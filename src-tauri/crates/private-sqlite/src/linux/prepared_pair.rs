//! A single existing prepared database with its independently held PERSIST journal.
//! The caller owns the account, consent, namespace and the domain's row format.
use super::*;
use rusqlite::{Params, Row};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Points where the owner must still admit the original operation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PreparedPairUse {
    OriginalObjects,
    BeforeHeaderInvalidation,
    AfterHeaderSync,
    BeforeClose,
    AfterClose,
}

/// Keep the withdrawal/namespace admission locked from before opening SQLite
/// through this entire call. Verify the independently held originals and current
/// operation without reacquiring that lock, doing SQLite work, or reentering the
/// facility. A cold reader holds its independently admitted historical owner.
pub trait PreparedPairCustody {
    fn originals_current(&self, at: PreparedPairUse) -> bool;

    /// Called once per writer, immediately before the first content mutation of
    /// the held pair. Both original Unix files must be attached to the pager and
    /// its main file must already hold the exclusive SQLite lock. A caller with
    /// a prewrite content witness can consume it here while retaining original
    /// object custody through every later check and close.
    fn admit_content_writes(&self) -> bool {
        true
    }
}

pub struct PreparedPair<'a> {
    pub main: PrivateStore<'a>,
    /// An existing private journal opened read-write for a writer, read-only
    /// for a reader. The original owner has already admitted this distinct file.
    pub journal: BorrowedFd<'a>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PreparedPairResult<T> {
    CommittedCandidate(T),
    RolledBack,
    /// Rejoin the original pair and use the domain's historical check.
    CheckOriginal,
}

/// The domain can bind values and read rows in one already-owned transaction.
/// Only the facility can complete the transaction or change the connection.
pub struct PreparedRows<'a>(&'a Connection, Option<&'a AtomicBool>);

struct IndexFill<'a>(&'a AtomicBool);

impl Drop for IndexFill<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl PreparedRows<'_> {
    /// The schema verifier must require this exact definition on every reopen.
    pub const ORIGINAL_FOLLOW_INDEX: &'static str = "CREATE UNIQUE INDEX followed_company_one_original_save ON followed_company_follow_outcomes (association) WHERE outcome = 'saved'";

    /// SQLite checks REINDEX while preparing the initial CREATE INDEX even
    /// on an empty table. Only this fixed statement can request its one fill.
    pub fn create_original_follow_index(&self) -> Result<(), PrivateStoreUnavailable> {
        let permit = self.1.ok_or(PrivateStoreUnavailable)?;
        if permit.swap(true, Ordering::SeqCst) {
            return Err(PrivateStoreUnavailable);
        }
        let _scope = IndexFill(permit);
        self.0.execute(Self::ORIGINAL_FOLLOW_INDEX, [])?;
        if permit.load(Ordering::SeqCst) {
            return Err(PrivateStoreUnavailable);
        }
        Ok(())
    }

    pub fn execute(&self, sql: &str, params: impl Params) -> rusqlite::Result<usize> {
        self.0.execute(sql, params)
    }

    pub fn query_row<T>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        self.0.query_row(sql, params, read)
    }
}

unsafe extern "C" {
    fn kareero_sqlite_pair_register(
        root: *const c_char,
        dir: *const c_char,
        leaf: *const c_char,
        name: *const c_char,
        original_root: c_int,
        original_dir: c_int,
        original_leaf: c_int,
        journal: c_int,
        writable: c_int,
        current: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
        custody: *mut c_void,
        scope: *mut *mut c_void,
    ) -> c_int;
    fn kareero_sqlite_pair_before_close(db: *mut ffi::sqlite3, scope: *mut c_void) -> c_int;
    fn kareero_sqlite_pair_finished(scope: *mut c_void, committed: c_int) -> c_int;
}

