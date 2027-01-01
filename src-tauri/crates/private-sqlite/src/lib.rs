//! Passive SQLite snapshots from a single existing, explicitly authorized local store.
//! All three handles come from the same product admission, before the VFS opens its main.
use rusqlite::Connection;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PrivateStoreUnavailable;

impl From<rusqlite::Error> for PrivateStoreUnavailable {
    fn from(_: rusqlite::Error) -> Self {
        Self
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use rusqlite::{
        OpenFlags, ffi,
        hooks::{AuthAction, AuthContext, Authorization},
    };
    use std::{
        ffi::{CString, c_char, c_int, c_void},
        os::{
            fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
            unix::ffi::OsStrExt,
        },
        path::Path,
        ptr::{NonNull, null_mut},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };

    thread_local! {
        static REFUSED_WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Each store opens one file watch while it is registered. After a failed
    /// registration, while its caller still holds its own watches, note whether
    /// the system has one left. This changes no answer.
    fn note_refused_watch() {
        unsafe extern "C" {
            fn inotify_init1(flags: c_int) -> c_int;
        }
        let queue = unsafe { inotify_init1(0) };
        if queue < 0 {
            REFUSED_WATCH.set(true);
        } else {
            drop(unsafe { OwnedFd::from_raw_fd(queue) });
        }
    }

    /// Start to listen for a store which gets no file watch on this thread.
    pub fn forget_refused_watch() {
        REFUSED_WATCH.set(false);
    }

    /// Whether a store got no file watch on this thread since.
    pub fn was_refused_a_watch() -> bool {
        REFUSED_WATCH.get()
    }

    mod assessment_receipts;
    pub use assessment_receipts::{AssessmentReceiptReader, AssessmentReceiptRow};

    /// The caller holds all three original objects for the entire operation.
    /// The main handle must be O_PATH, so releasing it cannot disturb SQLite locks.
    pub struct PrivateStore<'a> {
        pub root_path: &'a Path,
        pub root: BorrowedFd<'a>,
        pub directory_name: &'a str,
        pub directory: BorrowedFd<'a>,
        pub leaf_name: &'a str,
        pub leaf: BorrowedFd<'a>,
    }
    unsafe extern "C" {
        fn kareero_sqlite_private_register(
            root: *const c_char,
            dir: *const c_char,
            leaf: *const c_char,
            name: *const c_char,
            original_root: c_int,
            original_directory: c_int,
            original_leaf: c_int,
            scope: *mut *mut c_void,
        ) -> c_int;
        fn kareero_sqlite_private_verify(db: *mut ffi::sqlite3, scope: *mut c_void) -> c_int;
        fn kareero_sqlite_private_held_read_witness(scope: *mut c_void) -> c_int;
        fn kareero_sqlite_private_release(scope: *mut c_void);
        fn kareero_sqlite_history_reader_register(
            profile: *const c_char,
            name: *const c_char,
            original_profile: c_int,
            original_main: c_int,
            scope: *mut *mut c_void,
        ) -> c_int;
        fn kareero_sqlite_history_reader_finished(scope: *mut c_void) -> c_int;
        fn kareero_sqlite_mail_envelope_open(
            app_directory: *const c_char,
            envelope: *mut *mut c_void,
        ) -> c_int;
        fn kareero_sqlite_mail_envelope_release(envelope: *mut c_void);
        fn kareero_sqlite_mail_envelope_verify(envelope: *mut c_void) -> c_int;
        fn kareero_sqlite_mail_directory_handle(envelope: *mut c_void) -> c_int;
        fn kareero_sqlite_mail_directory_matches(envelope: *mut c_void, original: c_int) -> c_int;
        fn kareero_sqlite_mail_writer_register(
            app_directory: *const c_char,
            name: *const c_char,
            original_directory: c_int,
            original_history: c_int,
            scope: *mut *mut c_void,
        ) -> c_int;
        fn kareero_sqlite_mail_writer_verify(scope: *mut c_void) -> c_int;
        fn kareero_sqlite_mail_writer_closed(scope: *mut c_void) -> c_int;
        fn kareero_sqlite_mail_writer_release(scope: *mut c_void);
        fn kareero_sqlite_mail_register(
            envelope: *mut c_void,
            leaf: *const c_char,
            name: *const c_char,
            scope: *mut *mut c_void,
        ) -> c_int;
        fn kareero_sqlite_mail_lock(
            db: *mut ffi::sqlite3,
            scope: *mut c_void,
            acquire: c_int,
        ) -> c_int;
        fn kareero_sqlite_mail_verify(db: *mut ffi::sqlite3, scope: *mut c_void) -> c_int;
        fn kareero_sqlite_mail_identity(
            db: *mut ffi::sqlite3,
            scope: *mut c_void,
            device: *mut u64,
            inode: *mut u64,
        ) -> c_int;
        fn kareero_sqlite_mail_metadata_handle(db: *mut ffi::sqlite3, scope: *mut c_void) -> c_int;
        fn kareero_sqlite_mail_admission_arm(
            db: *mut ffi::sqlite3,
            app_directory: *const c_char,
            original_history: c_int,
            clock: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
            argument: *mut c_void,
            scope: *mut *mut c_void,
        ) -> c_int;
        fn kareero_sqlite_mail_admission_disarm(
            db: *mut ffi::sqlite3,
            scope: *mut c_void,
            device: *mut u64,
            inode: *mut u64,
            original: *mut c_int,
        ) -> c_int;
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum MailAdmissionPhase {
        BeforeFinalization,
        AfterJournalUnlink,
        AfterDirectorySync,
    }

    pub enum MailAdmissionClock {
        Open,
        Expired,
        Unproved,
    }

    #[derive(Debug)]
    pub enum MailAdmissionCommit {
        Timely(MailHistoryBinding),
        RolledBackAtCutoff(MailHistoryBinding),
        FinalizedWithoutTimelyProof,
        OutcomeUnproved,
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct MailHistoryIdentity(u64, u64);

    #[derive(Debug)]
    pub struct MailHistoryBinding {
        identity: MailHistoryIdentity,
        // Keeps this inode allocated between native writer and reader scopes.
        _original: OwnedFd,
    }

    unsafe extern "C" fn sample_admission<F>(argument: *mut c_void, phase: c_int) -> c_int
    where
        F: FnMut(MailAdmissionPhase) -> MailAdmissionClock,
    {
        let phase = match phase {
            0 => MailAdmissionPhase::BeforeFinalization,
            1 => MailAdmissionPhase::AfterJournalUnlink,
            2 => MailAdmissionPhase::AfterDirectorySync,
            _ => return -1,
        };
        // The native scope is armed only for the synchronous COMMIT below.
        let sample = unsafe { &mut *argument.cast::<F>() };
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sample(phase))) {
            Ok(MailAdmissionClock::Open) => 0,
            Ok(MailAdmissionClock::Expired) => 1,
            _ => -1,
        }
    }

    struct AdmissionRegistration<'a> {
        db: &'a Connection,
        scope: Option<NonNull<c_void>>,
    }

