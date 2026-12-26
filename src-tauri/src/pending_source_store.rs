//! Explicitly retained Panta references and durable operation fences.
use crate::{
    vacancies::{Lead, VacancyError},
    vacancy_store::open_destination_database,
};
use rusqlite::{Connection, TransactionBehavior, params, types::ValueRef};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use uuid::Uuid;

#[cfg(target_os = "linux")]
mod retained;
#[cfg(target_os = "linux")]
pub(crate) use retained::{
    RecoverySource, check_retained_source, check_retained_source_id,
    keep_retained_source_with_commit, recovery_source_ids,
};

#[cfg(all(test, target_os = "linux"))]
pub(crate) use retained::keep_retained_source;

const LEAF: &str = "pending-panta-sources-v2.sqlite3";
const APP: i64 = 0x4b505352;
const SCHEMA: &str = "CREATE TABLE pending_sources(id TEXT PRIMARY KEY NOT NULL, goal_id TEXT NOT NULL, operation_id TEXT UNIQUE NOT NULL, tuple_hash TEXT NOT NULL, state INTEGER NOT NULL CHECK(state IN (0,1,2)), record TEXT, digest TEXT, CHECK((state=0 AND record IS NOT NULL AND digest IS NOT NULL) OR (state IN (1,2) AND record IS NULL AND digest IS NULL))) STRICT";
const LIMIT: usize = 1000;
const MAX_RECORD: usize = 65536;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PendingSource {
    pub id: String,
    pub goal_id: String,
    pub read_id: String,
    pub operation_id: String,
    pub lead: Lead,
    pub reasons: Vec<String>,
    pub observed_at: String,
}

fn hash_fields(fields: &[&str]) -> String {
    let mut hash = Sha256::new();
    for field in fields {
        hash.update((field.len() as u64).to_be_bytes());
        hash.update(field.as_bytes());
    }
    format!("{:x}", hash.finalize())
}
fn tuple(goal: &str, read: &str, listing: &str) -> String {
    hash_fields(&[goal, read, listing])
}
fn id(goal: &str, read: &str, listing: &str, operation: &str) -> String {
    hash_fields(&[goal, read, listing, operation])
}
fn valid_operation(s: &str) -> bool {
    Uuid::parse_str(s)
        .ok()
        .is_some_and(|id| id.get_version_num() == 4 && id.to_string() == s)
}
fn valid_input(read: &str, listing: &str, operation: &str) -> bool {
    !read.is_empty()
        && read.len() <= 512
        && !listing.is_empty()
        && listing.len() <= 500
        && valid_operation(operation)
}
fn validate(
    row: &PendingSource,
    goal: &str,
    expected: &str,
    operation: &str,
    tuple_hash: &str,
) -> Result<(), VacancyError> {
    if row.goal_id != goal
        || row.id != expected
        || row.operation_id != operation
        || !valid_input(&row.read_id, &row.lead.listing_id, operation)
        || row.id != id(goal, &row.read_id, &row.lead.listing_id, operation)
        || tuple(goal, &row.read_id, &row.lead.listing_id) != tuple_hash
        || !row.lead.pending_links_valid()
        || row.observed_at.len() > 64
        || time::OffsetDateTime::parse(
            &row.observed_at,
            &time::format_description::well_known::Rfc3339,
        )
        .is_err()
        || row.reasons.is_empty()
        || row.reasons.len() > 4
        || row
            .reasons
            .iter()
            .enumerate()
            .any(|(i, r)| row.reasons[..i].contains(r))
        || row.reasons.iter().any(|r| {
            !matches!(
                r.as_str(),
                "source_status" | "workplace" | "region" | "engagement"
            )
        })
    {
        return Err(VacancyError::store());
    }
    Ok(())
}

pub(crate) fn connection(dir: &Path, create: bool) -> Result<Option<Connection>, VacancyError> {
    let Some(mut db) = open_destination_database(dir, LEAF, create)? else {
        return Ok(None);
    };
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if empty(&tx)? {
            if create {
                initialize(&tx)?;
            } else {
                // A creator may have created the file but not yet begun its schema transaction.
                // Release our SQLite lock before waiting; an abandoned file still fails closed.
                drop(tx);
                if Instant::now() >= deadline {
                    return Err(VacancyError::store());
                }
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
        } else {
            validate_schema(&tx)?;
        }
        tx.commit()?;
        return Ok(Some(db));
    }
}

fn empty(db: &Connection) -> Result<bool, VacancyError> {
    Ok(schema_state(db)? == (0, 0, 0))
}

fn schema_state(db: &Connection) -> Result<(i64, i64, i64), VacancyError> {
    let app = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    let version = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let count = db.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL",
        [],
        |r| r.get(0),
    )?;
    Ok((app, version, count))
}

fn initialize(db: &Connection) -> Result<(), VacancyError> {
    db.execute(SCHEMA, [])?;
    db.pragma_update(None, "application_id", APP)?;
    db.pragma_update(None, "user_version", 2)?;
    Ok(())
}

