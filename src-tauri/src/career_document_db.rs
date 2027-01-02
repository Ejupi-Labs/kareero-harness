//! Profile and leaf custody for the document-owned SQLite stores.
use crate::{
    store_file::{StoreFile, Witness, directory_exists},
    vacancies::VacancyError,
};
use ordinary_store::{
    first_save::{Found, OrdinaryStore},
    save_durably,
};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::Path,
    sync::{Mutex, MutexGuard},
};

static DOCUMENT_LOCK: Mutex<()> = Mutex::new(());
static HISTORY_LOCK: Mutex<()> = Mutex::new(());
static PACKET_LOCK: Mutex<()> = Mutex::new(());
static MATERIALS_LOCK: Mutex<()> = Mutex::new(());
#[cfg(any(test, all(target_os = "linux", feature = "cv-inspection-workspace")))]
static INSPECTION_CUSTODY_LOCK: Mutex<()> = Mutex::new(());
#[cfg(test)]
static LETTER_ATTEMPT_LOCK: Mutex<()> = Mutex::new(());

// History already holds an original read. Never queue behind a packet user
// that might itself need History, or change ordinary packet acquisition.
#[cfg(target_os = "linux")]
pub(crate) fn try_packet_read() -> Result<MutexGuard<'static, ()>, VacancyError> {
    PACKET_LOCK.try_lock().map_err(|_| VacancyError::store())
}

#[cfg(test)]
pub(crate) fn letter_attempt_read_guard() -> Result<MutexGuard<'static, ()>, VacancyError> {
    LETTER_ATTEMPT_LOCK
        .lock()
        .map_err(|_| VacancyError::store())
}

#[cfg(test)]
pub(crate) fn try_letter_attempt_read_guard() -> Result<MutexGuard<'static, ()>, VacancyError> {
    LETTER_ATTEMPT_LOCK
        .try_lock()
        .map_err(|_| VacancyError::store())
}

#[derive(Clone, Copy)]
pub(crate) enum StoreKind {
    Documents,
    History,
    Packet,
    Materials,
    #[cfg(test)]
    InspectionCustody,
    #[cfg(test)]
    LetterAttempt,
}
pub(crate) struct BoundDatabase {
    pub db: Connection,
    pub witness: StoreFile,
    pub root: std::path::PathBuf,
    pub leaf: &'static str,
    _lock: MutexGuard<'static, ()>,
}
impl BoundDatabase {
    pub fn recheck(&self) -> Result<(), VacancyError> {
        check_binding(&self.witness, &self.root, self.leaf)?;
        match fs::symlink_metadata(self.root.join(format!("{}-journal", self.leaf))) {
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            _ => return Err(VacancyError::store()),
        }
        check_binding(&self.witness, &self.root, self.leaf)
    }
}
pub(crate) fn check_binding(
    witness: &StoreFile,
    root: &Path,
    leaf: &str,
) -> Result<(), VacancyError> {
    witness.recheck().map_err(|_| VacancyError::store())?;
    for suffix in ["-wal", "-shm"] {
        match fs::symlink_metadata(root.join(format!("{leaf}{suffix}"))) {
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            _ => return Err(VacancyError::store()),
        }
    }
    witness.recheck().map_err(|_| VacancyError::store())
}

/// Open an already initialized rollback-mode database without recovery or creation.
pub(crate) fn open_initialized_read(
    root: &Path,
    leaf: &str,
) -> Result<(Connection, StoreFile), VacancyError> {
    let witness = StoreFile::bind(root, leaf, true).map_err(|_| VacancyError::store())?;
    let db = open_bound_initialized_read(&witness, root, leaf)?;
    Ok((db, witness))
}

