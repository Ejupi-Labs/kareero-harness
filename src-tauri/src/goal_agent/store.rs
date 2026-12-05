use super::{
    gmail_mandate::SCHEMA as MANDATE_SCHEMA,
    material_claim::MaterialClaim,
    types::{AgentError, Request, Result, Session, unavailable, uuid},
};
use crate::{store_file, vacancy_store::open_private_database};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions, TryLockError},
    io::ErrorKind,
    path::Path,
};

const NAME: &str = "goal-agent.sqlite3";
const APPLICATION_ID: i64 = 0x4b474153;
const SESSIONS: &str = "CREATE TABLE sessions (goal_id TEXT PRIMARY KEY NOT NULL, revision INTEGER NOT NULL CHECK(revision > 0), state TEXT NOT NULL) STRICT";
const REQUESTS: &str = "CREATE TABLE requests (id TEXT PRIMARY KEY NOT NULL, goal_id TEXT NOT NULL REFERENCES sessions(goal_id), digest BLOB NOT NULL CHECK(length(digest)=32)) STRICT";
const CLAIMS: &str = "CREATE TABLE delivery_claims (delivery_key TEXT PRIMARY KEY NOT NULL, attempt_id TEXT NOT NULL UNIQUE, goal_id TEXT NOT NULL REFERENCES sessions(goal_id)) STRICT";
const SCHEMA: [(&str, &str); 3] = [
    ("sessions", SESSIONS),
    ("requests", REQUESTS),
    ("delivery_claims", CLAIMS),
];
const HISTORY_REVIEWS: &str = "CREATE TABLE history_reviews (id TEXT PRIMARY KEY, digest TEXT NOT NULL, expires INTEGER NOT NULL) STRICT";
const HISTORY_REQUESTS: &str = "CREATE TABLE history_requests (operation TEXT PRIMARY KEY, digest TEXT NOT NULL, receipt TEXT NOT NULL) STRICT";
const HISTORY_ROWS: &str = "CREATE TABLE history_rows (source TEXT NOT NULL, row_id TEXT NOT NULL, state TEXT NOT NULL, posting_key TEXT, url_key TEXT, PRIMARY KEY(source, row_id)) STRICT";
const HISTORY_POSTING: &str =
    "CREATE INDEX history_posting ON history_rows(posting_key) WHERE posting_key IS NOT NULL";
const HISTORY_URL: &str =
    "CREATE INDEX history_url ON history_rows(url_key) WHERE url_key IS NOT NULL";
const SUBMISSION_SOURCES: &str = "CREATE TABLE submission_sources (posting_key TEXT PRIMARY KEY, url_key TEXT UNIQUE, attempt TEXT NOT NULL UNIQUE, goal TEXT NOT NULL, channel TEXT NOT NULL CHECK(channel IN ('mail','portal')), settled INTEGER NOT NULL CHECK(settled IN (0,1))) STRICT";
const HISTORY_SCHEMA: [(&str, &str); 6] = [
    ("submission_sources", SUBMISSION_SOURCES),
    ("history_reviews", HISTORY_REVIEWS),
    ("history_requests", HISTORY_REQUESTS),
    ("history_rows", HISTORY_ROWS),
    ("history_posting", HISTORY_POSTING),
    ("history_url", HISTORY_URL),
];

pub(super) fn digest(value: &impl Serialize) -> Result<[u8; 32]> {
    let data = serde_json::to_vec(value).map_err(|_| unavailable())?;
    Ok(Sha256::digest(data).into())
}

pub(super) fn sha_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(super) struct Store<'a> {
    root: &'a Path,
}

pub(super) struct Mutation<T> {
    pub session: Session,
    pub effect: Option<T>,
}

impl<'a> Store<'a> {
    pub fn new(root: &'a Path) -> Self {
        Self { root }
    }

