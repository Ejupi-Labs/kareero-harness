use crate::InboxError;
use rusqlite::{Connection, OpenFlags};
use std::{fs, io::ErrorKind, path::Path};

fn regular(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !metadata.file_type().is_symlink()
}

pub(crate) fn check_directory(directory: &Path) -> Result<(), InboxError> {
    match fs::symlink_metadata(directory) {
        Ok(meta) if regular(&meta) && meta.is_dir() => {
            #[cfg(target_os = "linux")]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.uid() != rustix::process::getuid().as_raw() || meta.mode() & 0o022 != 0 {
                    return Err(InboxError::Unavailable);
                }
            }
            Ok(())
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        _ => Err(InboxError::Unavailable),
    }
}

#[cfg(not(unix))]
fn ordinary_file(path: &Path) -> Result<fs::File, InboxError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| InboxError::Unavailable)?;
    if !regular(&metadata) || !metadata.is_file() {
        return Err(InboxError::Unavailable);
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).map_err(|_| InboxError::Unavailable)?;
    let opened = file.metadata().map_err(|_| InboxError::Unavailable)?;
    if !regular(&opened) || !opened.is_file() {
        return Err(InboxError::Unavailable);
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        // Windows fills the structure on success. Keep the handle live throughout.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0
            || unsafe { info.assume_init() }.nNumberOfLinks != 1
        {
            return Err(InboxError::Unavailable);
        }
    }
    Ok(file)
}

fn inbox_header(header: &[u8; 100]) -> Result<(), InboxError> {
    if &header[..16] != b"SQLite format 3\0"
        || header[18..20] != [1, 1]
        || (header[60..64] != 1i32.to_be_bytes() && header[60..64] != 2i32.to_be_bytes())
        || header[68..72] != 1263095384i32.to_be_bytes()
    {
        return Err(InboxError::Unavailable);
    }
    Ok(())
}

fn check_sidecars(path: &Path) -> Result<(), InboxError> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        let sidecar = Path::new(&name);
        match fs::symlink_metadata(sidecar) {
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Ok(_) if suffix == "-journal" => {
                #[cfg(unix)]
                unix_identity(sidecar)?;
                #[cfg(not(unix))]
                ordinary_file(sidecar)?;
            }
            _ => return Err(InboxError::Unavailable),
        }
    }
    Ok(())
}

#[cfg(unix)]
fn unix_identity(path: &Path) -> Result<(u64, u64), InboxError> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::symlink_metadata(path).map_err(|_| InboxError::Unavailable)?;
    if !m.is_file() || m.nlink() != 1 || m.mode() & 0o077 != 0 {
        return Err(InboxError::Unavailable);
    }
    #[cfg(target_os = "linux")]
    if m.uid() != rustix::process::getuid().as_raw() {
        return Err(InboxError::Unavailable);
    }
    Ok((m.dev(), m.ino()))
}

pub(crate) fn open(path: &Path, mode: OpenFlags, existing: bool) -> Result<Connection, InboxError> {
    check_sidecars(path)?;
    let length = fs::symlink_metadata(path)
        .map_err(|_| InboxError::Unavailable)?
        .len();
    if (existing && length < 100) || (!existing && length != 0) {
        return Err(InboxError::Unavailable);
    }
    #[cfg(unix)]
    let identity = unix_identity(path)?;
    #[cfg(not(unix))]
    if existing {
        use std::io::Read;
        let mut header = [0; 100];
        ordinary_file(path)?
            .read_exact(&mut header)
            .map_err(|_| InboxError::Unavailable)?;
        inbox_header(&header)?;
    }
    let db = Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    #[cfg(unix)]
    {
        if existing {
            let mut header = [0; 100];
            // Read the file handle SQLite already owns, before a PRAGMA can create WAL sidecars.
            let result = crate::sqlite_header::read_header(&db, c"main", &mut header)
                .map_err(|_| InboxError::Unavailable)?;
            if result != crate::sqlite_header::HeaderRead::Present {
                return Err(InboxError::Unavailable);
            }
            inbox_header(&header)?;
        }
        if unix_identity(path)? != identity {
            return Err(InboxError::Unavailable);
        }
        check_sidecars(path)?;
    }
    Ok(db)
}

pub(crate) fn create_exclusive(path: &Path) -> Result<(), InboxError> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map_err(|_| InboxError::Unavailable)?;
    Ok(())
}