pub(crate) fn open_bound_initialized_read(
    witness: &StoreFile,
    root: &Path,
    leaf: &str,
) -> Result<Connection, VacancyError> {
    check_read_snapshot(witness, root, leaf)?;
    #[cfg(not(unix))]
    witness
        .rollback_header(false)
        .map_err(|_| VacancyError::store())?;
    let db = Connection::open_with_flags(
        root.join(leaf),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    #[cfg(unix)]
    witness
        .rollback_header(&db, false)
        .map_err(|_| VacancyError::store())?;
    db.busy_timeout(std::time::Duration::from_millis(500))?;
    db.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;")?;
    let mode: String = db.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    if !mode.eq_ignore_ascii_case("delete") {
        return Err(VacancyError::store());
    }
    check_read_snapshot(witness, root, leaf)?;
    Ok(db)
}

pub(crate) fn check_read_snapshot(
    witness: &StoreFile,
    root: &Path,
    leaf: &str,
) -> Result<(), VacancyError> {
    if !matches!(fs::symlink_metadata(root.join(format!("{leaf}-journal"))),
        Err(error) if error.kind() == ErrorKind::NotFound)
    {
        return Err(VacancyError::store());
    }
    check_binding(witness, root, leaf)
}
pub(crate) fn open(
    root: &Path,
    leaf: &'static str,
    create: bool,
    kind: StoreKind,
) -> Result<Option<BoundDatabase>, VacancyError> {
    open_access(root, leaf, kind, create, create)
}

/// An existing claim or draft cannot create an empty store while its owner is being resolved.
pub(crate) fn open_existing_writer(
    root: &Path,
    leaf: &'static str,
    kind: StoreKind,
) -> Result<Option<BoundDatabase>, VacancyError> {
    open_access(root, leaf, kind, true, false)
}

fn open_access(
    root: &Path,
    leaf: &'static str,
    kind: StoreKind,
    writable: bool,
    create: bool,
) -> Result<Option<BoundDatabase>, VacancyError> {
    let guard = store_lock(kind).lock().map_err(|_| VacancyError::store())?;
    open_guarded(root, leaf, writable, create, None, Some(kind), guard)
}

/// Only the original claim may create a previously absent Documents store, or
/// fill the file which a stopped first save left. A competing creator requires a
/// new decision about the destination.
pub(crate) fn create_claimed_documents(
    root: &Path,
    leaf: &'static str,
    profile: (u64, u64),
) -> Result<BoundDatabase, VacancyError> {
    let guard = DOCUMENT_LOCK.lock().map_err(|_| VacancyError::store())?;
    open_guarded(
        root,
        leaf,
        true,
        true,
        Some(profile),
        Some(StoreKind::Documents),
        guard,
    )?
    .ok_or_else(VacancyError::store)
}

/// A document store as the shared rule of the ordinary stores knows it, with the
/// table of a new one and the format versions it opens. A leftover is rolled back
/// only in a file of one of those versions. Inspection custody and letter attempts
/// are not ordinary stores: they keep refusing an empty file and a leftover journal.
fn ordinary(
    kind: StoreKind,
    leaf: &'static str,
) -> Option<(OrdinaryStore<'static>, &'static str, &'static [i64])> {
    let (application_id, table, opens): (_, _, &[i64]) = match kind {
        StoreKind::Documents => (
            crate::career_documents::APP,
            crate::career_documents::SCHEMA,
            crate::career_documents::VERSIONS,
        ),
        StoreKind::History => (
            crate::career_history_drafts::APP,
            crate::career_history_drafts::SCHEMA,
            &[1],
        ),
        StoreKind::Packet => (
            crate::campaign_document_packet::APP,
            crate::campaign_document_packet::SCHEMA,
            &[1],
        ),
        StoreKind::Materials => (
            crate::campaign_materials::APP,
            crate::campaign_materials::SCHEMA,
            crate::campaign_materials::VERSIONS,
        ),
        #[cfg(test)]
        StoreKind::InspectionCustody | StoreKind::LetterAttempt => return None,
    };
    let store = OrdinaryStore {
        folder: "",
        file_name: leaf,
        application_id,
        // The version of a first save.
        versions: &[1],
        owner_only: true,
    };
    Some((store, table, opens))
}

/// Whether the document store holds only a first save which did not finish. A
/// reader then answers as it does for a store which does not exist.
pub(crate) fn unfinished_first_save(root: &Path, leaf: &'static str, kind: StoreKind) -> bool {
    ordinary(kind, leaf).is_some_and(|(store, ..)| store.look(root) == Found::UnfinishedFirstSave)
}

fn store_lock(kind: StoreKind) -> &'static Mutex<()> {
    match kind {
        StoreKind::Documents => &DOCUMENT_LOCK,
        StoreKind::History => &HISTORY_LOCK,
        StoreKind::Packet => &PACKET_LOCK,
        StoreKind::Materials => &MATERIALS_LOCK,
        #[cfg(test)]
        StoreKind::InspectionCustody => &INSPECTION_CUSTODY_LOCK,
        #[cfg(test)]
        StoreKind::LetterAttempt => &LETTER_ATTEMPT_LOCK,
    }
}