    pub fn turn_lease(&self, goal: &str, create: bool) -> Result<Option<File>> {
        uuid(goal)?;
        let leaf = format!("goal-agent-turn-{goal}.lock");
        let path = self.root.join(&leaf);
        if !store_file::directory_exists(self.root).map_err(|_| unavailable())? {
            return Err(unavailable());
        }
        if create {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&path) {
                Ok(_) => (),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
                Err(_) => return Err(unavailable()),
            }
        } else if std::fs::symlink_metadata(&path)
            .is_err_and(|error| error.kind() == ErrorKind::NotFound)
        {
            return Ok(None);
        }
        let bound =
            store_file::StoreFile::bind(self.root, &leaf, true).map_err(|_| unavailable())?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|_| unavailable())?;
        if !bound.matches_handle(&file).map_err(|_| unavailable())? {
            return Err(unavailable());
        }
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Err(AgentError::new("turn_in_progress")),
            Err(_) => Err(unavailable()),
        }
    }

    fn open(&self, create: bool) -> Result<Option<(Connection, store_file::StoreFile)>> {
        if !store_file::directory_exists(self.root).map_err(|_| unavailable())? {
            return if create { Err(unavailable()) } else { Ok(None) };
        }
        let Some(mut conn) =
            open_private_database(&self.root.join(NAME), create).map_err(|_| unavailable())?
        else {
            return Ok(None);
        };
        let file = store_file::StoreFile::bind(self.root, NAME, true).map_err(|_| unavailable())?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "trusted_schema", false)?;
        let tx = conn.transaction_with_behavior(if create {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        })?;
        let header: (i64, i64) = tx.query_row(
            "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if header == (0, 0) {
            if !create
                || tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema)", [], |r| {
                    r.get::<_, bool>(0)
                })?
            {
                return Err(unavailable());
            }
            for (_, schema) in SCHEMA {
                tx.execute(schema, [])?;
            }
            tx.pragma_update(None, "application_id", APPLICATION_ID)?;
            tx.pragma_update(None, "user_version", 1)?;
        } else if !matches!(header, (APPLICATION_ID, 1..=3)) {
            return Err(unavailable());
        }
        let mut statement =
            tx.prepare("SELECT name,sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY name")?;
        let schema = statement
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(statement);
        let extensions: &[(&str, &str)] = if header.1 >= 2 { &HISTORY_SCHEMA } else { &[] };
        let mandates: &[(&str, &str)] = if header.1 == 3 { &MANDATE_SCHEMA } else { &[] };
        if schema.len() != SCHEMA.len() + extensions.len() + mandates.len()
            || !SCHEMA
                .iter()
                .chain(extensions)
                .chain(mandates)
                .all(|(name, sql)| {
                    schema
                        .iter()
                        .any(|(actual, source)| actual == name && source == sql)
                })
        {
            return Err(unavailable());
        }
        file.recheck().map_err(|_| unavailable())?;
        tx.commit()?;
        Ok(Some((conn, file)))
    }

    pub(super) fn write_history<T>(
        &self,
        write: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        self.write_history_with_materials(|tx, _| write(tx))
    }

    pub(super) fn write_history_with_materials<T>(
        &self,
        write: impl FnOnce(&Transaction<'_>, &mut MaterialClaim) -> Result<T>,
    ) -> Result<T> {
        let (mut conn, file) = self.open(true)?.ok_or_else(unavailable)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_history(&tx)?;
        let mut materials = MaterialClaim::default();
        let result = write(&tx, &mut materials)?;
        file.recheck().map_err(|_| unavailable())?;
        materials.commit(self.root, || {
            tx.commit()
                .map_err(|_| AgentError::new("write_outcome_unknown"))
        })?;
        Ok(result)
    }

    pub(super) fn read_history<T>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<Option<T>> {
        let Some((conn, file)) = self.open(false)? else {
            return Ok(None);
        };
        if conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? < 2 {
            return Ok(None);
        }
        let result = read(&conn)?;
        file.recheck().map_err(|_| unavailable())?;
        Ok(Some(result))
    }

    pub fn read(&self, goal: &str) -> Result<Session> {
        uuid(goal)?;
        let Some((conn, file)) = self.open(false)? else {
            return Ok(Session::empty(goal));
        };
        let session = load(&conn, goal)?;
        file.recheck().map_err(|_| unavailable())?;
        Ok(session)
    }

    pub fn replay(
        &self,
        request: Request<'_>,
        command: &str,
        input: &impl Serialize,
    ) -> Result<Option<Session>> {
        uuid(request.goal)?;
        uuid(request.id)?;
        let Some((conn, file)) = self.open(false)? else {
            return Ok(None);
        };
        let hash = digest(&(command, input))?;
        let replayed = replay(&conn, request, &hash)?;
        let result = if replayed {
            Some(load(&conn, request.goal)?)
        } else {
            None
        };
        file.recheck().map_err(|_| unavailable())?;
        Ok(result)
    }

    pub fn apply<T>(
        &self,
        request: Request<'_>,
        command: &str,
        input: &impl Serialize,
        action: impl FnOnce(&Transaction<'_>, &mut Session) -> Result<T>,
    ) -> Result<Mutation<T>> {
        self.apply_with_materials(request, command, input, |tx, session, _| {
            action(tx, session)
        })
    }

    pub(super) fn apply_with_materials<T>(
        &self,
        request: Request<'_>,
        command: &str,
        input: &impl Serialize,
        action: impl FnOnce(&Transaction<'_>, &mut Session, &mut MaterialClaim) -> Result<T>,
    ) -> Result<Mutation<T>> {
        uuid(request.goal)?;
        uuid(request.id)?;
        let hash = digest(&(command, input))?;
        let (mut conn, file) = self.open(true)?.ok_or_else(unavailable)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut session = load(&tx, request.goal)?;
        if replay(&tx, request, &hash)? {
            file.recheck().map_err(|_| unavailable())?;
            return Ok(Mutation {
                session,
                effect: None,
            });
        }
        if session.revision != request.revision {
            return Err(AgentError::stale(session.revision));
        }
        // The row exists for any child record inserted by the mutation, even at revision zero.
        persist(&tx, &mut session)?;
        let mut materials = MaterialClaim::default();
        let effect = action(&tx, &mut session, &mut materials)?;
        write_state(&tx, &session)?;
        tx.execute(
            "INSERT INTO requests VALUES (?1,?2,?3)",
            params![request.id, request.goal, hash.as_slice()],
        )?;
        file.recheck().map_err(|_| unavailable())?;
        materials.commit(self.root, || {
            tx.commit()
                .map_err(|_| AgentError::new("write_outcome_unknown"))
        })?;
        Ok(Mutation {
            session,
            effect: Some(effect),
        })
    }

    pub fn checkpoint<T>(
        &self,
        goal: &str,
        action: impl FnOnce(&Transaction<'_>, &mut Session) -> Result<T>,
    ) -> Result<(Session, T)> {
        let (mut conn, file) = self.open(false)?.ok_or_else(unavailable)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut session = load(&tx, goal)?;
        if session.revision == 0 {
            return Err(unavailable());
        }
        let result = action(&tx, &mut session)?;
        persist(&tx, &mut session)?;
        file.recheck().map_err(|_| unavailable())?;
        tx.commit()
            .map_err(|_| AgentError::new("write_outcome_unknown"))?;
        Ok((session, result))
    }
}

pub(super) fn ensure_history(tx: &Transaction<'_>) -> Result<()> {
    if tx.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 1 {
        for (_, sql) in HISTORY_SCHEMA {
            tx.execute(sql, [])?;
        }
        tx.pragma_update(None, "user_version", 2)?;
    }
    Ok(())
}

pub(super) fn ensure_mandates(tx: &Transaction<'_>) -> Result<()> {
    ensure_history(tx)?;
    if tx.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 2 {
        for (_, schema) in MANDATE_SCHEMA {
            tx.execute(schema, [])?;
        }
        tx.pragma_update(None, "user_version", 3)?;
    }
    Ok(())
}

pub(super) fn prior_delivery_from_sessions(conn: &Connection, source: &str) -> Result<bool> {
    let mut statement = conn.prepare(
        "SELECT state FROM sessions WHERE json_array_length(json_extract(state,'$.applications')) > 0"
    )?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    for row in rows {
        let session: Session = serde_json::from_str(&row?).map_err(|_| unavailable())?;
        if session.applications.iter().any(|app| {
            use super::types::DeliveryStatus;
            app.review.posting_identity == source
                && matches!(
                    app.status,
                    DeliveryStatus::Sent | DeliveryStatus::Sending | DeliveryStatus::Uncertain
                )
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn load(conn: &Connection, goal: &str) -> Result<Session> {
    let Some((revision, state)): Option<(i64, String)> = conn
        .query_row(
            "SELECT revision,state FROM sessions WHERE goal_id=?1",
            [goal],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
    else {
        return Ok(Session::empty(goal));
    };
    let revision = u64::try_from(revision).map_err(|_| unavailable())?;
    let session: Session = serde_json::from_str(&state).map_err(|_| unavailable())?;
    if session.goal_id != goal || session.revision != revision || revision == 0 {
        return Err(unavailable());
    }
    Ok(session)
}

fn write_state(tx: &Transaction<'_>, session: &Session) -> Result<()> {
    let revision = i64::try_from(session.revision).map_err(|_| unavailable())?;
    let state = serde_json::to_string(session).map_err(|_| unavailable())?;
    tx.execute("INSERT INTO sessions VALUES (?1,?2,?3) ON CONFLICT(goal_id) DO UPDATE SET revision=excluded.revision,state=excluded.state",
        params![session.goal_id,revision,state])?;
    Ok(())
}

fn persist(tx: &Transaction<'_>, session: &mut Session) -> Result<()> {
    session.revision = session.revision.checked_add(1).ok_or_else(unavailable)?;
    write_state(tx, session)
}

fn replay(conn: &Connection, request: Request<'_>, hash: &[u8; 32]) -> Result<bool> {
    let previous: Option<(String, Vec<u8>)> = conn
        .query_row(
            "SELECT goal_id,digest FROM requests WHERE id=?1",
            [request.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match previous {
        Some((goal, saved)) if goal == request.goal && saved == hash.as_slice() => Ok(true),
        Some(_) => Err(AgentError::new("request_conflict")),
        None => Ok(false),
    }
}

pub(super) fn claimed(tx: &Transaction<'_>, delivery_key: &str) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM delivery_claims WHERE delivery_key=?1)",
        [delivery_key],
        |r| r.get(0),
    )?)
}

pub(super) fn claim(
    tx: &Transaction<'_>,
    goal: &str,
    delivery_key: &str,
    attempt: &str,
) -> Result<()> {
    if claimed(tx, delivery_key)? {
        return Err(AgentError::new("duplicate_application"));
    }
    tx.execute(
        "INSERT INTO delivery_claims VALUES (?1,?2,?3)",
        [delivery_key, attempt, goal],
    )?;
    Ok(())
}

pub(super) fn release(tx: &Transaction<'_>, goal: &str, attempt: &str) -> Result<()> {
    if tx.execute(
        "DELETE FROM delivery_claims WHERE goal_id=?1 AND attempt_id=?2",
        [goal, attempt],
    )? != 1
    {
        return Err(unavailable());
    }
    Ok(())
}
