#[cfg(not(target_os = "linux"))]
use std::fs::{self, DirBuilder, OpenOptions};
#[cfg(not(target_os = "linux"))]
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(not(target_os = "linux"))]
use rusqlite::OpenFlags;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use uuid::Uuid;

use crate::retained_search::RETAINED_SCHEMA;
#[cfg(test)]
use crate::retained_search::RetainedAdmission;
use crate::{AccessError, AttemptKind, RetryDelay, budget_file};

#[cfg(target_os = "linux")]
mod protected;
#[cfg(target_os = "linux")]
pub(crate) use protected::ProtectedBudget;

pub(crate) enum Rows<'a> {
    Ordinary(&'a Connection),
    #[cfg(target_os = "linux")]
    Protected(&'a private_sqlite::PreparedRows<'a>),
}

impl Rows<'_> {
    pub(crate) fn has_removal_index(&self) -> bool {
        match self {
            Self::Ordinary(_) => false,
            #[cfg(target_os = "linux")]
            Self::Protected(db) => db.panta_has_removal_index(),
        }
    }

    pub(crate) fn query_row<T>(
        &self,
        sql: &str,
        values: impl rusqlite::Params,
        read: impl FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        match self {
            Self::Ordinary(db) => db.query_row(sql, values, read),
            #[cfg(target_os = "linux")]
            Self::Protected(db) => db.query_row(sql, values, read),
        }
    }

    pub(crate) fn execute(
        &self,
        sql: &str,
        values: impl rusqlite::Params,
    ) -> rusqlite::Result<usize> {
        match self {
            Self::Ordinary(db) => db.execute(sql, values),
            #[cfg(target_os = "linux")]
            Self::Protected(db) => db.execute(sql, values),
        }
    }
}

const APPLICATION_ID: i64 = 0x4b504e54;
const MINUTE_MS: i64 = 60_000;
pub(crate) const SCHEMA: &str = "
    CREATE TABLE provider (
        singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
        hold_until INTEGER NOT NULL CHECK(hold_until >= 0),
        last_clock INTEGER NOT NULL CHECK(last_clock >= 0)
    ) STRICT;
    INSERT INTO provider VALUES (1, 0, 0);
    CREATE TABLE attempts (
        consent TEXT PRIMARY KEY NOT NULL,
        brief TEXT NOT NULL,
        operation BLOB NOT NULL CHECK(length(operation) = 32),
        started INTEGER NOT NULL CHECK(started >= 0),
        state TEXT NOT NULL CHECK(state IN ('in_flight', 'finished', 'retryable')),
        retry_at INTEGER NOT NULL CHECK(retry_at >= 0)
    ) STRICT;
    CREATE UNIQUE INDEX one_in_flight ON attempts(state) WHERE state = 'in_flight';
    CREATE INDEX brief_operations ON attempts(brief, operation);
    CREATE INDEX recent_attempts ON attempts(started);
";

impl From<rusqlite::Error> for AccessError {
    fn from(_: rusqlite::Error) -> Self {
        Self::LocalStateUnavailable
    }
}

pub(crate) enum Settlement {
    Finished,
    Retry {
        delay: RetryDelay,
        provider_wide: bool,
    },
}

pub(crate) struct Budget {
    db: Connection,
    // Drop the SQLite connection before releasing its VFS and descriptors.
    #[cfg(target_os = "linux")]
    _ordinary_custody: Option<budget_file::linux::OrdinaryBudgetCustody>,
    #[cfg(target_os = "linux")]
    ordinary_root: Option<std::sync::Arc<budget_file::linux::ReviewRoot>>,
    #[cfg(windows)]
    ordinary_origin: Option<(PathBuf, std::sync::Arc<budget_file::WindowsReviewRoot>)>,
    profile: PathBuf,
    binding: [u8; 32],
    #[cfg(test)]
    pub(crate) before_reservation_commit: Option<fn(&Connection)>,
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) struct PreviewBudget {
    profile: PathBuf,
    original_binding: Option<[u8; 32]>,
    #[cfg(target_os = "linux")]
    root: std::sync::Arc<budget_file::linux::ReviewRoot>,
    #[cfg(windows)]
    root: std::sync::Arc<budget_file::WindowsReviewRoot>,
}

