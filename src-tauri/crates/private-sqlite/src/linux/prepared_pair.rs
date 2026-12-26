//! A single existing prepared database with its independently held PERSIST journal.
//! The caller owns the account, consent, namespace and the domain's row format.
use super::*;

mod panta_history;
pub use panta_history::{
    PantaFirstIdentity, PantaForget, PantaOutcomeWitness, PantaRemovedAccounting,
    PantaRemovedSettlement, forget_panta_first, initialize_panta_history, read_panta_history,
    settle_removed_panta_first, write_panta_history,
};
#[cfg(test)]
pub(crate) use panta_history::{
    PantaFollowupAttempt, PantaFollowupCharge, PantaFollowupForget, PantaLateSettlement,
    PantaLiveAttempt, PantaLiveSettlement, PantaReviewedDisposition, PantaReviewedLink,
    charge_panta_followup_fixture, forget_panta_followups_fixture,
    initialize_followup_panta_history_fixture, initialize_prior_panta_history_fixture,
    read_followup_panta_history_fixture, settle_panta_live_fixture,
    settle_removed_panta_followup_fixture,
};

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

    /// A one-use witness from exclusive creation of both original provider
    /// files. The ordinary pair contract cannot authorize their initialization.
    /// Keep it live through the exclusive lock and consume it in the first
    /// `admit_content_writes` callback.
    fn owns_empty_panta_history(&self) -> bool {
        false
    }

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
pub struct PreparedRows<'a> {
    db: &'a Connection,
    permitted_changes: Option<&'static [&'static str]>,
    panta_removal_index: bool,
}
impl PreparedRows<'_> {
    /// True only for a provider snapshot whose complete indexed definitions were validated.
    pub fn panta_has_removal_index(&self) -> bool {
        self.panta_removal_index
    }
    pub fn execute(&self, sql: &str, params: impl Params) -> rusqlite::Result<usize> {
        if let Some(permitted) = self.permitted_changes
            && !permitted.iter().any(|statement| {
                statement
                    .split_ascii_whitespace()
                    .eq(sql.split_ascii_whitespace())
            })
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let sql = if self.panta_removal_index && self.permitted_changes.is_some() {
            panta_history::indexed_accounting_statement(sql)
        } else {
            sql
        };
        self.db.execute(sql, params)
    }

    pub fn query_row<T>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        if self.permitted_changes.is_some() {
            // A query with RETURNING must not bypass a fixed mutation list.
            let mut statement = self.db.prepare(sql)?;
            if !statement.readonly() {
                return Err(rusqlite::Error::InvalidQuery);
            }
            return statement.query_row(params, read);
        }
        self.db.query_row(sql, params, read)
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
        return catch_unwind(AssertUnwindSafe(|| guard.admit_content_writes()))
            .unwrap_or(false)
            .into();
    }
    let at = match point {
        0 => PreparedPairUse::OriginalObjects,
        1 => PreparedPairUse::BeforeHeaderInvalidation,
        2 => PreparedPairUse::AfterHeaderSync,
        3 => PreparedPairUse::AfterClose,
        4 => PreparedPairUse::BeforeClose,
        _ => return 0,
    };
    catch_unwind(AssertUnwindSafe(|| guard.originals_current(at)))
        .unwrap_or(false)
        .into()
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
    if panta_history::reserved(&pair.main) {
        return PreparedPairResult::CheckOriginal;
    }
    change_pair(pair, guard, |db| {
        db.authorizer(Some(domain_write))?;
        change(&PreparedRows {
            db,
            permitted_changes: None,
            panta_removal_index: false,
        })
    })
}

// Only this module and fixed, internal admission paths can install a writer
// authorizer. A domain closure never receives the connection or pager handle.
fn change_pair<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    change: impl FnOnce(&mut Connection) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    fn transact<T>(
        mut connection: PairConnection<'_>,
        change: impl FnOnce(&mut Connection) -> Result<T, PrivateStoreUnavailable>,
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
        if mode != "persist" {
            return Err(PrivateStoreUnavailable);
        }
        db.execute_batch(
            "PRAGMA main.synchronous=FULL; PRAGMA main.journal_size_limit=-1; BEGIN EXCLUSIVE",
        )?;
        connection.scope.verify(db, &mut || true)?;
        let candidate = change(db);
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
                db.execute_batch("ROLLBACK")?;
                connection.finish(false)?;
                Ok(PreparedPairResult::RolledBack)
            }
        }
    }
    open_pair(pair, guard, true)
        .and_then(|db| transact(db, change))
        .unwrap_or(PreparedPairResult::CheckOriginal)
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
    let result = read(&PreparedRows {
        db: &connection.db,
        permitted_changes: None,
        panta_removal_index: false,
    })?;
    connection
        .db
        .authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
    // SQLite releases this read-only transaction's actual shared lock at close.
    // The independently held historical owner spans that close and result release.
    connection.finish(false)?;
    Ok(result)
}
