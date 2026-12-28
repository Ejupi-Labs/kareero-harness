//! Publish only a closed SQLite sibling on the same filesystem.
use crate::{
    store_file::{StoreFile, Witness},
    vacancies::VacancyError,
};
use std::{
    fs,
    io::{self, ErrorKind},
    path::Path,
};

pub(super) fn absent(path: &Path) -> Result<bool, VacancyError> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
        Ok(_) => Ok(false),
        Err(_) => Err(VacancyError::store()),
    }
}

pub(super) fn settled_files(root: &Path, leaf: &str) -> Result<(), VacancyError> {
    for suffix in ["-journal", "-wal", "-shm"] {
        if !absent(&root.join(format!("{leaf}{suffix}")))? {
            return Err(VacancyError::store());
        }
    }
    Ok(())
}

pub(super) fn bind(root: &Path, leaf: &str) -> Result<StoreFile, VacancyError> {
    StoreFile::bind(root, leaf, true).map_err(|_| VacancyError::store())
}

pub(super) fn witness(file: &StoreFile) -> Result<Witness, VacancyError> {
    file.witness().map_err(|_| VacancyError::store())
}

pub(super) struct Stage {
    path: tempfile::TempPath,
    leaf: String,
    original: Witness,
}

impl Stage {
    pub fn new(root: &Path, prefix: &str) -> Result<Self, VacancyError> {
        let path = tempfile::Builder::new()
            .prefix(prefix)
            .tempfile_in(root)
            .map_err(|_| VacancyError::store())?
            .into_temp_path();
        let leaf = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(VacancyError::store)?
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

    pub fn verify(&self, root: &Path) -> Result<(), VacancyError> {
        settled_files(root, &self.leaf)?;
        if witness(&bind(root, &self.leaf)?)? != self.original {
            return Err(VacancyError::store());
        }
        Ok(())
    }

    /// None is a no-replace installation; Some is the witnessed previous
    /// closure authority, under the caller's original packet writer lock.
    pub fn publish(
        mut self,
        root: &Path,
        leaf: &str,
        previous: Option<Witness>,
    ) -> Result<Option<Witness>, VacancyError> {
        self.verify(root)?;
        let file = fs::OpenOptions::new()
            .write(true)
            .open(&self.path)
            .map_err(|_| VacancyError::store())?;
        let staged = bind(root, &self.leaf)?;
        if !staged
            .matches_handle(&file)
            .map_err(|_| VacancyError::store())?
        {
            return Err(VacancyError::store());
        }
        file.sync_all().map_err(|_| VacancyError::store())?;
        drop(file);
        drop(staged);
        self.verify(root)?;
        let destination = root.join(leaf);
        if let Some(expected) = previous {
            settled_files(root, leaf)?;
            if expected.0 != self.original.0 || witness(&bind(root, leaf)?)? != expected {
                return Err(VacancyError::store());
            }
        } else if !absent(&destination)? {
            return Ok(None);
        } else if settled_files(root, leaf).is_err() {
            if !absent(&destination)? {
                return Ok(None);
            }
            return Err(VacancyError::store());
        }
        self.verify(root)?;
        match move_file(&self.path, &destination, previous.is_some()) {
            Ok(()) => self.path.disable_cleanup(true),
            Err(error) if previous.is_none() && error.kind() == ErrorKind::AlreadyExists => {
                return Ok(None);
            }
            Err(_) => return Err(VacancyError::store()),
        }
        #[cfg(unix)]
        fs::File::open(root)
            .and_then(|directory| directory.sync_all())
            .map_err(|_| VacancyError::store())?;
        if !absent(&self.path)? || witness(&bind(root, leaf)?)? != self.original {
            return Err(VacancyError::store());
        }
        // A competing ordinary packet writer may already have created its
        // legitimate rollback journal after first publication. Its open path
        // validates and recovers that original. Closure callers hold the lock.
        Ok(Some(self.original))
    }
}

#[cfg(unix)]
fn move_file(from: &Path, to: &Path, replace: bool) -> io::Result<()> {
    if replace {
        return fs::rename(from, to);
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

#[cfg(test)]
pub(super) fn interrupt(stage: &str) {
    if std::env::var("KAREERO_PACKET_TEST_INTERRUPTION").as_deref() == Ok(stage) {
        use std::io::Write;
        println!("packet publication interruption reached");
        std::io::stdout().flush().unwrap();
        loop {
            std::thread::park();
        }
    }
}
#[cfg(not(test))]
pub(super) fn interrupt(_: &str) {}
