//! End a save that a stopped process left behind in an ordinary rollback-journal store.
//! SQLite does the rolling back under its own lock; this decides whether it may.

use crate::{
    sqlite_header::{HeaderRead, read_header},
    store_file::StoreFile,
};
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::Path,
    time::Duration,
};

/// The first bytes of a journal that SQLite has synced.
const SYNCED_JOURNAL: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// Another connection is still saving or reading. Ask again once it is done.
    Busy,
    /// The files are not provably this store and SQLite's own leftover.
    Unrecognized,
}

/// Leave `leaf` without a journal. Nothing changes when it has none, and
/// nothing changes on a refusal. `application_id` is the store's own.
pub(crate) fn end_stopped_save(
    root: &Path,
    leaf: &str,
    application_id: i64,
) -> Result<(), Refusal> {
    let store = root.join(leaf);
    let journal_leaf = format!("{leaf}-journal");
    let journal = root.join(&journal_leaf);
    if absent(&journal) {
        return Ok(());
    }
    if !["-wal", "-shm"]
        .iter()
        .all(|suffix| absent(&root.join(format!("{leaf}{suffix}"))))
    {
        return Err(Refusal::Unrecognized);
    }
    let witness = StoreFile::bind(root, leaf, true).map_err(|_| Refusal::Unrecognized)?;
    // A save that finishes meanwhile removes its own journal.
    let gone = |refusal| {
        if absent(&journal) {
            Ok(())
        } else {
            Err(refusal)
        }
    };
    if StoreFile::bind(root, &journal_leaf, true).is_err() {
        return gone(Refusal::Unrecognized);
    }
    let mut start = Vec::new();
    if File::open(&journal)
        .and_then(|file| file.take(8).read_to_end(&mut start))
        .is_err()
    {
        return gone(Refusal::Unrecognized);
    }
    if start != SYNCED_JOURNAL && start.iter().any(|byte| *byte != 0) {
        return gone(Refusal::Unrecognized);
    }

    let db = Connection::open_with_flags(
        &store,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(refusal)?;
    // Read before any SQL, so that nothing is rolled back into an unknown file.
    let mut header = [0; 72];
    let empty = || fs::symlink_metadata(&store).is_ok_and(|file| file.len() == 0);
    match read_header(&db, c"main", &mut header) {
        // Only a stop during the first save leaves an empty store.
        Ok(HeaderRead::Empty) if empty() => (),
        Ok(HeaderRead::Present)
            if header.starts_with(b"SQLite format 3\0")
                && header[18..20] == [1, 1]
                && i64::from(u32::from_be_bytes([
                    header[68], header[69], header[70], header[71],
                ])) == application_id
                && (start != SYNCED_JOURNAL || left_by_this_store(&journal, &header)) => {}
        _ => return Err(Refusal::Unrecognized),
    }
    witness.recheck().map_err(|_| Refusal::Unrecognized)?;
    db.busy_timeout(Duration::from_millis(500))
        .map_err(refusal)?;
    db.execute_batch("PRAGMA trusted_schema=OFF;PRAGMA synchronous=EXTRA;BEGIN IMMEDIATE;")
        .map_err(refusal)?;
    // Taking the writer lock rolled back a synced journal. One that is still
    // here was never synced, and only a committed write removes it.
    if !absent(&journal) && !empty() {
        let version: i64 = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(refusal)?;
        db.pragma_update(None, "user_version", version)
            .map_err(refusal)?;
    }
    db.execute_batch("COMMIT").map_err(refusal)?;
    witness.recheck().map_err(|_| Refusal::Unrecognized)
}

/// Whether a synced journal can be what a stopped save of this store left. A save raises
/// the change counter by one, so the store holds the counter which the journal kept, or
/// the next one. A journal of another or a later copy of the store differs.
fn left_by_this_store(journal: &Path, header: &[u8; 72]) -> bool {
    let number = |bytes: &[u8]| bytes.try_into().map_or(0, u32::from_be_bytes);
    let read = |file: &mut File, at: u64, bytes: &mut [u8]| {
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(bytes)
    };
    let Ok(mut file) = File::open(journal) else {
        return false;
    };
    // Record count, nonce, original page count, sector size and page size.
    let mut fields = [0; 20];
    if read(&mut file, 8, &mut fields).is_err() {
        return false;
    }
    let records = number(&fields[..4]);
    let sector = u64::from(number(&fields[12..16]));
    let page = number(&fields[16..]);
    let stored = match u16::from_be_bytes([header[16], header[17]]) {
        1 => 65536,
        size => u32::from(size),
    };
    if page != stored {
        return false;
    }
    let counter = number(&header[24..28]);
    // Each record is a page number, the page as it was and a checksum.
    for record in 0..u64::from(records) {
        let at = sector + record * (u64::from(page) + 8);
        let mut kept = [0; 32];
        if read(&mut file, at, &mut kept[..4]).is_err() {
            break;
        }
        if number(&kept[..4]) == 1 {
            return read(&mut file, at + 28, &mut kept[..4]).is_ok()
                && counter.wrapping_sub(number(&kept[..4])) <= 1;
        }
    }
    // The first page was not kept, so this save had not changed the counter.
    true
}

fn absent(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(error) if error.kind() == ErrorKind::NotFound)
}

fn refusal(error: rusqlite::Error) -> Refusal {
    match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Refusal::Busy,
        _ => Refusal::Unrecognized,
    }
}

#[cfg(test)]
pub(crate) mod tests;