/// Only first legacy inspection briefly needs both stores in order.
/// Bound the in-process wait as well as SQLite's separate busy timeout.
#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
pub(crate) fn open_for_reservation(
    root: &Path,
    leaf: &'static str,
    kind: StoreKind,
) -> Result<Option<BoundDatabase>, VacancyError> {
    use std::{
        sync::TryLockError,
        time::{Duration, Instant},
    };

    match kind {
        StoreKind::Materials => (),
        #[cfg(test)]
        StoreKind::InspectionCustody => (),
        _ => return Err(VacancyError::store()),
    }
    let lock = store_lock(kind);
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        match lock.try_lock() {
            Ok(guard) => return open_guarded(root, leaf, true, false, None, Some(kind), guard),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return Err(VacancyError::store()),
        }
    }
}

fn open_guarded(
    root: &Path,
    leaf: &'static str,
    writable: bool,
    create: bool,
    new_in_profile: Option<(u64, u64)>,
    kind: Option<StoreKind>,
    guard: MutexGuard<'static, ()>,
) -> Result<Option<BoundDatabase>, VacancyError> {
    if !directory_exists(root).map_err(|_| VacancyError::store())? {
        return if create {
            Err(VacancyError::store())
        } else {
            Ok(None)
        };
    }
    let ordinary = kind.and_then(|kind| ordinary(kind, leaf));
    if let Some((store, _, opens)) = ordinary {
        // A reader writes nothing and waits for nothing here, also while another
        // process is still filling the file.
        if !create && store.look(root) == Found::UnfinishedFirstSave {
            return Ok(None);
        }
        OrdinaryStore {
            versions: opens,
            ..store
        }
        .end_stopped_save(root)
        .map_err(|_| VacancyError::store())?;
    }
    for suffix in ["-wal", "-shm", "-journal"] {
        match fs::symlink_metadata(root.join(format!("{leaf}{suffix}"))) {
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            _ => return Err(VacancyError::store()),
        }
    }
    let path = root.join(leaf);
    if let Some(expected) = new_in_profile
        && crate::store_file::directory_identity(root).map_err(|_| VacancyError::store())?
            != expected
    {
        return Err(VacancyError::store());
    }
    let saved_here = match &ordinary {
        Some((store, table, _)) if create => store
            .create_and_identify(root, |db| db.execute(table, []).map(drop))
            .map_err(|_| VacancyError::store())?,
        _ => {
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.file_type().is_file() => (),
                Err(error) if error.kind() == ErrorKind::NotFound && !create => return Ok(None),
                Err(error) if error.kind() == ErrorKind::NotFound => {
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
                        Err(_) => return Err(VacancyError::store()),
                    }
                }
                _ => return Err(VacancyError::store()),
            }
            None
        }
    };
    // A claimed store must still be the file this call saved.
    let claimed = match new_in_profile {
        Some(expected) => Some((expected, saved_here.ok_or_else(VacancyError::store)?)),
        None => None,
    };
    connect_bound(
        root,
        leaf,
        writable,
        create,
        claimed,
        guard,
        #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
        None,
    )
    .map(Some)
}

#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
pub(crate) fn original_handle(db: &Connection) -> bool {
    use rusqlite::ffi;
    let mut moved: std::ffi::c_int = -1;
    // SQLite owns the main file for this entire borrow. The control writes one int.
    let rc = unsafe {
        ffi::sqlite3_file_control(
            db.handle(),
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_HAS_MOVED,
            std::ptr::addr_of_mut!(moved).cast(),
        )
    };
    rc == ffi::SQLITE_OK && moved == 0
}