#[cfg(any(target_os = "linux", windows))]
impl PreviewBudget {
    pub(crate) fn pin(profile: &Path) -> Result<Self, AccessError> {
        #[cfg(target_os = "linux")]
        let root = std::sync::Arc::new(budget_file::linux::ReviewRoot::pin(profile)?);
        #[cfg(windows)]
        let root = std::sync::Arc::new(budget_file::WindowsReviewRoot::pin(profile)?);
        #[cfg(windows)]
        let guard = root.guard(profile)?;
        #[cfg(target_os = "linux")]
        let original_binding = budget_file::binding(profile)?;
        #[cfg(windows)]
        let original_binding = budget_file::binding(&guard.path)?;
        #[cfg(target_os = "linux")]
        root.verify(profile)?;
        Ok(Self {
            profile: profile.to_owned(),
            original_binding,
            root,
        })
    }

    pub(crate) fn has_history(&self) -> bool {
        self.original_binding.is_some()
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn review_origin(
        &self,
    ) -> (std::sync::Arc<budget_file::linux::ReviewRoot>, PathBuf) {
        (std::sync::Arc::clone(&self.root), self.profile.clone())
    }

    #[cfg(windows)]
    pub(crate) fn review_origin(
        &self,
    ) -> (std::sync::Arc<budget_file::WindowsReviewRoot>, PathBuf) {
        (std::sync::Arc::clone(&self.root), self.profile.clone())
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn open(&self, before_use: impl FnOnce()) -> Result<Budget, AccessError> {
        self.open_with_cuts(before_use, |_, _| (), |_| (), || ())
    }

    #[cfg(target_os = "linux")]
    fn open_with_cuts(
        &self,
        before_use: impl FnOnce(),
        after_creation: impl FnOnce(&std::ffi::CStr, &rustix::fd::OwnedFd),
        after_stage: impl FnOnce(&std::ffi::CStr),
        after_leaf: impl FnOnce(),
    ) -> Result<Budget, AccessError> {
        let opened = self.root.open(
            &self.profile,
            self.original_binding,
            before_use,
            after_creation,
            after_stage,
            after_leaf,
        )?;
        let mut budget = Budget::finish_open(
            opened.db,
            &self.profile,
            opened.binding,
            false,
            opened.fresh,
            || Budget::verify_ordinary_root(Some(&self.root), &self.profile, opened.binding),
        )?;
        budget._ordinary_custody = Some(opened.custody);
        budget.ordinary_root = Some(std::sync::Arc::clone(&self.root));
        Ok(budget)
    }

    #[cfg(windows)]
    pub(crate) fn open(&self, before_use: impl FnOnce()) -> Result<Budget, AccessError> {
        let guard = self.root.guard(&self.profile)?;
        let original = budget_file::binding(&guard.path)?;
        if self.original_binding.is_some() && self.original_binding != original {
            return Err(AccessError::LocalStateUnavailable);
        }
        let held = original.map(|_| guard.hold_history()).transpose()?;
        if budget_file::binding(&guard.path)? != original {
            return Err(AccessError::LocalStateUnavailable);
        }
        before_use();
        let (_directory, leaf, fresh) = match held {
            Some((directory, leaf)) => (directory, leaf, false),
            None => guard.prepare_history()?,
        };
        let binding =
            budget_file::binding(&guard.path)?.ok_or(AccessError::LocalStateUnavailable)?;
        if original.is_some_and(|id| id != binding) {
            return Err(AccessError::LocalStateUnavailable);
        }
        let db = Connection::open_with_flags(
            budget_file::path(&guard.path),
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        guard.verify_open(&db, &leaf)?;
        let mut budget = Budget::finish_open(db, &guard.path, binding, false, fresh, || Ok(()))?;
        budget.ordinary_origin = Some((self.profile.clone(), std::sync::Arc::clone(&self.root)));
        Ok(budget)
    }
}

fn schema_version(
    db: &Connection,
    binding: &[u8; 32],
    custody: &budget_file::OperationCustody,
) -> Result<i64, AccessError> {
    let bad = AccessError::LocalStateUnavailable;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let application: i64 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    if application != APPLICATION_ID || !matches!(version, 1 | 2) {
        return Err(bad);
    }
    // Compare the stored table definitions, indexes and triggers before running any writes.
    // In particular a database with just a copied pragma or a substituted trigger is held.
    fn definitions(db: &Connection) -> Result<Vec<(String, String)>, AccessError> {
        let damaged: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE length(CAST(name AS BLOB)) > 128 OR length(CAST(sql AS BLOB)) > 8192) OR EXISTS(SELECT 1 FROM sqlite_schema LIMIT 1 OFFSET 40)", [], |r| r.get(0))?;
        if damaged {
            return Err(AccessError::LocalStateUnavailable);
        }
        let mut statement =
            db.prepare("SELECT name,coalesce(sql,'') FROM sqlite_schema ORDER BY name")?;
        Ok(statement
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?)
    }
    type Definition = Vec<(String, String)>;
    static KNOWN: std::sync::OnceLock<Result<[Definition; 2], AccessError>> =
        std::sync::OnceLock::new();
    let known = KNOWN
        .get_or_init(|| {
            let reference = Connection::open_in_memory()?;
            reference.execute_batch(SCHEMA)?;
            let legacy = definitions(&reference)?;
            reference.execute_batch(RETAINED_SCHEMA)?;
            Ok([legacy, definitions(&reference)?])
        })
        .as_ref()
        .map_err(|e| *e)?;
    if definitions(db)? != known[(version - 1) as usize] {
        return Err(bad);
    }
    if version == 2 {
        custody.require_private()?;
        let linked: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM retention_store WHERE singleton=1 AND binding=?1)",
            [&binding[..]],
            |r| r.get(0),
        )?;
        if !linked {
            return Err(bad);
        }
    }
    let valid_clock: bool = db.query_row("SELECT count(*)=1 AND min(last_clock)>=0 AND min(hold_until)>=0 FROM provider WHERE singleton=1", [], |r| r.get(0))?;
    if !valid_clock {
        return Err(bad);
    }
    Ok(version)
}

