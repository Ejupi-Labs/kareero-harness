//! Resolve a saved official occurrence inside the existing selected child.
use super::{
    APPLICATION_ID, ASSESSMENTS, BROWSER_ASSESSMENTS, INDEX, OFFICIAL_PROVIDER, SCHEMA,
    VacancyStore,
};
use crate::{
    assessment_store::{self, PostingChoice},
    campaign::prior_application_history::OwnedPosting,
    saved_goal_entries::{HeldSavedGoal, Unavailable},
    vacancies::{OfficialVacancySource, SavedVacancy},
};
use private_sqlite::{
    CampaignVacancyRead, CampaignVacancySchema, PrivateStoreUnavailable,
    read_original_campaign_vacancy,
};
use std::{
    fs::OpenOptions,
    os::{
        fd::{AsFd, AsRawFd},
        unix::fs::OpenOptionsExt,
    },
    path::Path,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

fn same_publication(url: &str, official: &OfficialVacancySource) -> bool {
    if official.authority == "greenhouse" {
        return provider_connections::greenhouse::publication_identity(url).is_some_and(
            |(tenant, posting)| tenant == official.tenant && posting == official.posting_id,
        );
    }
    provider_connections::ats_posting::target(url).is_some_and(|target| {
        target.authority == official.authority
            && target.tenant == official.tenant
            && target.posting_id == official.posting_id
    })
}

// Greenhouse and ATS both bound each present detail before storing it.
// Count the original UTF-8 bytes, including any surrounding whitespace.
fn valid_earlier_detail(value: &str) -> bool {
    value.len() <= 1024
        && !value.trim().is_empty()
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
}

fn valid_predecessor(saved: &SavedVacancy) -> bool {
    let Some(prior) = &saved.previous_observation else {
        return true;
    };
    let Some(official) = &saved.official_source else {
        return false;
    };
    // validate_adoption checked the canonical stamp and strict ordering.
    // The writer projects whole Unix seconds into signed nanoseconds.
    let Ok(at) = OffsetDateTime::parse(&prior.observed_at, &Rfc3339) else {
        return false;
    };
    let lead = &prior.lead;
    if at.nanosecond() != 0
        || i64::try_from(at.unix_timestamp_nanos()).is_err()
        || !valid_earlier_detail(&lead.title)
        || !lead.employer.as_deref().is_none_or(valid_earlier_detail)
        || !lead
            .location_text
            .as_deref()
            .is_none_or(valid_earlier_detail)
        || !lead
            .job_url
            .as_deref()
            .is_some_and(|url| same_publication(url, official))
    {
        return false;
    }
    let mut expected = saved.lead.clone();
    expected.title.clone_from(&lead.title);
    expected.employer.clone_from(&lead.employer);
    expected.location_text.clone_from(&lead.location_text);
    expected.job_url.clone_from(&lead.job_url);
    let [source] = expected.sources.as_mut_slice() else {
        return false;
    };
    source.source_url.clone_from(&lead.job_url);
    source.observed_open_at = Some(prior.observed_at.clone());
    source.verified_open_at = Some(prior.observed_at.clone());
    source.last_seen_at = Some(prior.observed_at.clone());
    expected == *lead
}

/// Keep the current owner and selected SQLite snapshot together. Never
/// reopen the held goal or resolve the selection from the document packet.
pub(crate) fn with_saved_choice(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    read: impl FnOnce(&PostingChoice, &dyn Fn() -> Result<(), Unavailable>) -> Result<(), Unavailable>,
) -> Result<(), Unavailable> {
    held.check_current()?;
    let expected = posting.direct_vacancy()?;
    let goal = posting.binding.goal_id;
    if goal.to_string() != held.goal.id || expected.goal_id != held.goal.id {
        return Err(Unavailable);
    }
    let main = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
        .open(
            Path::new("/proc/self/fd")
                .join(held.original_profile.as_raw_fd().to_string())
                .join("goal-vacancies.sqlite3"),
        )
        .map_err(|_| Unavailable)?;
    let source = CampaignVacancyRead {
        profile: held.profile,
        directory: held.original_profile.as_fd(),
        main: main.as_fd(),
        goal,
        listing: &expected.lead.listing_id,
        vacancy: &expected.vacancy_id,
        schema: CampaignVacancySchema {
            application_id: APPLICATION_ID,
            table: SCHEMA,
            index: INDEX,
            assessments: ASSESSMENTS,
            browser: BROWSER_ASSESSMENTS,
        },
    };
    read_original_campaign_vacancy(
        source,
        |_| held.check_current().is_ok(),
        |row, live| {
            let saved = VacancyStore::validate_adoption(
                &held.goal.id,
                &expected.vacancy_id,
                OFFICIAL_PROVIDER,
                &expected.lead.listing_id,
                row.checked_ns,
                row.record,
            )
            .map_err(|_| PrivateStoreUnavailable)?;
            if saved.official_source != expected.official_source
                || saved.lead != expected.lead
                || saved.observed_at != expected.observed_at
                || !valid_predecessor(&saved)
            {
                return Err(PrivateStoreUnavailable);
            }
            // A saved official adoption has exactly one source. A valid changed
            // row contributes its actual reference state to the evidence revision.
            let choice = assessment_store::choice(&held.goal.title, &saved, Some(0))
                .map_err(|_| PrivateStoreUnavailable)?;
            live()?;
            read(&choice, &|| live().map_err(|_| Unavailable)).map_err(|_| PrivateStoreUnavailable)
        },
    )
    .map_err(|_| Unavailable)
}