/// SQLite's Unix VFS owns a process lock on the byte following PENDING_BYTE.
/// The device printed for a lock can differ from a subvolume's file device.
/// Ask the kernel about the exact file directly, without acquiring a lock.
#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
pub(crate) fn reserved_byte_held(identity: (u64, u64)) -> bool {
    use std::{mem::MaybeUninit, os::fd::RawFd};
    const RESERVED_BYTE: libc::off_t = 0x4000_0001;
    // The descriptor number is observed, never borrowed as a Rust file or closed.
    // A descriptor disappearing or changing files during a check invalidates that check.
    let same_original = |fd: RawFd| {
        let mut metadata = MaybeUninit::<libc::stat>::uninit();
        // SAFETY: fstat checks the numeric descriptor and initializes this record on success.
        if unsafe { libc::fstat(fd, metadata.as_mut_ptr()) } != 0 {
            return false;
        }
        // SAFETY: the successful fstat above initialized the metadata.
        let metadata = unsafe { metadata.assume_init() };
        let inode = metadata.st_ino;
        // Some 32-bit Linux ABIs expose a narrower ino_t.
        #[cfg(target_pointer_width = "32")]
        let inode = u64::from(inode);
        (metadata.st_dev, inode) == identity
    };
    let Ok(entries) = fs::read_dir("/proc/self/fd") else {
        return false;
    };
    for entry in entries.take(4096).flatten() {
        let Some(fd) = entry.file_name().to_str().and_then(|s| s.parse().ok()) else {
            continue;
        };
        if !same_original(fd) {
            continue;
        }
        // An OFD conflict query sees even our own POSIX lock. F_GETLK would
        // ignore it. The first matching descriptor must pass every check.
        // SAFETY: Linux flock consists of integer fields. Input l_pid must be zero.
        let mut lock: libc::flock = unsafe { std::mem::zeroed() };
        lock.l_type = libc::F_WRLCK as _;
        lock.l_whence = libc::SEEK_SET as _;
        lock.l_start = RESERVED_BYTE;
        lock.l_len = 1;
        // SAFETY: the kernel checks fd and writes only the supplied flock.
        let rc = unsafe { libc::fcntl(fd, libc::F_OFD_GETLK, &mut lock) };
        return same_original(fd)
            && rc == 0
            && i32::from(lock.l_type) == libc::F_WRLCK
            && i32::from(lock.l_whence) == libc::SEEK_SET
            && lock.l_start == RESERVED_BYTE
            && lock.l_len == 1
            && lock.l_pid > 0
            && lock.l_pid as u32 == std::process::id();
    }
    false
}

/// Use the ordinary pager on a file the controlled owner still holds after
/// exclusive creation. This path cannot create, recover or adopt a database.
#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
pub(crate) fn connect_new_materials(
    root: &Path,
    leaf: &'static str,
    original: &std::fs::File,
) -> Result<BoundDatabase, VacancyError> {
    let guard = MATERIALS_LOCK
        .try_lock()
        .map_err(|_| VacancyError::store())?;
    connect_bound(root, leaf, true, true, None, guard, Some(original))
}

/// Initialize only the custody inode already created exclusively by the live setup owner.
#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
pub(crate) fn connect_new_inspection_custody(
    root: &Path,
    leaf: &'static str,
    original: &std::fs::File,
) -> Result<BoundDatabase, VacancyError> {
    let guard = INSPECTION_CUSTODY_LOCK
        .try_lock()
        .map_err(|_| VacancyError::store())?;
    let bound = connect_bound(root, leaf, true, true, None, guard, Some(original))?;
    bound.db.pragma_update(None, "trusted_schema", "OFF")?;
    bound.recheck()?;
    Ok(bound)
}

/// The ordinary inspection reader may only open an existing initialized custody ledger.
#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
pub(crate) fn open_inspection_custody_read(
    root: &Path,
    leaf: &'static str,
) -> Result<Option<BoundDatabase>, VacancyError> {
    open_existing_inspection_ledger(root, leaf, false)
}