fn validate_legacy(db: &Connection) -> Result<(), AccessError> {
    let bad = AccessError::LocalStateUnavailable;
    let integrity: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if integrity != "ok" {
        return Err(bad);
    }
    let inconsistent: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM attempts WHERE length(CAST(consent AS BLOB)) != 36 OR length(CAST(brief AS BLOB)) != 36 OR length(operation)!=32 OR started<0 OR started>(SELECT last_clock FROM provider) OR (state='retryable' AND retry_at<started) OR (state!='retryable' AND retry_at!=0)) OR EXISTS(SELECT 1 FROM attempts GROUP BY brief HAVING count(*)>4 OR count(DISTINCT operation)>2) OR EXISTS(SELECT 1 FROM attempts GROUP BY brief,operation HAVING count(*)>2)", [], |r| r.get(0))?;
    if inconsistent {
        return Err(bad);
    }
    let mut statement = db.prepare("SELECT consent,brief FROM attempts")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        for col in [0, 1] {
            let text: String = row.get(col)?;
            if Uuid::parse_str(&text)
                .ok()
                .is_none_or(|id| id.to_string() != text)
            {
                return Err(bad);
            }
        }
    }
    Ok(())
}

/// Capture the original objects once for both the passive query and the consent
/// that the caller may retain after it. An absent ledger carries no write authority.
pub(crate) struct ReadOrigin {
    pub(crate) profile: [u8; 16],
    pub(crate) ledger: Option<[u8; 32]>,
}

impl ReadOrigin {
    pub(crate) fn capture(profile: &Path) -> Result<Self, AccessError> {
        #[cfg(not(windows))]
        budget_file::require_retention_custody()?;
        let origin = Self {
            profile: budget_file::profile_identity(profile)?,
            ledger: budget_file::binding(profile)?,
        };
        origin.verify(profile)?;
        Ok(origin)
    }

