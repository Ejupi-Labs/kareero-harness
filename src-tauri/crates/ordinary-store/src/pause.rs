//! A pass-through SQLite VFS that holds one store's save at a chosen sync, so
//! that the public save itself is what another process kills.

use rusqlite::ffi;
use std::{
    ffi::{CStr, c_char, c_int},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

/// Where in a save a process is held.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cut {
    /// The journal has been written and not yet synced; the store is untouched.
    Journal,
    /// The journal is synced and the pages are in the store; the save is not finished.
    Pages,
}
impl Cut {
    pub const BOTH: [Self; 2] = [Self::Journal, Self::Pages];
    pub fn name(self) -> &'static str {
        match self {
            Self::Journal => "journal",
            Self::Pages => "pages",
        }
    }
}

struct Target {
    name: String,
    journal: bool,
    signal: PathBuf,
    /// Syncs to let through first, so that a later save of the same file is held.
    skip: AtomicUsize,
}
static TARGET: OnceLock<Target> = OnceLock::new();
static BASE: OnceLock<usize> = OnceLock::new();

/// Only connections opened after this call are held.
pub fn arm(leaf: &str, cut: Cut, signal: &Path) {
    arm_after(0, leaf, cut, signal);
}

/// Hold the sync which follows the first `skip` of them.
pub fn arm_after(skip: usize, leaf: &str, cut: Cut, signal: &Path) {
    let journal = cut == Cut::Journal;
    let name = if journal {
        format!("{leaf}-journal")
    } else {
        leaf.to_owned()
    };
    let target = Target {
        name,
        journal,
        signal: signal.to_owned(),
        skip: AtomicUsize::new(skip),
    };
    assert!(TARGET.set(target).is_ok(), "one pause per process");
    install(open, None);
}

type XOpen = unsafe extern "C" fn(
    *mut ffi::sqlite3_vfs,
    *const c_char,
    *mut ffi::sqlite3_file,
    c_int,
    *mut c_int,
) -> c_int;
type XDelete = unsafe extern "C" fn(*mut ffi::sqlite3_vfs, *const c_char, c_int) -> c_int;
type XSync = unsafe extern "C" fn(*mut ffi::sqlite3_file, c_int) -> c_int;

/// Make a copy of the default VFS with these calls the default one.
fn install(open: XOpen, delete: Option<XDelete>) {
    // SAFETY: the default VFS is a static SQLite object. The copy is leaked, so
    // it outlives every connection of this short-lived test process.
    unsafe {
        let base = ffi::sqlite3_vfs_find(std::ptr::null());
        assert!(!base.is_null());
        BASE.set(base as usize).unwrap();
        let mut shim = Box::new(*base);
        shim.pNext = std::ptr::null_mut();
        shim.zName = c"pausing-save".as_ptr();
        shim.xOpen = Some(open);
        if delete.is_some() {
            shim.xDelete = delete;
        }
        assert_eq!(
            ffi::sqlite3_vfs_register(Box::leak(shim), 1),
            ffi::SQLITE_OK
        );
    }
}

unsafe extern "C" fn open(
    _shim: *mut ffi::sqlite3_vfs,
    name: *const c_char,
    file: *mut ffi::sqlite3_file,
    flags: c_int,
    out_flags: *mut c_int,
) -> c_int {
    // SAFETY: SQLite passes the arguments it would pass the default VFS, and
    // the file it fills keeps its own methods apart from the sync below.
    unsafe {
        let base = *BASE.get().unwrap() as *mut ffi::sqlite3_vfs;
        let rc = (*base).xOpen.unwrap()(base, name, file, flags, out_flags);
        let target = TARGET.get().unwrap();
        let kind = if target.journal {
            ffi::SQLITE_OPEN_MAIN_JOURNAL
        } else {
            ffi::SQLITE_OPEN_MAIN_DB
        };
        if rc != ffi::SQLITE_OK || name.is_null() || flags & kind == 0 || (*file).pMethods.is_null()
        {
            return rc;
        }
        let path = CStr::from_ptr(name).to_string_lossy();
        if Path::new(path.as_ref()).file_name() == Some(target.name.as_ref()) {
            let mut methods = Box::new(*(*file).pMethods);
            methods.xSync = Some(sync);
            (*file).pMethods = Box::leak(methods);
        }
        rc
    }
}