fn validate_schema(db: &Connection) -> Result<(), VacancyError> {
    let valid: i64 = db.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE name='pending_sources' AND sql=?1",
        [SCHEMA],
        |r| r.get(0),
    )?;
    if schema_state(db)? != (APP, 2, 1) || valid != 1 {
        return Err(VacancyError::store());
    }
    Ok(())
}

#[derive(Debug)]
pub enum Existing {
    Missing,
    Active(Box<PendingSource>),
    Removed,
    Rejected,
}
fn text_at<'a>(
    row: &'a rusqlite::Row<'_>,
    index: usize,
    limit: usize,
) -> Result<&'a str, VacancyError> {
    match row.get_ref(index)? {
        ValueRef::Text(bytes) if bytes.len() <= limit => {
            std::str::from_utf8(bytes).map_err(|_| VacancyError::store())
        }
        _ => Err(VacancyError::store()),
    }
}
// Borrow SQLite text, check its length and digest, then deserialize one row at a time.
fn read_row(
    row: &rusqlite::Row<'_>,
    goal: &str,
) -> Result<(String, String, String, Existing), VacancyError> {
    let key = text_at(row, 0, 64)?;
    let operation = text_at(row, 1, 36)?;
    let tuple_hash = text_at(row, 2, 64)?;
    if key.len() != 64
        || tuple_hash.len() != 64
        || !key
            .bytes()
            .chain(tuple_hash.bytes())
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || !valid_operation(operation)
    {
        return Err(VacancyError::store());
    }
    let state: i64 = row.get(3)?;
    let item = match state {
        0 => {
            let record = text_at(row, 4, MAX_RECORD)?;
            let digest = text_at(row, 5, 64)?;
            if digest != format!("{:x}", Sha256::digest(record.as_bytes())) {
                return Err(VacancyError::store());
            }
            let parsed: Box<PendingSource> =
                serde_json::from_str(record).map_err(|_| VacancyError::store())?;
            validate(&parsed, goal, key, operation, tuple_hash)?;
            Existing::Active(parsed)
        }
        1 | 2
            if matches!(row.get_ref(4)?, ValueRef::Null)
                && matches!(row.get_ref(5)?, ValueRef::Null) =>
        {
            if state == 1 {
                Existing::Removed
            } else {
                Existing::Rejected
            }
        }
        _ => return Err(VacancyError::store()),
    };
    Ok((
        key.to_owned(),
        operation.to_owned(),
        tuple_hash.to_owned(),
        item,
    ))
}

fn operation_in(
    db: &Connection,
    goal: &str,
    read: &str,
    listing: &str,
    operation: &str,
) -> Result<Existing, VacancyError> {
    if !valid_input(read, listing, operation) {
        return Err(VacancyError::new("validation"));
    }
    let mut stmt = db.prepare("SELECT id,operation_id,tuple_hash,state,record,digest,goal_id FROM pending_sources WHERE operation_id=?1")?;
    let mut rows = stmt.query([operation])?;
    let Some(row) = rows.next()? else {
        return Ok(Existing::Missing);
    };
    if text_at(row, 6, 64)? != goal {
        return Err(VacancyError::new("validation"));
    }
    let (key, _, pair, existing) = read_row(row, goal)?;
    if key != id(goal, read, listing, operation) || pair != tuple(goal, read, listing) {
        return Err(VacancyError::new("validation"));
    }
    Ok(existing)
}
pub fn operation(
    dir: &Path,
    goal: &str,
    read: &str,
    listing: &str,
    operation: &str,
) -> Result<Existing, VacancyError> {
    if !valid_input(read, listing, operation) {
        return Err(VacancyError::new("validation"));
    }
    let Some(db) = connection(dir, false)? else {
        return Ok(Existing::Missing);
    };
    operation_in(&db, goal, read, listing, operation)
}
pub fn outcome(value: Existing) -> Result<Option<PendingSource>, VacancyError> {
    match value {
        Existing::Missing => Ok(None),
        Existing::Active(row) => Ok(Some(*row)),
        Existing::Removed => Err(VacancyError::new("source_removed")),
        Existing::Rejected => Err(VacancyError::new("source_already_kept")),
    }
}

pub fn keep(
    dir: &Path,
    goal: &str,
    read: &str,
    operation: &str,
    lead: Lead,
    reasons: Vec<String>,
    observed_at: String,
) -> Result<PendingSource, VacancyError> {
    let candidate = KeepCandidate::new(goal, read, operation, lead, reasons, observed_at)?;
    let mut db = connection(dir, true)?.ok_or_else(VacancyError::store)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let disposition = candidate.keep_in(&tx)?;
    tx.commit()?;
    outcome(disposition)?.ok_or_else(VacancyError::store)
}

struct KeepCandidate {
    row: PendingSource,
    pair: String,
    record: String,
    digest: String,
}

