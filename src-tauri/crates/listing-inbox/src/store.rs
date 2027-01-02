use crate::protocol::{CurrentSlot, Listing, Outcome, Request, Response, SlotState, valid_id};
use ordinary_store::{
    first_save::{CreateError, Found, OrdinaryStore},
    save_durably,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

const FILE: &str = "browser-listings.sqlite3";
const STORE: OrdinaryStore<'static> = OrdinaryStore {
    folder: "",
    file_name: FILE,
    application_id: 1263095384,
    // A new inbox gets the last one, 1. The first listing of format 2 raises it.
    versions: &[2, 1],
    owner_only: true,
};

const SCHEMA: &str = "
    CREATE TABLE operations (
        origin TEXT NOT NULL, operation TEXT NOT NULL, digest TEXT NOT NULL, first_seen INTEGER NOT NULL,
        retry_exchange TEXT, committed_exchange TEXT, receipt TEXT UNIQUE,
        CHECK ((committed_exchange IS NULL) = (receipt IS NULL)),
        CHECK (receipt IS NULL OR retry_exchange IS NULL),
        PRIMARY KEY (origin,operation)
    ) STRICT;
    CREATE TABLE listings (
        receipt TEXT PRIMARY KEY NOT NULL REFERENCES operations(receipt),
        payload BLOB NOT NULL, goal_id TEXT
    ) STRICT;
    CREATE UNIQUE INDEX one_pending ON listings((1)) WHERE goal_id IS NULL;
    CREATE TABLE exchanges (
        exchange TEXT PRIMARY KEY NOT NULL, origin TEXT NOT NULL, operation TEXT NOT NULL,
        kind TEXT NOT NULL CHECK(kind IN ('SUBMIT','STATUS','GRANT'))
    ) STRICT;
    PRAGMA application_id = 1263095384;
    PRAGMA user_version = 1;";

#[derive(Clone, Debug)]
pub struct Inbox {
    directory: PathBuf,
}

#[derive(Debug, Copy, Clone, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum InboxError {
    Unavailable,
    Busy,
    StaleItem,
    InvalidInput,
    GoalUnavailable,
}
fn admission_error(error: rusqlite::Error) -> InboxError {
    match error.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
            InboxError::Busy
        }
        _ => InboxError::Unavailable,
    }
}
impl From<rusqlite::Error> for InboxError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Unavailable
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedListing {
    pub operation_id: String,
    pub payload_sha256: String,
    pub commit_receipt_id: String,
    pub payload: Listing,
}

struct Operation {
    digest: String,
    first_seen: i64,
    grant: Option<String>,
    commit: Option<(String, String)>,
}
struct Occupied {
    origin: String,
    operation: String,
    digest: String,
}

type Catalog = Vec<(String, String, String, Option<String>)>;
fn catalog(db: &Connection) -> Result<Catalog, InboxError> {
    let mut statement =
        db.prepare("SELECT type,name,tbl_name,sql FROM sqlite_schema ORDER BY name LIMIT 32")?;
    Ok(statement
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?)
}

fn validate_snapshot(db: &Connection) -> Result<i64, InboxError> {
    static EXPECTED: std::sync::OnceLock<Result<Catalog, InboxError>> = std::sync::OnceLock::new();
    let expected = EXPECTED
        .get_or_init(|| {
            let pristine = Connection::open_in_memory()?;
            pristine.execute_batch(SCHEMA)?;
            catalog(&pristine)
        })
        .as_ref()
        .map_err(|_| InboxError::Unavailable)?;
    let app: i64 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let journal: String = db.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
    if !matches!((app, version), (1263095384, 1 | 2))
        || journal != "delete"
        || &catalog(db)? != expected
    {
        return Err(InboxError::Unavailable);
    }
    let integrity: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    let broken: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)
        OR EXISTS(SELECT 1 FROM operations o LEFT JOIN listings l ON l.receipt=o.receipt
            LEFT JOIN exchanges e ON e.exchange=o.committed_exchange AND e.origin=o.origin
            AND e.operation=o.operation AND e.kind='SUBMIT'
            WHERE o.receipt IS NOT NULL AND (l.receipt IS NULL OR e.exchange IS NULL))
        OR EXISTS(SELECT 1 FROM operations o LEFT JOIN exchanges e ON e.exchange=o.retry_exchange
            AND e.origin=o.origin AND e.operation=o.operation AND e.kind='GRANT'
            WHERE o.retry_exchange IS NOT NULL AND e.exchange IS NULL)",
        [],
        |r| r.get(0),
    )?;
    if integrity != "ok" || broken {
        return Err(InboxError::Unavailable);
    }
    // Validate linked observations as well as the waiting item under the actual inbox
    // version. Otherwise an older header could conceal newer content after assignment.
    let mut query = db.prepare(
        "SELECT o.operation,o.digest,l.receipt,l.payload,o.origin,o.committed_exchange
         FROM listings l LEFT JOIN operations o USING(receipt)",
    )?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let saved = decode_saved(row)?;
        let origin: String = row.get(4)?;
        let exchange: String = row.get(5)?;
        if (version == 1 && saved.payload.schema_version != 1)
            || !crate::host::valid_principal(&origin)
            || !valid_id(&exchange)
        {
            return Err(InboxError::Unavailable);
        }
    }
    Ok(version)
}

