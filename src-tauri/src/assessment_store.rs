use crate::{
    goal_store::GoalStore,
    goals::{ErrorCode, validate_id},
    vacancies::{GetInput, SavedVacancy, VacancyError, stamp},
    vacancy_assessment::*,
    vacancy_store::{ASSESSMENTS, BROWSER_ASSESSMENTS, VacancyStore},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostingChoice {
    pub selection: Selection,
    pub source: EvidenceSource,
}
fn goal_title(dir: &Path, id: &str) -> Result<String, VacancyError> {
    GoalStore::new(dir)
        .get_existing_goal(id)
        .map(|g| g.title)
        .map_err(|e| {
            VacancyError::new(match e.code {
                ErrorCode::GoalNotFound => "goal_not_found",
                ErrorCode::Validation => "invalid_selection",
                _ => "store_unavailable",
            })
        })
}
fn record(db: &Connection, goal: &str, vacancy: &str) -> Result<SavedVacancy, VacancyError> {
    VacancyStore::get_in(db, goal, vacancy)?.ok_or(VacancyError::new("vacancy_not_found"))
}
fn db(dir: &Path) -> Result<Connection, VacancyError> {
    VacancyStore::new(dir)
        .connection(false)?
        .ok_or(VacancyError::new("vacancy_not_found"))
}
fn browser_choice(
    dir: &Path,
    goal: &str,
    goal_title: &str,
    id: &str,
) -> Result<Option<PostingChoice>, VacancyError> {
    let Some(key) = id.strip_prefix("browser:") else {
        return Ok(None);
    };
    let mut fields = key.split(':');
    let (Some(receipt), Some(operation), Some(digest), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(VacancyError::new("invalid_selection"));
    };
    let item = listing_inbox::Inbox::new(dir)
        .attached(goal, receipt, operation, digest)
        .map_err(|e| {
            if e == listing_inbox::InboxError::InvalidInput {
                VacancyError::new("invalid_selection")
            } else {
                VacancyError::store()
            }
        })?
        .ok_or(VacancyError::new("vacancy_not_found"))?;
    let source = EvidenceSource {
        goal_id: goal.into(),
        goal_title: goal_title.into(),
        vacancy_id: id.into(),
        listing_id: item.payload.source.listing_id.clone(),
        listing_title: item.payload.title.clone(),
        provider: "Browser".into(),
        posting_index: None,
        source: None,
        observed_at: item.payload.observed_at.clone(),
        last_checked_at: None,
        reference_state: "attached".into(),
        advertised_type: None,
        browser_observation: Some(item),
        official_source: None,
    };
    let selection = Selection {
        goal_id: goal.into(),
        vacancy_id: id.into(),
        posting_index: None,
        revision: evidence_revision(&source)?,
    };
    Ok(Some(PostingChoice { source, selection }))
}
pub(crate) fn choice(
    goal_title: &str,
    saved: &SavedVacancy,
    index: Option<usize>,
) -> Result<PostingChoice, VacancyError> {
    let source = match index {
        Some(i) => Some(
            saved
                .lead
                .sources
                .get(i)
                .ok_or(VacancyError::new("stale_evidence"))?
                .clone(),
        ),
        None if saved.lead.sources.is_empty() => None,
        None => return Err(VacancyError::new("stale_evidence")),
    };
    let evidence = EvidenceSource {
        goal_title: goal_title.to_owned(),
        goal_id: saved.goal_id.clone(),
        vacancy_id: saved.vacancy_id.clone(),
        listing_id: saved.lead.listing_id.clone(),
        listing_title: saved.lead.title.clone(),
        provider: saved.provider.clone(),
        posting_index: index,
        source,
        advertised_type: saved.lead.employment_type.clone(),
        observed_at: saved.observed_at.clone(),
        last_checked_at: Some(saved.last_checked_at.clone()),
        browser_observation: None,
        official_source: saved.official_source.clone(),
        reference_state: serde_json::to_value(saved.state)
            .map_err(|_| VacancyError::store())?
            .as_str()
            .ok_or_else(VacancyError::store)?
            .into(),
    };
    let selection = Selection {
        goal_id: saved.goal_id.clone(),
        vacancy_id: saved.vacancy_id.clone(),
        posting_index: index,
        revision: evidence_revision(&evidence)?,
    };
    Ok(PostingChoice {
        selection,
        source: evidence,
    })
}
pub(crate) fn evidence_revision(source: &EvidenceSource) -> Result<String, VacancyError> {
    let bytes = serde_json::to_vec(source).map_err(|_| VacancyError::store())?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}
pub fn choices(dir: &Path, input: GetInput) -> Result<Vec<PostingChoice>, VacancyError> {
    let goal = goal_title(dir, &input.goal_id)?;
    if let Some(choice) = browser_choice(dir, &input.goal_id, &goal, &input.vacancy_id)? {
        return Ok(vec![choice]);
    }
    let conn = db(dir)?;
    let saved = record(&conn, &input.goal_id, &input.vacancy_id)?;
    if saved.lead.sources.is_empty() {
        return Ok(vec![choice(&goal, &saved, None)?]);
    }
    (0..saved.lead.sources.len())
        .map(|i| choice(&goal, &saved, Some(i)))
        .collect()
}

pub(crate) fn existing_adopted_choice(
    dir: &Path,
    selection: &Selection,
) -> Result<PostingChoice, VacancyError> {
    let title = goal_title(dir, &selection.goal_id)?;
    VacancyStore::new(dir).with_existing_adopted(
        &selection.goal_id,
        &selection.vacancy_id,
        |saved| choice(&title, &saved, selection.posting_index),
        |error| error,
    )
}
fn review(
    picked: PostingChoice,
    draft: &AssessmentDraft,
    at: String,
) -> Result<Preview, VacancyError> {
    let selection = &draft.selection;
    if picked.selection != *selection {
        return Err(VacancyError::new("stale_evidence"));
    }
    let findings = compare(&picked.source, &draft.criteria)?;
    Ok(Preview {
        source: picked.source,
        findings,
        interpreted_at: at,
    })
}
pub fn preview(dir: &Path, draft: AssessmentDraft) -> Result<Preview, VacancyError> {
    let s = &draft.selection;
    let title = goal_title(dir, &s.goal_id)?;
    let picked = match browser_choice(dir, &s.goal_id, &title, &s.vacancy_id)? {
        Some(browser) => browser,
        None => choice(
            &title,
            &record(&db(dir)?, &s.goal_id, &s.vacancy_id)?,
            s.posting_index,
        )?,
    };
    review(picked, &draft, stamp(OffsetDateTime::now_utc())?)
}
fn version(db: &Connection) -> Result<i64, VacancyError> {
    Ok(db.pragma_query_value(None, "user_version", |r| r.get(0))?)
}
fn decode(
    json: String,
    goal: &str,
    vacancy: &str,
    operation: &str,
) -> Result<Assessment, VacancyError> {
    let a: Assessment = serde_json::from_str(&json).map_err(|_| VacancyError::store())?;
    let s = &a.request.draft.selection;
    if s.goal_id != goal
        || s.vacancy_id != vacancy
        || a.request.operation_id != operation
        || a.preview.source.goal_id != goal
        || a.preview.source.vacancy_id != vacancy
        || a.preview.source.posting_index != s.posting_index
        || a.request.interpreted_at != a.preview.interpreted_at
        || s.revision != evidence_revision(&a.preview.source)?
    {
        return Err(VacancyError::store());
    }
    Ok(a)
}
fn replay(db: &Connection, input: &SaveAssessment) -> Result<Option<Assessment>, VacancyError> {
    let version = version(db)?;
    if version == 1 {
        return Ok(None);
    }
    let query = if version == 3 {
        "SELECT goal_id,vacancy_id,record FROM vacancy_assessments WHERE operation_id=?1
         UNION ALL SELECT goal_id,vacancy_id,record FROM browser_assessments WHERE operation_id=?1"
    } else {
        "SELECT goal_id,vacancy_id,record FROM vacancy_assessments WHERE operation_id=?1"
    };
    let prior: Option<(String, String, String)> = db
        .query_row(query, [&input.operation_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let Some((goal, vacancy, json)) = prior else {
        return Ok(None);
    };
    let saved = decode(json, &goal, &vacancy, &input.operation_id)?;
    if saved.request != *input {
        return Err(VacancyError::new("assessment_conflict"));
    }
    Ok(Some(saved))
}
fn check_input(input: &SaveAssessment) -> Result<(), VacancyError> {
    validate_id(&input.operation_id).map_err(|_| VacancyError::new("invalid_operation"))?;
    OffsetDateTime::parse(&input.interpreted_at, &Rfc3339)
        .map_err(|_| VacancyError::new("invalid_operation"))?;
    Ok(())
}
pub fn check(dir: &Path, input: SaveAssessment) -> Result<Option<Assessment>, VacancyError> {
    check_input(&input)?;
    let selection = &input.draft.selection;
    let title = goal_title(dir, &selection.goal_id)?;
    let attached =
        browser_choice(dir, &selection.goal_id, &title, &selection.vacancy_id)?.is_some();
    let Some(mut conn) = VacancyStore::new(dir).connection(false)? else {
        return if attached {
            Ok(None)
        } else {
            Err(VacancyError::new("vacancy_not_found"))
        };
    };
    let tx = conn.transaction()?;
    if !attached {
        record(&tx, &selection.goal_id, &selection.vacancy_id)?;
    }
    replay(&tx, &input)
}
pub fn save(dir: &Path, input: SaveAssessment) -> Result<Assessment, VacancyError> {
    check_input(&input)?;
    let selection = &input.draft.selection;
    let title = goal_title(dir, &selection.goal_id)?;
    let browser = browser_choice(dir, &selection.goal_id, &title, &selection.vacancy_id)?;
    let attached = browser.is_some();
    let mut conn = VacancyStore::new(dir)
        .connection(attached)?
        .ok_or(VacancyError::new("vacancy_not_found"))?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let kept = if attached {
        None
    } else {
        Some(record(&tx, &selection.goal_id, &selection.vacancy_id)?)
    };
    if let Some(prior) = replay(&tx, &input)? {
        return Ok(prior);
    }
    let picked = match (browser, kept) {
        (Some(c), None) => c,
        (None, Some(kept)) => choice(&title, &kept, selection.posting_index)?,
        _ => return Err(VacancyError::store()),
    };
    let preview = review(picked, &input.draft, input.interpreted_at.clone())?;
    if version(&tx)? == 1 {
        tx.execute(ASSESSMENTS, [])?;
        tx.pragma_update(None, "user_version", 2)?;
    }
    if attached && version(&tx)? == 2 {
        tx.execute(BROWSER_ASSESSMENTS, [])?;
        tx.pragma_update(None, "user_version", 3)?;
    }
    let snapshot = Assessment {
        request: input,
        preview,
        saved_at: stamp(OffsetDateTime::now_utc())?,
    };
    let json = serde_json::to_string(&snapshot).map_err(|_| VacancyError::store())?;
    let s = &snapshot.request.draft.selection;
    let insert = if attached {
        "INSERT INTO browser_assessments(operation_id,goal_id,vacancy_id,record) VALUES(?,?,?,?)"
    } else {
        "INSERT INTO vacancy_assessments(operation_id,goal_id,vacancy_id,record) VALUES(?,?,?,?)"
    };
    tx.execute(
        insert,
        params![snapshot.request.operation_id, s.goal_id, s.vacancy_id, json],
    )?;
    tx.commit()
        .map_err(|_| VacancyError::new("assessment_save_uncertain"))?;
    Ok(snapshot)
}
pub fn history(dir: &Path, input: GetInput) -> Result<Vec<Assessment>, VacancyError> {
    let title = goal_title(dir, &input.goal_id)?;
    let attached = browser_choice(dir, &input.goal_id, &title, &input.vacancy_id)?.is_some();
    let Some(mut conn) = VacancyStore::new(dir).connection(false)? else {
        return if attached {
            Ok(Vec::new())
        } else {
            Err(VacancyError::new("vacancy_not_found"))
        };
    };
    let tx = conn.transaction()?;
    if !attached {
        record(&tx, &input.goal_id, &input.vacancy_id)?;
    }
    let first_schema = if attached { 3 } else { 2 };
    if version(&tx)? < first_schema {
        return Ok(Vec::new());
    }
    let query = if attached {
        "SELECT operation_id,record FROM browser_assessments WHERE goal_id=? AND vacancy_id=? ORDER BY rowid DESC"
    } else {
        "SELECT operation_id,record FROM vacancy_assessments WHERE goal_id=? AND vacancy_id=? ORDER BY rowid DESC"
    };
    let mut q = tx.prepare(query)?;
    let rows = q.query_map(params![input.goal_id, input.vacancy_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    rows.map(|row| {
        let (op, json) = row?;
        decode(json, &input.goal_id, &input.vacancy_id, &op)
    })
    .collect()
}
