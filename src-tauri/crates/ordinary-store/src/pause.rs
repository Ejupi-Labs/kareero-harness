//! A pass-through SQLite VFS that holds one store's save at a chosen point, so
//! that the public save itself is what another process kills.

use rusqlite::ffi;
use std::{
    ffi::{CStr, c_char, c_int},
    path::{Path, PathBuf},
    sync::{
        Mutex, Once, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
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

/// Where in the first save of a store a process is held.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    /// The file has been created and opened; nothing is written to it.
    Created,
    /// As [`Cut::Journal`].
    JournalUnsynced,
    /// The journal is synced and no page is written to the store.
    JournalSynced,
    /// As [`Cut::Pages`].
    PagesWritten,
    /// The new store is complete under its temporary name.
    BeforePublication,
    /// The new store has its own name, or found it taken.
    Published,
}
impl Stop {
    pub const ALL: [Self; 6] = [
        Self::Created,
        Self::JournalUnsynced,
        Self::JournalSynced,
        Self::PagesWritten,
        Self::BeforePublication,
        Self::Published,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::JournalUnsynced => "journal-unsynced",
            Self::JournalSynced => "journal-synced",
            Self::PagesWritten => "pages-written",
            Self::BeforePublication => "before-publication",
            Self::Published => "published",
        }
    }
}

struct Target {
    name: String,
    /// Hold every file whose name starts with this one, for a temporary name.
    prefix: bool,
    stop: Stop,
    signal: PathBuf,
    /// Syncs to let through first, so that a later save of the same file is held.
    skip: AtomicUsize,
}
impl Target {
    fn journal(&self) -> bool {
        self.stop == Stop::JournalUnsynced
    }
    fn matches(&self, path: &Path) -> bool {
        let Some(found) = path.file_name().and_then(|name| name.to_str()) else {
            return false;
        };
        if !self.prefix {
            return found == self.name;
        }
        found.starts_with(&self.name) && found.ends_with("-journal") == self.journal()
    }
}
static TARGET: OnceLock<Target> = OnceLock::new();
static BASE: OnceLock<usize> = OnceLock::new();

/// Only connections opened after this call are held.
pub fn arm(leaf: &str, cut: Cut, signal: &Path) {
    arm_after(0, leaf, cut, signal);
}

/// Hold the sync which follows the first `skip` of them.
pub fn arm_after(skip: usize, leaf: &str, cut: Cut, signal: &Path) {
    let stop = match cut {
        Cut::Journal => Stop::JournalUnsynced,
        Cut::Pages => Stop::PagesWritten,
    };
    hold(skip, leaf, false, stop, signal);
}

/// Hold the first save of the store `leaf` at `stop`. A leaf which ends in `*`
/// stands for every name which starts like it, as a temporary one does. A held
/// process goes on only when the signal file's name with `go` as its extension
/// appears, which `BeforePublication` and `Published` honour.
pub fn arm_stop(leaf: &str, stop: Stop, signal: &Path) {
    match leaf.strip_suffix('*') {
        Some(prefix) => hold(0, prefix, true, stop, signal),
        None => hold(0, leaf, false, stop, signal),
    }
}

/// As [`arm_stop`], but hold the save which follows the first `skip` of them,
/// for [`Stop::JournalSynced`] and [`Stop::PagesWritten`].
pub fn arm_stop_after(skip: usize, leaf: &str, stop: Stop, signal: &Path) {
    hold(skip, leaf, false, stop, signal);
}

fn hold(skip: usize, leaf: &str, prefix: bool, stop: Stop, signal: &Path) {
    let name = if stop == Stop::JournalUnsynced && !prefix {
        format!("{leaf}-journal")
    } else {
        leaf.to_owned()
    };
    let target = Target {
        name,
        prefix,
        stop,
        signal: signal.to_owned(),
        skip: AtomicUsize::new(skip),
    };
    assert!(TARGET.set(target).is_ok(), "one pause per process");
    if !matches!(stop, Stop::BeforePublication | Stop::Published) {
        install(open, None);
    }
}

