//! A pass-through SQLite VFS that holds one store's save at a chosen sync, so
//! that the public save itself is what another process kills.

use super::Cut;
use rusqlite::ffi;
use std::{
    ffi::{CStr, c_char, c_int},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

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
pub(crate) fn arm(leaf: &str, cut: Cut, signal: &Path) {
    arm_after(0, leaf, cut, signal);
}

/// Hold the sync which follows the first `skip` of them.
pub(crate) fn arm_after(skip: usize, leaf: &str, cut: Cut, signal: &Path) {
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
