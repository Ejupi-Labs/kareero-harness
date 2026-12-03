#[cfg(test)]
#[path = "direction_comparison_tests.rs"]
mod tests;

use crate::goals::validate_id;
use crate::profile_fact_store::{ProfileFactStore, comparison_fact, validate_schema};
use crate::profile_facts::ProfileFact;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub(crate) const TABLE: &str = "CREATE TABLE direction_decisions (operation_id TEXT PRIMARY KEY NOT NULL, comparison_id TEXT NOT NULL, previous_id TEXT UNIQUE, request TEXT NOT NULL, confirmed_fact TEXT, decided_at TEXT NOT NULL, CHECK ((previous_id IS NULL AND comparison_id=operation_id AND confirmed_fact IS NOT NULL) OR (previous_id IS NOT NULL AND comparison_id<>operation_id AND confirmed_fact IS NULL)))";
pub(crate) const ORDER_INDEX: &str =
    "CREATE INDEX direction_history ON direction_decisions(comparison_id)";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DirectionExample {
    pub direction: String,
    pub example: String,
    pub source: String,
    pub excerpt: String,
    pub transfer: Option<String>,
    pub open_question: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Evidence {
    pub fact_id: String,
    pub fact_revision: String,
    pub options: [DirectionExample; 2],
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    First,
    Second,
    Deferred,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DecisionRequest {
    pub comparison_id: String,
    pub operation_id: String,
    pub previous_revision: Option<String>,
    pub evidence: Option<Evidence>,
    pub choice: Choice,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub comparison_id: String,
    pub revision: String,
    pub fact: ProfileFact,
    pub options: [DirectionExample; 2],
    pub choice: Choice,
    pub decided_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionReceipt {
    pub request: DecisionRequest,
    pub decided_at: String,
    pub current: Comparison,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectionError {
    Invalid,
    FactChanged,
    Conflict,
    Unchanged,
    Unavailable,
}
use DirectionError::*;

impl From<rusqlite::Error> for DirectionError {
    fn from(_: rusqlite::Error) -> Self {
        Unavailable
    }
}
impl From<serde_json::Error> for DirectionError {
    fn from(_: serde_json::Error) -> Self {
        Unavailable
    }
}

fn text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= max
        && value
            .chars()
            .all(|c| !c.is_control() || c == '\n' || c == '\t')
}

impl DecisionRequest {
    fn validate(&self) -> Result<(), DirectionError> {
        for id in [&self.comparison_id, &self.operation_id] {
            validate_id(id).map_err(|_| Invalid)?;
        }
        match (&self.previous_revision, &self.evidence) {
            (None, Some(e)) if self.comparison_id == self.operation_id => {
                for id in [&e.fact_id, &e.fact_revision] {
                    validate_id(id).map_err(|_| Invalid)?;
                }
                for v in &e.options {
                    if !(text(&v.direction, 120)
                        && text(&v.example, 200)
                        && text(&v.source, 2048)
                        && text(&v.excerpt, 1600)
                        && v.transfer.as_deref().is_none_or(|s| text(s, 1200))
                        && ((v.open_question.is_empty() && v.transfer.is_some())
                            || text(&v.open_question, 600)))
                    {
                        return Err(Invalid);
                    }
                }
                if e.options[0].direction.to_lowercase() == e.options[1].direction.to_lowercase() {
                    return Err(Invalid);
                }
            }
            (Some(base), None)
                if self.comparison_id != self.operation_id && base != &self.operation_id =>
            {
                validate_id(base).map_err(|_| Invalid)?;
            }
            _ => return Err(Invalid),
        }
        Ok(())
    }
}

fn version(db: &Connection) -> Result<i64, DirectionError> {
    Ok(db.pragma_query_value(None, "user_version", |r| r.get(0))?)
}

fn lookup(db: &Connection, id: &str) -> Result<Option<Comparison>, DirectionError> {
    let mut statement = db.prepare("SELECT operation_id,previous_id,request,confirmed_fact,decided_at FROM direction_decisions WHERE comparison_id=? ORDER BY rowid")?;
    let mut rows = statement.query([id])?;
    let mut current: Option<Comparison> = None;
    while let Some(row) = rows.next()? {
        let op: String = row.get(0)?;
        let base: Option<String> = row.get(1)?;
        let req: DecisionRequest = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let fact: Option<String> = row.get(3)?;
        let at: String = row.get(4)?;
        req.validate().map_err(|_| Unavailable)?;
        if req.comparison_id != id
            || req.operation_id != op
            || req.previous_revision != base
            || base.as_deref() != current.as_ref().map(|c| c.revision.as_str())
            || OffsetDateTime::parse(&at, &Rfc3339).is_err()
        {
            return Err(Unavailable);
        }
        match (&mut current, req.evidence, fact) {
            (None, Some(e), Some(raw)) => {
                let fact: ProfileFact = serde_json::from_str(&raw)?;
                if fact.id != e.fact_id || fact.revision != e.fact_revision {
                    return Err(Unavailable);
                }
                current = Some(Comparison {
                    comparison_id: id.into(),
                    revision: op,
                    fact,
                    options: e.options,
                    choice: req.choice,
                    decided_at: at,
                });
            }
            (Some(c), None, None) => {
                c.revision = op;
                c.choice = req.choice;
                c.decided_at = at;
            }
            _ => return Err(Unavailable),
        }
    }
    Ok(current)
}

fn prior(
    db: &Connection,
    req: &DecisionRequest,
) -> Result<Option<DecisionReceipt>, DirectionError> {
    let row: Option<(String, String, String)> = db
        .query_row(
            "SELECT comparison_id,request,decided_at FROM direction_decisions WHERE operation_id=?",
            [&req.operation_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((id, raw, at)) = row else {
        return Ok(None);
    };
    if id != req.comparison_id || serde_json::from_str::<DecisionRequest>(&raw)? != *req {
        return Err(Conflict);
    }
    Ok(Some(DecisionReceipt {
        request: req.clone(),
        decided_at: at,
        current: lookup(db, &id)?.ok_or(Unavailable)?,
    }))
}

impl ProfileFactStore {
    pub fn direction_comparisons(&self) -> Result<Vec<Comparison>, DirectionError> {
        let Some(mut db) = self.connection(false).map_err(|_| Unavailable)? else {
            return Ok(vec![]);
        };
        let tx = db.transaction()?;
        validate_schema(&tx).map_err(|_| Unavailable)?;
        if version(&tx)? == 1 {
            return Ok(vec![]);
        }
        let mut stmt=tx.prepare("SELECT comparison_id FROM direction_decisions GROUP BY comparison_id ORDER BY max(rowid) DESC")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        ids.iter()
            .map(|id| lookup(&tx, id)?.ok_or(Unavailable))
            .collect()
    }
    pub fn check_direction(
        &self,
        req: &DecisionRequest,
    ) -> Result<Option<DecisionReceipt>, DirectionError> {
        req.validate()?;
        let Some(mut db) = self.connection(false).map_err(|_| Unavailable)? else {
            return Ok(None);
        };
        let tx = db.transaction()?;
        validate_schema(&tx).map_err(|_| Unavailable)?;
        if version(&tx)? == 1 {
            return Ok(None);
        }
        prior(&tx, req)
    }
    pub fn choose_direction(
        &self,
        req: DecisionRequest,
    ) -> Result<DecisionReceipt, DirectionError> {
        req.validate()?;
        let mut db = self
            .connection(false)
            .map_err(|_| Unavailable)?
            .ok_or(FactChanged)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_schema(&tx).map_err(|_| Unavailable)?;
        if version(&tx)? == 1 {
            tx.execute(TABLE, [])?;
            tx.execute(ORDER_INDEX, [])?;
            tx.pragma_update(None, "user_version", 2)?;
        }
        if let Some(old) = prior(&tx, &req)? {
            return Ok(old);
        }
        let current = lookup(&tx, &req.comparison_id)?;
        if req.previous_revision.as_deref() != current.as_ref().map(|c| c.revision.as_str()) {
            return Err(Conflict);
        }
        if current.as_ref().is_some_and(|c| c.choice == req.choice) {
            return Err(Unchanged);
        }
        let snapshot = match &req.evidence {
            None => None,
            Some(e) => {
                let fact = comparison_fact(&tx, &e.fact_id)
                    .map_err(|_| Unavailable)?
                    .ok_or(FactChanged)?;
                if fact.revision != e.fact_revision {
                    return Err(FactChanged);
                }
                Some(serde_json::to_string(&fact)?)
            }
        };
        let decided_at = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|_| Unavailable)?;
        tx.execute("INSERT INTO direction_decisions(operation_id,comparison_id,previous_id,request,confirmed_fact,decided_at) VALUES (?,?,?,?,?,?)",
            params![req.operation_id,req.comparison_id,req.previous_revision,serde_json::to_string(&req)?,snapshot,decided_at])?;
        let result = prior(&tx, &req)?.ok_or(Unavailable)?;
        tx.commit()?;
        Ok(result)
    }
}

async fn local<T: Send + 'static>(
    app: tauri::AppHandle,
    work: impl FnOnce(ProfileFactStore) -> Result<T, DirectionError> + Send + 'static,
) -> Result<T, DirectionError> {
    use tauri::Manager;
    let root = app.path().app_local_data_dir().map_err(|_| Unavailable)?;
    tauri::async_runtime::spawn_blocking(move || work(ProfileFactStore::new(root)))
        .await
        .map_err(|_| Unavailable)?
}
#[tauri::command]
pub async fn list_direction_comparisons(
    app: tauri::AppHandle,
) -> Result<Vec<Comparison>, DirectionError> {
    local(app, |s| s.direction_comparisons()).await
}
#[tauri::command]
pub async fn save_direction_choice(
    app: tauri::AppHandle,
    input: DecisionRequest,
) -> Result<DecisionReceipt, DirectionError> {
    local(app, move |s| s.choose_direction(input)).await
}
#[tauri::command]
pub async fn check_direction_choice(
    app: tauri::AppHandle,
    input: DecisionRequest,
) -> Result<Option<DecisionReceipt>, DirectionError> {
    local(app, move |s| s.check_direction(&input)).await
}
