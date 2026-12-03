//! SQLite path checks without opening another descriptor for the database inode.
//! POSIX close of a separate descriptor can cancel SQLite's process-wide locks.
use rusqlite::Connection;
use std::{
    fs,
    io::ErrorKind,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy)]
pub struct FileError;
type Identity = (u64, u64);
pub type Witness = (Identity, Identity);

fn identity(path: &Path, directory: bool, private: bool) -> Result<Identity, FileError> {
    let m = fs::symlink_metadata(path).map_err(|_| FileError)?;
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

pub fn directory_exists(path: &Path) -> Result<bool, FileError> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Ok(_) => {
            identity(path, true, false)?;
            Ok(true)
        }
        Err(_) => Err(FileError),
    }
}

pub struct StoreFile {
    root: PathBuf,
    path: PathBuf,
    root_id: Identity,
    file_id: Identity,
    private: bool,
}
impl StoreFile {
    pub fn matches_handle(&self, file: &fs::File) -> Result<bool, FileError> {
        let m = file.metadata().map_err(|_| FileError)?;
        Ok(self.witness()?.1 == (m.dev(), m.ino()) && m.is_file() && m.nlink() == 1)
    }
    pub fn witness(&self) -> Result<Witness, FileError> {
        self.recheck()?;
        Ok((self.root_id, self.file_id))
    }
    pub fn bind(root: &Path, leaf: &str, private: bool) -> Result<Self, FileError> {
        let path = root.join(leaf);
        let result = Self {
            root: root.to_owned(),
            root_id: identity(root, true, false)?,
            file_id: identity(&path, false, private)?,
            path,
            private,
        };
        result.recheck()?;
        Ok(result)
    }
    pub fn recheck(&self) -> Result<(), FileError> {
        if identity(&self.root, true, false)? != self.root_id
            || identity(&self.path, false, self.private)? != self.file_id
        {
            return Err(FileError);
        }
        Ok(())
    }
    /// Call immediately after SQLite open, before any SQL, so a persistent WAL
    /// store cannot cause sidecars. The main file pointer remains owned by SQLite.
    pub fn rollback_header(&self, db: &Connection, allow_empty: bool) -> Result<(), FileError> {
        self.recheck()?;
        for suffix in ["-wal", "-shm"] {
            let mut name = self.path.as_os_str().to_os_string();
            name.push(suffix);
            match fs::symlink_metadata(PathBuf::from(name)) {
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                _ => return Err(FileError),
            }
        }
        let mut header = [0u8; 20];
        match crate::sqlite_header::read_header(db, c"main", &mut header).map_err(|_| FileError)? {
            crate::sqlite_header::HeaderRead::Empty if allow_empty => {
                // SQLite's Unix VFS reports a one-byte physical file as empty.
                // Accept initialization only when a bound lstat is actually zero.
                self.recheck()?;
                if fs::symlink_metadata(&self.path)
                    .map_err(|_| FileError)?
                    .len()
                    != 0
                {
                    return Err(FileError);
                }
                self.recheck()?;
            }
            crate::sqlite_header::HeaderRead::Present
                if &header[..16] == b"SQLite format 3\0" && header[18] == 1 && header[19] == 1 => {}
            _ => return Err(FileError),
        }
        self.recheck()
    }
}
