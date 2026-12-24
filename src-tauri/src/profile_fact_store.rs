use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior, params};
use time::{OffsetDateTime, format_description::BorrowedFormatItem, macros::format_description};

use crate::profile_facts::{
    ConfirmationInput, ConfirmationReceipt, ConfirmationResult, ProfileError, ProfileErrorCode,
    ProfileFact, ProfileField, normalize, payload_digest, validate_uuid,
};

const FACT_SCHEMA: &str = "CREATE TABLE profile_facts (id TEXT PRIMARY KEY NOT NULL, kind TEXT NOT NULL, contribution TEXT NOT NULL, source TEXT NOT NULL, revision TEXT NOT NULL, confirmed_at TEXT NOT NULL)";
const RECEIPT_SCHEMA: &str = "CREATE TABLE profile_receipts (request_id TEXT PRIMARY KEY NOT NULL, fact_id TEXT NOT NULL, base_revision TEXT, result_revision TEXT NOT NULL, confirmed_at TEXT NOT NULL, payload_digest BLOB NOT NULL)";
const TIMESTAMP: &[BorrowedFormatItem<'_>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");
const BUSY_TIMEOUT: Duration = Duration::from_millis(500);

fn unavailable() -> ProfileError {
    ProfileError::code(ProfileErrorCode::StoreUnavailable)
}
fn no_write() -> ProfileError {
    ProfileError::code(ProfileErrorCode::SaveNotWritten)
}
fn unknown() -> ProfileError {
    ProfileError::code(ProfileErrorCode::SaveOutcomeUnknown)
}
fn conflict() -> ProfileError {
    ProfileError::code(ProfileErrorCode::RequestConflict)
}

#[derive(Clone)]
pub struct ProfileFactStore {
    directory: PathBuf,
}

#[derive(Clone)]
struct StoredReceipt {
    public: ConfirmationReceipt,
    digest: Vec<u8>,
}

#[derive(Default)]
struct Snapshot {
    facts: HashMap<String, ProfileFact>,
    receipts: HashMap<String, StoredReceipt>,
}

// A hot journal belongs to an existing main database and is left to SQLite.
// Without a main database, known sidecars are not an empty profile.
fn verified_absent(path: &Path) -> Result<bool, ProfileError> {
    match fs::symlink_metadata(path) {
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => (),
        Err(_) => return Err(unavailable()),
    }
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        match fs::symlink_metadata(PathBuf::from(name)) {
            Ok(_) => {
                return match fs::symlink_metadata(path) {
                    Ok(_) => Ok(false),
                    Err(error) if error.kind() == ErrorKind::NotFound => Err(unavailable()),
                    Err(_) => Err(unavailable()),
                };
            }
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            Err(_) => return Err(unavailable()),
        }
    }
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
        Err(_) => Err(unavailable()),
    }
}

