//! An explicitly provisioned, disposable Campaign History. Every ordinary
//! reader and writer rejects this format. No ordinary database is migrated.
use super::{
    APPLICATION_ID, HISTORY_SCHEMA, LEGACY_DATABASE, LegacyHistoryAdmission, Mutation, SCHEMA,
    digest, read_session_row, replay, session_fields, write_session_row,
};
use crate::{
    goal_agent::{
        material_claim::MaterialClaim,
        types::{AgentError, Request, Result, Session, unavailable, uuid},
    },
    store_file,
    vacancy_store::open_private_database,
};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use std::{
    fs::File,
    ops::Deref,
    os::{fd::AsFd, unix::fs::MetadataExt},
    path::Path,
};

const VERSION: i64 = 4;
const PRIVATE: [(&str, &str); 5] = [
    (
        "history_owner",
        "CREATE TABLE history_owner (id INTEGER PRIMARY KEY CHECK(id=1), original BLOB NOT NULL CHECK(length(original)=32)) STRICT",
    ),
    (
        "application_reviews",
        "CREATE TABLE application_reviews (application TEXT PRIMARY KEY, goal TEXT NOT NULL REFERENCES sessions(goal_id), request TEXT NOT NULL UNIQUE REFERENCES requests(id), review TEXT NOT NULL CHECK(length(review)=64), stamp BLOB NOT NULL CHECK(length(stamp) BETWEEN 1 AND 2048), binding BLOB NOT NULL CHECK(length(binding)=32)) STRICT",
    ),
    (
        "application_approvals",
        "CREATE TABLE application_approvals (application TEXT PRIMARY KEY REFERENCES application_reviews(application), mandate TEXT NOT NULL UNIQUE, request TEXT NOT NULL UNIQUE REFERENCES requests(id), stamp BLOB NOT NULL CHECK(length(stamp) BETWEEN 1 AND 2048), binding BLOB NOT NULL CHECK(length(binding)=32)) STRICT",
    ),
    (
        "application_uses",
        "CREATE TABLE application_uses (attempt TEXT PRIMARY KEY REFERENCES delivery_claims(attempt_id), mandate TEXT NOT NULL UNIQUE REFERENCES application_approvals(mandate), request TEXT NOT NULL UNIQUE REFERENCES requests(id), binding BLOB NOT NULL CHECK(length(binding)=32)) STRICT",
    ),
    (
        "application_preventions",
        "CREATE TABLE application_preventions (attempt TEXT PRIMARY KEY REFERENCES application_uses(attempt), reason TEXT NOT NULL CHECK(reason IN ('excluded','new_review_required')), binding BLOB NOT NULL CHECK(length(binding)=32)) STRICT",
    ),
];

fn schema() -> impl Iterator<Item = (&'static str, &'static str)> {
    SCHEMA.into_iter().chain(HISTORY_SCHEMA).chain(PRIVATE)
}

// These types are constructed only after validating the protected layout and
// physical owner under the same read snapshot or writer transaction.
pub(in crate::goal_agent) struct HistoryReader<'a>(&'a Connection);
pub(in crate::goal_agent) struct HistoryWriter<'a>(Transaction<'a>);

impl Deref for HistoryReader<'_> {
    type Target = Connection;

    fn deref(&self) -> &Self::Target {
        self.0
    }
}

impl<'a> Deref for HistoryWriter<'a> {
    type Target = Transaction<'a>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

fn protected_session(db: &Connection, goal: &str) -> Result<Session> {
    uuid(goal)?;
    // Neither ordinary field belongs in a protected session. Explicit null
    // and zero still have a JSON type, so only absent keys qualify.
    Ok(read_session_row(
        db,
        goal,
        "SELECT revision, CASE WHEN json_type(state,'$.employerReplyCount') IS NULL
                                  AND json_type(state,'$.reportedReplies') IS NULL
                               THEN state END
           FROM sessions WHERE goal_id=?1",
    )?
    .unwrap_or_else(|| Session {
        reported_replies: None,
        ..Session::empty(goal)
    }))
}

impl HistoryReader<'_> {
    pub(in crate::goal_agent) fn session(&self, goal: &str) -> Result<Session> {
        protected_session(self.0, goal)
    }
}

impl HistoryWriter<'_> {
    pub(in crate::goal_agent) fn session(&self, goal: &str) -> Result<Session> {
        protected_session(&self.0, goal)
    }

    pub(in crate::goal_agent) fn write_state(&self, session: &Session) -> Result<()> {
        if session.reported_replies.is_some() || session.employer_reply_count != 0 {
            return Err(unavailable());
        }
        let revision = i64::try_from(session.revision).map_err(|_| unavailable())?;
        write_session_row(
            &self.0,
            &session.goal_id,
            revision,
            session_fields(session)?,
        )
    }

    fn persist(&self, session: &mut Session) -> Result<()> {
        session.revision = session.revision.checked_add(1).ok_or_else(unavailable)?;
        self.write_state(session)
    }

    fn commit(self) -> rusqlite::Result<()> {
        self.0.commit()
    }

    pub(in crate::goal_agent) fn rollback(self) -> rusqlite::Result<()> {
        self.0.rollback()
    }
}

