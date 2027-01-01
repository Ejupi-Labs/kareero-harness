#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(super) mod protected_application;

use super::{
    delivery::ExpiringAccountVerification,
    employer_exclusions, employer_replies,
    gmail_mandate::SCHEMA as MANDATE_SCHEMA,
    history_storage::{LEGACY_DATABASE, LegacyHistoryAdmission, OTHER_SAVE_WAIT},
    material_claim::MaterialClaim,
    types::{AgentError, Request, Result, Session, unavailable, uuid},
};
use crate::{stopped_save, store_file, vacancy_store::open_private_database};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions, TryLockError},
    io::ErrorKind,
    path::Path,
    time::{Duration, Instant},
};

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

/// Let SQLite undo a save which a stopped process left unfinished, so that the history
/// opens again. A save another process is making, and files which are not provably this
/// history's, stay as they are and the history stays refused.
pub(crate) fn end_stopped_save(root: &Path) {
    let Ok(Some(_admission)) = LegacyHistoryAdmission::acquire(root) else {
        return;
    };
    if stopped_save::end_stopped_save(root, LEGACY_DATABASE, APPLICATION_ID).is_err() {
        return;
    }
    // A stop during the first save leaves a file without tables, which reads refuse.
    // It gets the tables its next save would give it; any other store is only checked.
    let store = Store::new(root);
    if store.open(false).is_err() {
        let _ = store.open(true);
    }
}

/// A commit ends by removing its journal, and Windows and macOS need not write that
/// removal to disk before the commit returns. A power cut could then bring the journal
/// back, and start-up would undo the save. A further save syncs its own journal under
/// the same name, so whatever a power cut leaves can undo no more than that save. An
/// application's claim is therefore on disk before a provider is contacted.
fn keep_last_commit(conn: &mut Connection) -> Result<()> {
    let mut save = || -> rusqlite::Result<()> {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()
    };
    save().map_err(|_| AgentError::new("write_outcome_unknown"))
}

/// Read again while another process's save stands in the way, for as long as an
/// opening to save waits for it. A save which starts or ends during a reading
/// refuses that reading, so it is made again as a whole.
fn read_after_other_save<T>(mut read: impl FnMut() -> Result<T>) -> Result<T> {
    let until = Instant::now() + OTHER_SAVE_WAIT;
    loop {
        match read() {
            Err(error) if error.code == "store_unavailable" && Instant::now() < until => {
                #[cfg(test)]
                reading_hook(&AFTER_A_REFUSED_READING);
                std::thread::sleep(Duration::from_millis(5));
            }
            result => return result,
        }
    }
}

/// What a test does where another process's save can meet a reading of the history,
/// and after a reading which was refused. On Linux a reading shuts out a save for as
/// long as it lasts, so the save begins before it; elsewhere it can begin during it.
#[cfg(test)]
pub(super) type ReadingHook = std::cell::RefCell<Option<Box<dyn FnMut()>>>;
#[cfg(test)]
thread_local! {
    pub(super) static WHERE_A_SAVE_MEETS_A_READING: ReadingHook = const { std::cell::RefCell::new(None) };
    pub(super) static AFTER_A_REFUSED_READING: ReadingHook =
        const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
fn reading_hook(hook: &'static std::thread::LocalKey<ReadingHook>) {
    hook.with(|hook| {
        if let Some(run) = hook.borrow_mut().as_mut() {
            run();
        }
    });
}

// Stands for a save which is reported as unknown. The value says whether it
// reached the disk all the same.
#[cfg(test)]
thread_local!(pub(super) static NEXT_SAVE_UNKNOWN: std::cell::Cell<Option<bool>> =
    const { std::cell::Cell::new(None) });

pub(super) struct Store<'a> {
    root: &'a Path,
}

struct OrdinaryHistoryConnection<'a> {
    // SQLite must close before dropping the profile's shared recovery admission.
    connection: Connection,
    file: store_file::StoreFile,
    admission: LegacyHistoryAdmission<'a>,
}

pub(super) struct TurnLease<'a> {
    _file: File,
    _history: LegacyHistoryAdmission<'a>,
}

pub(super) struct Mutation<T> {
    pub session: Session,
    pub effect: Option<T>,
}

impl<'a> Store<'a> {
    pub fn new(root: &'a Path) -> Self {
        Self { root }
    }

