use super::*;
use crate::vacancy_assessment::matching::{Citation, CriterionFinding, Status as DecisionStatus};
use std::collections::BTreeSet;
use tauri::Manager;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Shortlist {
    goal_id: Uuid,
    eligible: Vec<Entry>,
    other_decisions: Vec<Entry>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    campaign_id: Uuid,
    assessment_id: Uuid,
    title: Option<String>,
    location: Option<String>,
    source_host: Option<String>,
    disposition: Disposition,
    rank: u8,
    findings: Vec<CriterionFinding>,
    holds: Vec<&'static str>,
    unresolved_citations: Vec<Citation>,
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
    let mut holds = saved
        .holds
        .into_iter()
        .map(|reason| reason.text())
        .collect::<Vec<_>>();
    if disposition == Disposition::Historical {
        holds.push("This saved result no longer passes the current eligibility check.");
    }
    let (title, location) =
        observation.map_or((None, None), |source| (Some(source.title), source.location));
    Ok(Entry {
        campaign_id: saved.binding.campaign_id,
        assessment_id: saved.assessment_id,
        title,
        location,
        source_host,
        disposition,
        rank: saved.rank,
        findings: saved.findings,
        holds,
        unresolved_citations: saved.unresolved_citations,
    })
}

pub(in crate::campaign) fn list(root: &Path, goal_id: Uuid, at: i64) -> Result<Shortlist> {
    ids(1, &[goal_id])?;
    GoalStore::new(root)
        .get_existing_goal(&goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let mut view = Shortlist {
        goal_id,
        eligible: Vec::new(),
        other_decisions: Vec::new(),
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
        let receipt: Receipt = stored(&receipt)?;
        let saved = receipt.assessment;
        if receipt.version != 1
            || saved.binding.goal_id != goal_id
            || saved.assessment_id.to_string() != id
        {
            return Err(Error::StoreUnavailable);
        }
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
    Ok(view)
}

#[tauri::command]
pub(crate) fn list_goal_campaign_shortlist(
    app: tauri::AppHandle,
    goal_id: Uuid,
) -> Result<Shortlist> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| Error::StoreUnavailable)?;
    list(&root, goal_id, now())
}

#[cfg(test)]
mod tests;