    impl AdmissionRegistration<'_> {
        fn disarm(&mut self) -> (c_int, Option<MailHistoryBinding>) {
            let (mut device, mut inode) = (0, 0);
            let mut original = -1;
            let result = self.scope.take().map_or(0, |scope| unsafe {
                kareero_sqlite_mail_admission_disarm(
                    self.db.handle(),
                    scope.as_ptr(),
                    &mut device,
                    &mut inode,
                    &mut original,
                )
            });
            (
                result,
                (original >= 0).then(|| MailHistoryBinding {
                    identity: MailHistoryIdentity(device, inode),
                    // Disarm transfers only the original O_PATH descriptor.
                    _original: unsafe { OwnedFd::from_raw_fd(original) },
                }),
            )
        }
    }

    impl Drop for AdmissionRegistration<'_> {
        fn drop(&mut self) {
            self.disarm();
        }
    }

    /// Commit only the original one-main mail history transaction. A successful
    /// SQLite return is insufficient without proved finalization and directory sync.
    /// The caller still joins any claimed rollback outcome to the exact old state.
    pub fn commit_mail_admission<F>(
        tx: rusqlite::Transaction<'_>,
        directory: &Path,
        original: &MailStoreBinding,
        mut sample: F,
    ) -> MailAdmissionCommit
    where
        F: FnMut(MailAdmissionPhase) -> MailAdmissionClock,
    {
        let Ok(directory) = CString::new(directory.as_os_str().as_bytes()) else {
            return MailAdmissionCommit::OutcomeUnproved;
        };
        let mut scope = null_mut();
        let rc = unsafe {
            kareero_sqlite_mail_admission_arm(
                tx.handle(),
                directory.as_ptr(),
                original.history.as_raw_fd(),
                sample_admission::<F>,
                std::ptr::from_mut(&mut sample).cast(),
                &mut scope,
            )
        };
        if rc != ffi::SQLITE_OK || scope.is_null() {
            return MailAdmissionCommit::OutcomeUnproved;
        }
        let mut registration = AdmissionRegistration {
            db: &tx,
            scope: NonNull::new(scope),
        };
        let commit = tx.execute_batch("COMMIT");
        let (observed, original) = registration.disarm();
        match (observed, commit.is_ok(), tx.is_autocommit(), original) {
            (2, true, true, Some(original)) => MailAdmissionCommit::Timely(original),
            (1, false, true, Some(original)) => MailAdmissionCommit::RolledBackAtCutoff(original),
            (2..=4, _, _, _) => MailAdmissionCommit::FinalizedWithoutTimelyProof,
            _ => MailAdmissionCommit::OutcomeUnproved,
        }
    }

    struct Registration(NonNull<c_void>);
    impl Drop for Registration {
        fn drop(&mut self) {
            unsafe { kareero_sqlite_private_release(self.0.as_ptr()) }
        }
    }
    impl Registration {
        fn new(store: &PrivateStore<'_>, name: &CString) -> Result<Self, PrivateStoreUnavailable> {
            let root = CString::new(store.root_path.as_os_str().as_bytes())
                .map_err(|_| PrivateStoreUnavailable)?;
            let dir = CString::new(store.directory_name).map_err(|_| PrivateStoreUnavailable)?;
            let leaf = CString::new(store.leaf_name).map_err(|_| PrivateStoreUnavailable)?;
            let mut scope = null_mut();
            let rc = unsafe {
                kareero_sqlite_private_register(
                    root.as_ptr(),
                    dir.as_ptr(),
                    leaf.as_ptr(),
                    name.as_ptr(),
                    store.root.as_raw_fd(),
                    store.directory.as_raw_fd(),
                    store.leaf.as_raw_fd(),
                    &mut scope,
                )
            };
            if rc != ffi::SQLITE_OK {
                note_refused_watch();
                return Err(PrivateStoreUnavailable);
            }
            NonNull::new(scope).map(Self).ok_or(PrivateStoreUnavailable)
        }
        fn verify(
            &self,
            db: &Connection,
            current: &mut impl FnMut() -> bool,
        ) -> Result<(), PrivateStoreUnavailable> {
            if !current()
                || unsafe { kareero_sqlite_private_verify(db.handle(), self.0.as_ptr()) }
                    != ffi::SQLITE_OK
            {
                return Err(PrivateStoreUnavailable);
            }
            Ok(())
        }
        fn held_read_witness(&self) -> Result<(), PrivateStoreUnavailable> {
            if unsafe { kareero_sqlite_private_held_read_witness(self.0.as_ptr()) }
                != ffi::SQLITE_OK
            {
                return Err(PrivateStoreUnavailable);
            }
            Ok(())
        }
    }

    // Report-side snapshots also measure stored byte lengths. The mail readers
    // retain their original function allowlist.
    fn readonly_sql(context: AuthContext<'_>) -> Authorization {
        if matches!(
            context.action,
            AuthAction::Function {
                function_name: "octet_length"
            }
        ) {
            Authorization::Allow
        } else {
            mail_readonly_sql(context)
        }
    }

    fn mail_readonly_sql(context: AuthContext<'_>) -> Authorization {
        use AuthAction::*;
        match context.action {
            Read { .. } | Select | Transaction { .. } | Recursive => Authorization::Allow,
            Function { function_name }
                if [
                    "count", "min", "max", "sum", "length", "typeof", "coalesce", "hex", "instr",
                    "substr",
                ]
                .contains(&function_name) =>
            {
                Authorization::Allow
            }
            Pragma {
                pragma_name,
                pragma_value,
            } if (pragma_value.is_none()
                && [
                    "application_id",
                    "user_version",
                    "journal_mode",
                    "synchronous",
                    "schema_version",
                    "query_only",
                ]
                .contains(&pragma_name))
                || [
                    "table_info",
                    "table_xinfo",
                    "index_list",
                    "index_info",
                    "quick_check",
                    "integrity_check",
                    "foreign_key_check",
                ]
                .contains(&pragma_name) =>
            {
                Authorization::Allow
            }
            _ => Authorization::Deny,
        }
    }

    struct MailEnvelope(NonNull<c_void>);

    impl Drop for MailEnvelope {
        fn drop(&mut self) {
            unsafe { kareero_sqlite_mail_envelope_release(self.0.as_ptr()) }
        }
    }

    impl MailEnvelope {
        fn open(directory: &Path) -> Result<Self, PrivateStoreUnavailable> {
            let directory = CString::new(directory.as_os_str().as_bytes())
                .map_err(|_| PrivateStoreUnavailable)?;
            let mut envelope = null_mut();
            let rc =
                unsafe { kareero_sqlite_mail_envelope_open(directory.as_ptr(), &mut envelope) };
            if rc != ffi::SQLITE_OK {
                return Err(PrivateStoreUnavailable);
            }
            NonNull::new(envelope)
                .map(Self)
                .ok_or(PrivateStoreUnavailable)
        }

        fn verify(&self) -> bool {
            unsafe { kareero_sqlite_mail_envelope_verify(self.0.as_ptr()) == ffi::SQLITE_OK }
        }

        fn retain_directory(&self) -> Result<OwnedFd, PrivateStoreUnavailable> {
            let fd = unsafe { kareero_sqlite_mail_directory_handle(self.0.as_ptr()) };
            if fd < 0 {
                return Err(PrivateStoreUnavailable);
            }
            Ok(unsafe { OwnedFd::from_raw_fd(fd) })
        }

        fn matches_directory(&self, original: &OwnedFd) -> bool {
            (unsafe {
                kareero_sqlite_mail_directory_matches(self.0.as_ptr(), original.as_raw_fd())
            }) == ffi::SQLITE_OK
        }

        fn register(
            &self,
            leaf: &CString,
            name: &CString,
        ) -> Result<Registration, PrivateStoreUnavailable> {
            let mut scope = null_mut();
            let rc = unsafe {
                kareero_sqlite_mail_register(
                    self.0.as_ptr(),
                    leaf.as_ptr(),
                    name.as_ptr(),
                    &mut scope,
                )
            };
            if rc != ffi::SQLITE_OK {
                return Err(PrivateStoreUnavailable);
            }
            NonNull::new(scope)
                .map(Registration)
                .ok_or(PrivateStoreUnavailable)
        }
    }

    struct MailWriterRegistration(NonNull<c_void>);

    impl Drop for MailWriterRegistration {
        fn drop(&mut self) {
            unsafe { kareero_sqlite_mail_writer_release(self.0.as_ptr()) }
        }
    }

    /// Open the exact original history under a dedicated exclusive Linux lock.
    /// The callback result is released only after SQLite closes its owner.
    pub fn with_original_mail_history<T>(
        directory: &Path,
        original: &MailStoreBinding,
        observe: impl FnOnce(&mut Connection, &dyn Fn() -> bool) -> Result<T, PrivateStoreUnavailable>,
    ) -> Result<T, PrivateStoreUnavailable> {
        let native_directory =
            CString::new(directory.as_os_str().as_bytes()).map_err(|_| PrivateStoreUnavailable)?;
        let name = format!("kareero-mail-writer-{}", uuid::Uuid::new_v4().simple());
        let native_name = CString::new(name.as_str()).map_err(|_| PrivateStoreUnavailable)?;
        let mut scope = null_mut();
        let rc = unsafe {
            kareero_sqlite_mail_writer_register(
                native_directory.as_ptr(),
                native_name.as_ptr(),
                original.directory.as_raw_fd(),
                original.history.as_raw_fd(),
                &mut scope,
            )
        };
        if rc != ffi::SQLITE_OK {
            return Err(PrivateStoreUnavailable);
        }
        let registration =
            MailWriterRegistration(NonNull::new(scope).ok_or(PrivateStoreUnavailable)?);
        let mut db = Connection::open_with_flags_and_vfs(
            directory.join("goal-agent.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_NOFOLLOW
                | OpenFlags::SQLITE_OPEN_PRIVATE_CACHE
                | OpenFlags::SQLITE_OPEN_FULL_MUTEX,
            name.as_str(),
        )?;
        db.busy_timeout(std::time::Duration::ZERO)?;
        let current = || {
            (unsafe { kareero_sqlite_mail_writer_verify(registration.0.as_ptr()) })
                == ffi::SQLITE_OK
        };
        if !current() {
            return Err(PrivateStoreUnavailable);
        }
        let outcome = observe(&mut db, &current);
        db.close().map_err(|_| PrivateStoreUnavailable)?;
        if unsafe { kareero_sqlite_mail_writer_closed(registration.0.as_ptr()) } != ffi::SQLITE_OK {
            return Err(PrivateStoreUnavailable);
        }
        outcome
    }

    /// Both connections use their actual opened SQLite main file and hold their
    /// read transactions through the callback. Call `verify` just before release.
    pub struct HeldMailSnapshots<'a> {
        envelope: &'a MailEnvelope,
        history_lock: &'a MailReadLock<'a>,
        catalog_lock: &'a MailReadLock<'a>,
        history: &'a Connection,
        catalog: &'a Connection,
    }

    #[derive(Clone, Copy, Eq, PartialEq)]
    struct MailStoreIdentity {
        history: (u64, u64),
        catalog: (u64, u64),
    }

    pub struct MailStoreBinding {
        identity: MailStoreIdentity,
        history: OwnedFd,
        _catalog: OwnedFd,
        directory: OwnedFd,
    }

    impl HeldMailSnapshots<'_> {
        /// The legacy generation supports verified reads. Its exclusive opener
        /// refuses writes because it does not own journal creation and recovery.
        /// A replacement generation must prove these before accepting a deadline.
        pub fn supports_finite_admission(&self) -> bool {
            false
        }

        pub fn history(&self) -> &Connection {
            self.history
        }

        pub fn catalog(&self) -> &Connection {
            self.catalog
        }

        pub fn verify(&self) -> Result<(), PrivateStoreUnavailable> {
            if !self.envelope.verify() || !self.history_lock.verify() || !self.catalog_lock.verify()
            {
                return Err(PrivateStoreUnavailable);
            }
            self.envelope
                .verify()
                .then_some(())
                .ok_or(PrivateStoreUnavailable)
        }

        fn identity(&self) -> Result<MailStoreIdentity, PrivateStoreUnavailable> {
            let identity = MailStoreIdentity {
                history: self.history_lock.identity()?,
                catalog: self.catalog_lock.identity()?,
            };
            self.verify()?;
            Ok(identity)
        }

        pub fn matches_history(
            &self,
            original: &MailHistoryBinding,
        ) -> Result<bool, PrivateStoreUnavailable> {
            let (device, inode) = self.history_lock.identity()?;
            self.verify()?;
            Ok(MailHistoryIdentity(device, inode) == original.identity)
        }

        pub fn retain_original_stores(&self) -> Result<MailStoreBinding, PrivateStoreUnavailable> {
            let identity = self.identity()?;
            let history = self.history_lock.retain_metadata()?;
            let catalog = self.catalog_lock.retain_metadata()?;
            let directory = self.envelope.retain_directory()?;
            self.verify()?;
            Ok(MailStoreBinding {
                identity,
                history,
                _catalog: catalog,
                directory,
            })
        }

        pub fn matches_original_stores(
            &self,
            original: &MailStoreBinding,
        ) -> Result<bool, PrivateStoreUnavailable> {
            Ok(self.identity()? == original.identity
                && self.envelope.matches_directory(&original.directory))
        }
    }

    /// The caller already owns the history writer. Hold the original catalogue
    /// separately so its selection cannot advance during the history commit.
    pub fn with_original_mail_catalog<T>(
        directory: &Path,
        original: &MailStoreBinding,
        read: impl FnOnce(&Connection, &dyn Fn() -> bool) -> Result<T, PrivateStoreUnavailable>,
    ) -> Result<T, PrivateStoreUnavailable> {
        let envelope = MailEnvelope::open(directory)?;
        let leaf = "provider-connections.sqlite3";
        let (scope, name) = register_mail_leaf(&envelope, leaf)?;
        let catalog = open_mail_leaf(&directory.join(leaf), &name)?;
        let mut lock = MailReadLock::acquire(&catalog, &scope)?;
        let tx = hold_mail_leaf(&catalog)?;
        let current = || {
            envelope.matches_directory(&original.directory)
                && lock.identity() == Ok(original.identity.catalog)
                && envelope.matches_directory(&original.directory)
        };
        if !current() {
            return Err(PrivateStoreUnavailable);
        }
        let result = read(&tx, &current);
        if !current() {
            return Err(PrivateStoreUnavailable);
        }
        drop(tx);
        lock.release()?;
        result
    }

    struct MailReadLock<'a> {
        db: &'a Connection,
        scope: &'a Registration,
        held: bool,
    }

    impl<'a> MailReadLock<'a> {
        fn acquire(
            db: &'a Connection,
            scope: &'a Registration,
        ) -> Result<Self, PrivateStoreUnavailable> {
            if unsafe { kareero_sqlite_mail_lock(db.handle(), scope.0.as_ptr(), 1) }
                != ffi::SQLITE_OK
            {
                return Err(PrivateStoreUnavailable);
            }
            Ok(Self {
                db,
                scope,
                held: true,
            })
        }

        fn verify(&self) -> bool {
            self.held
                && unsafe { kareero_sqlite_mail_verify(self.db.handle(), self.scope.0.as_ptr()) }
                    == ffi::SQLITE_OK
        }

        fn identity(&self) -> Result<(u64, u64), PrivateStoreUnavailable> {
            let (mut device, mut inode) = (0, 0);
            let rc = unsafe {
                kareero_sqlite_mail_identity(
                    self.db.handle(),
                    self.scope.0.as_ptr(),
                    &mut device,
                    &mut inode,
                )
            };
            if rc == ffi::SQLITE_OK {
                Ok((device, inode))
            } else {
                Err(PrivateStoreUnavailable)
            }
        }

        fn retain_metadata(&self) -> Result<OwnedFd, PrivateStoreUnavailable> {
            let original = unsafe {
                kareero_sqlite_mail_metadata_handle(self.db.handle(), self.scope.0.as_ptr())
            };
            if original < 0 {
                return Err(PrivateStoreUnavailable);
            }
            // SQLite duplicates the held metadata descriptor, not its own readable file.
            Ok(unsafe { OwnedFd::from_raw_fd(original) })
        }

        fn release(&mut self) -> Result<(), PrivateStoreUnavailable> {
            if self.held {
                if unsafe { kareero_sqlite_mail_lock(self.db.handle(), self.scope.0.as_ptr(), 0) }
                    != ffi::SQLITE_OK
                {
                    return Err(PrivateStoreUnavailable);
                }
                self.held = false;
            }
            Ok(())
        }
    }

    impl Drop for MailReadLock<'_> {
        fn drop(&mut self) {
            let _ = self.release();
        }
    }

    fn register_mail_leaf(
        envelope: &MailEnvelope,
        leaf: &str,
    ) -> Result<(Registration, String), PrivateStoreUnavailable> {
        let name = format!("kareero-private-{}", uuid::Uuid::new_v4().simple());
        let c_name = CString::new(name.as_str()).map_err(|_| PrivateStoreUnavailable)?;
        let leaf = CString::new(leaf).map_err(|_| PrivateStoreUnavailable)?;
        Ok((envelope.register(&leaf, &c_name)?, name))
    }

    fn open_mail_leaf(path: &Path, name: &str) -> Result<Connection, PrivateStoreUnavailable> {
        let mut db = Connection::open_with_flags_and_vfs(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NOFOLLOW
                | OpenFlags::SQLITE_OPEN_PRIVATE_CACHE,
            name,
        )?;
        db.pragma_update(None, "trusted_schema", false)?;
        db.busy_timeout(std::time::Duration::ZERO)?;
        db.authorizer(Some(mail_readonly_sql))?;
        Ok(db)
    }

    fn hold_mail_leaf(
        db: &Connection,
    ) -> Result<rusqlite::Transaction<'_>, PrivateStoreUnavailable> {
        let tx = db.unchecked_transaction()?;
        let mode: String = tx.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
        if mode != "delete" {
            return Err(PrivateStoreUnavailable);
        }
        // Establish the pager read lock even when a caller finds nothing to read.
        tx.query_row("SELECT count(*) FROM sqlite_schema", [], |row| {
            row.get::<_, i64>(0)
        })?;
        Ok(tx)
    }

    /// Visit the two exact existing mail authority stores in native lock order.
    /// A post-callback custody failure means the result is unavailable. A caller
    /// that already attempted an external write must preserve that uncertainty.
    pub fn with_existing_mail_snapshots<T, E: From<PrivateStoreUnavailable>>(
        directory: &Path,
        read: impl FnOnce(&HeldMailSnapshots<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let envelope = MailEnvelope::open(directory)?;
        let history_leaf = "goal-agent.sqlite3";
        let (history_scope, history_name) = register_mail_leaf(&envelope, history_leaf)?;
        let history = open_mail_leaf(&directory.join(history_leaf), &history_name)?;
        let mut history_lock = MailReadLock::acquire(&history, &history_scope)?;
        let history_tx = hold_mail_leaf(&history)?;
        if !history_lock.verify() || !envelope.verify() {
            return Err(PrivateStoreUnavailable.into());
        }

        let catalog_leaf = "provider-connections.sqlite3";
        let (catalog_scope, catalog_name) = register_mail_leaf(&envelope, catalog_leaf)?;
        let catalog = open_mail_leaf(&directory.join(catalog_leaf), &catalog_name)?;
        let mut catalog_lock = MailReadLock::acquire(&catalog, &catalog_scope)?;
        let catalog_tx = hold_mail_leaf(&catalog)?;
        let snapshots = HeldMailSnapshots {
            envelope: &envelope,
            history_lock: &history_lock,
            catalog_lock: &catalog_lock,
            history: &history_tx,
            catalog: &catalog_tx,
        };
        snapshots.verify()?;
        let result = read(&snapshots);
        snapshots.verify()?;
        drop(catalog_tx);
        catalog_lock.release()?;
        drop(history_tx);
        history_lock.release()?;
        result
    }

    /// Open just the current owned legacy application History. The directory is
    /// already held by the product and the original main must be an O_PATH fd.
    /// SQLite verifies the actual fd in xOpen, before any pager work.
    pub fn read_application_history<T, E: From<PrivateStoreUnavailable>>(
        profile: &Path,
        directory: BorrowedFd<'_>,
        original_main: BorrowedFd<'_>,
        current: impl FnMut() -> bool,
        read: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E> {
        read_application_history_with_file_check(
            profile,
            directory,
            original_main,
            current,
            |db, _| read(db),
        )
    }

    /// Lend the same SQLite main and namespace check for the lifetime of the
    /// original History snapshot, without reopening the main or its journal.
    pub fn read_application_history_with_file_check<T, E: From<PrivateStoreUnavailable>>(
        profile: &Path,
        directory: BorrowedFd<'_>,
        original_main: BorrowedFd<'_>,
        mut current: impl FnMut() -> bool,
        read: impl FnOnce(&Connection, &dyn Fn() -> Result<(), PrivateStoreUnavailable>) -> Result<T, E>,
    ) -> Result<T, E> {
        if !current() {
            return Err(PrivateStoreUnavailable.into());
        }
        let absolute = if profile.is_absolute() {
            profile.to_owned()
        } else {
            std::env::current_dir()
                .map_err(|_| PrivateStoreUnavailable)?
                .join(profile)
        };
        let profile: std::path::PathBuf = absolute.components().collect();
        let path =
            CString::new(profile.as_os_str().as_bytes()).map_err(|_| PrivateStoreUnavailable)?;
        let name = format!("kareero-private-{}", uuid::Uuid::new_v4().simple());
        let c_name = CString::new(name.as_str()).map_err(|_| PrivateStoreUnavailable)?;
        let mut raw = null_mut();
        if unsafe {
            kareero_sqlite_history_reader_register(
                path.as_ptr(),
                c_name.as_ptr(),
                directory.as_raw_fd(),
                original_main.as_raw_fd(),
                &mut raw,
            )
        } != ffi::SQLITE_OK
        {
            return Err(PrivateStoreUnavailable.into());
        }
        let scope = Registration(NonNull::new(raw).ok_or(PrivateStoreUnavailable)?);
        let mut db = Connection::open_with_flags_and_vfs(
            profile.join("goal-agent.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NOFOLLOW
                | OpenFlags::SQLITE_OPEN_PRIVATE_CACHE,
            name.as_str(),
        )
        .map_err(PrivateStoreUnavailable::from)?;
        scope.verify(&db, &mut current)?;
        db.pragma_update(None, "trusted_schema", false)
            .map_err(PrivateStoreUnavailable::from)?;
        db.busy_timeout(std::time::Duration::from_millis(500))
            .map_err(PrivateStoreUnavailable::from)?;
        db.authorizer(Some(application_history_readonly_sql))
            .map_err(PrivateStoreUnavailable::from)?;
        let mut lock = MailReadLock::acquire(&db, &scope)?;
        let tx = hold_mail_leaf(&db)?;
        scope.verify(&tx, &mut current)?;
        let result = read(&tx, &|| scope.verify(&tx, &mut || true))?;
        scope.verify(&tx, &mut current)?;
        drop(tx);
        scope.verify(&db, &mut current)?;
        lock.release()?;
        drop(lock);
        db.close().map_err(|_| PrivateStoreUnavailable)?;
        if !current()
            || unsafe { kareero_sqlite_history_reader_finished(scope.0.as_ptr()) } != ffi::SQLITE_OK
        {
            return Err(PrivateStoreUnavailable.into());
        }
        Ok(result)
    }

    fn application_history_readonly_sql(context: AuthContext<'_>) -> Authorization {
        if matches!(context.action, AuthAction::Function { function_name }
            if ["json_array_length", "json_extract", "json_type", "lower"].contains(&function_name))
        {
            Authorization::Allow
        } else {
            mail_readonly_sql(context)
        }
    }

    mod packet_history;
    pub use packet_history::*;

    mod vacancy_history;
    pub use vacancy_history::*;

    #[cfg(feature = "asked-questions")]
    pub mod asked_questions;
    mod prepared_pair;
    pub use prepared_pair::*;

    /// Release a read only while the original product authority, directory and
    /// SQLite-owned main still agree. Unproved journal or recovery paths close admission.
    pub fn read_snapshot<T, E: From<PrivateStoreUnavailable>>(
        store: PrivateStore<'_>,
        current: impl FnMut() -> bool,
        read: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E> {
        read_snapshot_with_file_check(store, current, |db, _| read(db))
    }

    /// Keep a check of this same SQLite-owned main and held namespace available
    /// inside the snapshot, including at another store's separately guarded admission.
    pub fn read_snapshot_with_file_check<T, E: From<PrivateStoreUnavailable>>(
        store: PrivateStore<'_>,
        current: impl FnMut() -> bool,
        read: impl FnOnce(&Connection, &dyn Fn() -> Result<(), PrivateStoreUnavailable>) -> Result<T, E>,
    ) -> Result<T, E> {
        read_held_snapshot(store, current, None, |db, check, _| read(db, check))
    }

    /// Lend the full connection check and a separate non-reentrant physical
    /// witness of the exact SQLite-owned main and retained SHARED transaction.
    /// Call the latter only after the original row has been read, from this
    /// borrowed callback on its own thread. It can be used inside another pager.
    pub fn read_snapshot_with_held_witness<T, E: From<PrivateStoreUnavailable>>(
        store: PrivateStore<'_>,
        current: impl FnMut() -> bool,
        read: impl FnOnce(
            &Connection,
            &dyn Fn() -> Result<(), PrivateStoreUnavailable>,
            &dyn Fn() -> Result<(), PrivateStoreUnavailable>,
        ) -> Result<T, E>,
    ) -> Result<T, E> {
        read_held_snapshot(store, current, None, read)
    }

    /// Offer the fixed Campaign assessment reader inside the same held original
    /// transaction. All other reads retain the default authorizer.
    pub fn read_snapshot_with_campaign_assessments<T, E: From<PrivateStoreUnavailable>>(
        store: PrivateStore<'_>,
        current: impl FnMut() -> bool,
        read: impl FnOnce(
            &Connection,
            &dyn Fn() -> Result<(), PrivateStoreUnavailable>,
            &AssessmentReceiptReader<'_>,
        ) -> Result<T, E>,
    ) -> Result<T, E> {
        read_snapshot_with_campaign_held_witness(store, current, |db, check, _, assessments| {
            read(db, check, assessments)
        })
    }

    /// The fixed Campaign projection with the separately borrowed physical read
    /// witness. Both checks remain tied to the same original transaction.
    pub fn read_snapshot_with_campaign_held_witness<T, E: From<PrivateStoreUnavailable>>(
        store: PrivateStore<'_>,
        current: impl FnMut() -> bool,
        read: impl FnOnce(
            &Connection,
            &dyn Fn() -> Result<(), PrivateStoreUnavailable>,
            &dyn Fn() -> Result<(), PrivateStoreUnavailable>,
            &AssessmentReceiptReader<'_>,
        ) -> Result<T, E>,
    ) -> Result<T, E> {
        let projection_authorized = Arc::new(AtomicBool::new(false));
        read_held_snapshot(
            store,
            current,
            Some(Arc::clone(&projection_authorized)),
            |db, check, witness| {
                read(
                    db,
                    check,
                    witness,
                    &AssessmentReceiptReader {
                        db,
                        projection_authorized: &projection_authorized,
                    },
                )
            },
        )
    }

    fn read_held_snapshot<T, E: From<PrivateStoreUnavailable>>(
        store: PrivateStore<'_>,
        mut current: impl FnMut() -> bool,
        projection_authorized: Option<Arc<AtomicBool>>,
        read: impl FnOnce(
            &Connection,
            &dyn Fn() -> Result<(), PrivateStoreUnavailable>,
            &dyn Fn() -> Result<(), PrivateStoreUnavailable>,
        ) -> Result<T, E>,
    ) -> Result<T, E> {
        if !current() {
            return Err(PrivateStoreUnavailable.into());
        }
        let name = format!("kareero-private-{}", uuid::Uuid::new_v4().simple());
        let c_name = CString::new(name.as_str()).map_err(|_| PrivateStoreUnavailable)?;
        // SQLite must close its file and release its locks before unregistering the VFS.
        let scope = Registration::new(&store, &c_name)?;
        let mut db = Connection::open_with_flags_and_vfs(
            store
                .root_path
                .join(store.directory_name)
                .join(store.leaf_name),
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NOFOLLOW
                | OpenFlags::SQLITE_OPEN_PRIVATE_CACHE,
            name.as_str(),
        )
        .map_err(PrivateStoreUnavailable::from)?;
        scope.verify(&db, &mut current)?;
        db.pragma_update(None, "trusted_schema", false)
            .map_err(PrivateStoreUnavailable::from)?;
        db.busy_timeout(std::time::Duration::ZERO)
            .map_err(PrivateStoreUnavailable::from)?;
        if let Some(projection_authorized) = projection_authorized {
            db.authorizer(Some(move |context: AuthContext<'_>| {
                if projection_authorized.load(Ordering::Relaxed)
                    && matches!(context.action, AuthAction::Function { function_name }
                        if ["json_extract", "json_remove", "json_type"].contains(&function_name))
                {
                    Authorization::Allow
                } else {
                    readonly_sql(context)
                }
            }))
        } else {
            db.authorizer(Some(readonly_sql))
        }
        .map_err(PrivateStoreUnavailable::from)?;
        let tx = db.transaction().map_err(PrivateStoreUnavailable::from)?;
        scope.verify(&tx, &mut current)?;
        let mode: String = tx
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .map_err(PrivateStoreUnavailable::from)?;
        if mode != "delete" {
            return Err(PrivateStoreUnavailable.into());
        }
        let result = read(&tx, &|| scope.verify(&tx, &mut || true), &|| {
            scope.held_read_witness()
        })?;
        scope.verify(&tx, &mut current)?;
        tx.commit().map_err(PrivateStoreUnavailable::from)?;
        scope.verify(&db, &mut current)?;
        Ok(result)
    }
}
#[cfg(target_os = "linux")]
pub use linux::{
    AssessmentReceiptReader, AssessmentReceiptRow, CampaignPacketRead, CampaignPacketRecord,
    CampaignVacancyRead, CampaignVacancyRecord, CampaignVacancySchema, HeldMailSnapshots,
    MailAdmissionClock, MailAdmissionCommit, MailAdmissionPhase, MailHistoryBinding,
    MailStoreBinding, PacketReadPhase, PreparedPair, PreparedPairCustody, PreparedPairResult,
    PreparedPairUse, PreparedRows, PrivateStore, VacancyReadPhase, commit_mail_admission,
    read_application_history, read_application_history_with_file_check,
    read_original_campaign_packet, read_original_campaign_vacancy, read_prepared_pair,
    read_snapshot, read_snapshot_with_campaign_assessments,
    read_snapshot_with_campaign_held_witness, read_snapshot_with_file_check,
    read_snapshot_with_held_witness, restore_prepared_pair, with_existing_mail_snapshots,
    with_original_mail_catalog, with_original_mail_history, write_first_employer_pair,
    write_prepared_pair,
};
#[cfg(target_os = "linux")]
pub use linux::{forget_refused_watch, was_refused_a_watch};

#[cfg(all(feature = "asked-questions", target_os = "linux"))]
pub use linux::asked_questions;

#[cfg(all(test, target_os = "linux"))]
mod tests;