/// Wait here if this is the armed point of publication.
pub(crate) fn reached(stop: Stop) {
    let Some(target) = TARGET.get().filter(|target| target.stop == stop) else {
        return;
    };
    std::fs::write(&target.signal, b"paused").unwrap();
    let go = target.signal.with_extension("go");
    while !go.exists() {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

thread_local! {
    static REFUSE_RENAME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static MEANWHILE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    static AFTERWARDS: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `action` once, on this thread, in the middle of the next look at a store
/// or end of a stopped save: after the store file was examined and before its
/// journal is. It stands for what another process does meanwhile.
pub fn during_the_next_look(action: impl FnOnce() + 'static) {
    MEANWHILE.set(Some(Box::new(action)));
}

pub(crate) fn looking() {
    if let Some(action) = MEANWHILE.take() {
        action();
    }
}

/// Run `action` once, on this thread, after the next look or end of a stopped
/// save has judged the files and before it compares them with what they were.
pub fn after_the_next_look(action: impl FnOnce() + 'static) {
    AFTERWARDS.set(Some(Box::new(action)));
}

pub(crate) fn looked() {
    if let Some(action) = AFTERWARDS.take() {
        action();
    }
}

/// The names whose folder sync fails once, after something is renamed to them.
static FAILING_RENAMES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// The next durable rename to `path`, on any thread, renames and then reports
/// that the folder could not be synced.
pub fn fail_the_folder_sync_after_renaming(path: &Path) {
    FAILING_RENAMES.lock().unwrap().push(path.to_owned());
}

pub(crate) fn folder_sync_after_renaming(path: &Path) -> std::io::Result<()> {
    let mut failing = FAILING_RENAMES.lock().unwrap();
    match failing.iter().position(|name| name == path) {
        Some(at) => {
            failing.remove(at);
            Err(std::io::Error::other("the folder was not synced"))
        }
        None => Ok(()),
    }
}

type Then = Box<dyn FnOnce() + Send>;
/// The journals whose removal is reported as failed once, and what then happens.
/// Nothing to do then lets that removal through.
static FAILING_REMOVALS: Mutex<Vec<(PathBuf, Option<Then>)>> = Mutex::new(Vec::new());
static REMOVING_BASE: AtomicUsize = AtomicUsize::new(0);

/// The next removal of the journal at `journal` by a connection opened after
/// this call removes it, runs `then` and reports that the folder could not be
/// synced, as a save does whose last sync fails.
pub fn fail_the_folder_sync_after_removing(journal: &Path, then: impl FnOnce() + Send + 'static) {
    fail_a_later_folder_sync_after_removing(0, journal, then);
}

/// As [`fail_the_folder_sync_after_removing`], after `skip` removals which
/// succeed.
pub fn fail_a_later_folder_sync_after_removing(
    skip: usize,
    journal: &Path,
    then: impl FnOnce() + Send + 'static,
) {
    let mut failing = FAILING_REMOVALS.lock().unwrap();
    for _ in 0..skip {
        failing.push((last_two_names(journal), None));
    }
    failing.push((last_two_names(journal), Some(Box::new(then))));
    drop(failing);
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        // SAFETY: as in `install` below; the other calls stay those of the default.
        unsafe {
            let base = ffi::sqlite3_vfs_find(std::ptr::null());
            assert!(!base.is_null());
            // Known before any connection can reach the new call.
            REMOVING_BASE.store(base as usize, Ordering::SeqCst);
            let mut shim = Box::new(*base);
            shim.pNext = std::ptr::null_mut();
            shim.zName = c"failing-folder-sync".as_ptr();
            shim.xDelete = Some(failing_delete);
            assert_eq!(
                ffi::sqlite3_vfs_register(Box::leak(shim), 1),
                ffi::SQLITE_OK
            );
        }
    });
}

/// The folder and the file name, which stay the same when SQLite resolves links.
fn last_two_names(path: &Path) -> PathBuf {
    let mut names: Vec<_> = path.components().rev().take(2).collect();
    names.reverse();
    names.into_iter().collect()
}

unsafe extern "C" fn failing_delete(
    _shim: *mut ffi::sqlite3_vfs,
    name: *const c_char,
    sync_directory: c_int,
) -> c_int {
    // SAFETY: SQLite passes the arguments it would pass the default VFS.
    unsafe {
        let base = REMOVING_BASE.load(Ordering::SeqCst) as *mut ffi::sqlite3_vfs;
        let rc = (*base).xDelete.unwrap()(base, name, sync_directory);
        if rc != ffi::SQLITE_OK || name.is_null() {
            return rc;
        }
        let removed = last_two_names(Path::new(CStr::from_ptr(name).to_string_lossy().as_ref()));
        let then = {
            let mut failing = FAILING_REMOVALS.lock().unwrap();
            let at = failing.iter().position(|(journal, _)| *journal == removed);
            at.and_then(|at| failing.remove(at).1)
        };
        match then {
            Some(then) => {
                then();
                ffi::SQLITE_IOERR_DIR_FSYNC
            }
            None => rc,
        }
    }
}

/// On this thread, answer like a file system which cannot rename without
/// replacing.
pub fn refuse_exclusive_rename() {
    REFUSE_RENAME.set(true);
}

pub(crate) fn rename_refused() -> bool {
    REFUSE_RENAME.get()
}

type XOpen = unsafe extern "C" fn(
    *mut ffi::sqlite3_vfs,
    *const c_char,
    *mut ffi::sqlite3_file,
    c_int,
    *mut c_int,
) -> c_int;
type XDelete = unsafe extern "C" fn(*mut ffi::sqlite3_vfs, *const c_char, c_int) -> c_int;
type XWrite = unsafe extern "C" fn(
    *mut ffi::sqlite3_file,
    *const std::ffi::c_void,
    c_int,
    ffi::sqlite3_int64,
) -> c_int;
/// The write of the default VFS, for the saves which are let through.
static BASE_WRITE: OnceLock<XWrite> = OnceLock::new();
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
        let kind = if target.journal() {
            ffi::SQLITE_OPEN_MAIN_JOURNAL
        } else {
            ffi::SQLITE_OPEN_MAIN_DB
        };
        if rc != ffi::SQLITE_OK || name.is_null() || flags & kind == 0 || (*file).pMethods.is_null()
        {
            return rc;
        }
        let path = CStr::from_ptr(name).to_string_lossy();
        if target.matches(Path::new(path.as_ref())) {
            if target.stop == Stop::Created {
                wait_to_be_killed();
            }
            let mut methods = Box::new(*(*file).pMethods);
            if target.stop == Stop::JournalSynced {
                // SQLite syncs the journal before the first page of the store,
                // and the store once at the end of each save.
                BASE_WRITE.get_or_init(|| methods.xWrite.unwrap());
                methods.xWrite = Some(write);
                if target.skip.load(Ordering::SeqCst) > 0 {
                    methods.xSync = Some(sync);
                }
            } else {
                methods.xSync = Some(sync);
            }
            (*file).pMethods = Box::leak(methods);
        }
        rc
    }
}