// Bind the exact original profile and main across independent processes. A
// replacement at the same name must not gain the first profile's approvals.
// The device numbers are left out: they can change at a restart, and a digest
// which covered them could not be matched again.
fn identity(directory: &File, main: &File) -> Result<[u8; 32]> {
    let dir = directory.metadata().map_err(|_| unavailable())?;
    let file = main.metadata().map_err(|_| unavailable())?;
    let uid = unsafe { libc::geteuid() };
    if !dir.is_dir()
        || dir.uid() != uid
        || dir.mode() & 0o022 != 0
        || !file.is_file()
        || file.uid() != uid
        || file.mode() & 0o077 != 0
        || file.nlink() != 1
    {
        return Err(unavailable());
    }
    digest(&("campaign-application-original-v2", dir.ino(), file.ino()))
}

fn validate(db: &Connection, owner: &[u8; 32]) -> Result<()> {
    let app: i64 = db.pragma_query_value(None, "application_id", |row| row.get(0))?;
    let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let journal: String = db.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    if (app, version) != (APPLICATION_ID, VERSION) || journal != "delete" {
        return Err(unavailable());
    }
    let mut statement = db.prepare("SELECT name,sql FROM sqlite_schema WHERE sql IS NOT NULL")?;
    let mut rows = statement.query([])?;
    let mut expected = schema().collect::<std::collections::BTreeMap<_, _>>();
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        let sql: String = row.get(1)?;
        if expected.remove(name.as_str()) != Some(sql.as_str()) {
            return Err(unavailable());
        }
    }
    let original: Vec<u8> =
        db.query_row("SELECT original FROM history_owner WHERE id=1", [], |row| {
            row.get(0)
        })?;
    if !expected.is_empty()
        || original != owner.as_slice()
        || db.prepare("PRAGMA foreign_key_check")?.exists([])?
    {
        return Err(unavailable());
    }
    Ok(())
}

#[cfg(test)]
pub(in crate::goal_agent) fn initialize(root: &Path) -> Result<()> {
    let admission = LegacyHistoryAdmission::acquire(root)?.ok_or_else(unavailable)?;
    if admission.existing_legacy_main()? {
        return Err(unavailable());
    }
    let pending = tempfile::Builder::new()
        .prefix(".disposable-application-")
        .tempfile_in(root)
        .map_err(|_| unavailable())?;
    let owner = identity(admission.held_directory(), pending.as_file())?;
    let mut db = open_private_database(pending.path(), false)
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    db.pragma_update(None, "foreign_keys", true)?;
    db.pragma_update(None, "trusted_schema", false)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for (_, sql) in schema() {
        tx.execute(sql, [])?;
    }
    tx.execute("INSERT INTO history_owner VALUES(1,?1)", [owner.as_slice()])?;
    tx.pragma_update(None, "application_id", APPLICATION_ID)?;
    tx.pragma_update(None, "user_version", VERSION)?;
    validate(&tx, &owner)?;
    tx.commit()?;
    db.close().map_err(|_| unavailable())?;
    pending.as_file().sync_all().map_err(|_| unavailable())?;
    if admission.existing_legacy_main()?
        || owner != identity(admission.held_directory(), pending.as_file())?
    {
        return Err(unavailable());
    }
    pending
        .persist_noclobber(root.join(LEGACY_DATABASE))
        .map_err(|_| unavailable())?;
    admission
        .held_directory()
        .sync_all()
        .map_err(|_| unavailable())?;
    read(root, |_| Ok(()))
}

