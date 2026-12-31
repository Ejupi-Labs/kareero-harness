use super::*;
use crate::campaign::source_check;
use crate::vacancy_assessment::matching::{Citation, CriterionFinding, Status as DecisionStatus};
use std::collections::BTreeSet;
use tauri::Manager;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Shortlist {
    goal_id: Uuid,
    eligible: Vec<Entry>,
    other_decisions: Vec<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retained_panta: Option<panta_assessment::RetainedShortlist>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    campaign_id: Uuid,
    assessment_id: Uuid,
    title: Option<String>,
    location: Option<String>,
    source_host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    organization: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    current_posting: Option<CurrentPosting>,
    disposition: Disposition,
    rank: u8,
    findings: Vec<CriterionFinding>,
    holds: Vec<&'static str>,
    unresolved_citations: Vec<Citation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_check: Option<source_check::Status>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CurrentPosting {
    organization: Option<String>,
    source_url: String,
}

fn current_posting(observation: &OfficialObservation) -> Option<CurrentPosting> {
    // Eligibility has just rechecked the exact saved official observation. Its
    // public URL must still identify that publication, even without History.
    if observation.transport.is_some() || !observation.has_adoptable_identity() {
        return None;
    }
    if observation.identity.authority == "greenhouse" {
        let (tenant, posting_id) =
            provider_connections::greenhouse::publication_identity(&observation.source_url)?;
        if observation.identity.tenant != tenant
            || observation.identity.posting_id != posting_id
            || observation.api_url
                != format!("https://boards-api.greenhouse.io/v1/boards/{tenant}/jobs/{posting_id}")
        {
            return None;
        }
    }
    Some(CurrentPosting {
        organization: observation.organization.clone(),
        source_url: observation.source_url.clone(),
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Disposition {
    Eligible,
    AdoptionReview,
    NeedsReview,
    Skipped,
    Historical,
}

fn display_source(
    tx: &Transaction<'_>,
    binding: &AssessmentBinding,
) -> Result<Option<OfficialObservation>> {
    match verify::load_for_matching(tx, binding) {
        Err(Error::ReviewUnavailable) => Ok(None),
        result => result,
    }
}

/// Why a result which was eligible cannot be used, and what is missing.
fn unusable_reason(
    tx: &Transaction<'_>,
    binding: &AssessmentBinding,
    assessed: &MatchingPlan,
    assessment_only: bool,
    at: i64,
) -> Result<&'static str> {
    if let Some(newer) = source_check::replaced_by(tx, binding)? {
        let (revision, plan) = current_plan(tx, newer)?;
        let control = crate::campaign::worker::settings(tx, &newer.to_string(), revision)?;
        return Ok(if plan.goal_id != binding.goal_id {
            "A search for another goal read this posting again and replaced this result, so start a new campaign for this goal to assess the newer read."
        } else if plan.matching.is_none() {
            "A newer search read this posting again and replaced this result, but that search has no matching criteria and did not assess the posting, so start a new campaign with matching criteria."
        } else if control.revoked {
            "A newer search read this posting again and replaced this result, but that search was revoked before it assessed the posting, so start a new campaign to assess it."
        } else if plan.expires_at <= at {
            "A newer search read this posting again and replaced this result, but that search ended before it assessed the posting, so start a new campaign to assess it."
        } else if control.paused {
            "A newer search read this posting again and replaced this result, but the newer read is not assessed yet and that search is paused: choose Resume campaign in its Run settings, then Open retained candidates to assess it."
        } else {
            "A newer search read this posting again and replaced this result, but the newer read is not assessed yet: choose Open retained candidates on that search to assess it."
        });
    }
    let (revision, plan) = current_plan(tx, binding.campaign_id)?;
    Ok(
        if revision != binding.revision && plan.matching.as_ref() != Some(assessed) {
            if assessment_only {
                // Its criteria were never the plan's, so none of them changed.
                return Ok(
                    "The search plan was renewed after this result, so start a new campaign to assess the posting again.",
                );
            }
            "The matching criteria of this search plan changed after this result, so start a new campaign to assess the posting again."
        } else {
            "This saved result no longer passes the current eligibility check."
        },
    )
}

fn project(
    root: &Path,
    tx: &Transaction<'_>,
    saved: Decision,
    assessment_only: bool,
    at: i64,
) -> Result<Entry> {
    let (disposition, observation) = match saved.status {
        DecisionStatus::Eligible => {
            match eligible_source(root, tx, saved.binding.campaign_id, saved.assessment_id, at) {
                Ok((_, current)) => (Disposition::Eligible, Some(current)),
                Err(
                    Error::ReviewUnavailable | Error::ConnectionUnavailable | Error::StaleRevision,
                ) => {
                    let historical =
                        || display_source(tx, &saved.binding).map(|o| (Disposition::Historical, o));
                    if assessment_only {
                        match retained::adoption::reviewable(
                            root,
                            tx,
                            saved.binding.goal_id,
                            saved.binding.campaign_id,
                            saved.assessment_id,
                            at,
                        ) {
                            Ok(observation) => (Disposition::AdoptionReview, Some(observation)),
                            Err(
                                Error::ReviewUnavailable
                                | Error::ConnectionUnavailable
                                | Error::StaleRevision,
                            ) => historical()?,
                            Err(error) => return Err(error),
                        }
                    } else {
                        historical()?
                    }
                }
                Err(error) => return Err(error),
            }
        }
        DecisionStatus::NeedsReview => (
            Disposition::NeedsReview,
            display_source(tx, &saved.binding)?,
        ),
        DecisionStatus::Skipped => (Disposition::Skipped, display_source(tx, &saved.binding)?),
    };
    let source_host = observation
        .as_ref()
        .and_then(|source| reqwest::Url::parse(&source.source_url).ok())
        .and_then(|url| url.host_str().map(str::to_owned));
    let public = crate::campaign::prior_application_history::original_version(tx, &saved).ok();
    let current_posting = if disposition == Disposition::Eligible && public.is_none() {
        observation.as_ref().and_then(current_posting)
    } else {
        None
    };
    let organization = public.and_then(|source| source.organization.clone());
    let source_url = public.map(|source| source.source_url.clone());
    let original_title = public.map(|source| source.title.clone());
    let mut holds = saved
        .holds
        .into_iter()
        .map(|reason| reason.text())
        .collect::<Vec<_>>();
    // A result awaiting adoption cannot be sent, so it has nothing to check yet.
    let mut source_check =
        if saved.status == DecisionStatus::Eligible && disposition != Disposition::AdoptionReview {
            match source_check::status_in(tx, saved.binding.campaign_id, saved.assessment_id, at) {
                Ok(status) => Some(status),
                Err(Error::ReviewUnavailable) => None,
                Err(error) => return Err(error),
            }
        } else {
            None
        };
    if disposition == Disposition::Historical {
        // A newer read comes first: an earlier answer is about the replaced one.
        let withdrawn = source_check
            .as_ref()
            .filter(|check| !check.replaced)
            .and_then(|check| check.found)
            .and_then(source_check::Found::hold_text);
        holds.push(match withdrawn {
            Some(reason) => reason,
            None => {
                // Another check would change nothing, so none is offered.
                source_check = None;
                unusable_reason(tx, &saved.binding, &saved.plan, assessment_only, at)?
            }
        });
    }
    let (title, location) =
        observation.map_or((None, None), |source| (Some(source.title), source.location));
    Ok(Entry {
        campaign_id: saved.binding.campaign_id,
        assessment_id: saved.assessment_id,
        title: title.or(original_title),
        location,
        source_host,
        organization,
        source_url,
        current_posting,
        disposition,
        rank: saved.rank,
        findings: saved.findings,
        holds,
        unresolved_citations: saved.unresolved_citations,
        source_check,
    })
}

pub(in crate::campaign) fn list(root: &Path, goal_id: Uuid, at: i64) -> Result<Shortlist> {
    list_with_retained_panta(root, goal_id, at, false)
}

fn list_with_retained_panta(
    root: &Path,
    goal_id: Uuid,
    at: i64,
    include_retained_panta: bool,
) -> Result<Shortlist> {
    ids(1, &[goal_id])?;
    GoalStore::new(root)
        .get_existing_goal(&goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let mut view = Shortlist {
        goal_id,
        eligible: Vec::new(),
        other_decisions: Vec::new(),
        retained_panta: include_retained_panta.then(Default::default),
    };
    let Some(mut db) = open(root, false)? else {
        return Ok(view);
    };
    let tx = db.transaction().map_err(database_error)?;
    let mut stmt = tx
        .prepare(
            "SELECT id, receipt FROM requests
        WHERE json_extract(receipt, '$.kind')='vacancy_assessment'
          AND json_extract(receipt, '$.assessment.binding.goalId')=?1
        ORDER BY rowid DESC",
        )
        .map_err(database_error)?;
    let rows = stmt
        .query_map([goal_id.to_string()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(database_error)?;
    let mut seen = BTreeSet::new();
    for row in rows {
        let (id, receipt) = row.map_err(database_error)?;
        let receipt = shortlist_receipt(&id, &receipt, goal_id)?;
        let saved = receipt.assessment;
        if let Some(observation) = &saved.observation {
            let identity = &observation.identity;
            if !seen.insert((
                identity.authority.clone(),
                identity.tenant.clone(),
                identity.posting_id.clone(),
            )) {
                continue;
            }
        }
        let entry = project(
            root,
            &tx,
            saved,
            receipt.assessment_only_review_id.is_some(),
            at,
        )?;
        if entry.disposition == Disposition::Eligible {
            view.eligible.push(entry);
        } else {
            view.other_decisions.push(entry);
        }
    }
    view.eligible.sort_by(|left, right| {
        right
            .rank
            .cmp(&left.rank)
            .then_with(|| left.title.cmp(&right.title))
            .then_with(|| left.assessment_id.cmp(&right.assessment_id))
    });
    if include_retained_panta {
        view.retained_panta = Some(
            panta_assessment::retained_shortlist(root, &tx, goal_id, at)
                .unwrap_or_else(|_| panta_assessment::RetainedShortlist::unavailable()),
        );
    }
    Ok(view)
}

#[tauri::command]
pub(crate) fn list_goal_campaign_shortlist(
    app: tauri::AppHandle,
    goal_id: Uuid,
    include_retained_panta: Option<bool>,
) -> Result<Shortlist> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| Error::StoreUnavailable)?;
    if include_retained_panta == Some(true) {
        list_with_retained_panta(&root, goal_id, now(), true)
    } else {
        list(&root, goal_id, now())
    }
}

#[cfg(test)]
mod tests;