fn ordered_facts(snapshot: Snapshot) -> Vec<ProfileFact> {
    let mut facts: Vec<_> = snapshot.facts.into_values().collect();
    facts.sort_by(|a, b| {
        b.confirmed_at
            .cmp(&a.confirmed_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    facts
}

/// Use the same receipt and current-version validation as Career profile, in
/// the caller's held read transaction. Never initialize or migrate this store.
#[cfg(target_os = "linux")]
pub(crate) fn confirmed_for_opening(db: &Connection) -> Result<Vec<ProfileFact>, ProfileError> {
    validate_schema(db)?;
    let oversized: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM profile_facts LIMIT 1 OFFSET 512) OR
                EXISTS(SELECT 1 FROM profile_receipts LIMIT 1 OFFSET 8192)",
            [],
            |row| row.get(0),
        )
        .map_err(|_| unavailable())?;
    if oversized {
        return Err(unavailable());
    }
    read_snapshot(db).map(ordered_facts)
}

impl ProfileFactStore {
    pub fn new(directory: impl AsRef<Path>) -> Self {
        Self {
            directory: directory.as_ref().to_owned(),
        }
    }

    pub(crate) fn connection(&self, create: bool) -> Result<Option<Connection>, ProfileError> {
        let path = self.directory.join("career-profile.sqlite3");
        if create {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                let mut builder = fs::DirBuilder::new();
                builder.recursive(true).mode(0o700);
                builder.create(&self.directory).map_err(|_| unavailable())?;
            }
            #[cfg(not(unix))]
            fs::create_dir_all(&self.directory).map_err(|_| unavailable())?;
            verified_absent(&path)?;
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&path) {
                Ok(file) => drop(file),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
                Err(_) => return Err(unavailable()),
            }
        }
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_file() => (),
            Ok(_) => return Err(unavailable()),
            Err(error) if error.kind() == ErrorKind::NotFound && !create => {
                // Only a missing directory or a readable directory without this file is empty.
                if verified_absent(&path)? {
                    match fs::metadata(&self.directory) {
                        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                        Ok(dir) if dir.is_dir() => {
                            fs::read_dir(&self.directory).map_err(|_| unavailable())?;
                            return Ok(None);
                        }
                        _ => return Err(unavailable()),
                    }
                } else {
                    match fs::symlink_metadata(&path) {
                        Ok(metadata) if metadata.file_type().is_file() => (),
                        _ => return Err(unavailable()),
                    }
                }
            }
            Err(_) => return Err(unavailable()),
        }
        let db = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|_| unavailable())?;
        db.busy_timeout(BUSY_TIMEOUT).map_err(|_| unavailable())?;
        let journal: String = db
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .map_err(|_| unavailable())?;
        if !journal.eq_ignore_ascii_case("delete") {
            return Err(unavailable());
        }
        if create {
            db.pragma_update(None, "secure_delete", "ON")
                .map_err(|_| unavailable())?;
            let secure: i64 = db
                .query_row("PRAGMA secure_delete", [], |row| row.get(0))
                .map_err(|_| unavailable())?;
            if secure != 1 {
                return Err(unavailable());
            }
        }
        db.pragma_update(None, "synchronous", "EXTRA")
            .map_err(|_| unavailable())?;
        let sync: i64 = db
            .query_row("PRAGMA synchronous", [], |row| row.get(0))
            .map_err(|_| unavailable())?;
        if sync != 3 {
            return Err(unavailable());
        }
        Ok(Some(db))
    }

    fn snapshot(&self) -> Result<Snapshot, ProfileError> {
        let Some(mut db) = self.connection(false)? else {
            return Ok(Snapshot::default());
        };
        let transaction = db.transaction().map_err(|_| unavailable())?;
        let version: i64 = transaction
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| unavailable())?;
        if version == 0 && pristine(&transaction)? {
            let check: String = transaction
                .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
                .map_err(|_| unavailable())?;
            if check != "ok" {
                return Err(unavailable());
            }
            transaction.rollback().map_err(|_| unavailable())?;
            return Ok(Snapshot::default());
        }
        validate_schema(&transaction)?;
        let snapshot = read_snapshot(&transaction)?;
        transaction.rollback().map_err(|_| unavailable())?;
        Ok(snapshot)
    }

    /// Keep a SQLite read snapshot alive for the whole supplied operation.
    /// Callers must not open another connection to this database inside the callback.
    pub(crate) fn with_stable_facts<T, E>(
        &self,
        action: impl FnOnce(&[ProfileFact]) -> Result<T, E>,
        map_error: impl Fn(ProfileError) -> E,
    ) -> Result<T, E> {
        let Some(mut db) = self.connection(false).map_err(&map_error)? else {
            return action(&[]);
        };
        let tx = db.transaction().map_err(|_| map_error(unavailable()))?;
        let version: i64 = tx
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| map_error(unavailable()))?;
        let snapshot = if version == 0 && pristine(&tx).map_err(&map_error)? {
            let check: String = tx
                .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
                .map_err(|_| map_error(unavailable()))?;
            if check != "ok" {
                return Err(map_error(unavailable()));
            }
            Snapshot::default()
        } else {
            validate_schema(&tx).map_err(&map_error)?;
            read_snapshot(&tx).map_err(&map_error)?
        };
        let facts: Vec<_> = snapshot.facts.into_values().collect();
        let result = action(&facts);
        tx.rollback().map_err(|_| map_error(unavailable()))?;
        result
    }

    /// Draft eligibility reads an initialized facts snapshot without running recovery.
    pub(crate) fn with_existing_facts<T, E>(
        &self,
        action: impl FnOnce(&[ProfileFact]) -> Result<T, E>,
        map_error: impl Fn(ProfileError) -> E,
    ) -> Result<T, E> {
        use crate::career_document_db::{check_read_snapshot, open_initialized_read};
        let leaf = "career-profile.sqlite3";
        let (mut db, witness) =
            open_initialized_read(&self.directory, leaf).map_err(|_| map_error(unavailable()))?;
        let tx = db.transaction().map_err(|_| map_error(unavailable()))?;
        validate_schema(&tx).map_err(&map_error)?;
        let facts: Vec<_> = read_snapshot(&tx)
            .map_err(&map_error)?
            .facts
            .into_values()
            .collect();
        check_read_snapshot(&witness, &self.directory, leaf)
            .map_err(|_| map_error(unavailable()))?;
        action(&facts)
    }

    /// An empty disclosure may use a positively absent facts store. The
    /// surrounding typed vacancy read supplies the root authority.
    pub(crate) fn with_disclosure_facts<T, E>(
        &self,
        action: impl FnOnce(&[ProfileFact]) -> Result<T, E>,
        map_error: impl Fn(ProfileError) -> E,
    ) -> Result<T, E> {
        let path = self.directory.join("career-profile.sqlite3");
        if !verified_absent(&path).map_err(&map_error)? {
            return self.with_existing_facts(action, map_error);
        }
        let root_witness =
            crate::store_file::StoreFile::bind(&self.directory, "goal-vacancies.sqlite3", true)
                .map_err(|_| map_error(unavailable()))?;
        if !verified_absent(&path).map_err(&map_error)? {
            return Err(map_error(unavailable()));
        }
        let result = action(&[]);
        if !verified_absent(&path).map_err(&map_error)? {
            return Err(map_error(unavailable()));
        }
        root_witness
            .recheck()
            .map_err(|_| map_error(unavailable()))?;
        result
    }

    pub fn list(&self) -> Result<Vec<ProfileFact>, ProfileError> {
        self.snapshot().map(ordered_facts)
    }

    pub fn get(&self, id: &str) -> Result<Option<ProfileFact>, ProfileError> {
        validate_uuid(id, ProfileField::FactId)?;
        Ok(self.snapshot()?.facts.remove(id))
    }

    pub fn check(&self, input: ConfirmationInput) -> Result<ConfirmationResult, ProfileError> {
        let input = normalize(input)?;
        result_for(&self.snapshot()?, &input)
    }

    pub fn confirm(&self, input: ConfirmationInput) -> Result<ConfirmationResult, ProfileError> {
        self.confirm_with_hooks(input, || false, || false)
    }

    fn confirm_with_hooks(
        &self,
        input: ConfirmationInput,
        before_commit: impl FnOnce() -> bool,
        lose_ack: impl FnOnce() -> bool,
    ) -> Result<ConfirmationResult, ProfileError> {
        let input = normalize(input)?;
        let mut db = self.connection(true)?.ok_or_else(unavailable)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| no_write())?;
        if let Err(error) = prepare_schema(&tx) {
            return rollback(tx, error);
        }
        let state = match read_snapshot(&tx) {
            Ok(value) => value,
            Err(error) => return rollback(tx, error),
        };
        match result_for(&state, &input) {
            Ok(result @ ConfirmationResult::Committed { .. }) => {
                tx.rollback().map_err(|_| unknown())?;
                return Ok(result);
            }
            Ok(ConfirmationResult::NoReceipt {
                base_matches: false,
                ..
            }) => return rollback(tx, conflict()),
            Ok(ConfirmationResult::NoReceipt {
                base_matches: true, ..
            }) => (),
            Err(error) => return rollback(tx, error),
        }
        let time = match OffsetDateTime::now_utc().format(TIMESTAMP) {
            Ok(value) => value,
            Err(_) => return rollback(tx, no_write()),
        };
        let target = input.target_id().to_owned();
        let written = if let Some(base) = &input.expected_revision {
            tx.execute("UPDATE profile_facts SET kind=?1,contribution=?2,source=?3,revision=?4,confirmed_at=?5 WHERE id=?6 AND revision=?7",
                       params![input.kind,input.contribution,input.source,input.request_id,time,target,base])
        } else {
            tx.execute("INSERT INTO profile_facts(id,kind,contribution,source,revision,confirmed_at) VALUES (?1,?2,?3,?4,?5,?6)",
                       params![target,input.kind,input.contribution,input.source,input.request_id,time])
        };
        if !matches!(written, Ok(1)) {
            return rollback(tx, no_write());
        }
        if tx.execute("INSERT INTO profile_receipts(request_id,fact_id,base_revision,result_revision,confirmed_at,payload_digest) VALUES (?1,?2,?3,?4,?5,?6)",
                      params![input.request_id,target,input.expected_revision,input.request_id,time,input.digest().as_slice()]).is_err() {
            return rollback(tx, no_write());
        }
        let next = match read_snapshot(&tx).and_then(|state| result_for(&state, &input)) {
            Ok(value @ ConfirmationResult::Committed { .. }) => value,
            _ => return rollback(tx, no_write()),
        };
        if before_commit() {
            return rollback(tx, no_write());
        }
        tx.commit().map_err(|_| unknown())?;
        if lose_ack() { Err(unknown()) } else { Ok(next) }
    }
}