pub(in crate::goal_agent) fn read<T>(
    root: &Path,
    use_original: impl FnOnce(&HistoryReader<'_>) -> Result<T>,
) -> Result<T> {
    let admission = LegacyHistoryAdmission::acquire(root)?.ok_or_else(unavailable)?;
    let original = admission.hold_legacy_main()?.ok_or_else(unavailable)?;
    let owner = identity(admission.held_directory(), &original)?;
    private_sqlite::read_application_history_with_file_check(
        root,
        admission.held_directory().as_fd(),
        original.as_fd(),
        || admission.check().is_ok(),
        |db, current| {
            Ok((|| {
                validate(db, &owner)?;
                let answer = use_original(&HistoryReader(db))?;
                current().map_err(|_| unavailable())?;
                Ok(answer)
            })())
        },
    )
    .map_err(|_: private_sqlite::PrivateStoreUnavailable| unavailable())?
}

pub(in crate::goal_agent) fn write<T>(
    root: &Path,
    change: impl FnOnce(HistoryWriter<'_>, &dyn Fn() -> Result<()>) -> Result<T>,
) -> Result<T> {
    let admission = LegacyHistoryAdmission::acquire(root)?.ok_or_else(unavailable)?;
    let original = admission.hold_legacy_main()?.ok_or_else(unavailable)?;
    let directory = admission.held_directory();
    let owner = identity(directory, &original)?;
    let current = || {
        admission.check()?;
        // Never open and close a second ordinary main descriptor while
        // SQLite owns POSIX locks. Rejoin the held O_PATH file by metadata.
        let named =
            std::fs::symlink_metadata(root.join(LEGACY_DATABASE)).map_err(|_| unavailable())?;
        let held = original.metadata().map_err(|_| unavailable())?;
        if !named.is_file()
            || (named.dev(), named.ino()) != (held.dev(), held.ino())
            || identity(directory, &original)? != owner
        {
            return Err(unavailable());
        }
        Ok(())
    };
    current()?;
    let witness =
        store_file::StoreFile::bind(root, LEGACY_DATABASE, true).map_err(|_| unavailable())?;
    if !witness
        .matches_handle(&original)
        .map_err(|_| unavailable())?
    {
        return Err(unavailable());
    }
    let mut passive =
        crate::career_document_db::open_bound_initialized_read(&witness, root, LEGACY_DATABASE)
            .map_err(|_| unavailable())?;
    let before = passive.transaction()?;
    validate(&before, &owner)?;
    let mut db = open_private_database(&root.join(LEGACY_DATABASE), false)
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    db.pragma_update(None, "foreign_keys", true)?;
    db.pragma_update(None, "trusted_schema", false)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    current()?;
    validate(&tx, &owner)?;
    before.rollback()?;
    current()?;
    change(HistoryWriter(tx), &current)
}

/// Use the original session, request and material owners. The private
/// proposal and any delivery reservations commit with that same revision.
pub(in crate::goal_agent) fn apply<T>(
    root: &Path,
    request: Request<'_>,
    hash: [u8; 32],
    validate_session: impl Fn(&Connection, &Session) -> Result<()>,
    action: impl FnOnce(&Transaction<'_>, &mut Session) -> Result<(MaterialClaim, T)>,
    confirm: impl FnOnce(&Transaction<'_>, &Session, &T) -> Result<()>,
) -> Result<Mutation<T>> {
    uuid(request.goal)?;
    uuid(request.id)?;
    write(root, |tx, current| {
        let mut session = tx.session(request.goal)?;
        validate_session(&tx, &session)?;
        if replay(&tx, request, &hash)? {
            current()?;
            return Ok(Mutation {
                session,
                effect: None,
            });
        }
        if session.revision != request.revision {
            return Err(AgentError::stale(session.revision));
        }
        tx.persist(&mut session)?;
        tx.execute(
            "INSERT INTO requests VALUES (?1,?2,?3)",
            params![request.id, request.goal, hash.as_slice()],
        )?;
        let (materials, effect) = action(&tx, &mut session)?;
        tx.write_state(&session)?;
        validate_session(&tx, &session)?;
        materials.commit(root, || {
            current()?;
            confirm(&tx, &session, &effect)?;
            current()?;
            tx.commit()
                .map_err(|_| AgentError::new("write_outcome_unknown"))
        })?;
        Ok(Mutation {
            session,
            effect: Some(effect),
        })
    })
}

pub(in crate::goal_agent) fn checkpoint(
    root: &Path,
    goal: &str,
    validate_session: impl Fn(&Connection, &Session) -> Result<()>,
    change: impl FnOnce(&Transaction<'_>, &mut Session) -> Result<()>,
) -> Result<Session> {
    uuid(goal)?;
    write(root, |tx, current| {
        let mut session = tx.session(goal)?;
        validate_session(&tx, &session)?;
        if session.revision == 0 {
            return Err(unavailable());
        }
        change(&tx, &mut session)?;
        tx.persist(&mut session)?;
        validate_session(&tx, &session)?;
        current()?;
        tx.commit()
            .map_err(|_| AgentError::new("write_outcome_unknown"))?;
        Ok(session)
    })
}

pub(in crate::goal_agent) fn commit_session(
    tx: HistoryWriter<'_>,
    state: &mut Session,
) -> Result<()> {
    tx.persist(state)?;
    tx.commit()
        .map_err(|_| AgentError::new("write_outcome_unknown"))
}

#[cfg(test)]
mod tests;
