use super::{ActionState, ApplicationSummary, PortalReceipt, Result, ReviewedAction};
use crate::store_file::{StoreFile, directory_exists};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{fs, io::ErrorKind, path::Path, time::Duration};

const FILE: &str = "application-actions.sqlite3";
const APP_ID: i64 = 0x4b434150;
const TABLE: &str = "CREATE TABLE applications(attempt TEXT PRIMARY KEY NOT NULL,preview TEXT UNIQUE NOT NULL,digest TEXT NOT NULL,goal TEXT NOT NULL,vacancy TEXT NOT NULL,destination TEXT NOT NULL,state TEXT NOT NULL CHECK(state IN ('approved','stopped','unconfirmed','sent','retryAvailable')),summary TEXT NOT NULL,review TEXT NOT NULL,payload TEXT NOT NULL,generation INTEGER NOT NULL DEFAULT 0 CHECK(generation>=0)) STRICT";

const INDEX: &str = "CREATE UNIQUE INDEX one_active_application ON applications(goal,vacancy,destination) WHERE state!='stopped'";

fn db_error(_: rusqlite::Error) -> &'static str {
    "application_store_unavailable"
}
fn missing(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
        Err(_) => Err("application_store_unavailable"),
    }
}
fn open(dir: &Path, write: bool, create: bool) -> Result<Option<(Connection, StoreFile)>> {
    if !directory_exists(dir).map_err(|_| "application_store_unavailable")? {
        return if create {
            Err("application_store_unavailable")
        } else {
            Ok(None)
        };
    }
    let path = dir.join(FILE);
    if missing(&path)? {
        for suffix in ["-wal", "-shm", "-journal"] {
            if !missing(&dir.join(format!("{FILE}{suffix}")))? {
                return Err("application_store_unavailable");
            }
        }
        if !create {
            return Ok(None);
        }
        let staging = tempfile::Builder::new()
            .prefix(".application-init-")
            .tempfile_in(dir)
            .map_err(|_| "application_store_unavailable")?
            .into_temp_path();
        {
            let init = Connection::open_with_flags(
                &staging,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )
            .map_err(db_error)?;
            init.execute_batch(
                "PRAGMA journal_mode=DELETE;PRAGMA synchronous=FULL;BEGIN IMMEDIATE",
            )
            .map_err(db_error)?;
            init.execute(TABLE, []).map_err(db_error)?;
            init.execute(INDEX, []).map_err(db_error)?;
            init.pragma_update(None, "application_id", APP_ID)
                .map_err(db_error)?;
            init.pragma_update(None, "user_version", 1)
                .map_err(db_error)?;
            init.execute_batch("COMMIT").map_err(db_error)?;
        }
        match staging.persist_noclobber(&path) {
            Ok(_) => (),
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists => (),
            Err(_) => return Err("application_store_unavailable"),
        }
    }
    let witness = StoreFile::bind(dir, FILE, true).map_err(|_| "application_store_unavailable")?;
    if fs::symlink_metadata(&path)
        .map_err(|_| "application_store_unavailable")?
        .len()
        < 100
    {
        return Err("application_store_unavailable");
    }
    #[cfg(not(unix))]
    witness
        .rollback_header(false)
        .map_err(|_| "application_store_unavailable")?;
    let flags = if write {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(&path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)
        .map_err(db_error)?;
    #[cfg(unix)]
    witness
        .rollback_header(&db, false)
        .map_err(|_| "application_store_unavailable")?;
    db.busy_timeout(Duration::from_millis(450))
        .map_err(db_error)?;
    if write {
        db.execute_batch("PRAGMA synchronous=FULL")
            .map_err(db_error)?;
    }
    let (a,v,sql,objects):(i64,i64,String,i64)=db.query_row("SELECT (SELECT application_id FROM pragma_application_id),(SELECT user_version FROM pragma_user_version),(SELECT sql FROM sqlite_schema WHERE name='applications'),(SELECT count(*) FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%')",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(db_error)?;
    if a != APP_ID
        || v != 1
        || sql != TABLE
        || objects != 2
        || db
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE name='one_active_application'",
                [],
                |r| r.get::<_, String>(0),
            )
            .map_err(db_error)?
            != INDEX
    {
        return Err("application_store_unavailable");
    }
    witness
        .recheck()
        .map_err(|_| "application_store_unavailable")?;
    Ok(Some((db, witness)))
}

fn row(db: &Connection, attempt: &str, preview: &str) -> Result<ApplicationSummary> {
    let (json, state, generation): (String, String, i64) = db
        .query_row(
            "SELECT summary,state,generation FROM applications WHERE attempt=?1 AND preview=?2",
            params![attempt, preview],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or("application_not_found")?;
    let mut entry: ApplicationSummary =
        serde_json::from_str(&json).map_err(|_| "application_store_unavailable")?;
    entry.generation = generation;
    entry.state = match state.as_str() {
        "approved" => ActionState::Approved,
        "unconfirmed" => ActionState::Unconfirmed,
        "sent" => ActionState::Sent,
        "stopped" => ActionState::Stopped,
        "retryAvailable" => ActionState::RetryAvailable,
        _ => return Err("application_store_unavailable"),
    };
    if entry.attempt_id != attempt
        || entry.preview_id != preview
        || (entry.state == ActionState::Sent) != entry.receipt.is_some()
    {
        return Err("application_store_unavailable");
    }
    Ok(entry)
}
pub(super) fn submitted(dir: &Path) -> Result<Vec<ApplicationSummary>> {
    let Some((db, witness)) = open(dir, false, false)? else {
        return Ok(Vec::new());
    };
    let mut statement = db
        .prepare("SELECT attempt,preview FROM applications WHERE state IN ('unconfirmed','sent')")
        .map_err(db_error)?;
    let keys = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(db_error)?;
    let mut result = Vec::new();
    for key in keys {
        let (attempt, preview) = key.map_err(db_error)?;
        result.push(row(&db, &attempt, &preview)?);
    }
    witness
        .recheck()
        .map_err(|_| "application_store_unavailable")?;
    Ok(result)
}

pub(super) fn record(dir: &Path, attempt: &str, preview: &str) -> Result<ApplicationSummary> {
    let (db, witness) = open(dir, false, false)?.ok_or("application_not_found")?;
    let value = row(&db, attempt, preview)?;
    witness
        .recheck()
        .map_err(|_| "application_store_unavailable")?;
    Ok(value)
}
pub(super) fn history(dir: &Path) -> Result<Vec<ApplicationSummary>> {
    let Some((mut db, witness)) = open(dir, false, false)? else {
        return Ok(vec![]);
    };
    let tx = db.transaction().map_err(db_error)?;
    let mut entries = Vec::new();
    {
        let mut query = tx
            .prepare("SELECT attempt,preview FROM applications ORDER BY rowid DESC")
            .map_err(db_error)?;
        let pairs = query
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(db_error)?;
        for pair in pairs {
            let (a, p) = pair.map_err(db_error)?;
            entries.push(row(&tx, &a, &p)?);
        }
    }
    tx.commit().map_err(db_error)?;
    witness
        .recheck()
        .map_err(|_| "application_store_unavailable")?;
    Ok(entries)
}
pub(super) fn approve(
    dir: &Path,
    review: &ReviewedAction,
    when: String,
) -> Result<ApplicationSummary> {
    let p = &review.preview;
    let summary = ApplicationSummary {
        attempt_id: p.attempt_id.clone(),
        preview_id: p.preview_id.clone(),
        goal_id: p.goal_id.clone(),
        vacancy_id: p.vacancy_id.clone(),
        packet_version: p.packet_version.clone(),
        role: p.role.clone(),
        source: p.source.clone(),
        observed_at: p.observed_at.clone(),
        destination: p.destination.clone(),
        destination_id: p.destination_id.clone(),
        payload_sha256: p.payload_sha256.clone(),
        approved_at: when,
        generation: 0,
        state: ActionState::Approved,
        receipt: None,
    };
    let (mut db, witness) = open(dir, true, true)?.ok_or("application_store_unavailable")?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let prior=tx.query_row("SELECT attempt,preview,digest FROM applications WHERE goal=?1 AND vacancy=?2 AND destination=?3 AND state!='stopped'",
        params![p.goal_id,p.vacancy_id,p.destination_id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))
        .optional().map_err(db_error)?;
    if let Some((attempt, preview, digest)) = prior {
        if attempt != p.attempt_id || preview != p.preview_id || digest != p.payload_sha256 {
            return Err("application_exists");
        }
        return row(&tx, &attempt, &preview);
    }
    let json = serde_json::to_string(&summary).map_err(|_| "application_store_unavailable")?;
    tx.execute("INSERT INTO applications(attempt,preview,digest,goal,vacancy,destination,state,summary,review,payload) VALUES(?,?,?,?,?,?,'approved',?,?,?)",
        params![p.attempt_id,p.preview_id,p.payload_sha256,p.goal_id,p.vacancy_id,p.destination_id,json,serde_json::to_string(p).map_err(|_|"application_store_unavailable")?,review.encoded_payload]).map_err(db_error)?;
    witness
        .recheck()
        .map_err(|_| "application_store_unavailable")?;
    tx.commit().map_err(db_error)?;
    Ok(summary)
}
pub(super) fn claim(dir: &Path, entry: &ApplicationSummary) -> Result<serde_json::Value> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let (mut db, witness) = open(dir, true, false)?.ok_or("application_not_found")?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let changed=tx.execute("UPDATE applications SET state='unconfirmed' WHERE attempt=?1 AND preview=?2 AND digest=?3 AND generation=?4 AND state='approved'",
         params![entry.attempt_id,entry.preview_id,entry.payload_sha256,entry.generation]).map_err(db_error)?;
    if changed != 1 {
        return Err("already_attempted");
    }
    let (payload, generation): (String, i64) = tx
        .query_row(
            "SELECT payload,generation FROM applications WHERE attempt=?",
            [&entry.attempt_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db_error)?;
    let bytes = STANDARD
        .decode(&payload)
        .map_err(|_| "application_store_unavailable")?;
    if super::hash(&bytes) != entry.payload_sha256 {
        return Err("application_store_unavailable");
    }
    witness
        .recheck()
        .map_err(|_| "application_store_unavailable")?;
    tx.commit().map_err(db_error)?;
    Ok(
        serde_json::json!({"attemptId":entry.attempt_id,"previewId":entry.preview_id,"payloadSha256":entry.payload_sha256,"generation":generation,"payload":payload}),
    )
}
pub(super) fn confirm(
    dir: &Path,
    entry: &ApplicationSummary,
    receipt: &PortalReceipt,
) -> Result<ApplicationSummary> {
    let (mut db, witness) = open(dir, true, false)?.ok_or("application_not_found")?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let mut current = row(&tx, &entry.attempt_id, &entry.preview_id)?;
    if current.payload_sha256 != receipt.payload_sha256
        || current.destination_id != receipt.destination_id
    {
        return Err("portal_unconfirmed");
    }
    if let Some(old) = &current.receipt {
        return if old == receipt {
            Ok(current)
        } else {
            Err("portal_unconfirmed")
        };
    }
    if current.state != ActionState::Unconfirmed {
        return Err("portal_unconfirmed");
    }
    current.state = ActionState::Sent;
    current.receipt = Some(receipt.clone());
    tx.execute(
        "UPDATE applications SET state='sent',summary=?2 WHERE attempt=?1",
        params![
            entry.attempt_id,
            serde_json::to_string(&current).map_err(|_| "application_store_unavailable")?
        ],
    )
    .map_err(db_error)?;
    witness
        .recheck()
        .map_err(|_| "application_store_unavailable")?;
    tx.commit().map_err(db_error)?;
    Ok(current)
}
pub(super) fn stop(dir: &Path, attempt: &str, preview: &str) -> Result<ApplicationSummary> {
    let (db, witness) = open(dir, true, false)?.ok_or("application_not_found")?;
    db.execute("UPDATE applications SET state='stopped' WHERE attempt=? AND preview=? AND state IN ('approved','retryAvailable')",params![attempt,preview]).map_err(db_error)?;
    witness
        .recheck()
        .map_err(|_| "application_store_unavailable")?;
    row(&db, attempt, preview)
}

pub(super) fn mark_fenced(dir: &Path, entry: &ApplicationSummary) -> Result<ApplicationSummary> {
    let (db, witness) = open(dir, true, false)?.ok_or("application_not_found")?;
    let changed = db.execute("UPDATE applications SET state='retryAvailable',generation=generation+1 WHERE attempt=? AND preview=? AND digest=? AND generation=? AND state='unconfirmed'",params![entry.attempt_id,entry.preview_id,entry.payload_sha256,entry.generation]).map_err(db_error)?;
    if changed != 1 {
        return Err("stale_review");
    }
    witness
        .recheck()
        .map_err(|_| "application_store_unavailable")?;
    row(&db, &entry.attempt_id, &entry.preview_id)
}
pub(super) fn allow_retry(
    dir: &Path,
    attempt: &str,
    preview: &str,
    generation: i64,
) -> Result<ApplicationSummary> {
    let (db, witness) = open(dir, true, false)?.ok_or("application_not_found")?;
    let changed=db.execute("UPDATE applications SET state='approved' WHERE attempt=? AND preview=? AND generation=? AND state='retryAvailable'",params![attempt,preview,generation]).map_err(db_error)?;
    if changed != 1 {
        return Err("stale_review");
    }
    witness
        .recheck()
        .map_err(|_| "application_store_unavailable")?;
    row(&db, attempt, preview)
}

pub(super) fn stored_review(
    dir: &Path,
    attempt: &str,
    preview: &str,
) -> Result<super::ApplicationPreview> {
    let (db, witness) = open(dir, false, false)?.ok_or("application_not_found")?;
    let item = row(&db, attempt, preview)?;
    let raw: String = db
        .query_row(
            "SELECT review FROM applications WHERE attempt=? AND preview=?",
            params![attempt, preview],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    let r: super::ApplicationPreview =
        serde_json::from_str(&raw).map_err(|_| "application_store_unavailable")?;
    if r.attempt_id != item.attempt_id
        || r.preview_id != item.preview_id
        || r.payload_sha256 != item.payload_sha256
        || r.packet_version != item.packet_version
        || r.destination_id != item.destination_id
    {
        return Err("application_store_unavailable");
    }
    witness
        .recheck()
        .map_err(|_| "application_store_unavailable")?;
    Ok(r)
}