fn rollback<T>(tx: Transaction<'_>, error: ProfileError) -> Result<T, ProfileError> {
    if tx.rollback().is_ok() {
        Err(error)
    } else {
        Err(unknown())
    }
}

fn prepare_schema(db: &Connection) -> Result<(), ProfileError> {
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|_| unavailable())?;
    if version == 0 {
        if !pristine(db)? {
            return Err(unavailable());
        }
        db.execute(FACT_SCHEMA, []).map_err(|_| unavailable())?;
        db.execute(RECEIPT_SCHEMA, []).map_err(|_| unavailable())?;
        db.pragma_update(None, "user_version", 1)
            .map_err(|_| unavailable())?;
    }
    validate_schema(db)
}

fn pristine(db: &Connection) -> Result<bool, ProfileError> {
    let objects: i64 = db
        .query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))
        .map_err(|_| unavailable())?;
    let schema: i64 = db
        .query_row("PRAGMA schema_version", [], |r| r.get(0))
        .map_err(|_| unavailable())?;
    let app: i64 = db
        .query_row("PRAGMA application_id", [], |r| r.get(0))
        .map_err(|_| unavailable())?;
    let pages: i64 = db
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .map_err(|_| unavailable())?;
    let free: i64 = db
        .query_row("PRAGMA freelist_count", [], |r| r.get(0))
        .map_err(|_| unavailable())?;
    Ok(objects == 0 && schema == 0 && app == 0 && pages <= 1 && free == 0)
}

pub(crate) fn validate_schema(db: &Connection) -> Result<(), ProfileError> {
    let integrity: String = db
        .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
        .map_err(|_| unavailable())?;
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|_| unavailable())?;
    let app: i64 = db
        .query_row("PRAGMA application_id", [], |r| r.get(0))
        .map_err(|_| unavailable())?;
    if integrity != "ok" || !matches!(version, 1 | 2) || app != 0 {
        return Err(unavailable());
    }
    let mut statement = db
        .prepare("SELECT type,name,tbl_name,sql FROM sqlite_schema ORDER BY name")
        .map_err(|_| unavailable())?;
    let actual = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(|_| unavailable())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| unavailable())?;
    let mut expected = vec![
        ("table", "profile_facts", "profile_facts", Some(FACT_SCHEMA)),
        (
            "table",
            "profile_receipts",
            "profile_receipts",
            Some(RECEIPT_SCHEMA),
        ),
        (
            "index",
            "sqlite_autoindex_profile_facts_1",
            "profile_facts",
            None,
        ),
        (
            "index",
            "sqlite_autoindex_profile_receipts_1",
            "profile_receipts",
            None,
        ),
    ];
    if version == 2 {
        use crate::direction_comparison::{ORDER_INDEX, TABLE};
        expected.extend([
            (
                "table",
                "direction_decisions",
                "direction_decisions",
                Some(TABLE),
            ),
            (
                "index",
                "direction_history",
                "direction_decisions",
                Some(ORDER_INDEX),
            ),
            (
                "index",
                "sqlite_autoindex_direction_decisions_1",
                "direction_decisions",
                None,
            ),
            (
                "index",
                "sqlite_autoindex_direction_decisions_2",
                "direction_decisions",
                None,
            ),
        ]);
        expected.sort_by_key(|object| object.1);
    }
    if actual.len() != expected.len()
        || !actual.iter().zip(expected).all(|(got, want)| {
            (
                got.0.as_str(),
                got.1.as_str(),
                got.2.as_str(),
                got.3.as_deref(),
            ) == want
        })
    {
        return Err(unavailable());
    }
    Ok(())
}

pub(crate) fn comparison_fact(
    tx: &Transaction<'_>,
    id: &str,
) -> Result<Option<ProfileFact>, ProfileError> {
    Ok(read_snapshot(tx)?.facts.remove(id))
}

fn valid_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 24
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'.'
        || b[23] != b'Z'
        || b.iter()
            .enumerate()
            .any(|(i, c)| ![4, 7, 10, 13, 16, 19, 23].contains(&i) && !c.is_ascii_digit())
    {
        return false;
    }
    let n = |range: std::ops::Range<usize>| s[range].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second), Some(millis)) = (
        n(0..4),
        n(5..7),
        n(8..10),
        n(11..13),
        n(14..16),
        n(17..19),
        n(20..23),
    ) else {
        return false;
    };
    let Ok(month) = time::Month::try_from(month as u8) else {
        return false;
    };
    time::Date::from_calendar_date(year as i32, month, day as u8).is_ok()
        && time::Time::from_hms_milli(hour as u8, minute as u8, second as u8, millis as u16).is_ok()
}

