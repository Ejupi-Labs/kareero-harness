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
    // The successful file-control call returns SQLite's live main VFS handle;
    // the connection remains borrowed for the duration of both accesses.
    let methods = NonNull::new(unsafe { file.as_ref().pMethods }.cast_mut()).ok_or(HeaderError)?;
    let size_fn = unsafe { methods.as_ref().xFileSize }.ok_or(HeaderError)?;
    let read_fn = unsafe { methods.as_ref().xRead }.ok_or(HeaderError)?;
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
