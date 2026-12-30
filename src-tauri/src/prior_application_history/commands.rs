//! Resolve a saved Campaign shortlist occurrence in its original physical workspace.
#[cfg(target_os = "linux")]
use super::matching;
use super::verify;
use crate::{
    saved_goal_entries::{HeldChecks, Unavailable},
    vacancy_assessment::matching::{AssessmentBinding, Decision, ObservationVersion},
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{fs::File, path::Path};
use uuid::Uuid;

#[cfg_attr(
    not(target_os = "linux"),
    expect(
        dead_code,
        reason = "Validate both identifiers on every platform before refusing unsupported reads"
    )
)]
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ShortlistRow {
    pub(crate) campaign_id: Uuid,
    pub(crate) assessment_id: Uuid,
}

#[derive(PartialEq, Eq)]
pub(crate) struct OwnedPosting {
    pub(crate) assessment_id: Uuid,
    pub(crate) binding: AssessmentBinding,
    pub(crate) version: ObservationVersion,
    // This is the expected official lead, not evidence that it was saved.
    // Reports and public posting references do not require an adoption.
    #[cfg(target_os = "linux")]
    direct: Option<crate::vacancies::SavedVacancy>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PostingReference {
    pub(crate) goal_title: String,
    pub(crate) title: String,
    pub(crate) organization: Option<String>,
    pub(crate) source_url: String,
}

impl OwnedPosting {
    #[cfg(target_os = "linux")]
    pub(crate) fn direct_vacancy(&self) -> Result<&crate::vacancies::SavedVacancy, Unavailable> {
        self.direct.as_ref().ok_or(Unavailable)
    }

    pub(crate) fn reference(&self, goal: &crate::goals::Goal) -> PostingReference {
        PostingReference {
            goal_title: goal.title.clone(),
            title: self.version.title.clone(),
            organization: self.version.organization.clone(),
            source_url: self.version.source_url.clone(),
        }
    }
}

pub(in crate::campaign) fn original_version<'a>(
    db: &Connection,
    saved: &'a Decision,
) -> Result<&'a ObservationVersion, Unavailable> {
    original_observation(db, saved).map(|(version, _)| version)
}

fn original_observation<'a>(
    db: &Connection,
    saved: &'a Decision,
) -> Result<
    (
        &'a ObservationVersion,
        crate::vacancy_assessment::official_observation::OfficialObservation,
    ),
    Unavailable,
> {
    let source =
        verify::official_for_prior_application(db, &saved.binding).map_err(|_| Unavailable)?;
    let version = saved.observation.as_ref().ok_or(Unavailable)?;
    if version != &ObservationVersion::from(&source) {
        return Err(Unavailable);
    }
    Ok((version, source))
}

#[cfg(target_os = "linux")]
fn resolve(
    db: &Connection,
    goal: Uuid,
    row: ShortlistRow,
    require_latest: bool,
    read_rows: impl FnOnce() -> Result<Vec<private_sqlite::AssessmentReceiptRow>, Unavailable>,
) -> Result<OwnedPosting, Unavailable> {
    super::validate_campaign_store(db).map_err(|_| Unavailable)?;
    super::ids(1, &[row.campaign_id, row.assessment_id, goal]).map_err(|_| Unavailable)?;
    let mut scoped = read_rows()?;
    // The fixed projection ends at the exact selected member. The shortlist's winner
    // may be in any Campaign in this goal, including an ineligible newer assessment.
    let selected = scoped.pop().ok_or(Unavailable)?;
    if selected.request_id != row.assessment_id.to_string() {
        return Err(Unavailable);
    }
    let receipt = matching::shortlist_receipt(&selected.request_id, &selected.receipt, goal)
        .map_err(|_| Unavailable)?;
    let direct = receipt.is_direct();
    let saved = receipt.assessment;
    if saved.binding.campaign_id != row.campaign_id {
        return Err(Unavailable);
    }
    let (version, observation) = original_observation(db, &saved)?;
    let mut previous = selected.row_id;
    for newer in scoped.into_iter().rev() {
        if newer.row_id <= previous {
            return Err(Unavailable);
        }
        previous = newer.row_id;
        let assessment = matching::shortlist_receipt(&newer.request_id, &newer.receipt, goal)
            .map_err(|_| Unavailable)?
            .assessment;
        if require_latest
            && assessment
                .observation
                .is_some_and(|newer| newer.identity == version.identity)
        {
            return Err(Unavailable);
        }
    }
    let direct = if direct {
        crate::vacancy_store::VacancyStore::official_projection(&goal.to_string(), &observation)
            .ok()
            .map(|(vacancy, _)| vacancy)
    } else {
        None
    };
    Ok(OwnedPosting {
        assessment_id: row.assessment_id,
        version: version.clone(),
        binding: saved.binding,
        direct,
    })
}