    pub fn turn_lease(&self, goal: &str, create: bool) -> Result<Option<TurnLease<'a>>> {
        uuid(goal)?;
        let history = LegacyHistoryAdmission::acquire(self.root)?.ok_or_else(unavailable)?;
        let leaf = format!("goal-agent-turn-{goal}.lock");
        let path = self.root.join(&leaf);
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
            Ok(()) => {
                history.check()?;
                Ok(Some(TurnLease {
                    _file: file,
                    _history: history,
                }))
            }
            Err(TryLockError::WouldBlock) => Err(AgentError::new("turn_in_progress")),
            Err(_) => Err(unavailable()),
        }
    }

    fn open(&self, create: bool) -> Result<Option<OrdinaryHistoryConnection<'_>>> {
        let Some(admission) = LegacyHistoryAdmission::acquire(self.root)? else {
            return if create { Err(unavailable()) } else { Ok(None) };
        };
        admission.existing_legacy_main()?;
        let Some(mut conn) = open_private_database(&self.root.join(LEGACY_DATABASE), create)
            .map_err(|_| unavailable())?
        else {
            return Ok(None);
        };
        let file = store_file::StoreFile::bind(self.root, LEGACY_DATABASE, true)
            .map_err(|_| unavailable())?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "trusted_schema", false)?;
        // Only macOS acts on this: a plain sync there can stay in the disk's cache.
        conn.pragma_update(None, "fullfsync", true)?;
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
        } else if !matches!(header, (APPLICATION_ID, 1..=5)) {
            return Err(unavailable());
        }
        verify_schema(&tx, header.1)?;
        admission.check()?;
        file.recheck().map_err(|_| unavailable())?;
        tx.commit()?;
        Ok(Some(OrdinaryHistoryConnection {
            connection: conn,
            file,
            admission,
        }))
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
        self.write_history_with_materials_commit(None, write, |tx, _| {
            tx.commit()
                .map_err(|_| AgentError::new("write_outcome_unknown"))
        })
    }

    pub(super) fn write_history_with_materials_commit<T>(
        &self,
        verification: Option<&ExpiringAccountVerification>,
        write: impl FnOnce(&Transaction<'_>, &mut MaterialClaim) -> Result<T>,
        commit: impl FnOnce(Transaction<'_>, &mut T) -> Result<()>,
    ) -> Result<T> {
        self.with_history_writer(true, verification, |conn, current| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            ensure_history(&tx)?;
            let mut materials = MaterialClaim::default();
            let mut result = write(&tx, &mut materials)?;
            current()?;
            materials.commit(self.root, || commit(tx, &mut result))?;
            // A verified account brings the guarded Linux writer, which syncs the folder.
            if verification.is_none() {
                keep_last_commit(conn)?;
            }
            Ok(result)
        })
    }

    fn with_history_writer<T>(
        &self,
        create_ordinary: bool,
        verification: Option<&ExpiringAccountVerification>,
        write: impl FnOnce(&mut Connection, &dyn Fn() -> Result<()>) -> Result<T>,
    ) -> Result<T> {
        // The original transport fixture measures SQLite's stock DELETE pager
        // independently of the guarded writer. It must use its own existing root.
        #[cfg(all(test, target_os = "linux"))]
        if let Some(root) = verification.and_then(|proof| proof.legacy_transport_root.as_deref()) {
            if root != self.root || verification.is_none_or(|proof| proof.native.is_none()) {
                return Err(unavailable());
            }
            let mut opened = self.open(false)?.ok_or_else(unavailable)?;
            opened
                .connection
                .pragma_update(None, "synchronous", "EXTRA")?;
            return write(&mut opened.connection, &|| {
                opened.admission.check()?;
                opened.file.recheck().map_err(|_| unavailable())
            });
        }
        #[cfg(target_os = "linux")]
        if let Some(original) = verification.and_then(|proof| proof.native.as_ref()) {
            let admission = LegacyHistoryAdmission::acquire(self.root)
                .and_then(|held| held.ok_or_else(unavailable))
                .map_err(|_| AgentError::new("mail_authority_unavailable"))?;
            let mut entered = false;
            let outcome = private_sqlite::with_original_mail_history(
                self.root,
                &original.stores,
                |conn, is_current| {
                    entered = true;
                    let validate = || {
                        admission.check()?;
                        is_current().then_some(()).ok_or_else(unavailable)
                    };
                    let result = (|| {
                        validate()?;
                        conn.pragma_update(None, "foreign_keys", true)?;
                        conn.pragma_update(None, "trusted_schema", false)?;
                        conn.pragma_update(None, "synchronous", "EXTRA")?;
                        let (application_id, version): (i64, i64) = conn.query_row(
                        "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
                        [], |row| Ok((row.get(0)?, row.get(1)?)),
                    )?;
                        if application_id != APPLICATION_ID || !(1..=5).contains(&version) {
                            return Err(unavailable());
                        }
                        verify_schema(conn, version)?;
                        write(conn, &validate)
                    })();
                    Ok(result)
                },
            );
            return outcome
                .and_then(|result| {
                    admission
                        .check()
                        .map_err(|_| private_sqlite::PrivateStoreUnavailable)?;
                    Ok(result)
                })
                .map_err(|_| {
                    AgentError::new(if entered {
                        "write_outcome_unknown"
                    } else {
                        "mail_authority_unavailable"
                    })
                })?;
        }
        #[cfg(not(target_os = "linux"))]
        let _ = verification;
        let mut opened = self.open(create_ordinary)?.ok_or_else(unavailable)?;
        write(&mut opened.connection, &|| {
            opened.admission.check()?;
            opened.file.recheck().map_err(|_| unavailable())
        })
    }

    #[cfg(target_os = "linux")]
    fn read_compatible<T>(&self, read: impl FnOnce(&Connection) -> Result<T>) -> Result<Option<T>> {
        #[cfg(test)]
        reading_hook(&WHERE_A_SAVE_MEETS_A_READING);
        self.with_compatible_history(None, || true, |db, _| read(db))
    }

    #[cfg(target_os = "linux")]
    fn with_compatible_history<T>(
        &self,
        original_directory: Option<&std::fs::File>,
        is_current: impl Fn() -> bool,
        read: impl FnOnce(&Connection, &dyn Fn() -> Result<()>) -> Result<T>,
    ) -> Result<Option<T>> {
        use std::os::{fd::AsFd, unix::fs::MetadataExt};
        let Some(admission) = LegacyHistoryAdmission::acquire(self.root)? else {
            return Ok(None);
        };
        let Some(original) = admission.hold_legacy_main()? else {
            return Ok(None);
        };
        let same_directory = || {
            original_directory.is_none_or(|directory| {
                let (Ok(expected), Ok(actual)) =
                    (directory.metadata(), admission.held_directory().metadata())
                else {
                    return false;
                };
                expected.is_dir()
                    && expected.dev() == actual.dev()
                    && expected.ino() == actual.ino()
            })
        };
        let current = || is_current() && same_directory() && admission.check().is_ok();
        let result = private_sqlite::read_application_history_with_file_check(
            self.root,
            admission.held_directory().as_fd(),
            original.as_fd(),
            &current,
            |conn, still_original| {
                Ok((|| {
                    verified_application_history_version(conn)?;
                    let recheck = || {
                        if !current() {
                            return Err(unavailable());
                        }
                        still_original().map_err(|_| unavailable())
                    };
                    read(conn, &recheck)
                })())
            },
        )
        .map_err(|_: private_sqlite::PrivateStoreUnavailable| unavailable())??;
        Ok(Some(result))
    }

    #[cfg(not(target_os = "linux"))]
    fn read_compatible<T>(&self, read: impl FnOnce(&Connection) -> Result<T>) -> Result<Option<T>> {
        use crate::career_document_db::{check_read_snapshot, open_initialized_read};
        let Some(admission) = LegacyHistoryAdmission::acquire(self.root)? else {
            return Ok(None);
        };
        if !admission.existing_legacy_main()? {
            return Ok(None);
        }
        let (mut connection, file) =
            open_initialized_read(self.root, LEGACY_DATABASE).map_err(|_| unavailable())?;
        let transaction = connection.transaction()?;
        verified_application_history_version(&transaction)?;
        let result = read(&transaction)?;
        #[cfg(test)]
        reading_hook(&WHERE_A_SAVE_MEETS_A_READING);
        check_read_snapshot(&file, self.root, LEGACY_DATABASE).map_err(|_| unavailable())?;
        transaction.commit()?;
        drop(connection);
        admission.check()?;
        check_read_snapshot(&file, self.root, LEGACY_DATABASE).map_err(|_| unavailable())?;
        Ok(Some(result))
    }

    pub(super) fn read_history<T>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<Option<T>> {
        self.read_compatible(|conn| {
            if conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? < 2 {
                return Ok(None);
            }
            read(conn).map(Some)
        })
        .map(Option::flatten)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn with_complete_mail_population<T>(
        &self,
        goal: &str,
        original_directory: Option<&std::fs::File>,
        is_current: impl Fn() -> bool,
        read: impl FnOnce(
            &Connection,
            Vec<super::types::Application>,
            &dyn Fn() -> Result<()>,
        ) -> Result<T>,
    ) -> Result<T> {
        uuid(goal)?;
        if !is_current() {
            return Err(unavailable());
        }
        self.with_compatible_history(original_directory, is_current, |conn, still_original| {
            if conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? < 2 {
                return Err(unavailable());
            }
            let population = complete_mail_population(conn, goal)?;
            still_original()?;
            read(conn, population, still_original)
        })?
        .ok_or_else(unavailable)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn with_complete_campaign_reply_session<T>(
        &self,
        goal: &str,
        is_current: impl Fn() -> bool,
        read: impl FnOnce(&Connection, &Session, &dyn Fn() -> Result<()>) -> Result<T>,
    ) -> Result<T> {
        uuid(goal)?;
        if !is_current() {
            return Err(unavailable());
        }
        self.with_compatible_history(None, is_current, |conn, still_original| {
            if conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? < 2 {
                return Err(unavailable());
            }
            let session = complete_campaign_reply_session(conn, goal)?;
            still_original()?;
            read(conn, &session, still_original)
        })?
        .ok_or_else(unavailable)
    }

    /// A read of the application history of any saved version.
    pub(super) fn read_any_history<T>(
        &self,
        mut read: impl FnMut(&Connection) -> Result<T>,
    ) -> Result<Option<T>> {
        read_after_other_save(|| self.read_compatible(&mut read))
    }

    pub fn read(&self, goal: &str) -> Result<Session> {
        uuid(goal)?;
        Ok(read_after_other_save(|| {
            self.read_compatible(|conn| load_ordinary_session(conn, goal))
        })?
        .unwrap_or_else(|| Session::empty(goal)))
    }

    pub fn replay(
        &self,
        request: Request<'_>,
        command: &str,
        input: &impl Serialize,
    ) -> Result<Option<Session>> {
        uuid(request.goal)?;
        uuid(request.id)?;
        let hash = digest(&(command, input))?;
        read_after_other_save(|| {
            self.read_compatible(|conn| {
                if replay(conn, request, &hash)? {
                    let session = load_ordinary_session(conn, request.goal)?;
                    return if session.reported_replies.is_some() {
                        Ok(Some(session))
                    } else {
                        Err(unavailable())
                    };
                }
                Ok(None)
            })
        })
        .map(Option::flatten)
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

    pub(super) fn apply_existing<T>(
        &self,
        request: Request<'_>,
        command: &str,
        input: &impl Serialize,
        action: impl FnOnce(&Transaction<'_>, &mut Session) -> Result<T>,
    ) -> Result<Mutation<T>> {
        self.apply_session(request, command, input, false, |tx, session, _| {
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
        self.apply_session(request, command, input, true, action)
    }

    fn apply_session<T>(
        &self,
        request: Request<'_>,
        command: &str,
        input: &impl Serialize,
        create: bool,
        action: impl FnOnce(&Transaction<'_>, &mut Session, &mut MaterialClaim) -> Result<T>,
    ) -> Result<Mutation<T>> {
        uuid(request.goal)?;
        uuid(request.id)?;
        let hash = digest(&(command, input))?;
        let mut opened = self.open(create)?.ok_or_else(unavailable)?;
        let tx = opened
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        verified_application_history_version(&tx)?;
        let mut session = load_ordinary_session(&tx, request.goal)?;
        if session.reported_replies.is_none() {
            return Err(unavailable());
        }
        if replay(&tx, request, &hash)? {
            opened.admission.check()?;
            opened.file.recheck().map_err(|_| unavailable())?;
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
        tx.execute(
            "INSERT INTO requests VALUES (?1,?2,?3)",
            params![request.id, request.goal, hash.as_slice()],
        )?;
        // The report decoder verifies the exact original request binding. Both
        // rows are present in this transaction before final state is published.
        write_state(&tx, &mut session)?;
        opened.admission.check()?;
        opened.file.recheck().map_err(|_| unavailable())?;
        #[cfg(test)]
        let unknown = NEXT_SAVE_UNKNOWN.take();
        #[cfg(test)]
        if unknown == Some(false) {
            return Err(AgentError::new("write_outcome_unknown"));
        }
        materials.commit(self.root, || {
            tx.commit()
                .map_err(|_| AgentError::new("write_outcome_unknown"))
        })?;
        keep_last_commit(&mut opened.connection)?;
        #[cfg(test)]
        if unknown == Some(true) {
            return Err(AgentError::new("write_outcome_unknown"));
        }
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
        self.checkpoint_with_commit(goal, None, action, |tx, _| {
            tx.commit()
                .map_err(|_| AgentError::new("write_outcome_unknown"))
        })
    }

    pub(super) fn checkpoint_with_commit<T>(
        &self,
        goal: &str,
        verification: Option<&ExpiringAccountVerification>,
        action: impl FnOnce(&Transaction<'_>, &mut Session) -> Result<T>,
        commit: impl FnOnce(Transaction<'_>, &mut T) -> Result<()>,
    ) -> Result<(Session, T)> {
        self.with_history_writer(false, verification, |conn, current| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            verified_application_history_version(&tx)?;
            let mut session = load_ordinary_session(&tx, goal)?;
            if session.revision == 0 || session.reported_replies.is_none() {
                return Err(unavailable());
            }
            let mut result = action(&tx, &mut session)?;
            persist(&tx, &mut session)?;
            current()?;
            commit(tx, &mut result)?;
            Ok((session, result))
        })
    }
}

fn verify_schema(conn: &Connection, version: i64) -> Result<()> {
    let mut statement =
        conn.prepare("SELECT name,sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY name")?;
    let schema = statement
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let extensions: &[(&str, &str)] = if version >= 2 { &HISTORY_SCHEMA } else { &[] };
    let mandates: &[(&str, &str)] = if version >= 3 { &MANDATE_SCHEMA } else { &[] };
    let reports: &[(&str, &str)] = if version >= 4 {
        &employer_replies::SCHEMA
    } else {
        &[]
    };
    let excluded: &[(&str, &str)] = if version >= 5 {
        &employer_exclusions::SCHEMA
    } else {
        &[]
    };
    if schema.len()
        != SCHEMA.len() + extensions.len() + mandates.len() + reports.len() + excluded.len()
        || !SCHEMA
            .iter()
            .chain(extensions)
            .chain(mandates)
            .chain(reports)
            .chain(excluded)
            .all(|(name, sql)| {
                schema
                    .iter()
                    .any(|(actual, source)| actual == name && source == sql)
            })
    {
        return Err(unavailable());
    }
    Ok(())
}

pub(super) fn verify_mail_history(conn: &Connection, delegated: bool) -> Result<()> {
    let version = verified_application_history_version(conn)?;
    if version < 2 || (delegated && version < 3) {
        return Err(unavailable());
    }
    Ok(())
}

pub(super) fn verified_application_history_version(conn: &Connection) -> Result<i64> {
    let app: i64 = conn.pragma_query_value(None, "application_id", |row| row.get(0))?;
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if app != APPLICATION_ID || !matches!(version, 1..=5) {
        return Err(unavailable());
    }
    verify_schema(conn, version)?;
    Ok(version)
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

pub(super) fn ensure_employer_replies(tx: &Transaction<'_>) -> Result<()> {
    ensure_mandates(tx)?;
    if tx.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 3 {
        for (_, schema) in employer_replies::SCHEMA {
            tx.execute(schema, [])?;
        }
        tx.pragma_update(None, "user_version", 4)?;
    }
    Ok(())
}

pub(super) fn ensure_exclusions(tx: &Transaction<'_>) -> Result<()> {
    ensure_employer_replies(tx)?;
    if tx.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 4 {
        for (_, schema) in employer_exclusions::SCHEMA {
            tx.execute(schema, [])?;
        }
        tx.pragma_update(None, "user_version", 5)?;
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

// The owner supplies its query after validating its layout in this snapshot.
// Both layouts require the original row's goal and revision.
fn read_session_row(conn: &Connection, goal: &str, query: &str) -> Result<Option<Session>> {
    let original: Option<(i64, String)> = conn
        .query_row(query, [goal], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((revision, state)) = original else {
        return Ok(None);
    };
    let revision = u64::try_from(revision).map_err(|_| unavailable())?;
    let session: Session = serde_json::from_str(&state).map_err(|_| unavailable())?;
    if session.goal_id != goal || session.revision != revision || revision == 0 {
        return Err(unavailable());
    }
    Ok(Some(session))
}

pub(super) fn load_ordinary_session(conn: &Connection, goal: &str) -> Result<Session> {
    let mut session = read_session_row(
        conn,
        goal,
        "SELECT revision,state FROM sessions WHERE goal_id=?1",
    )?
    .unwrap_or_else(|| Session::empty(goal));
    session.reported_replies = employer_replies::read(conn, &session).ok();
    Ok(session)
}

#[cfg(target_os = "linux")]
fn bounded_campaign_session_state(conn: &Connection, goal: &str) -> Result<(i64, String)> {
    // Refuse an incomplete projection before allocation. The ordinary goal
    // session API may synthesize an empty session for an absent original.
    const MAX_STATE_BYTES: i64 = 24 * 1024 * 1024;
    let (revision, state): (i64, Option<String>) = conn
        .query_row(
            "SELECT revision, CASE WHEN length(CAST(state AS BLOB)) <= ?2 THEN state END \
             FROM sessions WHERE goal_id=?1",
            params![goal, MAX_STATE_BYTES],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or_else(unavailable)?;
    Ok((revision, state.ok_or_else(unavailable)?))
}

#[cfg(target_os = "linux")]
fn check_campaign_population(
    actual_goal: &str,
    goal: &str,
    actual_revision: i64,
    revision: i64,
    applications: usize,
) -> Result<()> {
    if revision <= 0
        || actual_revision != revision
        || actual_goal != goal
        || applications > super::delivery::MAX_SESSION_APPLICATIONS
    {
        return Err(unavailable());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn complete_mail_population(
    conn: &Connection,
    goal: &str,
) -> Result<Vec<super::types::Application>> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Population {
        goal_id: String,
        revision: i64,
        applications: Vec<super::types::Application>,
    }
    let (revision, state) = bounded_campaign_session_state(conn, goal)?;
    let population: Population = serde_json::from_str(&state).map_err(|_| unavailable())?;
    check_campaign_population(
        &population.goal_id,
        goal,
        population.revision,
        revision,
        population.applications.len(),
    )?;
    Ok(population.applications)
}

#[cfg(target_os = "linux")]
fn complete_campaign_reply_session(conn: &Connection, goal: &str) -> Result<Session> {
    let (revision, state) = bounded_campaign_session_state(conn, goal)?;
    // Session only deserializes the persistent count. The reply projection is
    // assembled from the independent ledger in this same held snapshot.
    let session: Session = serde_json::from_str(&state).map_err(|_| unavailable())?;
    check_campaign_population(
        &session.goal_id,
        goal,
        i64::try_from(session.revision).map_err(|_| unavailable())?,
        revision,
        session.applications.len(),
    )?;
    Ok(session)
}

fn session_fields(session: &Session) -> Result<serde_json::Map<String, serde_json::Value>> {
    let serde_json::Value::Object(mut fields) =
        serde_json::to_value(session).map_err(|_| unavailable())?
    else {
        return Err(unavailable());
    };
    fields.remove("reportedReplies");
    Ok(fields)
}

fn write_session_row(
    tx: &Transaction<'_>,
    goal: &str,
    revision: i64,
    fields: serde_json::Map<String, serde_json::Value>,
) -> Result<()> {
    let state = serde_json::to_string(&fields).map_err(|_| unavailable())?;
    tx.execute("INSERT INTO sessions VALUES (?1,?2,?3) ON CONFLICT(goal_id) DO UPDATE SET revision=excluded.revision,state=excluded.state",
        params![goal, revision, state])?;
    Ok(())
}

fn write_state(tx: &Transaction<'_>, session: &mut Session) -> Result<()> {
    let revision = i64::try_from(session.revision).map_err(|_| unavailable())?;
    // Re-establish every retained report against the same transaction before
    // writing state. Persist the count, never the derived text or projection.
    let reports = employer_replies::read(tx, session)?;
    session.reported_replies = None;
    let fields = session_fields(session);
    session.reported_replies = Some(reports);
    let mut fields = fields?;
    if session.employer_reply_count != 0 {
        fields.insert(
            "employerReplyCount".into(),
            serde_json::json!(session.employer_reply_count),
        );
    }
    write_session_row(tx, &session.goal_id, revision, fields)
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

#[cfg(all(test, target_os = "linux"))]
mod campaign_reply_tests;