    fn verify(&self, profile: &Path) -> Result<(), AccessError> {
        if budget_file::profile_identity(profile)? != self.profile
            || budget_file::binding(profile)? != self.ledger
        {
            return Err(AccessError::LocalStateUnavailable);
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn snapshot<T>(
        &self,
        profile: &Path,
        read: impl FnOnce(&Connection, i64) -> Result<T, AccessError>,
    ) -> Result<Option<T>, AccessError> {
        self.verify(profile)?;
        let Some(binding) = self.ledger else {
            return Ok(None);
        };
        let held = budget_file::linux::HeldBudget::pin(profile)?;
        Self::read_held(
            &held,
            profile,
            &binding,
            || self.verify(profile).is_ok(),
            read,
        )
        .map(Some)
    }

    #[cfg(target_os = "linux")]
    fn read_held<T>(
        held: &budget_file::linux::HeldBudget,
        profile: &Path,
        binding: &[u8; 32],
        current: impl FnMut() -> bool,
        read: impl FnOnce(&Connection, i64) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        held.read_original(binding, current, |db| {
            let custody = budget_file::OperationCustody::begin(db, profile, true, false)?;
            let version = schema_version(db, binding, &custody)?;
            if version == 1 {
                validate_legacy(db)?;
            }
            read(db, version)
        })
    }

    #[cfg(windows)]
    pub(crate) fn snapshot<T>(
        &self,
        profile: &Path,
        read: impl FnOnce(&Connection, i64) -> Result<T, AccessError>,
    ) -> Result<Option<T>, AccessError> {
        let _preflight = budget_file::windows::Custody::inspect(profile)?;
        self.verify(profile)?;
        let Some(binding) = self.ledger else {
            return Ok(None);
        };
        let mut db = Connection::open_with_flags(
            budget_file::path(profile),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        let custody = budget_file::OperationCustody::begin(&db, profile, true, false)?;
        db.busy_timeout(Duration::ZERO)?;
        db.pragma_update(None, "trusted_schema", false)?;
        let tx = db.transaction()?;
        let version = schema_version(&tx, &binding, &custody)?;
        if version == 1 {
            validate_legacy(&tx)?;
        }
        let value = read(&tx, version)?;
        self.verify(profile)?;
        custody.verify(&tx, false)?;
        tx.commit()?;
        Ok(Some(value))
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    pub(crate) fn snapshot<T>(
        &self,
        _profile: &Path,
        _read: impl FnOnce(&Connection, i64) -> Result<T, AccessError>,
    ) -> Result<Option<T>, AccessError> {
        Err(AccessError::LocalStateUnavailable)
    }
}

/// Retain the original store handles and observe relevant namespace transitions between reads.
pub(crate) struct PinnedShelf {
    #[cfg(target_os = "linux")]
    origin: ReadOrigin,
    #[cfg(target_os = "linux")]
    watch: budget_file::linux::ShelfWatch,
}
impl PinnedShelf {
    pub(crate) fn capture(profile: &Path) -> Result<Self, AccessError> {
        #[cfg(target_os = "linux")]
        {
            let watch = budget_file::linux::ShelfWatch::new(profile)?;
            let origin = ReadOrigin::capture(profile)?;
            if watch.held().is_some() != origin.ledger.is_some() || !watch.unchanged() {
                return Err(AccessError::LocalStateUnavailable);
            }
            Ok(Self { origin, watch })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = profile;
            Err(AccessError::LocalStateUnavailable)
        }
    }

    pub(crate) fn verify(&self, profile: &Path) -> Result<(), AccessError> {
        #[cfg(target_os = "linux")]
        {
            self.origin.verify(profile)?;
            if self.watch.unchanged() {
                return Ok(());
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = profile;
        Err(AccessError::LocalStateUnavailable)
    }

    pub(crate) fn snapshot<T>(
        &self,
        profile: &Path,
        read: impl FnOnce(Option<(&Connection, i64)>) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        #[cfg(target_os = "linux")]
        {
            self.verify(profile)?;
            let result = match (self.watch.held(), self.origin.ledger.as_ref()) {
                (Some(held), Some(binding)) => ReadOrigin::read_held(
                    held,
                    profile,
                    binding,
                    || self.verify(profile).is_ok(),
                    |db, version| read(Some((db, version))),
                )?,
                (None, None) => read(None)?,
                _ => return Err(AccessError::LocalStateUnavailable),
            };
            self.verify(profile)?;
            Ok(result)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (profile, read);
            Err(AccessError::LocalStateUnavailable)
        }
    }
}

pub(crate) fn snapshot<T>(
    profile: &Path,
    read: impl FnOnce(&Connection, i64) -> Result<T, AccessError>,
) -> Result<Option<T>, AccessError> {
    ReadOrigin::capture(profile)?.snapshot(profile, read)
}

impl Budget {
    /// Use a directory as the first-use marker. An existing directory with a missing,
    /// unreadable or unrecognized database cannot establish that a previous hold expired.
    pub(crate) fn open(profile: &Path) -> Result<Self, AccessError> {
        Self::open_for(profile, false)
    }

    pub(crate) fn open_for(profile: &Path, _retained: bool) -> Result<Self, AccessError> {
        #[cfg(target_os = "linux")]
        {
            use budget_file::linux::HistoryLayout;
            if budget_file::linux::layout(profile)? == HistoryLayout::Protected {
                return Err(AccessError::LocalStateUnavailable);
            }
            PreviewBudget::pin(profile)?.open(|| ())
        }
        #[cfg(not(target_os = "linux"))]
        {
            #[cfg(windows)]
            let preflight = if _retained {
                Some(budget_file::windows::Custody::inspect(profile)?)
            } else {
                None
            };
            let (path, binding, fresh) = Self::prepare_paths(profile, || {
                #[cfg(windows)]
                if let Some(guard) = &preflight {
                    return guard.initialize(profile);
                }
                Ok(false)
            })?;
            let db = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )?;
            Self::finish_open(db, profile, binding, _retained, fresh, || Ok(()))
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn prepare_paths(
        profile: &Path,
        initialize: impl FnOnce() -> Result<bool, AccessError>,
    ) -> Result<(PathBuf, [u8; 32], bool), AccessError> {
        // Check the app-owned profile and any existing store before touching it.
        let prior_binding = budget_file::binding(profile)?;
        let directory = profile.join("swiss-listing-access");
        let private_creation = initialize()?;
        let builder = DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = builder;
            builder.mode(0o700);
            builder
        };
        let fresh = match builder.create(&directory) {
            Ok(()) => true,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => private_creation,
            Err(_) => return Err(AccessError::LocalStateUnavailable),
        };
        let metadata =
            fs::symlink_metadata(&directory).map_err(|_| AccessError::LocalStateUnavailable)?;
        if !metadata.file_type().is_dir() {
            return Err(AccessError::LocalStateUnavailable);
        }
        let path = directory.join("request-budget.sqlite3");
        if fresh && !private_creation {
            let mut file = OpenOptions::new();
            file.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                file.mode(0o600);
            }
            file.open(&path)
                .map_err(|_| AccessError::LocalStateUnavailable)?;
        }
        let metadata =
            fs::symlink_metadata(&path).map_err(|_| AccessError::LocalStateUnavailable)?;
        if !metadata.file_type().is_file() {
            return Err(AccessError::LocalStateUnavailable);
        }
        let binding = budget_file::binding(profile)?.ok_or(AccessError::LocalStateUnavailable)?;
        if prior_binding.is_some_and(|prior| prior != binding) {
            return Err(AccessError::LocalStateUnavailable);
        }
        Ok((path, binding, fresh))
    }

    fn finish_open(
        mut db: Connection,
        profile: &Path,
        binding: [u8; 32],
        retained: bool,
        fresh: bool,
        current: impl Fn() -> Result<(), AccessError>,
    ) -> Result<Self, AccessError> {
        current()?;
        let custody = budget_file::OperationCustody::begin(&db, profile, retained, fresh)?;
        db.busy_timeout(Duration::from_millis(300))?;
        db.pragma_update(None, "trusted_schema", false)?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.pragma_update(None, "synchronous", "EXTRA")?;
        let journal: String = db.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        let sync: i64 = db.query_row("PRAGMA synchronous", [], |row| row.get(0))?;
        if !journal.eq_ignore_ascii_case("delete") || sync != 3 {
            return Err(AccessError::LocalStateUnavailable);
        }
        if fresh {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(SCHEMA)?;
            tx.pragma_update(None, "application_id", APPLICATION_ID)?;
            tx.pragma_update(None, "user_version", 1)?;
            custody.verify(&tx, true)?;
            current()?;
            tx.commit()?;
        }
        let tx = db.transaction()?;
        schema_version(&tx, &binding, &custody)?;
        let integrity: String = tx.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if integrity != "ok" {
            return Err(AccessError::LocalStateUnavailable);
        }
        custody.verify(&tx, false)?;
        current()?;
        tx.commit()?;
        if budget_file::binding(profile)? != Some(binding) {
            return Err(AccessError::LocalStateUnavailable);
        }
        Ok(Self {
            db,
            #[cfg(target_os = "linux")]
            _ordinary_custody: None,
            #[cfg(target_os = "linux")]
            ordinary_root: None,
            #[cfg(windows)]
            ordinary_origin: None,
            profile: profile.to_owned(),
            binding,
            #[cfg(test)]
            before_reservation_commit: None,
        })
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn open_review_after_leaf(
        profile: &Path,
        cut: impl FnOnce(),
    ) -> Result<Self, AccessError> {
        PreviewBudget::pin(profile)?.open_with_cuts(|| (), |_, _| (), |_| (), cut)
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn open_review_after_stage(
        profile: &Path,
        cut: impl FnOnce(&std::ffi::CStr),
    ) -> Result<Self, AccessError> {
        PreviewBudget::pin(profile)?.open_with_cuts(|| (), |_, _| (), cut, || ())
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn open_review_after_creation(
        profile: &Path,
        cut: impl FnOnce(&std::ffi::CStr, &rustix::fd::OwnedFd),
    ) -> Result<Self, AccessError> {
        PreviewBudget::pin(profile)?.open_with_cuts(|| (), cut, |_| (), || ())
    }

    #[cfg(target_os = "linux")]
    fn verify_ordinary_root(
        root: Option<&budget_file::linux::ReviewRoot>,
        profile: &Path,
        binding: [u8; 32],
    ) -> Result<(), AccessError> {
        if let Some(root) = root {
            root.verify_ordinary_layout(profile)?;
            if budget_file::binding(profile)? != Some(binding) {
                return Err(AccessError::LocalStateUnavailable);
            }
            root.verify(profile)?;
        }
        Ok(())
    }

    pub(crate) fn verify_before_transport(&self) -> Result<(), AccessError> {
        #[cfg(target_os = "linux")]
        Self::verify_ordinary_root(self.ordinary_root.as_deref(), &self.profile, self.binding)?;
        #[cfg(windows)]
        self.hold_ordinary_history()?;
        Ok(())
    }

    #[cfg(windows)]
    fn hold_ordinary_history(
        &self,
    ) -> Result<Option<(budget_file::WindowsReviewGuard, fs::File, fs::File)>, AccessError> {
        let Some((profile, original)) = &self.ordinary_origin else {
            return Ok(None);
        };
        let guard = original.guard(profile)?;
        if guard.path != self.profile {
            return Err(AccessError::LocalStateUnavailable);
        }
        let (directory, leaf) = guard.hold_history()?;
        if budget_file::binding(&guard.path)? != Some(self.binding) {
            return Err(AccessError::LocalStateUnavailable);
        }
        guard.verify_open(&self.db, &leaf)?;
        Ok(Some((guard, directory, leaf)))
    }

    /// Charge the exact attempt before handing it to the transport. If the process
    /// dies before settlement, the response (including a possible 429) is unknown.
    pub(crate) fn reserve(
        &mut self,
        consent: Uuid,
        brief: Uuid,
        operation: &[u8; 32],
        kind: AttemptKind,
        now: i64,
    ) -> Result<(), AccessError> {
        self.reserve_with_collection(
            consent,
            brief,
            operation,
            kind,
            now,
            #[cfg(test)]
            None,
        )
    }

    pub(crate) fn reserve_with_collection(
        &mut self,
        consent: Uuid,
        brief: Uuid,
        operation: &[u8; 32],
        kind: AttemptKind,
        now: i64,
        #[cfg(test)] retained: Option<&RetainedAdmission>,
    ) -> Result<(), AccessError> {
        #[cfg(windows)]
        let _ordinary_history = self.hold_ordinary_history()?;
        #[cfg(target_os = "linux")]
        Self::verify_ordinary_root(self.ordinary_root.as_deref(), &self.profile, self.binding)?;
        #[cfg(test)]
        if retained.is_some() {
            budget_file::require_retention_custody()?;
        }
        let custody = budget_file::OperationCustody::begin(
            &self.db,
            &self.profile,
            {
                #[cfg(test)]
                {
                    retained.is_some()
                }
                #[cfg(not(test))]
                {
                    false
                }
            },
            false,
        )?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if budget_file::binding(&self.profile)? != Some(self.binding) {
            return Err(AccessError::LocalStateUnavailable);
        }
        let version = schema_version(&tx, &self.binding, &custody)?;
        Self::check_admission(&tx, brief, operation, kind, now)?;
        #[cfg(test)]
        let origin = if let Some(retained) = retained {
            custody.require_private()?;
            if version == 1 {
                validate_legacy(&tx)?;
                tx.execute_batch(RETAINED_SCHEMA)?;
                tx.execute(
                    "INSERT INTO retention_store VALUES (1,?1)",
                    [&self.binding[..]],
                )?;
                tx.pragma_update(None, "user_version", 2)?;
            }
            Some(retained.admit(&Rows::Ordinary(&tx), consent, brief, operation, now)?)
        } else {
            None
        };
        #[cfg(test)]
        let version = if retained.is_some() { 2 } else { version };
        let insert = if version == 2 {
            "INSERT INTO attempts(consent,brief,operation,started,state,retry_at,admission_version)
                VALUES (?1,?2,?3,?4,'in_flight',0,2)"
        } else {
            "INSERT INTO attempts(consent,brief,operation,started,state,retry_at)
                VALUES (?1,?2,?3,?4,'in_flight',0)"
        };
        tx.execute(
            insert,
            params![consent.to_string(), brief.to_string(), &operation[..], now],
        )?;
        #[cfg(test)]
        if let Some((retained, origin)) = retained.zip(origin) {
            tx.execute("INSERT INTO collection_attempts(collection,consent,ordinal,origin) VALUES (?1,?2,1,?3)",
                params![retained.collection.to_string(),consent.to_string(),&origin[..]])?;
        }
        tx.execute("UPDATE provider SET last_clock=?1 WHERE singleton=1", [now])?;
        #[cfg(test)]
        if let Some(before_commit) = self.before_reservation_commit {
            before_commit(&tx);
        }
        custody.verify(&tx, true)?;
        #[cfg(target_os = "linux")]
        Self::verify_ordinary_root(self.ordinary_root.as_deref(), &self.profile, self.binding)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn check_admission(
        tx: &Connection,
        brief: Uuid,
        operation: &[u8; 32],
        kind: AttemptKind,
        now: i64,
    ) -> Result<(), AccessError> {
        check_admission(&Rows::Ordinary(tx), brief, operation, kind, now)
    }

    pub(crate) fn settle(
        &mut self,
        consent: Uuid,
        settlement: Settlement,
        now: i64,
    ) -> Result<(), AccessError> {
        #[cfg(windows)]
        let _ordinary_history = self.hold_ordinary_history()?;
        #[cfg(target_os = "linux")]
        Self::verify_ordinary_root(self.ordinary_root.as_deref(), &self.profile, self.binding)?;
        let custody = budget_file::OperationCustody::begin(&self.db, &self.profile, false, false)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if budget_file::binding(&self.profile)? != Some(self.binding) {
            return Err(AccessError::LocalStateUnavailable);
        }
        schema_version(&tx, &self.binding, &custody)?;
        settle_rows(&Rows::Ordinary(&tx), consent, settlement, now)?;
        custody.verify(&tx, true)?;
        #[cfg(target_os = "linux")]
        Self::verify_ordinary_root(self.ordinary_root.as_deref(), &self.profile, self.binding)?;
        tx.commit()?;
        Ok(())
    }
}

fn check_admission(
    tx: &Rows<'_>,
    brief: Uuid,
    operation: &[u8; 32],
    kind: AttemptKind,
    now: i64,
) -> Result<(), AccessError> {
    let (last, hold): (i64, i64) = tx.query_row(
        "SELECT last_clock,hold_until FROM provider WHERE singleton=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if now < last {
        return Err(AccessError::ClockChanged);
    }
    if now < hold {
        return Err(AccessError::WaitUntil(hold));
    }
    let unsettled: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM attempts WHERE state='in_flight')",
        [],
        |r| r.get(0),
    )?;
    if unsettled {
        return Err(AccessError::UnsettledAttempt);
    }
    let cutoff = now.saturating_sub(MINUTE_MS);
    let (recent, oldest): (i64, Option<i64>) = tx.query_row(
        "SELECT count(*),min(started) FROM attempts WHERE started>=?1",
        [cutoff],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if recent >= 6 {
        return Err(AccessError::WaitUntil(
            oldest
                .ok_or(AccessError::LocalStateUnavailable)?
                .saturating_add(MINUTE_MS + 1),
        ));
    }
    let brief = brief.to_string();
    let (operations, total): (i64, i64) = tx.query_row(
        "SELECT count(DISTINCT operation),count(*) FROM attempts WHERE brief=?1",
        [&brief],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if total >= 4 {
        return Err(AccessError::BriefBudgetExhausted);
    }
    let attempts: i64 = tx.query_row(
        "SELECT count(*) FROM attempts WHERE brief=?1 AND operation=?2",
        params![brief, &operation[..]],
        |r| r.get(0),
    )?;
    match (kind, attempts) {
        (AttemptKind::Initial, 0) if operations < 2 => {}
        (AttemptKind::Initial, 0) => return Err(AccessError::BriefBudgetExhausted),
        (AttemptKind::Initial, _) => return Err(AccessError::AlreadyAttempted),
        (AttemptKind::Retry, 1) => {
            let retry_at: Option<i64> = tx
                .query_row(
                    "SELECT retry_at FROM attempts
                     WHERE brief = ?1 AND operation = ?2 AND state = 'retryable'",
                    params![brief, &operation[..]],
                    |row| row.get(0),
                )
                .optional()?;
            let deadline = retry_at.ok_or(AccessError::RetryNotEligible)?;
            if now < deadline {
                return Err(AccessError::WaitUntil(deadline));
            }
        }
        (AttemptKind::Retry, _) => return Err(AccessError::RetryNotEligible),
    }
    Ok(())
}

pub(crate) fn retry_deadline(delay: RetryDelay, now: i64) -> i64 {
    match delay {
        RetryDelay::Seconds(n) => i64::try_from(n)
            .ok()
            .and_then(|seconds| seconds.checked_mul(1000))
            // The stored timestamp is rounded down to milliseconds. Round the hold outward.
            .and_then(|milliseconds| now.checked_add(milliseconds)?.checked_add(1))
            .unwrap_or(i64::MAX),
        RetryDelay::Indefinite => i64::MAX,
    }
}

pub(crate) fn settle_rows(
    tx: &Rows<'_>,
    consent: Uuid,
    settlement: Settlement,
    now: i64,
) -> Result<(), AccessError> {
    let last: i64 = tx.query_row(
        "SELECT last_clock FROM provider WHERE singleton=1",
        [],
        |r| r.get(0),
    )?;
    let now = now.max(last);
    let (state, retry_at, provider_hold) = match settlement {
        Settlement::Finished => ("finished", 0, 0),
        Settlement::Retry {
            delay,
            provider_wide,
        } => {
            let until = retry_deadline(delay, now);
            ("retryable", until, if provider_wide { until } else { 0 })
        }
    };
    let changed = tx.execute(
        "UPDATE attempts SET state=?1,retry_at=?2 WHERE consent=?3 AND state='in_flight'",
        params![state, retry_at, consent.to_string()],
    )?;
    if changed != 1 {
        return Err(AccessError::LocalStateUnavailable);
    }
    tx.execute(
        "UPDATE provider SET last_clock=?1,hold_until=max(hold_until,?2) WHERE singleton=1",
        params![now, provider_hold],
    )?;
    Ok(())
}