#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(crate) struct OriginalEmployerOpening {
    company_url: String,
    email_digest: String,
    email: crate::vacancy_assessment::official_observation::ApplicationEmail,
}

#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
impl OriginalEmployerOpening {
    pub(crate) fn company_url(&self) -> &str {
        &self.company_url
    }

    pub(crate) fn matches_mail(&self, digest: &str, excerpt: &str, recipient: &str) -> bool {
        self.email_digest == digest
            && self.email.excerpt == excerpt
            && self.email.mailbox == recipient
    }
}

pub(crate) struct OriginalPosting {
    #[cfg(target_os = "linux")]
    pub(crate) form: crate::prior_application_history::OriginalReportForm,
    #[cfg(target_os = "linux")]
    pub(crate) changes: crate::prior_application_history::ReportChangeForm,
    #[cfg(target_os = "linux")]
    pub(crate) pages: crate::prior_application_history::HistoryContinuations,
    #[cfg(target_os = "linux")]
    parent: File,
    #[cfg(target_os = "linux")]
    campaign: File,
    #[cfg(target_os = "linux")]
    row: ShortlistRow,
    #[cfg(target_os = "linux")]
    selected: OwnedPosting,
    #[cfg(not(target_os = "linux"))]
    _unavailable: (),
}

#[cfg(target_os = "linux")]
impl OriginalPosting {
    pub(crate) fn open(
        profile: &Path,
        original_profile: &File,
        goal: Uuid,
        row: ShortlistRow,
        current: &dyn Fn() -> Result<(), Unavailable>,
    ) -> Result<Self, Unavailable> {
        let (parent, campaign) = Self::open_handles(profile, original_profile, current)?;
        let selected = Self::snapshot(
            profile,
            original_profile,
            (&parent, &campaign),
            (goal, row, true),
            current,
            HeldChecks {
                full: current,
                between_routes: current,
            },
            |selected, _, _, _| Ok(selected),
        )?;
        Ok(Self {
            form: Default::default(),
            changes: Default::default(),
            pages: Default::default(),
            parent,
            campaign,
            row,
            selected,
        })
    }

    fn open_handles(
        profile: &Path,
        original_profile: &File,
        current: &dyn Fn() -> Result<(), Unavailable>,
    ) -> Result<(File, File), Unavailable> {
        use std::{
            fs::OpenOptions,
            os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
        };
        current()?;
        let parent = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(profile.parent().ok_or(Unavailable)?)
            .map_err(|_| Unavailable)?;
        let campaign = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(
                Path::new("/proc/self/fd")
                    .join(original_profile.as_raw_fd().to_string())
                    .join(super::FILE),
            )
            .map_err(|_| Unavailable)?;
        Ok((parent, campaign))
    }