unsafe extern "C" fn check_custody<C: PreparedPairCustody>(
    context: *mut c_void,
    point: c_int,
) -> c_int {
    // open_pair borrows this exact guard until the connection and VFS are gone.
    let guard = unsafe { &*context.cast::<C>() };
    if point == 5 {
        #[cfg(feature = "asked-questions")]
        let open = asked_questions::Open::new(asked_questions::Question::ContentWrites);
        let allowed =
            catch_unwind(AssertUnwindSafe(|| guard.admit_content_writes())).unwrap_or(false);
        #[cfg(feature = "asked-questions")]
        open.answered(allowed);
        return allowed.into();
    }
    let at = match point {
        0 => PreparedPairUse::OriginalObjects,
        1 => PreparedPairUse::BeforeHeaderInvalidation,
        2 => PreparedPairUse::AfterHeaderSync,
        3 => PreparedPairUse::AfterClose,
        4 => PreparedPairUse::BeforeClose,
        _ => return 0,
    };
    #[cfg(feature = "asked-questions")]
    let open = asked_questions::Open::new(asked_questions::Question::Originals(at));
    let allowed = catch_unwind(AssertUnwindSafe(|| guard.originals_current(at))).unwrap_or(false);
    #[cfg(feature = "asked-questions")]
    open.answered(allowed);
    allowed.into()
}

struct PairConnection<'a> {
    // SQLite must close before the VFS can unregister and release the journal.
    db: Connection,
    scope: Registration,
    _loans: std::marker::PhantomData<&'a ()>,
}

impl PairConnection<'_> {
    fn finish(self, committed: bool) -> Result<(), PrivateStoreUnavailable> {
        self.scope.verify(&self.db, &mut || true)?;
        if unsafe { kareero_sqlite_pair_before_close(self.db.handle(), self.scope.0.as_ptr()) } != 1
        {
            return Err(PrivateStoreUnavailable);
        }
        self.db.close().map_err(|_| PrivateStoreUnavailable)?;
        if unsafe { kareero_sqlite_pair_finished(self.scope.0.as_ptr(), committed.into()) } == 1 {
            Ok(())
        } else {
            Err(PrivateStoreUnavailable)
        }
    }
}

fn open_pair<'a, C: PreparedPairCustody>(
    pair: PreparedPair<'a>,
    guard: &'a C,
    writable: bool,
) -> Result<PairConnection<'a>, PrivateStoreUnavailable> {
    let store = &pair.main;
    let path = store
        .root_path
        .join(store.directory_name)
        .join(store.leaf_name);
    let name = format!("kareero-private-{}", uuid::Uuid::new_v4().simple());
    let c_name = CString::new(name.as_str()).map_err(|_| PrivateStoreUnavailable)?;
    let root = CString::new(store.root_path.as_os_str().as_bytes())
        .map_err(|_| PrivateStoreUnavailable)?;
    let dir = CString::new(store.directory_name).map_err(|_| PrivateStoreUnavailable)?;
    let leaf = CString::new(store.leaf_name).map_err(|_| PrivateStoreUnavailable)?;
    let mut raw = null_mut();
    let rc = unsafe {
        kareero_sqlite_pair_register(
            root.as_ptr(),
            dir.as_ptr(),
            leaf.as_ptr(),
            c_name.as_ptr(),
            store.root.as_raw_fd(),
            store.directory.as_raw_fd(),
            store.leaf.as_raw_fd(),
            pair.journal.as_raw_fd(),
            writable.into(),
            check_custody::<C>,
            std::ptr::from_ref(guard).cast_mut().cast(),
            &mut raw,
        )
    };
    if rc != ffi::SQLITE_OK {
        note_refused_watch();
        return Err(PrivateStoreUnavailable);
    }
    let scope = Registration(NonNull::new(raw).ok_or(PrivateStoreUnavailable)?);
    let access = if writable {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags_and_vfs(
        path,
        access | OpenFlags::SQLITE_OPEN_NOFOLLOW | OpenFlags::SQLITE_OPEN_PRIVATE_CACHE,
        name.as_str(),
    )?;
    scope.verify(&db, &mut || true)?;
    db.busy_timeout(std::time::Duration::ZERO)?;
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=ON",
    )?;
    Ok(PairConnection {
        db,
        scope,
        _loans: std::marker::PhantomData,
    })
}

