//! Publish only a closed SQLite sibling on the same filesystem.
use crate::store_file::{StoreFile, Witness};
use std::{
    fs,
    io::{self, ErrorKind},
    path::Path,
};

/// The new store was not published, or what is there is not what was expected.
#[derive(Debug, Clone, Copy)]
pub struct PublicationError;

pub fn absent(path: &Path) -> Result<bool, PublicationError> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
        Ok(_) => Ok(false),
        Err(_) => Err(PublicationError),
    }
}

pub fn settled_files(root: &Path, leaf: &str) -> Result<(), PublicationError> {
    for suffix in ["-journal", "-wal", "-shm"] {
        if !absent(&root.join(format!("{leaf}{suffix}")))? {
            return Err(PublicationError);
        }
    }
    Ok(())
}

pub fn bind(root: &Path, leaf: &str) -> Result<StoreFile, PublicationError> {
    StoreFile::bind(root, leaf, true).map_err(|_| PublicationError)
}

pub fn witness(file: &StoreFile) -> Result<Witness, PublicationError> {
    file.witness().map_err(|_| PublicationError)
}

pub struct Stage {
    path: tempfile::TempPath,
    leaf: String,
    original: Witness,
}

impl Stage {
    pub fn new(root: &Path, prefix: &str) -> Result<Self, PublicationError> {
        let path = tempfile::Builder::new()
            .prefix(prefix)
            .tempfile_in(root)
            .map_err(|_| PublicationError)?
            .into_temp_path();
        let leaf = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(PublicationError)?
            .to_owned();
        let original = witness(&bind(root, &leaf)?)?;
        Ok(Self {
            path,
            leaf,
            original,
        })
    }

    pub fn leaf(&self) -> &str {
        &self.leaf
    }

    pub fn verify(&self, root: &Path) -> Result<(), PublicationError> {
        settled_files(root, &self.leaf)?;
        if witness(&bind(root, &self.leaf)?)? != self.original {
            return Err(PublicationError);
        }
        Ok(())
    }

    /// None is a no-replace installation; Some is the witnessed previous
    /// closure authority, under the caller's original packet writer lock.
    pub fn publish(
        self,
        root: &Path,
        leaf: &str,
        previous: Option<Witness>,
    ) -> Result<Option<Witness>, PublicationError> {
        match self.place(root, leaf, previous)? {
            Placed::Published(witness) => Ok(Some(witness)),
            Placed::Taken => Ok(None),
            Placed::Unsupported => Err(PublicationError),
        }
    }

    pub(crate) fn place(
        mut self,
        root: &Path,
        leaf: &str,
        previous: Option<Witness>,
    ) -> Result<Placed, PublicationError> {
        self.verify(root)?;
        let file = fs::OpenOptions::new()
            .write(true)
            .open(&self.path)
            .map_err(|_| PublicationError)?;
        let staged = bind(root, &self.leaf)?;
        if !staged.matches_handle(&file).map_err(|_| PublicationError)? {
            return Err(PublicationError);
        }
        file.sync_all().map_err(|_| PublicationError)?;
        drop(file);
        drop(staged);
        self.verify(root)?;
        let destination = root.join(leaf);
        if let Some(expected) = previous {
            settled_files(root, leaf)?;
            if expected.0 != self.original.0 || witness(&bind(root, leaf)?)? != expected {
                return Err(PublicationError);
            }
        } else if !absent(&destination)? {
            return Ok(Placed::Taken);
        } else if settled_files(root, leaf).is_err() {
            if !absent(&destination)? {
                return Ok(Placed::Taken);
            }
            return Err(PublicationError);
        }
        self.verify(root)?;
        match move_file(&self.path, &destination, previous.is_some()) {
            Ok(()) => self.path.disable_cleanup(true),
            Err(error) if previous.is_none() && error.kind() == ErrorKind::AlreadyExists => {
                return Ok(Placed::Taken);
            }
            Err(error) if previous.is_none() && cannot_keep_the_other(&error) => {
                return Ok(Placed::Unsupported);
            }
            Err(_) => return Err(PublicationError),
        }
        #[cfg(unix)]
        fs::File::open(root)
            .and_then(|directory| directory.sync_all())
            .map_err(|_| PublicationError)?;
        if !absent(&self.path)? || witness(&bind(root, leaf)?)? != self.original {
            return Err(PublicationError);
        }
        // A competing ordinary packet writer may already have created its
        // legitimate rollback journal after first publication. Its open path
        // validates and recovers that original. Closure callers hold the lock.
        Ok(Placed::Published(self.original))
    }
}

/// Give `from` the name `to`, replacing what has that name, so that a power cut
/// does not undo it: the folder is synced on Unix, and Windows writes the rename
/// through. After an error the rename may have happened; `from` then is gone.
pub fn rename_durably(from: &Path, to: &Path) -> io::Result<()> {
    move_file(from, to, true)?;
    #[cfg(feature = "test-support")]
    crate::pause::folder_sync_after_renaming(to)?;
    #[cfg(unix)]
    if let Some(folder) = to.parent() {
        fs::File::open(folder)?.sync_all()?;
    }
    Ok(())
}

pub(crate) enum Placed {
    Published(Witness),
    /// Another file has the name. It was not replaced.
    Taken,
    /// The file system cannot rename without replacing. Nothing was renamed.
    Unsupported,
}

/// Whether a rename which must not replace was refused because this system or
/// file system has no such rename.
fn cannot_keep_the_other(error: &io::Error) -> bool {
    #[cfg(unix)]
    let refused = error.raw_os_error().is_some_and(|code| {
        [libc::EINVAL, libc::ENOSYS, libc::ENOTSUP, libc::EOPNOTSUPP].contains(&code)
    });
    #[cfg(not(unix))]
    let refused = false;
    refused || error.kind() == ErrorKind::Unsupported
}

#[cfg(unix)]
fn move_file(from: &Path, to: &Path, replace: bool) -> io::Result<()> {
    if replace {
        return fs::rename(from, to);
    }
    #[cfg(feature = "test-support")]
    if crate::pause::rename_refused() {
        return Err(io::Error::from_raw_os_error(libc::EINVAL));
    }
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    #[cfg(target_vendor = "apple")]
    let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
    return Err(ErrorKind::Unsupported.into());
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
fn move_file(from: &Path, to: &Path, replace: bool) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    #[cfg(feature = "test-support")]
    if !replace && crate::pause::rename_refused() {
        return Err(ErrorKind::Unsupported.into());
    }
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let from = wide(from);
    let to = wide(to);
    let flags = MOVEFILE_WRITE_THROUGH
        | if replace {
            MOVEFILE_REPLACE_EXISTING
        } else {
            0
        };
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) } != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A folder which may be changed but not opened lets a rename happen and
    /// refuses the sync after it. The system's administrator may open it anyway.
    #[test]
    fn a_durable_rename_syncs_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("folder");
        fs::create_dir(&folder).unwrap();
        let (from, to) = (folder.join("new"), folder.join("kept"));
        fs::write(&from, b"synthetic").unwrap();
        let mode = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
        mode(0o300);
        let cannot_be_opened = fs::File::open(&folder).is_err();
        let renamed = rename_durably(&from, &to);
        mode(0o700);
        assert_eq!(renamed.is_err(), cannot_be_opened);
        assert!(!from.exists() && to.exists());
    }
}
