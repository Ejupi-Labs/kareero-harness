use crate::{
    goal_search_types::{SearchOutcome, SearchRun, StartInput, TOOL},
    goals::validate_id,
};
#[path = "search_return_store.rs"]
pub(crate) mod returning;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::{
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

// Every local search-store opening takes this lock until SQLite owns its file.
// The sole create_new descriptor is closed before another local SQLite open.
static OPENING: std::sync::Mutex<()> = std::sync::Mutex::new(());
use time::{
    OffsetDateTime,
    format_description::{BorrowedFormatItem, well_known::Rfc3339},
    macros::format_description,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    Unavailable,
    Busy,
}
impl StoreError {
    fn from_sqlite(error: rusqlite::Error) -> Self {
        match error {
            rusqlite::Error::SqliteFailure(code, _)
                if code.code == rusqlite::ErrorCode::DatabaseBusy
                    || code.code == rusqlite::ErrorCode::DatabaseLocked =>
            {
                Self::Busy
            }
            _ => Self::Unavailable,
        }
    }
}
type StoredRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);

const SCHEMA: &str = "CREATE TABLE search_runs (sequence INTEGER PRIMARY KEY AUTOINCREMENT CHECK(sequence > 0), run_id TEXT NOT NULL UNIQUE, goal_id TEXT NOT NULL, review_id TEXT NOT NULL UNIQUE, request TEXT NOT NULL, authorized_at TEXT NOT NULL, phase TEXT NOT NULL, entered_at TEXT, outcome TEXT)";
const LATEST_INDEX: &str =
    "CREATE INDEX search_runs_goal_latest ON search_runs(goal_id, sequence DESC)";
const TIMESTAMP: &[BorrowedFormatItem<'_>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:9]Z");
const TIMEOUT: Duration = Duration::from_millis(500);
#[derive(Clone)]
pub struct SearchStore {
    directory: PathBuf,
    required_identity: Option<StoreIdentity>,
}
pub(crate) type StoreIdentity = crate::store_file::Witness;

pub fn now() -> Result<String, StoreError> {
    OffsetDateTime::now_utc()
        .format(TIMESTAMP)
        .map_err(|_| StoreError::Unavailable)
}

// A missing main file with residual SQLite sidecars is not an authoritative empty ledger.
fn verified_absent(path: &Path) -> Result<bool, StoreError> {
    match fs::symlink_metadata(path) {
        Ok(_) => return Ok(false),
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(_) => return Err(StoreError::Unavailable),
    }
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        match fs::symlink_metadata(PathBuf::from(name)) {
            Ok(_) => {
                return match fs::symlink_metadata(path) {
                    Ok(_) => Ok(false),
                    _ => Err(StoreError::Unavailable),
                };
            }
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(_) => return Err(StoreError::Unavailable),
        }
    }
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
        Err(_) => Err(StoreError::Unavailable),
    }
}

struct BoundDb {
    db: Connection,
    binding: crate::store_file::StoreFile,
}
impl std::ops::Deref for BoundDb {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.db
    }
}
impl std::ops::DerefMut for BoundDb {
    fn deref_mut(&mut self) -> &mut Connection {
        &mut self.db
    }
}
impl BoundDb {
    fn recheck(&self) -> Result<(), StoreError> {
        self.binding.recheck().map_err(|_| StoreError::Unavailable)
    }
}

