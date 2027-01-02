//! Read from SQLite's own VFS file without opening or closing another database FD.
use rusqlite::{Connection, ffi};
use std::{ffi::CStr, ptr::NonNull};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderRead {
    Empty,
    Present,
}
#[derive(Debug, Clone, Copy)]
pub struct HeaderError;

/// The live VFS file of one database of `db`. SQLite owns it: it is never
/// retained or closed, and `db` stays borrowed while it is used.
fn main_file(
    db: &Connection,
    schema: &CStr,
) -> Result<(NonNull<ffi::sqlite3_file>, &'static ffi::sqlite3_io_methods), HeaderError> {
    let mut file: *mut ffi::sqlite3_file = std::ptr::null_mut();
    let rc = unsafe {
        ffi::sqlite3_file_control(
            db.handle(),
            schema.as_ptr(),
            ffi::SQLITE_FCNTL_FILE_POINTER,
            (&mut file as *mut *mut ffi::sqlite3_file).cast(),
        )
    };
    if rc != ffi::SQLITE_OK {
        return Err(HeaderError);
    }
    let file = NonNull::new(file).ok_or(HeaderError)?;
    // The successful file-control call returns SQLite's live main VFS handle,
    // whose methods are a static table of its VFS.
    let methods = unsafe { file.as_ref().pMethods.as_ref() }.ok_or(HeaderError)?;
    Ok((file, methods))
}

/// Read what the database file holds at `offset`, through SQLite's own handle.
/// The caller holds a lock through `db`, so that no save changes the file.
/// Bytes past the end of the file read as zeros.
pub fn read_at(
    db: &Connection,
    schema: &CStr,
    offset: i64,
    buffer: &mut [u8],
) -> Result<(), HeaderError> {
    let length = i32::try_from(buffer.len()).map_err(|_| HeaderError)?;
    let (file, methods) = main_file(db, schema)?;
    let read_fn = methods.xRead.ok_or(HeaderError)?;
    // SAFETY: the buffer holds `length` bytes and the connection is borrowed.
    match unsafe { read_fn(file.as_ptr(), buffer.as_mut_ptr().cast(), length, offset) } {
        ffi::SQLITE_OK | ffi::SQLITE_IOERR_SHORT_READ => Ok(()),
        _ => Err(HeaderError),
    }
}

/// Use before SQL. The SQLite-owned file pointer is never retained or closed.
pub fn read_header(
    db: &Connection,
    schema: &CStr,
    buffer: &mut [u8],
) -> Result<HeaderRead, HeaderError> {
    let length = i32::try_from(buffer.len()).map_err(|_| HeaderError)?;
    if length == 0 {
        return Err(HeaderError);
    }
    let (file, methods) = main_file(db, schema)?;
    let size_fn = methods.xFileSize.ok_or(HeaderError)?;
    let read_fn = methods.xRead.ok_or(HeaderError)?;
    let mut size = 0;
    if unsafe { size_fn(file.as_ptr(), &mut size) } != ffi::SQLITE_OK || size < 0 {
        return Err(HeaderError);
    }
    if size == 0 {
        return Ok(HeaderRead::Empty);
    }
    if size < i64::from(length)
        || unsafe { read_fn(file.as_ptr(), buffer.as_mut_ptr().cast(), length, 0) }
            != ffi::SQLITE_OK
    {
        return Err(HeaderError);
    }
    Ok(HeaderRead::Present)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn reads_only_bounded_nonempty_sqlite_owned_files() {
        let temp = tempfile::tempdir().unwrap();
        let db = Connection::open(temp.path().join("header.sqlite3")).unwrap();
        assert!(read_header(&db, c"main", &mut []).is_err());
        let mut header = [0; 100];
        assert_eq!(
            read_header(&db, c"main", &mut header).unwrap(),
            HeaderRead::Empty
        );
        db.execute_batch("PRAGMA user_version=1").unwrap();
        assert_eq!(
            read_header(&db, c"main", &mut header).unwrap(),
            HeaderRead::Present
        );
        assert_eq!(&header[..16], b"SQLite format 3\0");
        assert!(read_header(&db, c"unknown", &mut header).is_err());
    }

    #[test]
    fn opening_and_reading_a_wal_header_never_creates_sidecars() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("wal.sqlite3");
        let setup = Connection::open(&path).unwrap();
        setup
            .execute_batch("CREATE TABLE fixture(value TEXT)")
            .unwrap();
        assert_eq!(
            setup
                .query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0))
                .unwrap()
                .to_lowercase(),
            "wal"
        );
        drop(setup);
        let before = std::fs::read(&path).unwrap();
        let no_sidecars = || {
            assert!(!temp.path().join("wal.sqlite3-wal").exists());
            assert!(!temp.path().join("wal.sqlite3-shm").exists());
        };
        no_sidecars();
        let db = Connection::open_with_flags(
            &path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .unwrap();
        no_sidecars();
        let mut header = [0; 20];
        assert_eq!(
            read_header(&db, c"main", &mut header).unwrap(),
            HeaderRead::Present
        );
        assert_eq!(&header[18..20], &[2, 2]);
        no_sidecars();
        drop(db);
        no_sidecars();
        assert_eq!(before, std::fs::read(path).unwrap());
    }
}