impl KeepCandidate {
    fn new(
        goal: &str,
        read: &str,
        operation: &str,
        lead: Lead,
        reasons: Vec<String>,
        observed_at: String,
    ) -> Result<Self, VacancyError> {
        if !valid_input(read, &lead.listing_id, operation) {
            return Err(VacancyError::new("validation"));
        }
        let row = PendingSource {
            id: id(goal, read, &lead.listing_id, operation),
            goal_id: goal.into(),
            read_id: read.into(),
            operation_id: operation.into(),
            lead,
            reasons,
            observed_at,
        };
        let pair = tuple(goal, read, &row.lead.listing_id);
        validate(&row, goal, &row.id, operation, &pair)?;
        let record = serde_json::to_string(&row).map_err(|_| VacancyError::store())?;
        if record.len() > MAX_RECORD {
            return Err(VacancyError::store());
        }
        let digest = format!("{:x}", Sha256::digest(record.as_bytes()));
        Ok(Self {
            row,
            pair,
            record,
            digest,
        })
    }

    fn keep_in(self, db: &Connection) -> Result<Existing, VacancyError> {
        let Self {
            row,
            pair,
            record,
            digest,
        } = self;
        let goal = &row.goal_id;
        let operation = &row.operation_id;
        let read = &row.read_id;
        let existing = operation_in(db, goal, read, &row.lead.listing_id, operation)?;
        if !matches!(existing, Existing::Missing) {
            return Ok(existing);
        }
        let count: i64 = db.query_row(
            "SELECT count(*) FROM pending_sources WHERE goal_id=?1",
            [goal],
            |r| r.get(0),
        )?;
        if count >= LIMIT as i64 {
            return Err(VacancyError::new("source_limit"));
        }
        let active = {
            let mut stmt = db.prepare("SELECT id,operation_id,tuple_hash,state,record,digest FROM pending_sources WHERE goal_id=?1 AND tuple_hash=?2 AND state=0 LIMIT 2")?;
            let mut rows = stmt.query(params![goal, pair])?;
            if let Some(first) = rows.next()? {
                if !matches!(read_row(first, goal)?.3, Existing::Active(_))
                    || rows.next()?.is_some()
                {
                    return Err(VacancyError::store());
                }
                true
            } else {
                false
            }
        };
        if active {
            db.execute("INSERT INTO pending_sources(id,goal_id,operation_id,tuple_hash,state,record,digest) VALUES (?1,?2,?3,?4,2,NULL,NULL)", params![row.id, goal, operation, pair])?;
            return Ok(Existing::Rejected);
        }
        db.execute("INSERT INTO pending_sources(id,goal_id,operation_id,tuple_hash,state,record,digest) VALUES (?1,?2,?3,?4,0,?5,?6)", params![row.id, goal, operation, pair, record, digest])?;
        Ok(Existing::Active(Box::new(row)))
    }
}

pub fn list(dir: &Path, goal: &str) -> Result<Vec<PendingSource>, VacancyError> {
    let Some(db) = connection(dir, false)? else {
        return Ok(Vec::new());
    };
    let mut stmt = db.prepare("SELECT id,operation_id,tuple_hash,state,record,digest FROM pending_sources WHERE goal_id=?1 ORDER BY id LIMIT 1001")?;
    let mut rows = stmt.query([goal])?;
    let mut result = Vec::new();
    let mut seen = 0usize;
    while let Some(row) = rows.next()? {
        seen += 1;
        if seen > LIMIT {
            return Err(VacancyError::store());
        }
        if let (_, _, _, Existing::Active(item)) = read_row(row, goal)? {
            result.push(*item)
        }
    }
    Ok(result)
}
pub fn get(dir: &Path, goal: &str, key: &str) -> Result<Option<PendingSource>, VacancyError> {
    if key.len() != 64 {
        return Err(VacancyError::new("validation"));
    }
    let Some(db) = connection(dir, false)? else {
        return Ok(None);
    };
    get_in(&db, goal, key)
}
pub(crate) fn get_in(
    db: &Connection,
    goal: &str,
    key: &str,
) -> Result<Option<PendingSource>, VacancyError> {
    if key.len() != 64 {
        return Err(VacancyError::new("validation"));
    }
    let mut stmt = db.prepare("SELECT id,operation_id,tuple_hash,state,record,digest FROM pending_sources WHERE goal_id=?1 AND id=?2")?;
    let mut rows = stmt.query(params![goal, key])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    match read_row(row, goal)?.3 {
        Existing::Active(item) => Ok(Some(*item)),
        Existing::Removed | Existing::Rejected => Ok(None),
        Existing::Missing => Err(VacancyError::store()),
    }
}
pub fn remove(dir: &Path, goal: &str, key: &str) -> Result<bool, VacancyError> {
    if key.len() != 64 {
        return Err(VacancyError::new("validation"));
    }
    let Some(mut db) = connection(dir, false)? else {
        return Ok(false);
    };
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let updated = tx.execute("UPDATE pending_sources SET state=1,record=NULL,digest=NULL WHERE id=?1 AND goal_id=?2 AND state=0", params![key, goal])? == 1;
    tx.commit()?;
    Ok(updated)
}