/// Say that the cut is reached and wait to be killed.
unsafe extern "C" fn sync(_file: *mut ffi::sqlite3_file, _flags: c_int) -> c_int {
    let skipped =
        TARGET
            .get()
            .unwrap()
            .skip
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            });
    if skipped.is_ok() {
        return ffi::SQLITE_OK;
    }
    std::fs::write(&TARGET.get().unwrap().signal, b"paused").unwrap();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

/// A disk which keeps a removed journal until a later journal of the same name
/// is synced, as one does when nothing flushes the removal before a power cut.
struct Removal {
    journal: PathBuf,
    removed: Mutex<Option<Vec<u8>>>,
}
static REMOVAL: OnceLock<Removal> = OnceLock::new();
static BASE_SYNC: OnceLock<XSync> = OnceLock::new();

/// Follow the removals of this store's journal. `cut_power` shows what the disk
/// could still hold.
pub fn watch_removals(root: &Path, leaf: &str) {
    let removal = Removal {
        journal: root.join(format!("{leaf}-journal")),
        removed: Mutex::new(None),
    };
    assert!(REMOVAL.set(removal).is_ok(), "one watch per process");
    install(watched_open, Some(watched_delete));
}

/// Put back a removal which nothing made durable, then wait to be killed.
pub fn cut_power(signal: &Path) -> ! {
    let removal = REMOVAL.get().unwrap();
    if let Some(journal) = removal.removed.lock().unwrap().take() {
        std::fs::write(&removal.journal, journal).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&removal.journal, std::fs::Permissions::from_mode(0o600))
                .unwrap();
        }
    }
    std::fs::write(signal, b"paused").unwrap();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

fn watched(name: *const c_char) -> bool {
    // SAFETY: SQLite passes a terminated path, or none.
    !name.is_null()
        && Path::new(unsafe { CStr::from_ptr(name) }.to_string_lossy().as_ref()).file_name()
            == REMOVAL.get().unwrap().journal.file_name()
}

unsafe extern "C" fn watched_open(
    _shim: *mut ffi::sqlite3_vfs,
    name: *const c_char,
    file: *mut ffi::sqlite3_file,
    flags: c_int,
    out_flags: *mut c_int,
) -> c_int {
    // SAFETY: as in `open` above.
    unsafe {
        let base = *BASE.get().unwrap() as *mut ffi::sqlite3_vfs;
        let rc = (*base).xOpen.unwrap()(base, name, file, flags, out_flags);
        if rc == ffi::SQLITE_OK && watched(name) && !(*file).pMethods.is_null() {
            let mut methods = Box::new(*(*file).pMethods);
            BASE_SYNC.get_or_init(|| methods.xSync.unwrap());
            methods.xSync = Some(watched_sync);
            (*file).pMethods = Box::leak(methods);
        }
        rc
    }
}

unsafe extern "C" fn watched_sync(file: *mut ffi::sqlite3_file, flags: c_int) -> c_int {
    // SAFETY: the file is the one the saved method was taken from.
    let rc = unsafe { BASE_SYNC.get().unwrap()(file, flags) };
    if rc == ffi::SQLITE_OK {
        REMOVAL.get().unwrap().removed.lock().unwrap().take();
    }
    rc
}

unsafe extern "C" fn watched_delete(
    _shim: *mut ffi::sqlite3_vfs,
    name: *const c_char,
    sync_directory: c_int,
) -> c_int {
    // SAFETY: SQLite passes the arguments it would pass the default VFS.
    unsafe {
        let base = *BASE.get().unwrap() as *mut ffi::sqlite3_vfs;
        if watched(name) {
            let removal = REMOVAL.get().unwrap();
            *removal.removed.lock().unwrap() = std::fs::read(&removal.journal).ok();
        }
        (*base).xDelete.unwrap()(base, name, sync_directory)
    }
}