/// Check a confirmed value from either the active profile or a retained review.
pub(crate) fn validate_stored_fact(fact: &ProfileFact) -> Result<(), ProfileError> {
    validate_uuid(&fact.id, ProfileField::FactId).map_err(|_| unavailable())?;
    validate_uuid(&fact.revision, ProfileField::ExpectedRevision).map_err(|_| unavailable())?;
    let canonical = normalize(ConfirmationInput {
        request_id: fact.revision.clone(),
        fact_id: None,
        expected_revision: None,
        kind: fact.kind.clone(),
        contribution: fact.contribution.clone(),
        source: fact.source.clone(),
    })
    .map_err(|_| unavailable())?;
    if canonical.contribution != fact.contribution
        || canonical.source != fact.source
        || !valid_timestamp(&fact.confirmed_at)
    {
        return Err(unavailable());
    }
    Ok(())
}

fn read_snapshot(db: &Connection) -> Result<Snapshot, ProfileError> {
    let mut snapshot = Snapshot::default();
    let mut stmt = db
        .prepare("SELECT id,kind,contribution,source,revision,confirmed_at FROM profile_facts")
        .map_err(|_| unavailable())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(ProfileFact {
                id: r.get(0)?,
                kind: r.get(1)?,
                contribution: r.get(2)?,
                source: r.get(3)?,
                revision: r.get(4)?,
                confirmed_at: r.get(5)?,
            })
        })
        .map_err(|_| unavailable())?;
    for row in rows {
        let fact = row.map_err(|_| unavailable())?;
        validate_stored_fact(&fact)?;
        if snapshot.facts.insert(fact.id.clone(), fact).is_some() {
            return Err(unavailable());
        }
    }
    drop(stmt);
    let mut stmt = db.prepare("SELECT request_id,fact_id,base_revision,result_revision,confirmed_at,payload_digest FROM profile_receipts").map_err(|_| unavailable())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(StoredReceipt {
                public: ConfirmationReceipt {
                    request_id: r.get(0)?,
                    fact_id: r.get(1)?,
                    base_revision: r.get(2)?,
                    result_revision: r.get(3)?,
                    confirmed_at: r.get(4)?,
                },
                digest: r.get(5)?,
            })
        })
        .map_err(|_| unavailable())?;
    for row in rows {
        let receipt = row.map_err(|_| unavailable())?;
        let r = &receipt.public;
        validate_uuid(&r.request_id, ProfileField::RequestId).map_err(|_| unavailable())?;
        validate_uuid(&r.fact_id, ProfileField::FactId).map_err(|_| unavailable())?;
        if let Some(base) = &r.base_revision {
            validate_uuid(base, ProfileField::ExpectedRevision).map_err(|_| unavailable())?;
        }
        if r.result_revision != r.request_id
            || receipt.digest.len() != 32
            || !valid_timestamp(&r.confirmed_at)
            || !snapshot.facts.contains_key(&r.fact_id)
            || (r.base_revision.is_none() && r.request_id != r.fact_id)
        {
            return Err(unavailable());
        }
        if snapshot
            .receipts
            .insert(r.request_id.clone(), receipt)
            .is_some()
        {
            return Err(unavailable());
        }
    }
    let mut successors = HashMap::<String, String>::new();
    let mut roots = HashMap::<String, String>::new();
    for receipt in snapshot.receipts.values() {
        let r = &receipt.public;
        if let Some(base) = &r.base_revision {
            let prior = snapshot.receipts.get(base).ok_or_else(unavailable)?;
            if prior.public.fact_id != r.fact_id
                || successors
                    .insert(base.clone(), r.request_id.clone())
                    .is_some()
            {
                return Err(unavailable());
            }
        } else if roots
            .insert(r.fact_id.clone(), r.request_id.clone())
            .is_some()
        {
            return Err(unavailable());
        }
    }
    let mut visited = HashSet::new();
    for fact in snapshot.facts.values() {
        let mut id = roots.get(&fact.id).ok_or_else(unavailable)?.clone();
        loop {
            if !visited.insert(id.clone()) {
                return Err(unavailable());
            }
            match successors.get(&id) {
                Some(next) => id = next.clone(),
                None => break,
            }
        }
        let current = snapshot.receipts.get(&id).ok_or_else(unavailable)?;
        if fact.revision != id
            || fact.confirmed_at != current.public.confirmed_at
            || current.digest.as_slice()
                != payload_digest(&fact.kind, &fact.contribution, &fact.source)
        {
            return Err(unavailable());
        }
    }
    if visited.len() != snapshot.receipts.len() {
        return Err(unavailable());
    }
    Ok(snapshot)
}