/// Only the existing inspection ledger can receive confirmed passage positions.
/// The caller keeps the original ledger and inspection lock held across this open.
#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
pub(crate) fn open_inspection_custody_write(
    root: &Path,
    leaf: &'static str,
) -> Result<Option<BoundDatabase>, VacancyError> {
    if leaf != "saved-cv-inspection-custody.sqlite3" {
        return Err(VacancyError::store());
    }
    open_existing_inspection_ledger(root, leaf, true)
}

#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
fn open_existing_inspection_ledger(
    root: &Path,
    leaf: &'static str,
    writable: bool,
) -> Result<Option<BoundDatabase>, VacancyError> {
    let guard = INSPECTION_CUSTODY_LOCK
        .try_lock()
        .map_err(|_| VacancyError::store())?;
    let bound = open_guarded(root, leaf, writable, false, None, None, guard)?;
    if let Some(bound) = &bound {
        bound.db.pragma_update(None, "trusted_schema", "OFF")?;
        bound.recheck()?;
    }
    Ok(bound)
}

fn connect_bound(
    root: &Path,
    leaf: &'static str,
    writable: bool,
    allow_empty: bool,
    claimed: Option<((u64, u64), Witness)>,
    guard: MutexGuard<'static, ()>,
    #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
    original: Option<&std::fs::File>,
) -> Result<BoundDatabase, VacancyError> {
    let path = root.join(leaf);
    let witness = StoreFile::bind(root, leaf, true).map_err(|_| VacancyError::store())?;
    if let Some((expected, saved_here)) = claimed {
        let found = witness.witness().map_err(|_| VacancyError::store())?;
        if found.0 != expected || found != saved_here {
            return Err(VacancyError::store());
        }
    }
    #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
    if let Some(first) = original {
        check_read_snapshot(&witness, root, leaf)?;
        if !witness
            .matches_handle(first)
            .map_err(|_| VacancyError::store())?
            || first.metadata().map_err(|_| VacancyError::store())?.len() != 0
        {
            return Err(VacancyError::store());
        }
    }
    #[cfg(not(unix))]
    witness
        .rollback_header(allow_empty)
        .map_err(|_| VacancyError::store())?;
    let flags = if writable {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(&path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    #[cfg(unix)]
    witness
        .rollback_header(&db, allow_empty)
        .map_err(|_| VacancyError::store())?;
    witness.recheck().map_err(|_| VacancyError::store())?;
    db.busy_timeout(std::time::Duration::from_millis(500))?;
    #[cfg(all(test, target_os = "linux"))]
    if leaf == "campaign-reviewed-materials.sqlite3" && writable {
        crate::campaign_materials::draft_order::tests::pause_at(
            root,
            "before-original-journal-mode",
        );
    }
    let journal: String = db.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    if !journal.eq_ignore_ascii_case("delete") {
        return Err(VacancyError::store());
    }
    if writable {
        save_durably(&db, "main")?;
        if leaf == crate::campaign_materials::FILE {
            overwrite_deleted_data(&db)?;
        }
    } else {
        db.pragma_update(None, "query_only", "ON")?;
    }
    Ok(BoundDatabase {
        db,
        witness,
        root: root.to_owned(),
        leaf,
        _lock: guard,
    })
}

/// A deleted photo must not stay readable in the free pages of the store.
fn overwrite_deleted_data(db: &Connection) -> Result<(), VacancyError> {
    db.pragma_update(None, "secure_delete", "ON")?;
    let set: i64 = db.query_row("PRAGMA secure_delete", [], |row| row.get(0))?;
    // SQLite ignores a setting which it cannot make.
    if set == 1 {
        Ok(())
    } else {
        Err(VacancyError::store())
    }
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use std::{process::Command, time::Duration};

    const CHILD_PATH: &str = "KAREERO_DOCUMENT_LOCK_TEST_PATH";
    const CHILD_EXPECT: &str = "KAREERO_DOCUMENT_LOCK_TEST_EXPECT";

    /// Each case owns one fresh process. Keep that case's threads and real
    /// SQLite writers together while unrelated roots use their own mutexes.
    #[cfg(target_os = "linux")]
    pub(crate) mod reservation_probe {
        use std::{
            cell::Cell,
            process::{Command, Output},
        };

        const CHILD: &str = "KAREERO_TEST_CV_RESERVATION";
        thread_local! { static OBSERVE: Cell<bool> = const { Cell::new(false) }; }

        pub(crate) fn record(step: &str) {
            println!("Reservation probe: {step}");
        }

        // A refusal before a deliberately corrupted value or held writer
        // is not evidence that the corresponding guard was exercised.
        pub(crate) fn observing<T>(request: impl FnOnce() -> T) -> T {
            assert!(!OBSERVE.replace(true));
            let result = request();
            OBSERVE.set(false);
            result
        }

        pub(crate) fn observed(step: &str) {
            if OBSERVE.get() {
                record(step);
            }
        }

        fn run(selector: &str) -> Output {
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    selector,
                    "--test-threads=1",
                    "--show-output",
                    "--format",
                    "pretty",
                    "--color",
                    "never",
                ])
                .env_remove("RUST_TEST_NOCAPTURE")
                .env(CHILD, selector)
                .output()
                .unwrap()
        }

        fn verified(success: bool, stdout: &str, case: &str, steps: &[&str]) -> bool {
            let passed = format!("test {case} ... ok");
            let complete = format!("Reservation complete: {case}");
            let mut evidence = stdout.lines().filter(|line| {
                line.starts_with("running ")
                    || (line.starts_with("test ") && !line.starts_with("test result:"))
                    || line.starts_with("Independent writer ")
                    || line.starts_with("Reservation probe:")
                    || line.starts_with("Reservation complete:")
            });
            if !success
                || evidence.next() != Some("running 1 test")
                || evidence.next() != Some(passed.as_str())
            {
                return false;
            }
            for &step in steps {
                let Some(line) = evidence.next() else {
                    return false;
                };
                if matches!(step, "blocked" | "released") {
                    let Some((pid, result)) = line
                        .strip_prefix("Independent writer ")
                        .and_then(|s| s.split_once(" observed "))
                    else {
                        return false;
                    };
                    if !pid.parse::<u32>().is_ok_and(|id| id > 0) || result != step {
                        return false;
                    }
                } else if line.strip_prefix("Reservation probe: ") != Some(step) {
                    return false;
                }
            }
            evidence.next() == Some(complete.as_str()) && evidence.next().is_none()
        }

        pub(crate) fn isolated(case: &str, steps: &[&str], exercise: fn()) {
            if let Some(child) = std::env::var_os(CHILD) {
                assert_eq!(child, case);
                exercise();
                println!("Reservation complete: {case}");
                return;
            }
            let output = run(case);
            let stdout = String::from_utf8(output.stdout).unwrap();
            assert!(
                verified(output.status.success(), &stdout, case, steps),
                "Reservation probe for {case} failed: {stdout}{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }

        #[test]
        fn verifies_one_completed_reservation_test() {
            let case = "career_document_db::tests::original_admission_has_bounded_existing_only_access_to_both_store_locks";
            let empty = run(&format!("{case}_missing"));
            assert!(empty.status.success());
            let empty = String::from_utf8(empty.stdout).unwrap();
            assert!(empty.lines().any(|line| line == "running 0 tests"));
            assert!(!verified(true, &empty, case, &[]));

            let complete = format!("Reservation complete: {case}");
            let result = format!(
                "running 1 test\ntest {case} ... ok\nIndependent writer 1 observed blocked\n\
                 Independent writer 2 observed blocked\nIndependent writer 3 observed released\n{complete}\n"
            );
            let writers = ["blocked", "blocked", "released"];
            assert!(verified(true, &result, case, &writers));
            assert!(!verified(false, &result, case, &writers));
            for invalid in [
                result.replace(case, &format!("{case}_other")),
                result.replace("running 1 test", "running 11 tests"),
                result.replace("released", "blocked"),
                result.replace("Independent writer 1 observed ", "Reservation probe: "),
                result.replace("Independent writer 3 ", "Independent writer 0 "),
                result.replace(&complete, ""),
                result.replace(&complete, &format!("{complete} incomplete")),
                result.replace(&complete, &format!("Reservation probe: {complete}")),
                format!("{result}{complete}\n"),
            ] {
                assert!(!verified(true, &invalid, case, &writers));
            }

            // Even a passing child and exact completion cannot substitute
            // an earlier check for the specific intended refusal.
            let steps = ["token", "borrowed snapshot", "refused"];
            let reports = format!(
                "running 1 test\ntest {case} ... ok\nReservation probe: token\n\
                 Reservation probe: borrowed snapshot\nReservation probe: refused\n{complete}\n"
            );
            assert!(verified(true, &reports, case, &steps));
            for invalid in [
                reports.replace("Reservation probe: borrowed snapshot\n", ""),
                reports.replace("borrowed snapshot", "identity refused"),
                reports.replace("borrowed snapshot", "refused"),
                reports.replace(&complete, &format!("{complete}_other")),
            ] {
                assert!(!verified(true, &invalid, case, &steps));
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn original_admission_has_bounded_existing_only_access_to_both_store_locks() {
        reservation_probe::isolated(
            concat!(
                "career_document_db::tests::",
                "original_admission_has_bounded_existing_only_access_to_both_store_locks"
            ),
            &[
                "materials.sqlite3",
                "absent",
                "first refusal",
                "unchanged after reopen",
                "custody.sqlite3",
                "absent",
                "first refusal",
                "unchanged after reopen",
            ],
            check_both_store_locks,
        );
    }

    #[cfg(target_os = "linux")]
    fn check_both_store_locks() {
        use reservation_probe::record;
        for leaf in ["materials.sqlite3", "custody.sqlite3"] {
            record(leaf);
            let dir = tempfile::tempdir().unwrap();
            let requested = || {
                if leaf == "materials.sqlite3" {
                    StoreKind::Materials
                } else {
                    StoreKind::InspectionCustody
                }
            };
            assert!(
                open_for_reservation(dir.path(), leaf, requested())
                    .unwrap()
                    .is_none()
            );
            assert!(!dir.path().join(leaf).exists());
            record("absent");
            let bound = open(dir.path(), leaf, true, requested()).unwrap().unwrap();
            bound
                .db
                .execute_batch("CREATE TABLE fixture(value INTEGER)")
                .unwrap();
            let original = std::fs::read(dir.path().join(leaf)).unwrap();
            let (send, receive) = std::sync::mpsc::channel();
            let refused = std::thread::scope(|scope| {
                scope.spawn(|| {
                    let result = open_for_reservation(dir.path(), leaf, requested());
                    send.send(result.is_err()).unwrap();
                });
                let outcome = receive.recv_timeout(Duration::from_secs(4));
                drop(bound);
                outcome
            });
            assert_eq!(refused, Ok(true));
            record("first refusal");
            let reopened = open_for_reservation(dir.path(), leaf, requested())
                .unwrap()
                .unwrap();
            reopened.recheck().unwrap();
            drop(reopened);
            assert_eq!(std::fs::read(dir.path().join(leaf)).unwrap(), original);
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
            record("unchanged after reopen");
        }

        // This is the live passage writer's mutex and existing-only opener.
        const LEAF: &str = "saved-cv-inspection-custody.sqlite3";
        let dir = tempfile::tempdir().unwrap();
        let writer = || open_inspection_custody_write(dir.path(), LEAF);
        assert!(writer().unwrap().is_none());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        assert!(open_inspection_custody_write(dir.path(), "materials.sqlite3").is_err());
        let database = open(dir.path(), LEAF, true, StoreKind::InspectionCustody)
            .unwrap()
            .unwrap();
        database
            .db
            .execute_batch("CREATE TABLE fixture(value INTEGER)")
            .unwrap();
        assert!(writer().is_err());
        drop(database);
        let before = std::fs::read(dir.path().join(LEAF)).unwrap();
        let ledger = writer().unwrap().unwrap();
        assert!(original_handle(&ledger.db));
        assert_eq!(
            ledger
                .db
                .query_row("PRAGMA trusted_schema", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert!(open_inspection_custody_read(dir.path(), LEAF).is_err());
        ledger.recheck().unwrap();
        drop(ledger);
        let journal = dir.path().join(format!("{LEAF}-journal"));
        std::fs::write(&journal, b"unresolved").unwrap();
        assert!(writer().is_err());
        assert_eq!(std::fs::read(&journal).unwrap(), b"unresolved");
        assert_eq!(std::fs::read(dir.path().join(LEAF)).unwrap(), before);
    }

    /// The child attempts an immediate transaction and rolls it back if it can acquire the writer.
    pub(crate) fn assert_writer_reservation(path: &Path, reserved: bool) {
        let expected = if reserved { "blocked" } else { "released" };
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "career_document_db::tests::custody_checks_preserve_sqlite_write_lock_across_processes",
                "--nocapture",
            ])
            .env(CHILD_PATH, path)
            .env(CHILD_EXPECT, expected)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "child test failed: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("1 passed"), "child test did not run");
        let observation = stdout
            .lines()
            .find_map(|line| line.split_once("Independent writer "))
            .unwrap();
        println!("Independent writer {}", observation.1);
    }

    // The child is a separate process: POSIX record locks belong to processes,
    // so two SQLite connections in this test process cannot demonstrate this.
    #[test]
    fn custody_checks_preserve_sqlite_write_lock_across_processes() {
        if let Some(path) = std::env::var_os(CHILD_PATH) {
            let db = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )
            .unwrap();
            db.busy_timeout(Duration::ZERO).unwrap();
            let result = db.execute_batch("BEGIN IMMEDIATE; ROLLBACK;");
            let expected = std::env::var(CHILD_EXPECT).unwrap();
            match expected.as_str() {
                "blocked" => assert!(
                    matches!(result, Err(rusqlite::Error::SqliteFailure(ref e, _)) if e.code == rusqlite::ErrorCode::DatabaseBusy)
                ),
                "released" => result.unwrap(),
                _ => panic!("invalid child expectation"),
            }
            println!(
                "Independent writer {} observed {expected}",
                std::process::id()
            );
            return;
        }

        for (leaf, kind) in [
            ("career-documents.sqlite3", StoreKind::Documents),
            ("history-mapping-drafts.sqlite3", StoreKind::History),
            ("campaign-document-packets.sqlite3", StoreKind::Packet),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let bound = open(dir.path(), leaf, true, kind).unwrap().unwrap();
            bound
                .db
                .execute_batch("CREATE TABLE fixture(value INTEGER)")
                .unwrap();
            bound
                .db
                .execute_batch("BEGIN IMMEDIATE; INSERT INTO fixture VALUES (1)")
                .unwrap();
            for _ in 0..3 {
                check_binding(&bound.witness, &bound.root, bound.leaf).unwrap();
                StoreFile::bind(dir.path(), leaf, true)
                    .unwrap()
                    .recheck()
                    .unwrap();
            }
            assert_writer_reservation(&dir.path().join(leaf), true);
            bound.db.execute_batch("ROLLBACK").unwrap();
            bound.recheck().unwrap();
            assert_writer_reservation(&dir.path().join(leaf), false);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn independent_close_is_a_lock_loss_negative_control() {
        // The child's failed acquisition verifies that this exact SQLite VFS
        // uses process-scoped advisory locks before demonstrating the hazard.
        let dir = tempfile::tempdir().unwrap();
        let leaf = "career-documents.sqlite3";
        let bound = open(dir.path(), leaf, true, StoreKind::Documents)
            .unwrap()
            .unwrap();
        bound
            .db
            .execute_batch("CREATE TABLE fixture(value INTEGER)")
            .unwrap();
        bound.db.execute_batch("BEGIN IMMEDIATE").unwrap();
        // Run the same child probe used by the positive test. Its own test
        // assertion ensures an accidentally filtered child cannot pass.
        let probe = |expect: &str| {
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "career_document_db::tests::custody_checks_preserve_sqlite_write_lock_across_processes",
                    "--nocapture",
                ])
                .env("KAREERO_DOCUMENT_LOCK_TEST_PATH", dir.path().join(leaf))
                .env("KAREERO_DOCUMENT_LOCK_TEST_EXPECT", expect)
                .output()
                .unwrap();
            assert!(output.status.success());
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        };
        probe("blocked");
        drop(std::fs::File::open(dir.path().join(leaf)).unwrap());
        probe("released");
        bound.db.execute_batch("ROLLBACK").unwrap();
    }
}
