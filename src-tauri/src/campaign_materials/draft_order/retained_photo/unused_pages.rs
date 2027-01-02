//! SQLite writes into a page which no table uses without first keeping a copy
//! of it, so a refused or stopped photo change can leave pixels there which no
//! record names. Rows of zeros take those pages and leave again.
use super::Error;
use crate::{campaign_materials::storage_schema, sqlite_header};
use rusqlite::{Connection, params};
use std::path::Path;
use uuid::Uuid;

/// The most one save fills.
const PORTION: i64 = 8 * 1024 * 1024;
/// What one save fills on a disk without room for that.
const SMALL_PORTION: i64 = 1024 * 1024;
/// Stands where a photo row names its CV, so no CV owns a row of zeros.
const FILLING: &str = "blank";

fn number(db: &Connection, name: &str) -> Result<i64, Error> {
    db.pragma_query_value(None, name, |row| row.get(0))
        .map_err(|_| Error::StoreUnavailable)
}

fn read(db: &Connection, offset: i64, buffer: &mut [u8]) -> Result<(), Error> {
    sqlite_header::read_at(db, c"main", offset, buffer).map_err(|_| Error::StoreUnavailable)
}

/// The number which the file holds at this place, four bytes with the highest first.
fn stored(page: &[u8], at: usize) -> Result<u32, Error> {
    page.get(at..at + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u32::from_be_bytes)
        .ok_or(Error::StoreUnavailable)
}

/// Whether a page which no table uses holds anything but zeros. SQLite lists
/// those pages in a chain, which begins in the header of the file. The pages
/// of the chain itself are always kept in the journal, so they are not read.
fn holds_data(db: &Connection) -> Result<bool, Error> {
    let unused = number(db, "freelist_count")?;
    if unused == 0 {
        return Ok(false);
    }
    let size = number(db, "page_size")?;
    let mut page = vec![0; usize::try_from(size).map_err(|_| Error::StoreUnavailable)?];
    let offset = |number: u32| {
        i64::from(number)
            .checked_sub(1)
            .filter(|before| *before > 0)
            .map(|before| before * size)
            .ok_or(Error::StoreUnavailable)
    };
    read(db, 0, &mut page)?;
    let mut next = stored(&page, 32)?;
    let mut list = page.clone();
    let mut seen = 0;
    while next != 0 {
        read(db, offset(next)?, &mut list)?;
        next = stored(&list, 0)?;
        let leaves = stored(&list, 4)?;
        seen += 1 + i64::from(leaves);
        // A damaged chain ends here.
        if seen > unused {
            return Err(Error::StoreUnavailable);
        }
        for leaf in 0..leaves as usize {
            read(db, offset(stored(&list, 8 + 4 * leaf)?)?, &mut page)?;
            if page.iter().any(|byte| *byte != 0) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn has_rows(db: &Connection) -> Result<bool, Error> {
    if !storage_schema::recognize(db)?.has_photo_choices() {
        return Ok(false);
    }
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM cv_photo_assets WHERE draft=?1)",
        [FILLING],
        |row| row.get(0),
    )
    .map_err(|_| Error::StoreUnavailable)
}

/// Whether there is anything to fill or to take out again.
pub(super) fn wanted(db: &Connection) -> Result<bool, Error> {
    Ok(has_rows(db)? || holds_data(db)?)
}

/// The bytes which would take this many pages. At least one whole page, so
/// that the row does not fit beside other rows and takes an unused one.
fn bytes_for(db: &Connection, pages: i64) -> Result<i64, Error> {
    let size = number(db, "page_size")?;
    Ok(pages.saturating_mul(size - 4).max(size))
}

#[cfg(test)]
thread_local! {
    /// What a test says the disk has free, one answer for each question. The
    /// last one stays.
    static ANSWERS: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(crate) fn answer_free_room(answers: &[u64]) {
    ANSWERS.with_borrow_mut(|kept| *kept = answers.to_vec());
}

/// The bytes which the disk of this folder still takes from this account.
fn free_room(folder: &Path) -> Option<u64> {
    #[cfg(test)]
    if let Some(answer) = ANSWERS.with_borrow_mut(|kept| {
        if kept.len() > 1 {
            Some(kept.remove(0))
        } else {
            kept.first().copied()
        }
    }) {
        return Some(answer);
    }
    system_free_room(folder)
}

#[cfg(unix)]
fn system_free_room(folder: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut found = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path ends with a zero byte and the answer has its place.
    if unsafe { libc::statvfs(path.as_ptr(), found.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: the call succeeded, so it filled the answer.
    let found = unsafe { found.assume_init() };
    // The two numbers are narrower on some systems.
    #[allow(clippy::unnecessary_cast)]
    Some((found.f_bavail as u64).saturating_mul(found.f_frsize as u64))
}

#[cfg(windows)]
fn system_free_room(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut room = 0;
    // SAFETY: the path ends with a zero and only the first number is asked for.
    let found = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut room,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (found != 0).then_some(room)
}

/// Taking a row out again first keeps a copy of it in the save journal, so a
/// portion is added only when the disk has room for twice its size.
fn portion_with_room(folder: &Path) -> Option<i64> {
    let room = free_room(folder)?;
    [PORTION, SMALL_PORTION]
        .into_iter()
        .find(|portion| room >= 2 * portion.unsigned_abs())
}

/// One save which fills unused pages of the store in `folder`. Tells whether
/// another one follows, and fails when the disk has no room for one.
pub(super) fn fill(db: &Connection, folder: &Path) -> Result<bool, Error> {
    let unused = number(db, "freelist_count")?;
    if unused == 0 {
        return Ok(false);
    }
    let execute = |query: &str| db.execute_batch(query).map_err(|_| Error::StoreUnavailable);
    if !storage_schema::recognize(db)?.has_photo_choices() {
        // No table can keep rows between two saves, so one save does it all.
        execute("CREATE TABLE cv_unused_pages(content BLOB NOT NULL)")?;
        let mut left = number(db, "freelist_count")?;
        while left > 0 {
            db.execute(
                "INSERT INTO cv_unused_pages VALUES(zeroblob(?1))",
                [bytes_for(db, left)?.min(PORTION)],
            )
            .map_err(|_| Error::StoreUnavailable)?;
            let after = number(db, "freelist_count")?;
            if after >= left {
                break;
            }
            left = after;
        }
        execute("DROP TABLE cv_unused_pages")?;
        return Ok(false);
    }
    let portion = portion_with_room(folder).ok_or(Error::StoreUnavailable)?;
    db.execute(
        "INSERT INTO cv_photo_assets(asset,draft,rgb) VALUES(?1,?2,zeroblob(?3))",
        params![
            Uuid::new_v4().to_string(),
            FILLING,
            bytes_for(db, unused)?.min(portion)
        ],
    )
    .map_err(|_| Error::StoreUnavailable)?;
    let left = number(db, "freelist_count")?;
    Ok(left > 0 && left < unused)
}

/// One save which takes one row of zeros out again. Tells whether there was one.
pub(super) fn remove_one(db: &Connection) -> Result<bool, Error> {
    if !has_rows(db)? {
        return Ok(false);
    }
    db.execute(
        "DELETE FROM cv_photo_assets WHERE asset=
         (SELECT asset FROM cv_photo_assets WHERE draft=?1 LIMIT 1)",
        [FILLING],
    )
    .map(|deleted| deleted == 1)
    .map_err(|_| Error::StoreUnavailable)
}