fn waiting(db: &Connection) -> Result<Option<(Occupied, SavedListing)>, InboxError> {
    let mut query = db.prepare(
        "SELECT o.operation,o.digest,l.receipt,l.payload,o.origin,o.committed_exchange
        FROM listings l LEFT JOIN operations o USING(receipt) WHERE l.goal_id IS NULL LIMIT 2",
    )?;
    let mut rows = query.query([])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let saved = decode_saved(row)?;
    let origin: String = row.get(4)?;
    let exchange: String = row.get(5)?;
    if !crate::host::valid_principal(&origin) || !valid_id(&exchange) || rows.next()?.is_some() {
        return Err(InboxError::Unavailable);
    }
    Ok(Some((
        Occupied {
            origin,
            operation: saved.operation_id.clone(),
            digest: saved.payload_sha256.clone(),
        },
        saved,
    )))
}

impl Inbox {
    pub fn new(directory: impl AsRef<Path>) -> Self {
        Self {
            directory: directory.as_ref().to_owned(),
        }
    }
    /// Whether there is an inbox to read. A first save which did not finish
    /// holds nothing, so it counts as none. Anything else which is there is
    /// opened and checked.
    fn is_saved(&self) -> Result<bool, InboxError> {
        crate::database_file::check_directory(&self.directory)?;
        Ok(STORE.look(&self.directory) == Found::Store)
    }

    /// End a save which a stopped process left unfinished. A busy or unknown
    /// file stays unchanged.
    pub fn end_stopped_save(&self) {
        let _ = STORE.end_stopped_save(&self.directory);
    }

