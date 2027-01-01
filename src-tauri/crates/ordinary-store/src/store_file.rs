//! Bind the ordinary application-local directory and store leaf before SQLite opens it.
//! SQLite opens the pathname separately, so rechecks do not make a same-user swap atomic.
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
#[derive(Debug, Clone, Copy)]
pub struct FileError;

type Identity = (u64, u64);
pub type Witness = (Identity, Identity);
fn open_bound(path: &Path, directory: bool) -> Result<File, FileError> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(
            libc::O_NOFOLLOW | libc::O_NONBLOCK | if directory { libc::O_DIRECTORY } else { 0 },
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        options.custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT
                | if directory {
                    FILE_FLAG_BACKUP_SEMANTICS
                } else {
                    0
                },
        );
    }
    options.open(path).map_err(|_| FileError)
}
#[cfg(unix)]
fn identity(file: &File, directory: bool, private: bool) -> Result<Identity, FileError> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata().map_err(|_| FileError)?;
    if m.uid() != unsafe { libc::geteuid() }
        || if directory {
            !m.is_dir() || m.mode() & 0o022 != 0
        } else {
            !m.is_file() || m.nlink() != 1 || (private && m.mode() & 0o077 != 0)
        }
    {
        return Err(FileError);
    }
    Ok((m.dev(), m.ino()))
}
#[cfg(windows)]
fn identity(file: &File, directory: bool, _private: bool) -> Result<Identity, FileError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_TYPE_DISK,
        GetFileInformationByHandle, GetFileType,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let handle = file.as_raw_handle();
    // This verifies the opened handle; it does not authenticate SQLite's later separate open.
    let valid = unsafe {
        GetFileType(handle) == FILE_TYPE_DISK && GetFileInformationByHandle(handle, &mut info) != 0
    };
    let m = file.metadata().map_err(|_| FileError)?;
    if !valid
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || if directory {
            !m.is_dir()
        } else {
            !m.is_file() || info.nNumberOfLinks != 1
        }
    {
        return Err(FileError);
    }
    Ok((
        u64::from(info.dwVolumeSerialNumber),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}
/// Modes are not checked on Windows, so no folder is refused for them.
pub fn others_can_write(_: &Path) -> bool {
    false
}

pub fn directory_identity(path: &Path) -> Result<(u64, u64), FileError> {
    identity(&open_bound(path, true)?, true, false)
}

/// A missing directory can represent absence; linked or non-directory roots cannot.
pub fn directory_exists(path: &Path) -> Result<bool, FileError> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Ok(m) if m.is_dir() && !m.file_type().is_symlink() => {
            directory_identity(path)?;
            Ok(true)
        }
        _ => Err(FileError),
    }
}
/// Keep existing Materials writes available on platforms without a demonstrated
/// common writer gate. Such platforms cannot establish a fresh still-v1 inspection.
#[cfg(windows)]
pub struct ProfileLifecycle {
    root: PathBuf,
    directory: File,
}

#[cfg(windows)]
impl ProfileLifecycle {
    pub fn for_materials(root: &Path) -> Result<Self, FileError> {
        Ok(Self {
            root: root.into(),
            directory: open_bound(root, true)?,
        })
    }

    pub fn recheck(&self, expected: Identity) -> Result<(), FileError> {
        if identity(&self.directory, true, false)? != expected
            || identity(&open_bound(&self.root, true)?, true, false)? != expected
        {
            return Err(FileError);
        }
        Ok(())
    }
}

pub struct StoreFile {
    root: PathBuf,
    path: PathBuf,
    root_id: Identity,
    file_id: Identity,
    root_handle: File,
    file_handle: File,
    private: bool,
}
impl StoreFile {
    pub fn matches_handle(&self, file: &File) -> Result<bool, FileError> {
        Ok(self.witness()?.1 == identity(file, false, self.private)?)
    }
    pub fn witness(&self) -> Result<Witness, FileError> {
        self.recheck()?;
        Ok((self.root_id, self.file_id))
    }
    pub fn bind(root: &Path, leaf: &str, private: bool) -> Result<Self, FileError> {
        if !directory_exists(root)? {
            return Err(FileError);
        }
        let root_handle = open_bound(root, true)?;
        let root_id = identity(&root_handle, true, false)?;
        let path = root.join(leaf);
        let file_handle = open_bound(&path, false)?;
        let file_id = identity(&file_handle, false, private)?;
        let result = Self {
            root: root.to_owned(),
            path,
            root_id,
            file_id,
            root_handle,
            file_handle,
            private,
        };
        result.recheck()?;
        Ok(result)
    }
    pub fn recheck(&self) -> Result<(), FileError> {
        if identity(&self.root_handle, true, false)? != self.root_id
            || identity(&self.file_handle, false, self.private)? != self.file_id
        {
            return Err(FileError);
        }
        let root = open_bound(&self.root, true)?;
        let file = open_bound(&self.path, false)?;
        if identity(&root, true, false)? != self.root_id
            || identity(&file, false, self.private)? != self.file_id
        {
            return Err(FileError);
        }
        Ok(())
    }
    /// Check the SQLite header before opening SQLite, so an unsupported WAL store
    /// cannot create sidecars as a side effect of a read or a failed write.
    pub fn rollback_header(&self, allow_empty: bool) -> Result<(), FileError> {
        for suffix in ["-wal", "-shm"] {
            let mut name = self.path.as_os_str().to_os_string();
            name.push(suffix);
            match fs::symlink_metadata(PathBuf::from(name)) {
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                _ => return Err(FileError),
            }
        }
        let mut file = self.file_handle.try_clone().map_err(|_| FileError)?;
        let len = file.metadata().map_err(|_| FileError)?.len();
        if allow_empty && len == 0 {
            return self.recheck();
        }
        let mut header = [0u8; 20];
        file.seek(SeekFrom::Start(0)).map_err(|_| FileError)?;
        file.read_exact(&mut header).map_err(|_| FileError)?;
        if &header[..16] != b"SQLite format 3\0" || header[18] != 1 || header[19] != 1 {
            return Err(FileError);
        }
        self.recheck()
    }
}
