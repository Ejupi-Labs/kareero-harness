use super::*;
use crate::{
    campaign::prior_application_history::{OriginalEmployerOpening, OriginalPosting, ShortlistRow},
    goal_agent::campaign_history::{
        EarlierMailCandidate, EarlierMailRead, earlier_mail_population, with_earlier_mail,
    },
};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(PartialEq, Eq)]
pub(crate) struct EarlierCampaignMail {
    pub(crate) title: String,
    pub(crate) settled_at: OffsetDateTime,
}

/// Verify the complete original goal population, lend every earlier candidate
/// through its exact producer, saved vacancy, packet and receipt, then prove the
/// unique match again before releasing a read-only summary.
pub(crate) fn find_earlier_campaign_mail(
    held: &HeldSavedGoal<'_>,
    goal: Uuid,
    cutoff: OffsetDateTime,
    current: &dyn Fn() -> Result<(), Unavailable>,
    mut matches: impl FnMut(
        &OwnedPosting,
        &OriginalEmployerOpening,
        &dyn Fn() -> Result<(), Unavailable>,
    ) -> Result<bool, Unavailable>,
) -> Result<EarlierCampaignMail, Unavailable> {
    let goal_id = goal.to_string();
    if held.goal.id != goal_id {
        return Err(Unavailable);
    }
    let live = || {
        current()?;
        held.check_current()
    };
    live()?;
    let population = earlier_mail_population(
        held.profile,
        held.original_profile,
        &goal_id,
        cutoff,
        || live().is_ok(),
    )
    .map_err(|_| Unavailable)?;
    let mut verify = |candidate: &EarlierMailCandidate| {
        OriginalPosting::with_exact_mail_posting(
            held.profile,
            held.original_profile,
            goal,
            ShortlistRow {
                campaign_id: candidate.campaign_id,
                assessment_id: candidate.assessment_id,
            },
            &live,
            |posting, opening, campaign_current| {
                let mut summary = None;
                with_saved_choice(held, posting, |choice, vacancy_current| {
                    let joined = || {
                        campaign_current()?;
                        vacancy_current()
                    };
                    let read = EarlierMailRead {
                        root: held.profile,
                        original: held.original_profile,
                        cutoff,
                        population: &population,
                        candidate,
                        opening,
                    };
                    let scope = OriginalCampaignMailScope {
                        assessment_id: posting.assessment_id,
                        binding: &posting.binding,
                        version: &posting.version,
                        selection: &choice.selection,
                    };
                    with_earlier_mail(
                        read,
                        scope,
                        || joined().is_ok(),
                        |operation, read| {
                            lend_packet(held, posting, choice, operation, read, &joined)
                        },
                        |title, original_current| {
                            let check = || original_current().map_err(|_| Unavailable);
                            check().map_err(|_| unavailable())?;
                            if matches(posting, opening, &check).map_err(|_| unavailable())? {
                                summary = Some((
                                    EarlierCampaignMail {
                                        title: title.to_owned(),
                                        settled_at: candidate.settled_at,
                                    },
                                    posting.binding.clone(),
                                    posting.version.clone(),
                                    opening.company_url().to_owned(),
                                    choice.selection.clone(),
                                    choice.source.clone(),
                                ));
                            }
                            check().map_err(|_| unavailable())
                        },
                    )
                    .map_err(|_| Unavailable)
                })?;
                Ok(summary)
            },
        )
    };
    let mut winner = None;
    for candidate in &population.candidates {
        if let Some(summary) = verify(candidate)? {
            if winner.is_some() {
                return Err(Unavailable);
            }
            winner = Some((candidate, summary));
        }
    }
    let (candidate, original) = winner.ok_or(Unavailable)?;
    let verified = verify(candidate)?
        .filter(|summary| summary == &original)
        .ok_or(Unavailable)?;
    live()?;
    Ok(verified.0)
}