unsafe extern "C" fn write(
    file: *mut ffi::sqlite3_file,
    buffer: *const std::ffi::c_void,
    length: c_int,
    offset: ffi::sqlite3_int64,
) -> c_int {
    if TARGET.get().unwrap().skip.load(Ordering::SeqCst) > 0 {
        // SAFETY: the arguments SQLite passed, to the write they were meant for.
        return unsafe { BASE_WRITE.get().unwrap()(file, buffer, length, offset) };
    }
    wait_to_be_killed()
}

fn wait_to_be_killed() -> ! {
    std::fs::write(&TARGET.get().unwrap().signal, b"paused").unwrap();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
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
    wait_to_be_killed()
}

/// The store file whose next sync fails, and whether it has failed.
static REFUSING: OnceLock<String> = OnceLock::new();
static REFUSED: AtomicBool = AtomicBool::new(false);

/// The next sync of the store `leaf` by a connection opened after this call
/// fails once, as on a disk which cannot keep what was written. SQLite refuses
/// the save after the pages were written, and rolls it back.
pub fn refuse_the_next_sync(leaf: &str) {
    assert!(
        REFUSING.set(leaf.to_owned()).is_ok(),
        "one refusal per process"
    );
    install(refusing_open, None);
}

unsafe extern "C" fn refusing_open(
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
        if rc == ffi::SQLITE_OK
            && !name.is_null()
            && flags & ffi::SQLITE_OPEN_MAIN_DB != 0
            && !(*file).pMethods.is_null()
            && Path::new(CStr::from_ptr(name).to_string_lossy().as_ref())
                .file_name()
                .and_then(|found| found.to_str())
                == REFUSING.get().map(String::as_str)
        {
            let mut methods = Box::new(*(*file).pMethods);
            BASE_SYNC.get_or_init(|| methods.xSync.unwrap());
            methods.xSync = Some(refusing_sync);
            (*file).pMethods = Box::leak(methods);
        }
        rc
    }
}

unsafe extern "C" fn refusing_sync(file: *mut ffi::sqlite3_file, flags: c_int) -> c_int {
    if !REFUSED.swap(true, Ordering::SeqCst) {
        return ffi::SQLITE_IOERR_FSYNC;
    }
    // SAFETY: the file is the one the saved method was taken from.
    unsafe { BASE_SYNC.get().unwrap()(file, flags) }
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