fn domain_write(context: AuthContext<'_>) -> Authorization {
    use AuthAction::*;
    // No application-provided transaction, attachment, mode or schema control.
    // The pinned, trusted domain schema may have ordinary keys and constraints.
    match context.action {
        CreateIndex { .. } | CreateTable { .. } | Insert { .. } | Update { .. } | Delete { .. }
            if context.database_name == Some("main") && context.accessor.is_none() =>
        {
            Authorization::Allow
        }
        Transaction { .. } => Authorization::Deny,
        _ => readonly_sql(context),
    }
}
fn domain_read(context: AuthContext<'_>) -> Authorization {
    if matches!(context.action, AuthAction::Transaction { .. }) {
        Authorization::Deny
    } else {
        readonly_sql(context)
    }
}

/// Execute one changed-page transaction. An empty prepared pair may acquire
/// its schema here; only the domain may decide what its rows authorize.
pub fn write_prepared_pair<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    change: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    write_pair(pair, guard, None, change)
}

/// A positively unused employer owner can reoffer the same two originals
/// after a rejected first decision. Other domains keep ordinary PERSIST.
pub fn write_first_employer_pair<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    change: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    let Some(originals) = EmptyOriginals::hold(&pair) else {
        return PreparedPairResult::CheckOriginal;
    };
    write_pair(pair, guard, Some(&originals), change)
}

struct EmptyOriginals([std::fs::File; 2]);

impl EmptyOriginals {
    fn hold(pair: &PreparedPair<'_>) -> Option<Self> {
        // Keep both duplicates alive until after SQLite closes. Closing an
        // ordinary main descriptor while locked can release process locks.
        let held = Self([
            pair.main.leaf.try_clone_to_owned().ok()?.into(),
            pair.journal.try_clone_to_owned().ok()?.into(),
        ]);
        held.empty().then_some(held)
    }

    fn empty(&self) -> bool {
        self.0
            .iter()
            .all(|file| file.metadata().is_ok_and(|m| m.is_file() && m.len() == 0))
    }
}

fn write_pair<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    first: Option<&EmptyOriginals>,
    change: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    fn transact<T>(
        mut connection: PairConnection<'_>,
        first: Option<&EmptyOriginals>,
        change: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
    ) -> Result<PreparedPairResult<T>, PrivateStoreUnavailable> {
        let db = &mut connection.db;
        // The pager owns one existing pair with ordinary Unix locks.
        let locking: String =
            db.query_row("PRAGMA main.locking_mode=EXCLUSIVE", [], |row| row.get(0))?;
        if locking != "exclusive" {
            return Err(PrivateStoreUnavailable);
        }
        let mode: String =
            db.query_row("PRAGMA main.journal_mode=PERSIST", [], |row| row.get(0))?;
        if mode != "persist" || first.is_some_and(|files| !files.empty()) {
            return Err(PrivateStoreUnavailable);
        }
        db.execute_batch(
            "PRAGMA main.synchronous=FULL; PRAGMA main.journal_size_limit=-1; BEGIN EXCLUSIVE",
        )?;
        connection.scope.verify(db, &mut || true)?;
        let index_fill = Arc::new(AtomicBool::new(false));
        let active = Arc::clone(&index_fill);
        db.authorizer(Some(move |context: AuthContext<'_>| {
            if matches!(
                context.action,
                AuthAction::Reindex {
                    index_name: "followed_company_one_original_save",
                }
            ) && context.database_name == Some("main")
                && context.accessor.is_none()
                && active.swap(false, Ordering::SeqCst)
            {
                return Authorization::Allow;
            }
            domain_write(context)
        }))?;
        let candidate = change(&PreparedRows(db, Some(&index_fill)));
        db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
        connection.scope.verify(db, &mut || true)?;
        if db.is_autocommit() {
            return Err(PrivateStoreUnavailable);
        }
        match candidate {
            Ok(value) => {
                db.execute_batch("COMMIT")?;
                connection.finish(true)?;
                Ok(PreparedPairResult::CommittedCandidate(value))
            }
            Err(_) => {
                if first.is_some() {
                    // BEGIN EXCLUSIVE can journal page one before the domain
                    // accepts a row. Let SQLite itself truncate and sync its
                    // original journal during this rollback under the lock.
                    let limit: i64 =
                        db.query_row("PRAGMA main.journal_size_limit=0", [], |row| row.get(0))?;
                    if limit != 0 || db.is_autocommit() {
                        return Err(PrivateStoreUnavailable);
                    }
                }
                db.execute_batch("ROLLBACK")?;
                connection.finish(false)?;
                if first.is_some_and(|files| !files.empty()) {
                    return Err(PrivateStoreUnavailable);
                }
                Ok(PreparedPairResult::RolledBack)
            }
        }
    }
    open_pair(pair, guard, true)
        .and_then(|db| transact(db, first, change))
        .unwrap_or(PreparedPairResult::CheckOriginal)
}