    /// Create the inbox, or fill the empty file which a stopped first save left.
    fn create(&self) -> Result<(), InboxError> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(&self.directory)
            .map_err(|_| InboxError::Unavailable)?;
        crate::database_file::check_directory(&self.directory)?;
        match STORE.create(&self.directory, |db| db.execute_batch(SCHEMA)) {
            Ok(_) => Ok(()),
            Err(CreateError::Busy) => Err(InboxError::Busy),
            Err(CreateError::Failed) => Err(InboxError::Unavailable),
        }
    }

    fn read_connection(&self) -> Result<Option<Connection>, InboxError> {
        if !self.is_saved()? {
            return Ok(None);
        }
        let path = self.directory.join(FILE);
        let connection =
            crate::database_file::open(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        connection.busy_timeout(Duration::from_millis(250))?;
        Ok(Some(connection))
    }

    fn open(&self, allow_new: bool) -> Result<Connection, InboxError> {
        if !self.is_saved()? {
            if !allow_new {
                return Err(InboxError::Unavailable);
            }
            self.create()?;
        }
        let connection = crate::database_file::open(
            &self.directory.join(FILE),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?;
        connection.busy_timeout(Duration::from_millis(250))?;
        connection.execute_batch("PRAGMA foreign_keys=ON;")?;
        save_durably(&connection, "main")?;
        Ok(connection)
    }

    /// The caller must positively match the origin against the local pairing before entering.
    pub fn exchange(&self, origin: &str, request: &Request) -> Response {
        if !crate::host::valid_principal(origin) {
            return request.reply(Outcome::Unavailable);
        }
        self.process(origin, request).unwrap_or_else(|error| {
            if request.payload.is_some() && error == InboxError::Busy {
                return request.reply(Outcome::BusyRefused);
            }
            if request.payload.is_none()
                && error == InboxError::Busy
                && let Ok(Some(receipt)) = self.previous_commit(origin, request)
            {
                return receipt;
            }
            request.reply(Outcome::Unavailable)
        })
    }

    fn previous_commit(
        &self,
        origin: &str,
        request: &Request,
    ) -> Result<Option<Response>, InboxError> {
        let Some(mut connection) = self.read_connection()? else {
            return Ok(None);
        };
        let tx = connection.transaction()?;
        validate_snapshot(&tx)?;
        waiting(&tx)?;
        let row: Option<(String, String, i64)> = tx
            .query_row(
                "SELECT receipt,committed_exchange,first_seen
            FROM operations WHERE origin=?1 AND operation=?2 AND digest=?3 AND receipt IS NOT NULL",
                params![origin, request.operation, request.digest],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((receipt, exchange, created)) = row else {
            return Ok(None);
        };
        if !(0..86400).contains(
            &OffsetDateTime::now_utc()
                .unix_timestamp()
                .saturating_sub(created),
        ) || !valid_id(&receipt)
            || !valid_id(&exchange)
        {
            return Ok(None);
        }
        let mut reply = request.reply(Outcome::RecordedForThisSend);
        reply.commit_receipt_id = Some(receipt);
        reply.committed_exchange_id = Some(exchange);
        Ok(Some(reply))
    }

    fn process(&self, origin: &str, request: &Request) -> Result<Response, InboxError> {
        // A check records before it answers, so it creates the inbox too.
        let mut conn = self.open(true)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(admission_error)?;
        let now = OffsetDateTime::now_utc();
        let version = validate_snapshot(&tx)?;
        let mut op = tx
            .query_row(
                "SELECT digest,first_seen,retry_exchange,committed_exchange,receipt
            FROM operations WHERE origin=?1 AND operation=?2",
                params![origin, request.operation],
                |row| {
                    let committed: Option<String> = row.get(3)?;
                    let receipt: Option<String> = row.get(4)?;
                    Ok(Operation {
                        digest: row.get(0)?,
                        first_seen: row.get(1)?,
                        grant: row.get(2)?,
                        commit: committed.zip(receipt),
                    })
                },
            )
            .optional()?;
        if op.as_ref().is_some_and(|o| o.digest != request.digest) {
            return Ok(request.reply(if request.payload.is_some() {
                Outcome::InvalidInput
            } else {
                Outcome::Unavailable
            }));
        }
        let binding: Option<(String, String, String)> = tx
            .query_row(
                "SELECT origin,operation,kind FROM exchanges WHERE exchange=?1",
                [&request.exchange],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let kind = if request.payload.is_some() {
            "SUBMIT"
        } else {
            "STATUS"
        };
        match binding {
            None => {
                tx.execute(
                    "INSERT INTO exchanges VALUES(?1,?2,?3,?4)",
                    params![request.exchange, origin, request.operation, kind],
                )?;
            }
            Some((owner, id, seen_kind))
                if owner == origin
                    && id == request.operation
                    && kind == "SUBMIT"
                    && (seen_kind == "GRANT" || seen_kind == "SUBMIT") =>
            {
                tx.execute(
                    "UPDATE exchanges SET kind='SUBMIT' WHERE exchange=?1",
                    [&request.exchange],
                )?;
            }
            _ => return Ok(request.reply(Outcome::Unavailable)),
        }
        // A check of a send which the inbox does not know, or knows as unsaved
        // and outside its 24 hours, records it now. Without a current grant a
        // late copy of that send is then refused, so "not saved" stays true.
        let outside_its_day = |first_seen: i64| {
            !(0..86400).contains(&now.unix_timestamp().saturating_sub(first_seen))
        };
        if request.payload.is_none()
            && op
                .as_ref()
                .is_none_or(|o| o.commit.is_none() && outside_its_day(o.first_seen))
        {
            tx.execute(
                "INSERT INTO operations(origin,operation,digest,first_seen) VALUES(?1,?2,?3,?4)
                 ON CONFLICT(origin,operation) DO UPDATE SET first_seen=excluded.first_seen",
                params![
                    origin,
                    request.operation,
                    request.digest,
                    now.unix_timestamp()
                ],
            )?;
            op = Some(Operation {
                digest: request.digest.clone(),
                first_seen: now.unix_timestamp(),
                grant: None,
                commit: None,
            });
        }
        let occupied = waiting(&tx)?.map(|(owner, _)| owner);

        let matched = occupied.as_ref().is_some_and(|s| {
            s.origin == origin && s.operation == request.operation && s.digest == request.digest
        });
        let identical = occupied
            .as_ref()
            .is_some_and(|s| s.origin == origin && s.digest == request.digest);
        let occupied_outcome = if identical {
            Outcome::IdenticalAlreadyWaiting
        } else {
            Outcome::OccupiedDifferent
        };
        let expired = op.as_ref().is_some_and(|o| outside_its_day(o.first_seen));
        // A SUBMIT refused for its age writes nothing. Returning rolls the
        // exchange back, so the retry grant is not left pointing at a used one,
        // which the next check of the whole inbox would refuse.
        if expired && !matched && request.payload.is_some() {
            return Ok(request.reply(Outcome::Unavailable));
        }
        // A later status may recover an exact commit whose observation is still linked.
        let linked_status = if request.payload.is_none()
            && !matched
            && expired
            && let Some((_, receipt)) = op.as_ref().and_then(|o| o.commit.as_ref())
        {
            let goal: Option<String> = tx.query_row(
                "SELECT goal_id FROM listings WHERE receipt=?1",
                [receipt],
                |row| row.get(0),
            )?;
            goal.as_deref().is_some_and(valid_id)
        } else {
            false
        };
        let mut response = if expired && !matched && !linked_status {
            request.reply(Outcome::Unavailable)
        } else if let Some((exchange, receipt)) = op.as_ref().and_then(|o| o.commit.as_ref()) {
            let mut reply = request.reply(Outcome::RecordedForThisSend);
            reply.commit_receipt_id = Some(receipt.clone());
            reply.committed_exchange_id = Some(exchange.clone());
            reply
        } else if let Some(payload) = &request.payload {
            // Once admitted for a decision, every exchange for an existing operation
            // requires the grant minted by its most recent settled, empty STATUS.
            if let Some(previous) = &op {
                if previous.grant.as_ref() != Some(&request.exchange) {
                    return Ok(request.reply(Outcome::Unavailable));
                }
                tx.execute(
                    "UPDATE operations SET retry_exchange=NULL WHERE origin=?1 AND operation=?2",
                    params![origin, request.operation],
                )?;
            } else {
                tx.execute("INSERT INTO operations(origin,operation,digest,first_seen) VALUES(?1,?2,?3,?4)",
                    params![origin,request.operation,request.digest,now.unix_timestamp()])?;
            }
            if occupied.is_some() {
                request.reply(occupied_outcome)
            } else {
                let receipt = Uuid::new_v4().to_string();
                let bytes = payload
                    .canonical_bytes()
                    .map_err(|_| InboxError::InvalidInput)?;
                tx.execute("UPDATE operations SET receipt=?3,committed_exchange=?4 WHERE origin=?1 AND operation=?2",
                    params![origin,request.operation,receipt,request.exchange])?;
                tx.execute(
                    "INSERT INTO listings(receipt,payload) VALUES(?1,?2)",
                    params![receipt, bytes],
                )?;
                if version == 1 && payload.schema_version == 2 {
                    tx.pragma_update(None, "user_version", 2)?;
                }
                let mut reply = request.reply(Outcome::Committed);
                reply.commit_receipt_id = Some(receipt);
                reply.committed_exchange_id = Some(request.exchange.clone());
                reply
            }
        } else if occupied.is_some() {
            tx.execute(
                "UPDATE operations SET retry_exchange=NULL WHERE origin=?1 AND operation=?2",
                params![origin, request.operation],
            )?;
            request.reply(occupied_outcome)
        } else {
            let grant = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO exchanges VALUES(?1,?2,?3,'GRANT')",
                params![grant, origin, request.operation],
            )?;
            tx.execute(
                "UPDATE operations SET retry_exchange=?3 WHERE origin=?1 AND operation=?2",
                params![origin, request.operation, grant],
            )?;
            let mut reply = request.reply(Outcome::VerifiedEmptyNotCommitted);
            reply.retry_exchange_id = Some(grant);
            reply
        };
        if request.payload.is_none() {
            response.current_slot = Some(CurrentSlot {
                state: if matched {
                    SlotState::MatchingCurrent
                } else if occupied.is_some() {
                    SlotState::Other
                } else {
                    SlotState::Empty
                },
                checked_at: Some(now.format(&Rfc3339).map_err(|_| InboxError::Unavailable)?),
            });
        }
        tx.commit()?;
        Ok(response)
    }

    pub fn pending(&self) -> Result<Option<SavedListing>, InboxError> {
        let Some(mut connection) = self.read_connection()? else {
            return Ok(None);
        };
        let tx = connection.transaction()?;
        validate_snapshot(&tx)?;
        Ok(waiting(&tx)?.map(|(_, saved)| saved))
    }

    pub fn for_goal(&self, goal: &str) -> Result<Vec<SavedListing>, InboxError> {
        if !valid_id(goal) {
            return Err(InboxError::InvalidInput);
        }
        let Some(mut connection) = self.read_connection()? else {
            return Ok(Vec::new());
        };
        let tx = connection.transaction()?;
        validate_snapshot(&tx)?;
        waiting(&tx)?;
        let mut query = tx.prepare(
            "SELECT o.operation,o.digest,l.receipt,l.payload FROM listings l
            JOIN operations o USING(receipt) WHERE l.goal_id=?1 ORDER BY l.rowid",
        )?;
        let mut rows = query.query([goal])?;
        let mut saved = Vec::new();
        while let Some(row) = rows.next()? {
            saved.push(decode_saved(row)?);
        }
        Ok(saved)
    }

    /// Resolve only the exact immutable observation already linked to this goal.
    pub fn attached(
        &self,
        goal: &str,
        receipt: &str,
        operation: &str,
        digest: &str,
    ) -> Result<Option<SavedListing>, InboxError> {
        if !valid_id(goal)
            || !valid_id(receipt)
            || !valid_id(operation)
            || digest.len() != 64
            || !digest
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Err(InboxError::InvalidInput);
        }
        let Some(mut conn) = self.read_connection()? else {
            return Ok(None);
        };
        let tx = conn.transaction()?;
        validate_snapshot(&tx)?;
        let mut query=tx.prepare("SELECT o.operation,o.digest,l.receipt,l.payload FROM listings l
          JOIN operations o USING(receipt) WHERE l.goal_id=? AND l.receipt=? AND o.operation=? AND o.digest=?")?;
        let mut rows = query.query(params![goal, receipt, operation, digest])?;
        rows.next()?.map(decode_saved).transpose()
    }

    /// GoalStore verifies the chosen existing goal before the desktop calls this.
    /// The receipt identifies one native commit even if origin-local operation IDs collide.
    pub fn assign(
        &self,
        receipt: &str,
        operation: &str,
        digest: &str,
        goal: &str,
    ) -> Result<(), InboxError> {
        if !valid_id(receipt) || !valid_id(operation) || !valid_id(goal) {
            return Err(InboxError::InvalidInput);
        }
        if !self.is_saved()? {
            return Err(InboxError::StaleItem);
        }
        let mut conn = self.open(false)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(admission_error)?;
        validate_snapshot(&tx)?;
        waiting(&tx)?;
        let changed=tx.execute("UPDATE listings SET goal_id=?1 WHERE receipt=?2 AND (goal_id IS NULL OR goal_id=?1)
            AND EXISTS (SELECT 1 FROM operations o WHERE o.receipt=?2 AND o.operation=?3 AND o.digest=?4)",
            params![goal,receipt,operation,digest])?;
        if changed != 1 {
            return Err(InboxError::StaleItem);
        }
        tx.commit()?;
        Ok(())
    }
}

fn decode_saved(row: &rusqlite::Row<'_>) -> Result<SavedListing, InboxError> {
    let digest: String = row.get(1)?;
    let bytes: Vec<u8> = row.get(3)?;
    let payload: Listing = serde_json::from_slice(&bytes).map_err(|_| InboxError::Unavailable)?;
    if payload.digest().ok().as_ref() != Some(&digest) {
        return Err(InboxError::Unavailable);
    }
    let operation: String = row.get(0)?;
    let receipt: String = row.get(2)?;
    if !valid_id(&operation) || !valid_id(&receipt) {
        return Err(InboxError::Unavailable);
    }
    Ok(SavedListing {
        operation_id: operation,
        payload_sha256: digest,
        commit_receipt_id: receipt,
        payload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_which_writes_has_the_full_save_setting() {
        let dir = tempfile::tempdir().unwrap();
        let db = Inbox::new(dir.path()).open(true).unwrap();
        for (setting, expected) in [("synchronous", 3), ("fullfsync", 1)] {
            let set: i64 = db
                .query_row(&format!("PRAGMA {setting}"), [], |row| row.get(0))
                .unwrap();
            assert_eq!(set, expected, "{setting}");
        }
    }
}