fn result_for(
    state: &Snapshot,
    input: &ConfirmationInput,
) -> Result<ConfirmationResult, ProfileError> {
    let current = state.facts.get(input.target_id()).cloned();
    if let Some(stored) = state.receipts.get(&input.request_id) {
        let receipt = &stored.public;
        if receipt.fact_id != input.target_id()
            || receipt.base_revision != input.expected_revision
            || receipt.result_revision != input.request_id
            || stored.digest.as_slice() != input.digest()
        {
            return Err(conflict());
        }
        return Ok(ConfirmationResult::Committed {
            receipt: receipt.clone(),
            current_fact: current.ok_or_else(unavailable)?,
        });
    }
    let base_matches = match (&input.fact_id, &input.expected_revision, &current) {
        (None, None, None) => true,
        (Some(_), Some(base), Some(fact)) => fact.revision == *base,
        _ => false,
    };
    Ok(ConfirmationResult::NoReceipt {
        base_matches,
        current_fact: current,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{Arc, Barrier, mpsc},
        thread,
    };

    const A: &str = "11111111-1111-4111-8111-111111111111";
    const B: &str = "22222222-2222-4222-8222-222222222222";
    const C: &str = "33333333-3333-4333-8333-333333333333";
    const D: &str = "44444444-4444-4444-8444-444444444444";
    const E: &str = "55555555-5555-4555-8555-555555555555";
    fn create(id: &str, kind: &str) -> ConfirmationInput {
        ConfirmationInput {
            request_id: id.into(),
            fact_id: None,
            expected_revision: None,
            kind: kind.into(),
            contribution: "  First\r\nSecond  ".into(),
            source: "  reference  ".into(),
        }
    }
    fn edit(id: &str, target: &str, base: &str, text: &str) -> ConfirmationInput {
        ConfirmationInput {
            request_id: id.into(),
            fact_id: Some(target.into()),
            expected_revision: Some(base.into()),
            kind: "project".into(),
            contribution: text.into(),
            source: "reference".into(),
        }
    }
    fn committed(result: ConfirmationResult) -> (ConfirmationReceipt, ProfileFact) {
        match result {
            ConfirmationResult::Committed {
                receipt,
                current_fact,
            } => (receipt, current_fact),
            _ => panic!("expected committed"),
        }
    }
    #[test]
    fn guarded_snapshot_child() {
        let Some(root) = std::env::var_os("KAREERO_FACT_GUARD_ROOT") else {
            return;
        };
        let store = ProfileFactStore::new(root);
        assert!(
            store
                .confirm(edit(B, A, A, "Concurrent replacement"))
                .is_err()
        );
    }

    #[test]
    fn guarded_snapshot_blocks_another_process_until_callback_finishes() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileFactStore::new(dir.path());
        store.confirm(create(A, "project")).unwrap();
        store
            .with_stable_facts(
                |facts| {
                    assert_eq!(facts.len(), 1);
                    assert_eq!(facts[0].revision, A);
                    let child = std::process::Command::new(std::env::current_exe().unwrap())
                        .args([
                            "--exact",
                            "profile_fact_store::tests::guarded_snapshot_child",
                            "--nocapture",
                        ])
                        .env("KAREERO_FACT_GUARD_ROOT", dir.path())
                        .output()
                        .unwrap();
                    assert!(child.status.success());
                    assert!(String::from_utf8_lossy(&child.stdout).contains("1 passed"));
                    Ok::<_, ProfileError>(())
                },
                |e| e,
            )
            .unwrap();
        assert!(matches!(
            store.confirm(edit(B, A, A, "After release")).unwrap(),
            ConfirmationResult::Committed { .. }
        ));
    }

    #[test]
    fn absent_reads_do_not_create_and_independent_facts_survive_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileFactStore::new(dir.path());
        assert!(store.list().unwrap().is_empty());
        assert_eq!(store.get(A).unwrap(), None);
        assert!(!dir.path().join("career-profile.sqlite3").exists());
        let (receipt, project) = committed(store.confirm(create(A, "project")).unwrap());
        assert_eq!(
            (&project.id, &project.revision, &receipt.fact_id),
            (&A.to_string(), &A.to_string(), &A.to_string())
        );
        assert_eq!(project.contribution, "First\nSecond");
        assert_eq!(project.source, "reference");
        let (_, employment) = committed(store.confirm(create(B, "employment")).unwrap());
        drop(store);
        let reopened = ProfileFactStore::new(dir.path());
        assert_eq!(reopened.list().unwrap().len(), 2);
        assert_eq!(reopened.get(A).unwrap(), Some(project));
        assert_eq!(reopened.get(B).unwrap(), Some(employment));
    }
    #[test]
    fn exact_receipt_survives_lost_ack_and_later_edit_without_historical_plaintext() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileFactStore::new(dir.path());
        let first = create(A, "project");
        assert_eq!(
            store
                .confirm_with_hooks(first.clone(), || false, || true)
                .unwrap_err()
                .code,
            ProfileErrorCode::SaveOutcomeUnknown
        );
        let (_, old) = committed(store.check(first.clone()).unwrap());
        assert_eq!(old.revision, A);
        let (edit_receipt, new) = committed(
            store
                .confirm(edit(B, A, A, "A new current version"))
                .unwrap(),
        );
        assert_eq!(edit_receipt.request_id, B);
        assert_eq!(edit_receipt.fact_id, A);
        assert_eq!(edit_receipt.base_revision.as_deref(), Some(A));
        assert_eq!(edit_receipt.result_revision, B);
        assert_eq!(edit_receipt.confirmed_at, new.confirmed_at);
        let (original, current) = committed(store.check(first.clone()).unwrap());
        assert_eq!(original.request_id, A);
        assert_eq!(original.fact_id, A);
        assert_eq!(original.base_revision, None);
        assert_eq!(original.result_revision, A);
        assert_eq!(original.confirmed_at, old.confirmed_at);
        assert_eq!(current, new);
        assert_eq!(current.revision, B);
        assert_eq!(committed(store.confirm(first).unwrap()).1, new);
        let raw = fs::read(dir.path().join("career-profile.sqlite3")).unwrap();
        assert!(
            !raw.windows(b"First\nSecond".len())
                .any(|x| x == b"First\nSecond")
        );
    }
    #[test]
    fn competing_same_base_edits_have_one_winner_and_distinct_receipts() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileFactStore::new(dir.path());
        store.confirm(create(A, "project")).unwrap();
        let barrier = Arc::new(Barrier::new(3));
        let handles: Vec<_> = [B, C]
            .into_iter()
            .map(|id| {
                let s = store.clone();
                let b = barrier.clone();
                thread::spawn(move || {
                    b.wait();
                    s.confirm(edit(id, A, A, "Identical revision"))
                })
            })
            .collect();
        barrier.wait();
        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|r| r
                    .as_ref()
                    .is_err_and(|e| e.code == ProfileErrorCode::RequestConflict))
                .count(),
            1
        );
        let current = store.get(A).unwrap().unwrap();
        let loser = if current.revision == B { C } else { B };
        assert!(matches!(
            store
                .check(edit(loser, A, A, "Identical revision"))
                .unwrap(),
            ConfirmationResult::NoReceipt {
                base_matches: false,
                ..
            }
        ));
    }
    #[test]
    fn concurrent_first_creates_and_independent_edits_keep_both_identities() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileFactStore::new(dir.path());
        let gate = Arc::new(Barrier::new(3));
        let threads: Vec<_> = [(A, "project"), (B, "employment")]
            .into_iter()
            .map(|(id, kind)| {
                let s = store.clone();
                let g = gate.clone();
                thread::spawn(move || {
                    g.wait();
                    s.confirm(create(id, kind))
                })
            })
            .collect();
        gate.wait();
        for t in threads {
            t.join().unwrap().unwrap();
        }
        let gate = Arc::new(Barrier::new(3));
        let threads: Vec<_> = [(C, A, "project"), (D, B, "employment")]
            .into_iter()
            .map(|(id, target, kind)| {
                let s = store.clone();
                let g = gate.clone();
                thread::spawn(move || {
                    g.wait();
                    let mut input = edit(id, target, target, "Independent edit");
                    input.kind = kind.into();
                    s.confirm(input)
                })
            })
            .collect();
        gate.wait();
        for t in threads {
            t.join().unwrap().unwrap();
        }
        assert_eq!(store.get(A).unwrap().unwrap().revision, C);
        assert_eq!(store.get(B).unwrap().unwrap().revision, D);
        assert_eq!(store.get(A).unwrap().unwrap().kind, "project");
        assert_eq!(store.get(B).unwrap().unwrap().kind, "employment");
    }
    #[test]
    fn no_write_retry_conflict_and_invalid_or_unknown_store_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileFactStore::new(dir.path());
        let input = create(A, "project");
        assert_eq!(
            store
                .confirm_with_hooks(input.clone(), || true, || false)
                .unwrap_err()
                .code,
            ProfileErrorCode::SaveNotWritten
        );
        assert!(matches!(
            store.check(input.clone()).unwrap(),
            ConfirmationResult::NoReceipt {
                base_matches: true,
                ..
            }
        ));
        store.confirm(input.clone()).unwrap();
        let mut changed = input;
        changed.source = "different".into();
        assert_eq!(
            store.check(changed).unwrap_err().code,
            ProfileErrorCode::RequestConflict
        );
        assert!(matches!(
            store.check(edit(E, A, B, "stale")).unwrap(),
            ConfirmationResult::NoReceipt {
                base_matches: false,
                ..
            }
        ));
        let bad = tempfile::tempdir().unwrap();
        let path = bad.path().join("career-profile.sqlite3");
        fs::write(&path, b"not a database").unwrap();
        let before = fs::read(&path).unwrap();
        assert_eq!(
            ProfileFactStore::new(bad.path()).list().unwrap_err().code,
            ProfileErrorCode::StoreUnavailable
        );
        assert_eq!(
            ProfileFactStore::new(bad.path())
                .confirm(create(C, "project"))
                .unwrap_err()
                .code,
            ProfileErrorCode::StoreUnavailable
        );
        assert_eq!(fs::read(path).unwrap(), before);
    }
    #[test]
    fn malformed_current_or_receipt_data_withholds_entire_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileFactStore::new(dir.path());
        store.confirm(create(A, "project")).unwrap();
        let db = store.connection(false).unwrap().unwrap();
        db.execute(
            "UPDATE profile_receipts SET payload_digest=?1 WHERE request_id=?2",
            params![vec![0u8; 32], A],
        )
        .unwrap();
        drop(db);
        assert_eq!(
            store.list().unwrap_err().code,
            ProfileErrorCode::StoreUnavailable
        );
        assert_eq!(
            store.check(create(A, "project")).unwrap_err().code,
            ProfileErrorCode::StoreUnavailable
        );
    }
    #[test]
    fn overlapping_duplicate_dispatches_commit_once_and_return_one_receipt() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileFactStore::new(dir.path());
        let barrier = Arc::new(Barrier::new(3));
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let s = store.clone();
                let b = barrier.clone();
                thread::spawn(move || {
                    b.wait();
                    s.confirm(create(A, "project"))
                })
            })
            .collect();
        barrier.wait();
        let results: Vec<_> = handles
            .into_iter()
            .map(|handle| committed(handle.join().unwrap().unwrap()))
            .collect();
        let first = results[0].clone();
        assert_eq!(results[1], first);
        // Both invocations have settled; a fresh exact check must agree.
        assert_eq!(committed(store.check(create(A, "project")).unwrap()), first);
        let db = store.connection(false).unwrap().unwrap();
        let receipts: i64 = db
            .query_row("SELECT count(*) FROM profile_receipts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(receipts, 1);
    }
    #[test]
    fn actual_sqlite_lock_is_known_no_write_and_retry_uses_the_same_intent() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileFactStore::new(dir.path());
        store.confirm(create(A, "project")).unwrap();
        let mut locker = store.connection(false).unwrap().unwrap();
        let lock = locker
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        let pending = edit(B, A, A, "A blocked edit");
        assert_eq!(
            store.confirm(pending.clone()).unwrap_err().code,
            ProfileErrorCode::SaveNotWritten
        );
        lock.rollback().unwrap();
        assert!(matches!(
            store.check(pending.clone()).unwrap(),
            ConfirmationResult::NoReceipt {
                base_matches: true,
                ..
            }
        ));
        assert_eq!(committed(store.confirm(pending).unwrap()).1.revision, B);
    }
    #[test]
    fn unknown_schema_and_version_remain_unavailable_without_changing_their_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("career-profile.sqlite3");
        let db = Connection::open(&path).unwrap();
        db.execute("CREATE TABLE unrelated (value TEXT)", [])
            .unwrap();
        db.pragma_update(None, "user_version", 7).unwrap();
        drop(db);
        let before = fs::read(&path).unwrap();
        let store = ProfileFactStore::new(dir.path());
        assert_eq!(
            store.list().unwrap_err().code,
            ProfileErrorCode::StoreUnavailable
        );
        assert_eq!(
            store.confirm(create(A, "project")).unwrap_err().code,
            ProfileErrorCode::StoreUnavailable
        );
        assert_eq!(fs::read(path).unwrap(), before);
    }

    #[test]
    fn extra_schema_objects_are_rejected_and_preserved() {
        for object in [
            "CREATE TABLE sqliteXunrelated (value TEXT)",
            "CREATE TRIGGER unexpected AFTER INSERT ON profile_facts BEGIN SELECT 1; END",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let store = ProfileFactStore::new(dir.path());
            store.confirm(create(A, "project")).unwrap();
            let db = store.connection(false).unwrap().unwrap();
            db.execute_batch(object).unwrap();
            drop(db);
            let path = dir.path().join("career-profile.sqlite3");
            let before = fs::read(&path).unwrap();
            assert_eq!(
                store.list().unwrap_err().code,
                ProfileErrorCode::StoreUnavailable
            );
            assert_eq!(
                store.confirm(create(B, "employment")).unwrap_err().code,
                ProfileErrorCode::StoreUnavailable
            );
            assert_eq!(fs::read(path).unwrap(), before);
        }
    }

    #[test]
    fn each_orphan_sidecar_withholds_reads_and_initialization_without_modification() {
        for suffix in ["-journal", "-wal", "-shm"] {
            let dir = tempfile::tempdir().unwrap();
            let main = dir.path().join("career-profile.sqlite3");
            let sidecar = dir.path().join(format!("career-profile.sqlite3{suffix}"));
            let before = b"orphaned synthetic sqlite recovery evidence";
            fs::write(&sidecar, before).unwrap();
            let store = ProfileFactStore::new(dir.path());
            assert_eq!(
                store.list().unwrap_err().code,
                ProfileErrorCode::StoreUnavailable
            );
            assert_eq!(
                store.check(create(A, "project")).unwrap_err().code,
                ProfileErrorCode::StoreUnavailable
            );
            assert_eq!(
                store.confirm(create(A, "project")).unwrap_err().code,
                ProfileErrorCode::StoreUnavailable
            );
            assert!(!main.exists());
            assert_eq!(fs::read(sidecar).unwrap(), before);
        }
    }

    #[test]
    fn secure_delete_removes_a_shrunk_overflow_value_from_closed_database() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileFactStore::new(dir.path());
        let mut input = create(A, "project");
        input.contribution = "🧪".repeat(1900);
        store.confirm(input).unwrap();
        let needle = "🧪".repeat(100).into_bytes();
        let path = dir.path().join("career-profile.sqlite3");
        assert!(
            fs::read(&path)
                .unwrap()
                .windows(needle.len())
                .any(|x| x == needle)
        );
        let db = store.connection(true).unwrap().unwrap();
        let secure: i64 = db
            .query_row("PRAGMA secure_delete", [], |row| row.get(0))
            .unwrap();
        assert_eq!(secure, 1);
        drop(db);
        store
            .confirm(edit(B, A, A, "short current contribution"))
            .unwrap();
        let bytes = fs::read(path).unwrap();
        assert!(!bytes.windows(needle.len()).any(|x| x == needle));
        assert_eq!(
            store.get(A).unwrap().unwrap().contribution,
            "short current contribution"
        );
    }

    #[test]
    fn negative_check_during_inflight_write_does_not_imply_settlement() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileFactStore::new(dir.path());
        store.confirm(create(A, "project")).unwrap();
        let pending = edit(B, A, A, "In flight");
        let (entered_tx, entered_rx) = mpsc::channel();
        let (finish_tx, finish_rx) = mpsc::channel();
        let worker_store = store.clone();
        let worker_input = pending.clone();
        let worker = thread::spawn(move || {
            worker_store.confirm_with_hooks(
                worker_input,
                || {
                    entered_tx.send(()).unwrap();
                    finish_rx.recv().unwrap();
                    false
                },
                || false,
            )
        });
        entered_rx.recv().unwrap();
        assert!(matches!(
            store.check(pending.clone()).unwrap(),
            ConfirmationResult::NoReceipt {
                base_matches: true,
                ..
            }
        ));
        assert!(!worker.is_finished());
        finish_tx.send(()).unwrap();
        let result = committed(worker.join().unwrap().unwrap());
        assert_eq!(committed(store.check(pending).unwrap()), result);
    }

    #[test]
    fn profile_success_and_corruption_do_not_change_existing_goals() {
        use crate::{goal_store::GoalStore, goals::CreateGoalInput};
        let dir = tempfile::tempdir().unwrap();
        let goals = GoalStore::new(dir.path());
        let first = goals
            .create_goal(CreateGoalInput {
                id: A.into(),
                title: "One".into(),
                aim: Some("Aim".into()),
            })
            .unwrap();
        let second = goals
            .create_goal(CreateGoalInput {
                id: B.into(),
                title: "Two".into(),
                aim: None,
            })
            .unwrap();
        let latest = goals.get_today().unwrap().recent_goal.unwrap();
        let profile = ProfileFactStore::new(dir.path());
        profile.confirm(create(C, "project")).unwrap();
        assert_eq!(goals.get_goal(A).unwrap(), first);
        assert_eq!(goals.get_goal(B).unwrap(), second);
        assert_eq!(goals.get_today().unwrap().recent_goal.unwrap(), latest);
        let path = dir.path().join("career-profile.sqlite3");
        fs::write(path, b"corrupt profile").unwrap();
        assert_eq!(
            profile.list().unwrap_err().code,
            ProfileErrorCode::StoreUnavailable
        );
        assert_eq!(goals.get_goal(A).unwrap(), first);
        assert_eq!(goals.get_goal(B).unwrap(), second);
        assert_eq!(goals.get_today().unwrap().recent_goal.unwrap(), latest);
    }

    #[test]
    #[ignore = "child-only owned hot-journal fixture"]
    fn hot_journal_fixture() {
        use sha2::{Digest, Sha256};
        let directory = PathBuf::from(
            std::env::var_os("PROFILE_TEST_HOT_JOURNAL_DIRECTORY").expect("owned directory"),
        );
        let marker = PathBuf::from(
            std::env::var_os("PROFILE_TEST_HOT_JOURNAL_MARKER").expect("parent challenge"),
        );
        let expected = std::env::var("PROFILE_TEST_HOT_JOURNAL_DIGEST").expect("parent digest");
        assert!(
            expected.len() == 64
                && expected
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        );
        assert!(
            fs::symlink_metadata(&directory)
                .unwrap()
                .file_type()
                .is_dir()
        );
        let canonical_dir = fs::canonicalize(&directory).unwrap();
        assert_eq!(
            canonical_dir.parent(),
            Some(fs::canonicalize(std::env::temp_dir()).unwrap().as_path())
        );
        assert!(
            directory
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("profile-hot-")
        );
        assert!(fs::symlink_metadata(&marker).unwrap().file_type().is_file());
        assert_eq!(
            fs::canonicalize(&marker).unwrap().parent(),
            Some(canonical_dir.as_path())
        );
        let name = marker.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("profile-hot-token-"));
        assert_eq!(
            fs::read(&marker).unwrap(),
            format!("PROFILE-HOT-CHALLENGE-v1\n{name}\n{expected}\n").as_bytes()
        );
        let path = directory.join("career-profile.sqlite3");
        assert!(fs::symlink_metadata(&path).unwrap().file_type().is_file());
        assert_eq!(
            fs::canonicalize(&path).unwrap().parent(),
            Some(canonical_dir.as_path())
        );
        assert_eq!(
            format!("{:x}", Sha256::digest(fs::read(&path).unwrap())),
            expected
        );
        for suffix in ["-journal", "-wal", "-shm"] {
            assert!(
                !directory
                    .join(format!("career-profile.sqlite3{suffix}"))
                    .exists()
            );
        }
        let mut db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .unwrap();
        db.pragma_update(None, "journal_mode", "DELETE").unwrap();
        db.pragma_update(None, "synchronous", "EXTRA").unwrap();
        let databases: i64 = db
            .query_row("SELECT count(*) FROM pragma_database_list", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(databases, 1);
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        tx.execute(
            "UPDATE profile_facts SET contribution=?1, revision=?2 WHERE id=?3",
            params!["uncommitted synthetic ".repeat(1000), B, A],
        )
        .unwrap();
        tx.execute("INSERT INTO profile_receipts(request_id,fact_id,base_revision,result_revision,confirmed_at,payload_digest) VALUES (?1,?2,?3,?4,?5,?6)",
                   params![B,A,A,B,"2026-12-01T10:00:00.000Z",vec![0u8;32]]).unwrap();
        // Force dirty pages to the main database while the rollback transaction
        // is still uncommitted; process exit intentionally skips SQLite cleanup.
        let result = unsafe { rusqlite::ffi::sqlite3_db_cacheflush(tx.handle()) };
        assert_eq!(result, rusqlite::ffi::SQLITE_OK);
        println!("HOT_FIXTURE_CACHE_FLUSHED_SINGLE_DATABASE");
        std::process::exit(0);
    }

    #[test]
    fn existing_main_recovers_a_real_hot_rollback_journal() {
        use sha2::{Digest, Sha256};
        use std::io::Write;
        let dir = tempfile::Builder::new()
            .prefix("profile-hot-")
            .tempdir()
            .unwrap();
        let store = ProfileFactStore::new(dir.path());
        let input = create(A, "project");
        let (receipt, fact) = committed(store.confirm(input.clone()).unwrap());
        let main = dir.path().join("career-profile.sqlite3");
        let journal = dir.path().join("career-profile.sqlite3-journal");
        let initial = fs::read(&main).unwrap();
        let initial_hash = format!("{:x}", Sha256::digest(&initial));
        assert!(!journal.exists());
        let mut token = tempfile::Builder::new()
            .prefix("profile-hot-token-")
            .tempfile_in(dir.path())
            .unwrap();
        let token_name = token
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        write!(
            token,
            "PROFILE-HOT-CHALLENGE-v1\n{token_name}\n{initial_hash}\n"
        )
        .unwrap();
        token.flush().unwrap();
        let (token_file, token_path) = token.keep().unwrap();
        drop(token_file);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("profile_fact_store::tests::hot_journal_fixture")
            .arg("--ignored")
            .arg("--nocapture")
            .env("PROFILE_TEST_HOT_JOURNAL_DIRECTORY", dir.path())
            .env("PROFILE_TEST_HOT_JOURNAL_MARKER", &token_path)
            .env("PROFILE_TEST_HOT_JOURNAL_DIGEST", &initial_hash)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .contains("HOT_FIXTURE_CACHE_FLUSHED_SINGLE_DATABASE")
        );
        let hot = fs::read(&journal).unwrap();
        assert!(hot.len() > 512);
        assert_eq!(&hot[..8], &[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]);
        let records = u32::from_be_bytes(hot[8..12].try_into().unwrap());
        let sector = u32::from_be_bytes(hot[20..24].try_into().unwrap());
        let page = u32::from_be_bytes(hot[24..28].try_into().unwrap());
        assert!(
            records > 0
                && sector >= 512
                && sector.is_power_of_two()
                && page >= 512
                && page.is_power_of_two()
        );
        assert_ne!(fs::read(&main).unwrap(), initial);
        let journal_hash = format!("{:x}", Sha256::digest(&hot));
        let recovered = store.list().unwrap();
        assert_eq!(recovered, vec![fact.clone()]);
        assert_eq!(
            committed(store.check(input).unwrap()),
            (receipt, fact.clone())
        );
        assert!(
            matches!(store.check(edit(B,A,A,"uncommitted synthetic")).unwrap(),
                         ConfirmationResult::NoReceipt {base_matches:true,current_fact:Some(current)} if current==fact)
        );
        assert!(!journal.exists());
        println!(
            "HOT_JOURNAL_RECOVERED writer=EXITED owned_digest=MATCHED single_database=YES header=VALID journal_bytes={} journal_sha256={} committed_fact=MATCHED receipt=MATCHED pending=NO_RECEIPT journal_after=REMOVED",
            hot.len(),
            journal_hash
        );
    }

    #[test]
    fn hot_fixture_is_excluded_from_normal_run_and_rejects_ambient_directory() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileFactStore::new(dir.path());
        store.confirm(create(A, "project")).unwrap();
        let main = dir.path().join("career-profile.sqlite3");
        let before = fs::read(&main).unwrap();
        let invoke = |ignored: bool| {
            let mut command = std::process::Command::new(std::env::current_exe().unwrap());
            command
                .arg("--exact")
                .arg("profile_fact_store::tests::hot_journal_fixture")
                .arg("--nocapture");
            if ignored {
                command.arg("--ignored");
            }
            command
                .env("PROFILE_TEST_HOT_JOURNAL_DIRECTORY", dir.path())
                .env_remove("PROFILE_TEST_HOT_JOURNAL_MARKER")
                .env_remove("PROFILE_TEST_HOT_JOURNAL_DIGEST")
                .output()
                .unwrap()
        };
        let ordinary = invoke(false);
        assert!(ordinary.status.success());
        assert!(!String::from_utf8_lossy(&ordinary.stdout).contains("HOT_FIXTURE_CACHE_FLUSHED"));
        let forced = invoke(true);
        assert!(!forced.status.success());
        assert_eq!(fs::read(&main).unwrap(), before);
        assert!(!dir.path().join("career-profile.sqlite3-journal").exists());
    }
}