/// Restore the held pair after a writer stopped inside a transaction, using
/// SQLite's own rollback of the active journal. The exclusive connection clears
/// the same journal object instead of deleting it. The owner must already hold
/// exclusive custody of the pair and verify both original objects afterwards.
pub fn restore_prepared_pair(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
) -> Result<(), PrivateStoreUnavailable> {
    if !guard.originals_current(PreparedPairUse::OriginalObjects) {
        return Err(PrivateStoreUnavailable);
    }
    // Resolved through the held directory. The ordinary VFS is needed because
    // the pinned pair VFS never replays a journal.
    let path = format!(
        "/proc/self/fd/{}/{}",
        pair.main.directory.as_raw_fd(),
        pair.main.leaf_name
    );
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(std::time::Duration::ZERO)?;
    let locking: String =
        db.query_row("PRAGMA main.locking_mode=EXCLUSIVE", [], |row| row.get(0))?;
    if locking != "exclusive" {
        return Err(PrivateStoreUnavailable);
    }
    // This first read replays the journal.
    let _: i64 = db.query_row("PRAGMA main.schema_version", [], |row| row.get(0))?;
    // Closing leaves exclusive mode, and the default journal mode would then
    // delete the journal.
    let mode: String = db.query_row("PRAGMA main.journal_mode=PERSIST", [], |row| row.get(0))?;
    if mode != "persist" {
        return Err(PrivateStoreUnavailable);
    }
    db.close().map_err(|_| PrivateStoreUnavailable)?;
    guard
        .originals_current(PreparedPairUse::AfterClose)
        .then_some(())
        .ok_or(PrivateStoreUnavailable)
}

/// Open an initialized original for a passive, existing-only historical read.
/// The reader never registers a writer, replays a journal or initializes schema.
pub fn read_prepared_pair<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    read: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> Result<T, PrivateStoreUnavailable> {
    let mut connection = open_pair(pair, guard, false)?;
    connection.db.execute_batch("PRAGMA query_only=ON; BEGIN")?;
    // Force admission of a real SQLite read snapshot before exposing rows.
    let _: i64 = connection
        .db
        .query_row("PRAGMA main.schema_version", [], |row| row.get(0))?;
    connection.scope.verify(&connection.db, &mut || true)?;
    connection.db.authorizer(Some(domain_read))?;
    let result = read(&PreparedRows(&connection.db, None))?;
    connection
        .db
        .authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
    // SQLite releases this read-only transaction's actual shared lock at close.
    // The independently held historical owner spans that close and result release.
    connection.finish(false)?;
    Ok(result)
}