    #[cfg(feature = "protected-employer-discovery")]
    pub(crate) fn with_exact_mail_posting<T>(
        profile: &Path,
        original_profile: &File,
        goal: Uuid,
        row: ShortlistRow,
        current: &dyn Fn() -> Result<(), Unavailable>,
        project: impl FnOnce(
            &OwnedPosting,
            &OriginalEmployerOpening,
            &dyn Fn() -> Result<(), Unavailable>,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        let (parent, campaign) = Self::open_handles(profile, original_profile, current)?;
        Self::snapshot(
            profile,
            original_profile,
            (&parent, &campaign),
            (goal, row, false),
            current,
            HeldChecks {
                full: current,
                between_routes: current,
            },
            |posting, db, snapshot, witness| {
                let check = || {
                    snapshot()?;
                    (witness.full)()
                };
                posting.direct_vacancy()?;
                check()?;
                let (company_url, email_digest, email) =
                    verify::employer_opening_for_prior_application(
                        db,
                        &posting.binding,
                        &posting.version,
                    )
                    .map_err(|_| Unavailable)?;
                let opening = OriginalEmployerOpening {
                    company_url,
                    email_digest,
                    email,
                };
                let result = project(&posting, &opening, &check)?;
                check()?;
                Ok(result)
            },
        )
    }

    fn snapshot<T>(
        profile: &Path,
        original_profile: &File,
        handles: (&File, &File),
        (goal, row, require_latest): (Uuid, ShortlistRow, bool),
        current: &dyn Fn() -> Result<(), Unavailable>,
        held_current: HeldChecks<'_>,
        project: impl FnOnce(
            OwnedPosting,
            &Connection,
            &dyn Fn() -> Result<(), Unavailable>,
            HeldChecks<'_>,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        use std::os::fd::AsFd;
        let store = private_sqlite::PrivateStore {
            root_path: profile.parent().ok_or(Unavailable)?,
            root: handles.0.as_fd(),
            directory_name: profile
                .file_name()
                .and_then(|v| v.to_str())
                .ok_or(Unavailable)?,
            directory: original_profile.as_fd(),
            leaf_name: super::FILE,
            leaf: handles.1.as_fd(),
        };
        private_sqlite::read_snapshot_with_campaign_held_witness(
            store,
            || current().is_ok(),
            |db, verify, witness, assessments| {
                let check = || {
                    current()?;
                    verify().map_err(|_| Unavailable)
                };
                check()?;
                let selected = resolve(db, goal, row, require_latest, || {
                    assessments
                        .read(goal, row.assessment_id)
                        .map_err(|_| Unavailable)
                })?;
                let check_held = || {
                    (held_current.full)()?;
                    witness().map_err(|_| Unavailable)
                };
                let check_held_between_routes = || {
                    (held_current.between_routes)()?;
                    witness().map_err(|_| Unavailable)
                };
                check()?;
                let result = project(
                    selected,
                    db,
                    &check,
                    HeldChecks {
                        full: &check_held,
                        between_routes: &check_held_between_routes,
                    },
                )?;
                check()?;
                Ok(result)
            },
        )
    }

    pub(crate) fn with_current<T>(
        &self,
        profile: &Path,
        original_profile: &File,
        goal: Uuid,
        current: &dyn Fn() -> Result<(), Unavailable>,
        held_current: HeldChecks<'_>,
        use_posting: impl FnOnce(&OwnedPosting, HeldChecks<'_>) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        Self::snapshot(
            profile,
            original_profile,
            (&self.parent, &self.campaign),
            (goal, self.row, true),
            current,
            held_current,
            |selected, _, _, held_check| {
                if selected != self.selected {
                    return Err(Unavailable);
                }
                (held_check.full)()?;
                let result = use_posting(&self.selected, held_check)?;
                (held_check.full)()?;
                Ok(result)
            },
        )
    }
}

#[cfg(not(target_os = "linux"))]
impl OriginalPosting {
    pub(crate) fn open(
        _: &Path,
        _: &File,
        _: Uuid,
        _: ShortlistRow,
        _: &dyn Fn() -> Result<(), Unavailable>,
    ) -> Result<Self, Unavailable> {
        Err(Unavailable)
    }
    pub(crate) fn with_current<T>(
        &self,
        _: &Path,
        _: &File,
        _: Uuid,
        _: &dyn Fn() -> Result<(), Unavailable>,
        _: HeldChecks<'_>,
        _: impl FnOnce(&OwnedPosting, HeldChecks<'_>) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        Err(Unavailable)
    }
}
