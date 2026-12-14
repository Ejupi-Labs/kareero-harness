#[cfg(target_os = "linux")]
pub(crate) mod linux;

use crate::AccessError;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

const UNAVAILABLE: AccessError = AccessError::LocalStateUnavailable;

pub(crate) fn path(profile: &Path) -> PathBuf {
    profile
        .join("swiss-listing-access")
        .join("request-budget.sqlite3")
}

#[cfg(unix)]
fn identity(path: &Path, directory: bool, private: bool) -> Result<[u8; 16], AccessError> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::symlink_metadata(path).map_err(|_| UNAVAILABLE)?;
    if (directory && !m.is_dir())
        || (!directory && (!m.is_file() || m.nlink() != 1))
        || m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & if private { 0o077 } else { 0o022 } != 0
    {
        return Err(UNAVAILABLE);
    }
    let mut id = [0; 16];
    id[..8].copy_from_slice(&m.dev().to_be_bytes());
    id[8..].copy_from_slice(&m.ino().to_be_bytes());
    Ok(id)
}

#[cfg(windows)]
fn identity(path: &Path, directory: bool, _: bool) -> Result<[u8; 16], AccessError> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_TYPE_DISK,
        GetFileInformationByHandle, GetFileType,
    };
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| UNAVAILABLE)?;
    let handle = file.as_raw_handle();
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The local handle pins the inspected filesystem object until both calls finish.
    let ok = unsafe {
        GetFileType(handle) == FILE_TYPE_DISK && GetFileInformationByHandle(handle, &mut info) != 0
    };
    if !ok
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && info.nNumberOfLinks != 1)
    {
        return Err(UNAVAILABLE);
    }
    let mut id = [0; 16];
    id[4..8].copy_from_slice(&info.dwVolumeSerialNumber.to_be_bytes());
    id[8..12].copy_from_slice(&info.nFileIndexHigh.to_be_bytes());
    id[12..].copy_from_slice(&info.nFileIndexLow.to_be_bytes());
    Ok(id)
}

#[cfg(windows)]
pub(crate) mod windows;

/// On Windows the guard pins the actual app-local ancestry and joins SQLite's live
/// handles. Unix retains the budget's existing owner, permission and identity checks.
pub(crate) struct OperationCustody {
    #[cfg(windows)]
    private: Option<windows::Custody>,
}
impl OperationCustody {
    pub(crate) fn begin(
        db: &rusqlite::Connection,
        profile: &Path,
        retained: bool,
        fresh: bool,
    ) -> Result<Self, AccessError> {
        #[cfg(windows)]
        {
            let raw = unsafe { db.handle() };
            let private = if retained || !windows::ordinary_version(raw, fresh)? {
                let guard = windows::Custody::inspect(profile)?;
                guard.verify(raw, false)?;
                Some(guard)
            } else {
                None
            };
            Ok(Self { private })
        }
        #[cfg(unix)]
        {
            let _ = (db, profile, retained, fresh);
            Ok(Self {})
        }
    }
    pub(crate) fn require_private(&self) -> Result<(), AccessError> {
        #[cfg(windows)]
        if self.private.is_none() {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
    pub(crate) fn verify(
        &self,
        db: &rusqlite::Connection,
        written: bool,
    ) -> Result<(), AccessError> {
        #[cfg(windows)]
        if let Some(guard) = &self.private {
            guard.verify(unsafe { db.handle() }, written)?;
        }
        #[cfg(unix)]
        let _ = (db, written);
        Ok(())
    }
}

/// Retained budget mutations require the qualified platform custody.
pub(crate) fn require_retention_custody() -> Result<(), AccessError> {
    if cfg!(target_os = "linux") {
        Ok(())
    } else {
        Err(UNAVAILABLE)
    }
}

/// No supported target can bind DELETE-mode journal finalization through commit.
pub(crate) fn require_guarded_journal_writer() -> Result<(), AccessError> {
    Err(UNAVAILABLE)
}

pub(crate) fn profile_identity(profile: &Path) -> Result<[u8; 16], AccessError> {
    identity(profile, true, false)
}

/// Absence is established only by a missing provider directory under the real profile.
/// A surviving directory with a missing ledger cannot establish a fresh budget.
pub(crate) fn binding(profile: &Path) -> Result<Option<[u8; 32]>, AccessError> {
    let root = identity(profile, true, false)?;
    let directory = profile.join("swiss-listing-access");
    if let Err(e) = fs::symlink_metadata(&directory) {
        return if e.kind() == ErrorKind::NotFound {
            Ok(None)
        } else {
            Err(UNAVAILABLE)
        };
    }
    let dir = identity(&directory, true, true)?;
    let file = identity(&path(profile), false, true)?;
    for suffix in ["-wal", "-shm", "-journal"] {
        let side = directory.join(format!("request-budget.sqlite3{suffix}"));
        match fs::symlink_metadata(&side) {
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Ok(_) if suffix == "-journal" => {
                identity(&side, false, true)?;
            }
            _ => return Err(UNAVAILABLE),
        }
    }
    Ok(Some(
        Sha256::new()
            .chain_update(root)
            .chain_update(dir)
            .chain_update(file)
            .finalize()
            .into(),
    ))
}