impl SearchStore {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            directory: path.as_ref().to_owned(),
            required_identity: None,
        }
    }
    pub fn bound_to(mut self, identity: Option<StoreIdentity>) -> Self {
        self.required_identity = identity;
        self
    }
    /// Only admission may use this narrow retry after a first creation was
    /// interrupted before SQLite initialized the owner-bound empty file.
    pub(crate) fn confirmed_pristine_empty(&self) -> Result<bool, StoreError> {
        let opening = OPENING.lock().map_err(|_| StoreError::Unavailable)?;
        let path = self.directory.join("goal-search.sqlite3");
        let binding =
            crate::store_file::StoreFile::bind(&self.directory, "goal-search.sqlite3", true)
                .map_err(|_| StoreError::Unavailable)?;
        let clean = || -> Result<bool, StoreError> {
            binding.recheck().map_err(|_| StoreError::Unavailable)?;
            if fs::symlink_metadata(&path)
                .map_err(|_| StoreError::Unavailable)?
                .len()
                != 0
            {
                return Ok(false);
            }
            for suffix in ["-journal", "-wal", "-shm"] {
                let mut name = path.as_os_str().to_os_string();
                name.push(suffix);
                match fs::symlink_metadata(PathBuf::from(name)) {
                    Err(e) if e.kind() == ErrorKind::NotFound => (),
                    _ => return Ok(false),
                }
            }
            binding.recheck().map_err(|_| StoreError::Unavailable)?;
            Ok(true)
        };
        if !clean()? {
            return Ok(false);
        }
        #[cfg(windows)]
        binding
            .rollback_header(true)
            .map_err(|_| StoreError::Unavailable)?;
        let db = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(StoreError::from_sqlite)?;
        drop(opening);
        #[cfg(unix)]
        binding
            .rollback_header(&db, true)
            .map_err(|_| StoreError::Unavailable)?;
        db.busy_timeout(TIMEOUT).map_err(StoreError::from_sqlite)?;
        db.execute_batch("BEGIN").map_err(StoreError::from_sqlite)?;
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(StoreError::from_sqlite)?;
        let schema: i64 = db
            .query_row("PRAGMA schema_version", [], |r| r.get(0))
            .map_err(StoreError::from_sqlite)?;
        let objects: i64 = db
            .query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))
            .map_err(StoreError::from_sqlite)?;
        let valid = version == 0 && schema == 0 && objects == 0 && clean()?;
        db.execute_batch("COMMIT")
            .map_err(StoreError::from_sqlite)?;
        Ok(valid && clean()?)
    }
    fn open(&self, write: bool) -> Result<Option<BoundDb>, StoreError> {
        self.open_inner(write, write, None)
    }
    fn open_inner(
        &self,
        write: bool,
        initialize: bool,
        expected: Option<StoreIdentity>,
    ) -> Result<Option<BoundDb>, StoreError> {
        if expected.is_some()
            && self.required_identity.is_some()
            && expected != self.required_identity
        {
            return Err(StoreError::Unavailable);
        }
        let expected = expected.or(self.required_identity);
        let initialize = initialize && expected.is_none();
        let opening = OPENING.lock().map_err(|_| StoreError::Unavailable)?;
        let path = self.directory.join("goal-search.sqlite3");
        if initialize {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                let mut b = fs::DirBuilder::new();
                b.recursive(true).mode(0o700);
                b.create(&self.directory)
                    .map_err(|_| StoreError::Unavailable)?;
            }
            #[cfg(not(unix))]
            fs::create_dir_all(&self.directory).map_err(|_| StoreError::Unavailable)?;
            if !crate::store_file::directory_exists(&self.directory)
                .map_err(|_| StoreError::Unavailable)?
            {
                return Err(StoreError::Unavailable);
            }
            verified_absent(&path)?;
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            match opts.open(&path) {
                Ok(f) => drop(f),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
                Err(_) => return Err(StoreError::Unavailable),
            }
        }
        if !crate::store_file::directory_exists(&self.directory)
            .map_err(|_| StoreError::Unavailable)?
        {
            return if write || expected.is_some() {
                Err(StoreError::Unavailable)
            } else {
                Ok(None)
            };
        }
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound && !write => {
                return if expected.is_none() && verified_absent(&path)? {
                    Ok(None)
                } else {
                    Err(StoreError::Unavailable)
                };
            }
            Ok(m) if m.file_type().is_file() && !m.file_type().is_symlink() => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    // The file contains private goals and must remain owner-only.
                    if m.mode() & 0o077 != 0 || m.uid() != unsafe { libc::geteuid() } {
                        return Err(StoreError::Unavailable);
                    }
                }
            }
            _ => return Err(StoreError::Unavailable),
        }
        let binding =
            crate::store_file::StoreFile::bind(&self.directory, "goal-search.sqlite3", true)
                .map_err(|_| StoreError::Unavailable)?;
        if expected.is_some_and(|identity| binding.witness().ok() != Some(identity)) {
            return Err(StoreError::Unavailable);
        }
        #[cfg(windows)]
        binding
            .rollback_header(write)
            .map_err(|_| StoreError::Unavailable)?;
        let flags = if write {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        } else {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        };
        let mut db = Connection::open_with_flags(
            &path,
            flags | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| StoreError::Unavailable)?;
        drop(opening);
        #[cfg(unix)]
        binding
            .rollback_header(&db, write)
            .map_err(|_| StoreError::Unavailable)?;
        db.busy_timeout(TIMEOUT)
            .map_err(|_| StoreError::Unavailable)?;
        let check: String = db
            .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
            .map_err(StoreError::from_sqlite)?;
        if check != "ok" {
            return Err(StoreError::Unavailable);
        }
        let journal: String = db
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .map_err(|_| StoreError::Unavailable)?;
        if !journal.eq_ignore_ascii_case("delete") {
            return Err(StoreError::Unavailable);
        }
        if write {
            db.pragma_update(None, "synchronous", "EXTRA")
                .map_err(|_| StoreError::Unavailable)?;
            let sync: i64 = db
                .query_row("PRAGMA synchronous", [], |r| r.get(0))
                .map_err(|_| StoreError::Unavailable)?;
            if sync != 3 {
                return Err(StoreError::Unavailable);
            }
        }
        let app_id: i64 = db
            .query_row("PRAGMA application_id", [], |r| r.get(0))
            .map_err(|_| StoreError::Unavailable)?;
        if app_id != 0 {
            return Err(StoreError::Unavailable);
        }
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| StoreError::Unavailable)?;
        if version == 0 && initialize {
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|_| StoreError::Unavailable)?;
            let current: i64 = tx
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .map_err(|_| StoreError::Unavailable)?;
            if current == 0 {
                let objects: i64 = tx
                    .query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))
                    .map_err(|_| StoreError::Unavailable)?;
                let schema: i64 = tx
                    .query_row("PRAGMA schema_version", [], |r| r.get(0))
                    .map_err(|_| StoreError::Unavailable)?;
                let app: i64 = tx
                    .query_row("PRAGMA application_id", [], |r| r.get(0))
                    .map_err(|_| StoreError::Unavailable)?;
                let pages: i64 = tx
                    .query_row("PRAGMA page_count", [], |r| r.get(0))
                    .map_err(|_| StoreError::Unavailable)?;
                if objects != 0 || schema != 0 || app != 0 || pages > 1 {
                    return Err(StoreError::Unavailable);
                }
                tx.execute(SCHEMA, [])
                    .map_err(|_| StoreError::Unavailable)?;
                tx.execute(LATEST_INDEX, [])
                    .map_err(|_| StoreError::Unavailable)?;
                tx.pragma_update(None, "user_version", 1)
                    .map_err(|_| StoreError::Unavailable)?;
            } else if current != 1 && current != 2 {
                return Err(StoreError::Unavailable);
            }
            tx.commit().map_err(|_| StoreError::Unavailable)?;
        } else if version != 1 && version != 2 {
            return Err(StoreError::Unavailable);
        }
        let inspection = db
            .unchecked_transaction()
            .map_err(StoreError::from_sqlite)?;
        Self::validate_schema(&inspection)?;
        inspection.commit().map_err(StoreError::from_sqlite)?;
        binding.recheck().map_err(|_| StoreError::Unavailable)?;
        Ok(Some(BoundDb { db, binding }))
    }

    fn validate_schema(db: &Connection) -> Result<i64, StoreError> {
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(StoreError::from_sqlite)?;
        let mut statement = db
            .prepare("SELECT type,name,sql FROM sqlite_schema ORDER BY name")
            .map_err(|_| StoreError::Unavailable)?;
        let objects: Vec<(String, String, Option<String>)> = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .map_err(|_| StoreError::Unavailable)?
            .collect::<Result<_, _>>()
            .map_err(|_| StoreError::Unavailable)?;
        let mut expected = vec![
            (
                "table".to_owned(),
                "search_runs".to_owned(),
                Some(SCHEMA.to_owned()),
            ),
            (
                "index".to_owned(),
                "search_runs_goal_latest".to_owned(),
                Some(LATEST_INDEX.to_owned()),
            ),
            (
                "index".to_owned(),
                "sqlite_autoindex_search_runs_1".to_owned(),
                None,
            ),
            (
                "index".to_owned(),
                "sqlite_autoindex_search_runs_2".to_owned(),
                None,
            ),
            (
                "table".to_owned(),
                "sqlite_sequence".to_owned(),
                Some("CREATE TABLE sqlite_sequence(name,seq)".to_owned()),
            ),
        ];
        if version == 2 {
            for (name, sql) in returning::TABLES {
                expected.push(("table".into(), name.to_string(), Some(sql.to_string())));
            }
            expected.sort_by(|a, b| a.1.cmp(&b.1));
        } else if version != 1 {
            return Err(StoreError::Unavailable);
        }
        if objects != expected {
            return Err(StoreError::Unavailable);
        }
        Ok(version)
    }
    #[cfg(test)]
    pub fn authorize(&self, input: &StartInput) -> Result<(), StoreError> {
        self.authorize_tracked(input).0
    }
    #[cfg(test)]
    pub(crate) fn authorize_tracked(
        &self,
        input: &StartInput,
    ) -> (Result<(), StoreError>, Option<StoreIdentity>) {
        let mut db = match self.open(true) {
            Ok(Some(db)) => db,
            Ok(None) => return (Err(StoreError::Unavailable), None),
            Err(e) => return (Err(e), None),
        };
        let identity = match db.binding.witness() {
            Ok(value) => value,
            Err(_) => return (Err(StoreError::Unavailable), None),
        };
        let result = (|| {
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|_| StoreError::Unavailable)?;
            let request = serde_json::to_string(input).map_err(|_| StoreError::Unavailable)?;
            tx.execute("INSERT INTO search_runs(run_id,goal_id,review_id,request,authorized_at,phase) VALUES (?1,?2,?3,?4,?5,'authorized')",params![input.run_id,input.goal_id,input.review_id,request,now()?]).map_err(|_| StoreError::Unavailable)?;
            tx.commit().map_err(|_| StoreError::Unavailable)?;
            db.recheck()
        })();
        (result, Some(identity))
    }
    pub(crate) fn claim_bound(
        &self,
        input: &StartInput,
        expected: StoreIdentity,
    ) -> Result<bool, StoreError> {
        let mut db = self
            .open_inner(true, false, Some(expected))?
            .ok_or(StoreError::Unavailable)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| StoreError::Unavailable)?;
        if !returning::live_for_dispatch(&tx, &input.run_id)? {
            return Ok(false);
        }
        let request = serde_json::to_string(input).map_err(|_| StoreError::Unavailable)?;
        let changed=tx.execute("UPDATE search_runs SET phase='dispatch_claimed' WHERE run_id=?1 AND goal_id=?2 AND review_id=?3 AND request=?4 AND phase='authorized'",params![input.run_id,input.goal_id,input.review_id,request]).map_err(|_|StoreError::Unavailable)?;
        if changed == 1 {
            returning::tracked_event(&tx, &input.run_id, "dispatch_claimed")?;
        }
        tx.commit().map_err(|_| StoreError::Unavailable)?;
        db.recheck()?;
        Ok(changed == 1)
    }
    pub(crate) fn enter_bound(
        &self,
        input: &StartInput,
        expected: StoreIdentity,
    ) -> Result<Option<StoreIdentity>, StoreError> {
        let mut db = self
            .open_inner(true, false, Some(expected))?
            .ok_or(StoreError::Unavailable)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| StoreError::Unavailable)?;
        if !returning::live_for_dispatch(&tx, &input.run_id)? {
            return Ok(None);
        }
        let request = serde_json::to_string(input).map_err(|_| StoreError::Unavailable)?;
        let authorized:Option<String>=tx.query_row("SELECT authorized_at FROM search_runs WHERE run_id=?1 AND goal_id=?2 AND review_id=?3 AND request=?4 AND phase='dispatch_claimed' AND entered_at IS NULL",params![input.run_id,input.goal_id,input.review_id,request],|r|r.get(0)).optional().map_err(|_|StoreError::Unavailable)?;
        let Some(authorized) = authorized else {
            tx.rollback().map_err(|_| StoreError::Unavailable)?;
            return Ok(None);
        };
        let entered = now()?;
        if !authorized.ends_with('Z')
            || OffsetDateTime::parse(&authorized, &Rfc3339).map_err(|_| StoreError::Unavailable)?
                > OffsetDateTime::parse(&entered, &Rfc3339).map_err(|_| StoreError::Unavailable)?
        {
            return Err(StoreError::Unavailable);
        }
        let changed=tx.execute("UPDATE search_runs SET entered_at=?5 WHERE run_id=?1 AND goal_id=?2 AND review_id=?3 AND request=?4 AND phase='dispatch_claimed' AND entered_at IS NULL",params![input.run_id,input.goal_id,input.review_id,request,entered]).map_err(|_|StoreError::Unavailable)?;
        if changed == 1 {
            returning::tracked_event(&tx, &input.run_id, "connector_entered")?;
        }
        tx.commit().map_err(|_| StoreError::Unavailable)?;
        db.recheck()?;
        let identity = db.binding.witness().map_err(|_| StoreError::Unavailable)?;
        if identity != expected {
            return Err(StoreError::Unavailable);
        }
        Ok((changed == 1).then_some(identity))
    }
    #[cfg(test)]
    pub fn claim(&self, input: &StartInput) -> Result<bool, StoreError> {
        let identity = self
            .find_bound(&input.goal_id, Some(&input.run_id))?
            .ok_or(StoreError::Unavailable)?
            .1;
        self.claim_bound(input, identity)
    }
    #[cfg(test)]
    pub fn enter(&self, input: &StartInput) -> Result<bool, StoreError> {
        let identity = self
            .find_bound(&input.goal_id, Some(&input.run_id))?
            .ok_or(StoreError::Unavailable)?
            .1;
        Ok(self.enter_bound(input, identity)?.is_some())
    }
    #[cfg(test)]
    pub fn save(
        &self,
        input: &StartInput,
        expected: &SearchRun,
        outcome: &SearchOutcome,
        expected_store: StoreIdentity,
    ) -> Result<(), StoreError> {
        self.finish(input, expected, outcome, expected_store, None)
    }

    pub fn finish(
        &self,
        input: &StartInput,
        expected: &SearchRun,
        outcome: &SearchOutcome,
        expected_store: StoreIdentity,
        generation: Option<&str>,
    ) -> Result<(), StoreError> {
        if !valid_outcome(outcome, &input.fixture_input) {
            return Err(StoreError::Unavailable);
        }
        let mut db = self
            .open_inner(true, false, Some(expected_store))?
            .ok_or(StoreError::Unavailable)?;
        if db.binding.witness().map_err(|_| StoreError::Unavailable)? != expected_store {
            return Err(StoreError::Unavailable);
        }
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| StoreError::Unavailable)?;
        let request = serde_json::to_string(input).map_err(|_| StoreError::Unavailable)?;
        let json = serde_json::to_string(outcome).map_err(|_| StoreError::Unavailable)?;
        let tracked = if returning::version(&tx)? == 2 {
            tx.query_row(
                "SELECT generation,fenced FROM attempt_owners WHERE run_id=?1",
                [&input.run_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)),
            )
            .optional()?
        } else {
            None
        };
        if tracked.as_ref().map(|(token, _)| token.as_str()) != generation
            || tracked.as_ref().is_some_and(|(_, fenced)| *fenced)
        {
            return Err(StoreError::Unavailable);
        }
        if tracked.is_some() {
            let saved: Option<String>=tx.query_row("SELECT outcome FROM search_runs WHERE run_id=?1 AND goal_id=?2 AND review_id=?3 AND request=?4 AND phase='outcome_saved' AND authorized_at=?5 AND entered_at=?6",params![input.run_id,input.goal_id,input.review_id,request,expected.authorized_at,expected.connector_entered_at],|r|r.get(0)).optional()?;
            if let Some(first) = saved {
                if expected.run_id != input.run_id
                    || expected.goal_id != input.goal_id
                    || expected.review_id != input.review_id
                    || expected.tool != input.tool
                    || expected.fixture_input != input.fixture_input
                    || expected.phase != "dispatch_claimed"
                    || !valid_observation(expected, outcome)
                {
                    return Err(StoreError::Unavailable);
                }
                if first == json {
                    return Ok(());
                }
                returning::event(&tx, &input.run_id, "conflicting_response")?;
                tx.commit()?;
                db.recheck()?;
                return Err(StoreError::Unavailable);
            }
        }
        let bound:Option<(String,String)>=tx.query_row("SELECT authorized_at,entered_at FROM search_runs WHERE run_id=?1 AND goal_id=?2 AND review_id=?3 AND request=?4 AND phase='dispatch_claimed' AND entered_at IS NOT NULL AND outcome IS NULL",params![input.run_id,input.goal_id,input.review_id,request],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(|_|StoreError::Unavailable)?;
        let (authorized, entered) = bound.ok_or(StoreError::Unavailable)?;
        if expected.run_id != input.run_id
            || expected.goal_id != input.goal_id
            || expected.review_id != input.review_id
            || expected.tool != input.tool
            || expected.fixture_input != input.fixture_input
            || expected.phase != "dispatch_claimed"
            || expected.authorized_at != authorized
            || expected.connector_entered_at.as_deref() != Some(&entered)
            || !valid_observation(expected, outcome)
        {
            return Err(StoreError::Unavailable);
        }
        let changed=tx.execute("UPDATE search_runs SET phase='outcome_saved',outcome=?5 WHERE run_id=?1 AND goal_id=?2 AND review_id=?3 AND request=?4 AND phase='dispatch_claimed' AND entered_at IS NOT NULL AND outcome IS NULL",params![input.run_id,input.goal_id,input.review_id,request,json]).map_err(|_|StoreError::Unavailable)?;
        if changed != 1 {
            return Err(StoreError::Unavailable);
        }
        if tracked.is_some() {
            returning::event(&tx, &input.run_id, "outcome_saved")?;
            if let Some(item) = &outcome.observation {
                tx.execute("INSERT INTO search_opportunities(search_id,source_ref,first_run) SELECT search_id,?2,run_id FROM attempt_owners WHERE run_id=?1 ON CONFLICT(search_id,source_ref) DO NOTHING",params![input.run_id,item.fixture_ref])?;
            }
        }
        tx.commit().map_err(|_| StoreError::Unavailable)?;
        db.recheck()
    }
    #[cfg(test)]
    pub fn find(&self, goal: &str, run: Option<&str>) -> Result<Option<SearchRun>, StoreError> {
        Ok(self.find_bound(goal, run)?.map(|(value, _)| value))
    }
    pub(crate) fn matches_identity(&self, expected: StoreIdentity) -> bool {
        crate::store_file::StoreFile::bind(&self.directory, "goal-search.sqlite3", true)
            .and_then(|binding| binding.witness())
            .is_ok_and(|current| current == expected)
    }
    pub(crate) fn find_bound(
        &self,
        goal: &str,
        run: Option<&str>,
    ) -> Result<Option<(SearchRun, StoreIdentity)>, StoreError> {
        let Some(db) = self.open(false)? else {
            return Ok(None);
        };
        let witness = db.binding.witness().map_err(|_| StoreError::Unavailable)?;
        let run = Self::stored_run(&db, goal, run)?;
        db.recheck()?;
        Ok(run.map(|value| (value, witness)))
    }

    fn stored_run(
        db: &Connection,
        goal: &str,
        run: Option<&str>,
    ) -> Result<Option<SearchRun>, StoreError> {
        let raw: Option<StoredRow> = if let Some(run) = run {
            db.query_row("SELECT run_id,goal_id,review_id,request,authorized_at,phase,entered_at,outcome FROM search_runs WHERE goal_id=?1 AND run_id=?2",params![goal,run],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?))).optional().map_err(StoreError::from_sqlite)?
        } else {
            db.query_row("SELECT run_id,goal_id,review_id,request,authorized_at,phase,entered_at,outcome FROM search_runs WHERE goal_id=?1 ORDER BY sequence DESC LIMIT 1",[goal],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?))).optional().map_err(|_| StoreError::Unavailable)?
        };
        raw.map(
            |(
                stored_run,
                stored_goal,
                stored_review,
                request,
                authorized_at,
                phase,
                connector_entered_at,
                outcome,
            )| {
                let request: StartInput =
                    serde_json::from_str(&request).map_err(|_| StoreError::Unavailable)?;
                if stored_run != request.run_id
                    || stored_goal != request.goal_id
                    || stored_review != request.review_id
                    || validate_id(&request.run_id).is_err()
                    || validate_id(&request.review_id).is_err()
                    || validate_id(&request.goal_id).is_err()
                    || request.goal_id != goal
                    || run.is_some_and(|id| id != request.run_id)
                    || request.tool != TOOL
                    || !authorized_at.ends_with('Z')
                    || OffsetDateTime::parse(&authorized_at, &Rfc3339).is_err()
                    || connector_entered_at.as_ref().is_some_and(|s| {
                        !s.ends_with('Z') || OffsetDateTime::parse(s, &Rfc3339).is_err()
                    })
                {
                    return Err(StoreError::Unavailable);
                }
                let normalized = crate::goals::normalize_input(crate::goals::CreateGoalInput {
                    id: request.goal_id.clone(),
                    title: request.fixture_input.title.clone(),
                    aim: request.fixture_input.aim.clone(),
                })
                .map_err(|_| StoreError::Unavailable)?;
                if normalized.title != request.fixture_input.title
                    || normalized.aim != request.fixture_input.aim
                    || request
                        .fixture_input
                        .location
                        .as_ref()
                        .is_some_and(|location| {
                            location.trim() != location
                                || location.is_empty()
                                || location.chars().count() > 120
                                || location
                                    .chars()
                                    .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
                        })
                {
                    return Err(StoreError::Unavailable);
                }
                let outcome: Option<SearchOutcome> = outcome
                    .map(|s| serde_json::from_str(&s).map_err(|_| StoreError::Unavailable))
                    .transpose()?;
                let coherent = match phase.as_str() {
                    "authorized" => connector_entered_at.is_none() && outcome.is_none(),
                    "dispatch_claimed" => outcome.is_none(),
                    "outcome_saved" => connector_entered_at.is_some() && outcome.is_some(),
                    _ => false,
                };
                let authorization_time = OffsetDateTime::parse(&authorized_at, &Rfc3339)
                    .map_err(|_| StoreError::Unavailable)?;
                let entry_time = connector_entered_at
                    .as_ref()
                    .map(|s| {
                        OffsetDateTime::parse(s, &Rfc3339).map_err(|_| StoreError::Unavailable)
                    })
                    .transpose()?;
                let ordered = entry_time.is_none_or(|entry| {
                    entry >= authorization_time
                        && outcome.as_ref().is_none_or(|o| {
                            OffsetDateTime::parse(&o.completed_at, &Rfc3339)
                                .is_ok_and(|completed| completed >= entry)
                        })
                });
                if !coherent
                    || !ordered
                    || outcome
                        .as_ref()
                        .is_some_and(|o| !valid_outcome(o, &request.fixture_input))
                {
                    return Err(StoreError::Unavailable);
                }
                Ok(SearchRun {
                    run_id: request.run_id,
                    goal_id: request.goal_id,
                    review_id: request.review_id,
                    tool: request.tool,
                    fixture_input: request.fixture_input,
                    authorized_at,
                    phase,
                    connector_entered_at,
                    outcome,
                })
            },
        )
        .transpose()
    }
    pub fn find_run(&self, id: &str) -> Result<Option<SearchRun>, StoreError> {
        Ok(self.find_run_bound(id)?.map(|(value, _)| value))
    }
    pub(crate) fn find_run_bound(
        &self,
        id: &str,
    ) -> Result<Option<(SearchRun, StoreIdentity)>, StoreError> {
        let Some(db) = self.open(false)? else {
            return Ok(None);
        };
        let goal: Option<String> = db
            .query_row(
                "SELECT goal_id FROM search_runs WHERE run_id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| StoreError::Unavailable)?;
        let identity = db.binding.witness().map_err(|_| StoreError::Unavailable)?;
        drop(db);
        match goal {
            Some(goal) => match self.find_bound(&goal, Some(id))? {
                Some((run, bound)) if bound == identity => Ok(Some((run, bound))),
                _ => Err(StoreError::Unavailable),
            },
            None => Ok(None),
        }
    }
    /// With the original writer gone, jointly exclude both ways of finding this attempt.
    pub(crate) fn admission_absent(
        &self,
        input: &StartInput,
        expected: StoreIdentity,
    ) -> Result<bool, StoreError> {
        let mut db = self
            .open_inner(true, false, Some(expected))?
            .ok_or(StoreError::Unavailable)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let absent = tx.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM search_runs WHERE run_id=?1 OR review_id=?2)",
            params![input.run_id, input.review_id],
            |row| row.get::<_, bool>(0),
        )?;
        tx.commit()?;
        db.recheck()?;
        Ok(absent)
    }

    pub fn by_review(&self, id: &str) -> Result<Option<String>, StoreError> {
        let Some(db) = self.open(false)? else {
            return Ok(None);
        };
        let run: Option<String> = db
            .query_row(
                "SELECT run_id FROM search_runs WHERE review_id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| StoreError::Unavailable)?;
        db.recheck()?;
        drop(db);
        if let Some(run_id) = run {
            let found = self.find_run(&run_id)?.ok_or(StoreError::Unavailable)?;
            if found.review_id != id {
                return Err(StoreError::Unavailable);
            }
            Ok(Some(run_id))
        } else {
            Ok(None)
        }
    }
}
pub(crate) fn valid_observation(run: &SearchRun, outcome: &SearchOutcome) -> bool {
    let Some(entered) = run.connector_entered_at.as_ref() else {
        return false;
    };
    if run.phase != "dispatch_claimed"
        || !run.authorized_at.ends_with('Z')
        || !entered.ends_with('Z')
        || !valid_outcome(outcome, &run.fixture_input)
    {
        return false;
    }
    match (
        OffsetDateTime::parse(&run.authorized_at, &Rfc3339),
        OffsetDateTime::parse(entered, &Rfc3339),
        OffsetDateTime::parse(&outcome.completed_at, &Rfc3339),
    ) {
        (Ok(authorization), Ok(entry), Ok(completed)) => {
            authorization <= entry && entry <= completed
        }
        _ => false,
    }
}
fn valid_outcome(o: &SearchOutcome, input: &crate::goal_search_types::FixtureInput) -> bool {
    if !o.completed_at.ends_with('Z') || OffsetDateTime::parse(&o.completed_at, &Rfc3339).is_err() {
        return false;
    }
    match o.kind.as_str() {
        "match" => {
            o.result_count == Some(1)
                && o.observation.as_ref()
                    == crate::listing_fixture::expected_observation(input).as_ref()
                && o.observation.is_some()
        }
        "empty" => o.result_count == Some(0) && o.observation.is_none(),
        "failed" | "interrupted" => o.result_count.is_none() && o.observation.is_none(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal_search_types::FixtureInput;
    pub(super) fn request() -> StartInput {
        StartInput {
            goal_id: "11111111-1111-4111-8111-111111111111".into(),
            review_id: "22222222-2222-4222-8222-222222222222".into(),
            run_id: "33333333-3333-4333-8333-333333333333".into(),
            tool: TOOL.into(),
            fixture_input: FixtureInput {
                title: "Environmental data internship".into(),
                aim: Some("Use Python to analyze water-quality data".into()),
                location: None,
            },
        }
    }
    fn witness(store: &SearchStore, input: &StartInput) -> StoreIdentity {
        store
            .find_bound(&input.goal_id, Some(&input.run_id))
            .unwrap()
            .unwrap()
            .1
    }
    #[test]
    fn orphan_sidecars_and_unknown_store_are_unavailable_without_repair() {
        for suffix in ["-journal", "-wal", "-shm"] {
            let temp = tempfile::tempdir().unwrap();
            let side = temp.path().join(format!("goal-search.sqlite3{suffix}"));
            fs::write(&side, b"owned evidence").unwrap();
            let store = SearchStore::new(temp.path());
            assert!(store.find(&request().goal_id, None).is_err());
            assert!(store.authorize(&request()).is_err());
            assert_eq!(fs::read(&side).unwrap(), b"owned evidence");
            assert!(!temp.path().join("goal-search.sqlite3").exists());
        }
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("goal-search.sqlite3");
        {
            let db = Connection::open(&path).unwrap();
            db.execute("CREATE TABLE foreign_table (secret TEXT)", [])
                .unwrap();
        }
        let before = fs::read(&path).unwrap();
        let store = SearchStore::new(temp.path());
        assert!(store.find(&request().goal_id, None).is_err());
        assert!(store.authorize(&request()).is_err());
        assert_eq!(before, fs::read(path).unwrap());
    }
    #[test]
    fn claim_entry_and_outcome_require_the_exact_committed_request() {
        let temp = tempfile::tempdir().unwrap();
        let store = SearchStore::new(temp.path());
        let request = request();
        store.authorize(&request).unwrap();
        let mut wrong = request.clone();
        wrong.fixture_input.title.push('!');
        assert!(!store.claim(&wrong).unwrap());
        assert!(store.claim(&request).unwrap());
        assert!(!store.enter(&wrong).unwrap());
        assert!(store.enter(&request).unwrap());
        let saved = SearchOutcome {
            kind: "empty".into(),
            completed_at: now().unwrap(),
            result_count: Some(0),
            observation: None,
        };
        assert!(
            store
                .save(
                    &wrong,
                    &store.find_run(&request.run_id).unwrap().unwrap(),
                    &saved,
                    witness(&store, &request),
                )
                .is_err()
        );
        store
            .save(
                &request,
                &store.find_run(&request.run_id).unwrap().unwrap(),
                &saved,
                witness(&store, &request),
            )
            .unwrap();
        assert_eq!(
            store
                .find(&request.goal_id, Some(&request.run_id))
                .unwrap()
                .unwrap()
                .outcome,
            Some(saved)
        );
    }
    #[test]
    fn mismatched_index_and_forged_evidence_are_never_reported_as_saved() {
        let temp = tempfile::tempdir().unwrap();
        let store = SearchStore::new(temp.path());
        let request = request();
        store.authorize(&request).unwrap();
        assert!(store.claim(&request).unwrap());
        assert!(store.enter(&request).unwrap());
        let mut observation =
            crate::listing_fixture::expected_observation(&request.fixture_input).unwrap();
        observation.reasons[0].source = "invented".into();
        let forged = SearchOutcome {
            kind: "match".into(),
            completed_at: now().unwrap(),
            result_count: Some(1),
            observation: Some(observation),
        };
        assert!(
            store
                .save(
                    &request,
                    &store.find_run(&request.run_id).unwrap().unwrap(),
                    &forged,
                    witness(&store, &request),
                )
                .is_err()
        );
        let db = Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        db.execute(
            "UPDATE search_runs SET phase='outcome_saved',outcome=?1",
            [serde_json::to_string(&forged).unwrap()],
        )
        .unwrap();
        drop(db);
        assert!(store.find(&request.goal_id, Some(&request.run_id)).is_err());
    }
    #[test]
    fn schema_requires_exact_objects_and_latest_query_uses_the_goal_index() {
        let temp = tempfile::tempdir().unwrap();
        let store = SearchStore::new(temp.path());
        let request = request();
        store.authorize(&request).unwrap();
        let db = Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        let plan:String=db.query_row("EXPLAIN QUERY PLAN SELECT request FROM search_runs WHERE goal_id=?1 ORDER BY sequence DESC LIMIT 1",[&request.goal_id],|r|r.get(3)).unwrap();
        assert!(
            plan.contains("search_runs_goal_latest"),
            "unexpected plan: {plan}"
        );
        db.execute("CREATE TABLE sqliteXhidden(value TEXT)", [])
            .unwrap();
        drop(db);
        assert!(store.find(&request.goal_id, None).is_err());
    }
    #[test]
    fn backward_clock_cannot_commit_entry_or_outcome() {
        let temp = tempfile::tempdir().unwrap();
        let store = SearchStore::new(temp.path());
        let request = request();
        store.authorize(&request).unwrap();
        assert!(store.claim(&request).unwrap());
        let db = Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        db.execute(
            "UPDATE search_runs SET authorized_at='2999-01-01T00:00:00Z'",
            [],
        )
        .unwrap();
        drop(db);
        assert!(store.enter(&request).is_err());
        let db = Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        db.execute("UPDATE search_runs SET authorized_at='2000-01-01T00:00:00Z',entered_at='2999-01-01T00:00:00Z'",[]).unwrap();
        drop(db);
        let outcome = SearchOutcome {
            kind: "failed".into(),
            completed_at: now().unwrap(),
            result_count: None,
            observation: None,
        };
        assert!(
            store
                .save(
                    &request,
                    &store.find_run(&request.run_id).unwrap().unwrap(),
                    &outcome,
                    witness(&store, &request),
                )
                .is_err()
        );
    }
    #[test]
    fn latest_uses_admission_sequence_when_wall_clock_reverses_or_ties() {
        let temp = tempfile::tempdir().unwrap();
        let store = SearchStore::new(temp.path());
        let first = request();
        let mut second = first.clone();
        second.run_id = "44444444-4444-4444-8444-444444444444".into();
        second.review_id = "55555555-5555-4555-8555-555555555555".into();
        store.authorize(&first).unwrap();
        store.authorize(&second).unwrap();
        let db = Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        for (old, new) in [
            ("2099-01-01T00:00:00Z", "2000-01-01T00:00:00Z"),
            ("2000-01-01T00:00:00Z", "2000-01-01T00:00:00Z"),
        ] {
            db.execute(
                "UPDATE search_runs SET authorized_at=?1 WHERE run_id=?2",
                params![old, first.run_id],
            )
            .unwrap();
            db.execute(
                "UPDATE search_runs SET authorized_at=?1 WHERE run_id=?2",
                params![new, second.run_id],
            )
            .unwrap();
            assert_eq!(
                store.find(&first.goal_id, None).unwrap().unwrap().run_id,
                second.run_id
            );
        }
    }
    #[test]
    fn save_requires_the_original_entry_timestamp() {
        let temp = tempfile::tempdir().unwrap();
        let store = SearchStore::new(temp.path());
        let input = request();
        store.authorize(&input).unwrap();
        assert!(store.claim(&input).unwrap());
        assert!(store.enter(&input).unwrap());
        let pinned = store.find_run(&input.run_id).unwrap().unwrap();
        let db = Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        db.execute(
            "UPDATE search_runs SET entered_at='2099-01-01T00:00:00Z'",
            [],
        )
        .unwrap();
        drop(db);
        let outcome = SearchOutcome {
            kind: "empty".into(),
            completed_at: "2100-01-01T00:00:00Z".into(),
            result_count: Some(0),
            observation: None,
        };
        assert!(
            store
                .save(&input, &pinned, &outcome, witness(&store, &input))
                .is_err()
        );
        assert!(
            store
                .find_run(&input.run_id)
                .unwrap()
                .unwrap()
                .outcome
                .is_none()
        );
    }
    #[test]
    fn save_rejects_an_identical_row_on_a_replaced_ledger() {
        let temp = tempfile::tempdir().unwrap();
        let store = SearchStore::new(temp.path());
        let input = request();
        store.authorize(&input).unwrap();
        assert!(store.claim(&input).unwrap());
        assert!(store.enter(&input).unwrap());
        let (pinned, identity) = store
            .find_bound(&input.goal_id, Some(&input.run_id))
            .unwrap()
            .unwrap();
        let path = temp.path().join("goal-search.sqlite3");
        let copy = temp.path().join("copy.sqlite3");
        fs::copy(&path, &copy).unwrap();
        fs::rename(&path, temp.path().join("original.sqlite3")).unwrap();
        fs::rename(copy, &path).unwrap();
        let outcome = SearchOutcome {
            kind: "empty".into(),
            completed_at: now().unwrap(),
            result_count: Some(0),
            observation: None,
        };
        assert!(store.save(&input, &pinned, &outcome, identity).is_err());
        assert!(
            store
                .find_run(&input.run_id)
                .unwrap()
                .unwrap()
                .outcome
                .is_none()
        );
    }
    #[test]
    fn save_never_creates_or_initializes_a_missing_or_empty_replacement() {
        let temp = tempfile::tempdir().unwrap();
        let store = SearchStore::new(temp.path());
        let input = request();
        store.authorize(&input).unwrap();
        assert!(store.claim(&input).unwrap());
        assert!(store.enter(&input).unwrap());
        let (pinned, identity) = store
            .find_bound(&input.goal_id, Some(&input.run_id))
            .unwrap()
            .unwrap();
        let path = temp.path().join("goal-search.sqlite3");
        fs::rename(&path, temp.path().join("original.sqlite3")).unwrap();
        let outcome = SearchOutcome {
            kind: "empty".into(),
            completed_at: now().unwrap(),
            result_count: Some(0),
            observation: None,
        };
        assert!(store.save(&input, &pinned, &outcome, identity).is_err());
        assert!(!path.exists());
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        drop(options.open(&path).unwrap());
        assert!(store.save(&input, &pinned, &outcome, identity).is_err());
        assert_eq!(fs::metadata(&path).unwrap().len(), 0);
        assert!(!temp.path().join("goal-search.sqlite3-journal").exists());
        assert!(!temp.path().join("goal-search.sqlite3-wal").exists());
        assert!(!temp.path().join("goal-search.sqlite3-shm").exists());
    }
    #[test]
    fn authorization_identity_gates_claim_and_entry_after_replacement() {
        for entered in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let store = SearchStore::new(temp.path());
            let input = request();
            let (result, identity) = store.authorize_tracked(&input);
            result.unwrap();
            let identity = identity.unwrap();
            if entered {
                assert!(store.claim_bound(&input, identity).unwrap());
            }
            let path = temp.path().join("goal-search.sqlite3");
            let copy = temp.path().join("copy.sqlite3");
            fs::copy(&path, &copy).unwrap();
            fs::rename(&path, temp.path().join("original.sqlite3")).unwrap();
            fs::rename(copy, &path).unwrap();
            if entered {
                assert!(store.enter_bound(&input, identity).is_err());
            } else {
                assert!(store.claim_bound(&input, identity).is_err());
            }
            assert!(
                store
                    .find_run(&input.run_id)
                    .unwrap()
                    .unwrap()
                    .connector_entered_at
                    .is_none()
            );
        }
    }
    #[test]
    fn wal_and_hardlinked_ledgers_are_rejected_without_side_effects() {
        let temp = tempfile::tempdir().unwrap();
        let origin = temp.path().join("origin");
        let profile = temp.path().join("profile");
        fs::create_dir(&origin).unwrap();
        fs::create_dir(&profile).unwrap();
        let store = SearchStore::new(&origin);
        let input = request();
        store.authorize(&input).unwrap();
        let path = origin.join("goal-search.sqlite3");
        let linked = profile.join("goal-search.sqlite3");
        fs::hard_link(&path, &linked).unwrap();
        let before = fs::read(&path).unwrap();
        let linked_store = SearchStore::new(&profile);
        assert!(linked_store.find(&input.goal_id, None).is_err());
        assert!(linked_store.authorize(&input).is_err());
        assert_eq!(before, fs::read(&path).unwrap());
        fs::remove_file(linked).unwrap();
        let db = Connection::open(&path).unwrap();
        assert_eq!(
            db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0))
                .unwrap()
                .to_lowercase(),
            "wal"
        );
        drop(db);
        let before = fs::read(&path).unwrap();
        assert!(!origin.join("goal-search.sqlite3-wal").exists());
        assert!(!origin.join("goal-search.sqlite3-shm").exists());
        assert!(store.find(&input.goal_id, None).is_err());
        assert!(store.authorize(&input).is_err());
        assert_eq!(before, fs::read(path).unwrap());
        assert!(!origin.join("goal-search.sqlite3-wal").exists());
        assert!(!origin.join("goal-search.sqlite3-shm").exists());
    }
    #[test]
    fn interrupted_empty_initialization_can_be_completed_without_extra_links() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("goal-search.sqlite3");
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        drop(options.open(&path).unwrap());
        let store = SearchStore::new(temp.path());
        let input = request();
        assert!(store.find(&input.goal_id, None).is_err());
        store.authorize(&input).unwrap();
        assert_eq!(
            store.find(&input.goal_id, None).unwrap().unwrap().run_id,
            input.run_id
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(fs::metadata(path).unwrap().nlink(), 1);
        }
    }
    #[test]
    fn one_byte_ledger_is_not_initialized_or_changed() {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("goal-search.sqlite3");
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path).unwrap();
        file.write_all(&[0x5a]).unwrap();
        drop(file);
        let store = SearchStore::new(temp.path());
        assert!(store.authorize(&request()).is_err());
        assert!(!store.confirmed_pristine_empty().unwrap());
        assert_eq!(fs::read(path).unwrap(), [0x5a]);
    }
    #[test]
    fn linked_profile_directory_cannot_create_or_read_a_ledger() {
        let temp = tempfile::tempdir().unwrap();
        let foreign = temp.path().join("foreign");
        let linked = temp.path().join("profile");
        fs::create_dir(&foreign).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&foreign, &linked).unwrap();
        #[cfg(windows)]
        assert!(
            std::process::Command::new("cmd.exe")
                .args(["/C", "mklink", "/J"])
                .arg(&linked)
                .arg(&foreign)
                .status()
                .unwrap()
                .success()
        );
        let store = SearchStore::new(&linked);
        let input = request();
        assert!(
            crate::goal_store::GoalStore::new(&linked)
                .get_existing_goal(&input.goal_id)
                .is_err()
        );
        assert!(store.find(&input.goal_id, None).is_err());
        assert!(store.authorize(&input).is_err());
        assert!(!foreign.join("goal-search.sqlite3").exists());
        #[cfg(windows)]
        fs::remove_dir(&linked).unwrap();
    }
    #[cfg(unix)]
    #[test]
    #[ignore = "child-only independent SQLite writer"]
    fn independent_writer_probe() {
        let path = std::env::var_os("KAREERO_SEARCH_LOCK_PROBE").expect("owned child path");
        let db = Connection::open(path).unwrap();
        db.busy_timeout(Duration::from_millis(100)).unwrap();
        let error = db.execute_batch("BEGIN IMMEDIATE").unwrap_err();
        assert!(
            matches!(error, rusqlite::Error::SqliteFailure(code, _) if code.code == rusqlite::ErrorCode::DatabaseBusy || code.code == rusqlite::ErrorCode::DatabaseLocked)
        );
    }
    #[cfg(unix)]
    #[test]
    fn checked_read_does_not_release_another_local_sqlite_writer_lock() {
        let temp = tempfile::tempdir().unwrap();
        let store = SearchStore::new(temp.path());
        let input = request();
        store.authorize(&input).unwrap();
        let path = temp.path().join("goal-search.sqlite3");
        let writer = Connection::open(&path).unwrap();
        writer.execute_batch("BEGIN IMMEDIATE").unwrap();
        let probe = || {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "goal_search_store::tests::independent_writer_probe",
                    "--ignored",
                ])
                .env("KAREERO_SEARCH_LOCK_PROBE", &path)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "independent writer was not excluded"
            );
            let report = String::from_utf8_lossy(&result.stdout);
            assert!(
                report.contains("1 passed; 0 failed"),
                "independent writer probe did not run"
            );
        };
        probe();
        assert!(
            store
                .find(&input.goal_id, Some(&input.run_id))
                .unwrap()
                .is_some()
        );
        probe();
        writer.execute_batch("ROLLBACK").unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn nonprivate_ledger_is_unavailable_without_changing_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let store = SearchStore::new(temp.path());
        let input = request();
        store.authorize(&input).unwrap();
        let path = temp.path().join("goal-search.sqlite3");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(store.find(&input.goal_id, None).is_err());
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o644
        );
    }
}
