//! End a save that a stopped process left behind in an ordinary rollback-journal store.
//! SQLite does the rolling back under its own lock; this decides whether it may.

use crate::{
    sqlite_header::{HeaderRead, read_header},
    store_file::StoreFile,
};
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::{
    fs::{self, File},
    hash::{BuildHasher, Hasher, RandomState},
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::Path,
    time::{Duration, Instant},
};

/// The first bytes of a journal that SQLite has synced.
const SYNCED_JOURNAL: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Another connection is still saving or reading. Ask again once it is done.
    Busy,
    /// The files are not provably this store and SQLite's own leftover.
    Unrecognized,
}

/// What a store must show before anything of it is rolled back or filled.
pub(crate) struct Rule<'a> {
    pub application_id: i64,
    /// The format versions the store knows. `None` leaves the version to the
    /// store's own checks.
    pub versions: Option<&'a [i64]>,
    /// Only its owner may read it; otherwise no one else may write it.
    pub owner_only: bool,
}

impl Rule<'_> {
    /// Bind a file of the store, refusing one which its rule does not allow.
    pub(crate) fn bind(&self, directory: &Path, leaf: &str) -> Option<StoreFile> {
        let file = StoreFile::bind(directory, leaf, self.owner_only).ok()?;
        // Modes are not checked on Windows.
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let written_by_others =
                fs::symlink_metadata(directory.join(leaf)).map(|found| found.mode() & 0o022);
            if !matches!(written_by_others, Ok(0)) {
                return None;
            }
        }
        Some(file)
    }

    /// Whether the first bytes are those of this store, in the rollback journal mode.
    pub(crate) fn header_is_own(&self, header: &[u8; 72]) -> bool {
        let number = |at: usize| {
            u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
        };
        header.starts_with(b"SQLite format 3\0")
            && header[18..20] == [1, 1]
            && i64::from(number(68)) == self.application_id
            && self
                .versions
                .is_none_or(|known| known.contains(&i64::from(number(60))))
            // Without an id of its own, the store must also have the page size
            // which SQLite gives a new one.
            && (self.application_id != 0 || header[16..18] == PAGE_SIZE.to_be_bytes())
    }
}

/// The page size of a new SQLite database. No ordinary store changes it.
const PAGE_SIZE: u16 = 4096;

/// What the journal beside a store says about the save which left it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Journal {
    /// SQLite never synced it, so no page of the store was written from it.
    /// `of_pages` says that the save had already recorded a store with pages.
    NeverSynced { of_pages: bool },
    /// Synced by a save which started from an empty store.
    FromEmpty,
    /// Synced by a save which started from a store with pages.
    FromPages,
    /// Not the start of a SQLite journal.
    Unknown,
}

impl Journal {
    /// Whether the journal records a store which had pages. SQLite writes that
    /// count before it syncs the journal.
    pub(crate) fn records_pages(self) -> bool {
        matches!(self, Self::FromPages | Self::NeverSynced { of_pages: true })
    }
}

pub(crate) fn read_journal(path: &Path) -> std::io::Result<Journal> {
    let mut start = Vec::new();
    // The header: magic, record count, nonce and the original page count.
    File::open(path)?.take(20).read_to_end(&mut start)?;
    let first = &start[..start.len().min(8)];
    let of_pages = start.get(16..20).is_some_and(|count| count != [0; 4]);
    Ok(if first.iter().all(|byte| *byte == 0) {
        Journal::NeverSynced { of_pages }
    } else if first != SYNCED_JOURNAL || start.len() < 20 {
        Journal::Unknown
    } else if of_pages {
        Journal::FromPages
    } else {
        Journal::FromEmpty
    })
}

/// Leave `leaf` without a journal. Nothing changes when it has none. A file
/// which is refused for its names, owner, mode or first bytes, or for what its
/// journal records, stays unchanged; only a journal which SQLite began to roll
/// back and could not finish can leave changed files behind a refusal.
/// `application_id` is the store's own, and only
/// its owner may read it. A store which describes itself asks
/// [`crate::first_save::OrdinaryStore::end_stopped_save`] instead.
pub fn end_stopped_save(root: &Path, leaf: &str, application_id: i64) -> Result<(), Refusal> {
    end_by_rule(
        root,
        leaf,
        &Rule {
            application_id,
            versions: None,
            owner_only: true,
        },
    )
}

/// How long the tries to end a leftover go on after the first busy answer.
const ENDING: Duration = Duration::from_millis(500);
/// How long one try of them waits.
const ONE_TRY: Duration = Duration::from_millis(100);

pub(crate) fn end_by_rule(root: &Path, leaf: &str, rule: &Rule) -> Result<(), Refusal> {
    // Set by the first busy answer. A slow first try, such as one during which
    // the other process is slow to end, takes nothing from the tries after it.
    let mut deadline = None;
    loop {
        // Only this refusal can come from another process ending the same
        // leftover while this one looks.
        let ended = judge_steadily(
            root,
            leaf,
            |ended| *ended != Err(Refusal::Unrecognized),
            || {
                let left = deadline.map_or(ONE_TRY, |deadline: Instant| {
                    deadline.saturating_duration_since(Instant::now())
                });
                end_once(root, leaf, rule, left.min(ONE_TRY))
            },
        );
        if ended != Err(Refusal::Busy)
            || Instant::now() >= *deadline.get_or_insert_with(|| Instant::now() + ENDING)
        {
            return ended;
        }
        // Two processes which end the same leftover can each hold what the
        // other needs. Waits of random length take them out of step.
        std::thread::sleep(Duration::from_millis(
            1 + RandomState::new().build_hasher().finish() % 50,
        ));
    }
}

/// How often the files of a store are judged while the answer does not hold.
const LOOKS: u32 = 8;

/// Judge the files of a store, and again while another process may be ending a
/// leftover of it. An answer which is not `settled` stands once the store file
/// and its journal are the same before and after it and the store file has
/// content: ending the leftover of an empty store makes a journal and removes it
/// again, which leaves both as they were.
pub(crate) fn judge_steadily<T>(
    directory: &Path,
    leaf: &str,
    settled: impl Fn(&T) -> bool,
    judge: impl Fn() -> T,
) -> T {
    // The length and the time of the last change of the store and its journal.
    let traces = || {
        ["", "-journal"].map(|suffix| {
            fs::symlink_metadata(directory.join(format!("{leaf}{suffix}")))
                .ok()
                .map(|found| (found.len(), found.modified().ok()))
        })
    };
    let mut looks = 1;
    loop {
        let before = traces();
        let answer = judge();
        #[cfg(feature = "test-support")]
        crate::pause::looked();
        let holds = || before[0].is_some_and(|(length, _)| length > 0) && traces() == before;
        if settled(&answer) || looks == LOOKS || holds() {
            return answer;
        }
        looks += 1;
    }
}

fn end_once(root: &Path, leaf: &str, rule: &Rule, wait: Duration) -> Result<(), Refusal> {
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
    let witness = rule.bind(root, leaf).ok_or(Refusal::Unrecognized)?;
    #[cfg(feature = "test-support")]
    crate::pause::looking();
    // A save that finishes meanwhile removes its own journal.
    let gone = |refusal| {
        if absent(&journal) {
            Ok(())
        } else {
            Err(refusal)
        }
    };
    if rule.bind(root, &journal_leaf).is_none() {
        return gone(Refusal::Unrecognized);
    }
    let recorded = match read_journal(&journal) {
        Ok(Journal::Unknown) | Err(_) => return gone(Refusal::Unrecognized),
        Ok(recorded) => recorded,
    };
    let synced = !matches!(recorded, Journal::NeverSynced { .. });

    let db = Connection::open_with_flags(
        &store,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(refusal)?;
    // Read before any SQL, so that nothing is rolled back into an unknown file.
    let mut header = [0; 72];
    let empty = || fs::symlink_metadata(&store).is_ok_and(|file| file.len() == 0);
    match read_header(&db, c"main", &mut header) {
        // A stop leaves an empty store only during its first save. Beside a
        // journal of pages, that journal may hold all that is left of it.
        Ok(HeaderRead::Empty) if empty() && !recorded.records_pages() => (),
        Ok(HeaderRead::Present)
            if rule.header_is_own(&header)
                && (!synced || left_by_this_store(&journal, &header)) => {}
        _ => return Err(Refusal::Unrecognized),
    }
    witness.recheck().map_err(|_| Refusal::Unrecognized)?;
    db.busy_timeout(wait).map_err(refusal)?;
    db.execute_batch("PRAGMA trusted_schema=OFF")
        .map_err(refusal)?;
    crate::save_durably(&db, "main").map_err(refusal)?;
    db.execute_batch("BEGIN IMMEDIATE").map_err(refusal)?;
    // Taking the writer lock rolled back a synced journal and removed one beside
    // an empty store. A commit would give that store a first page, which its own
    // checks may then refuse, so an empty one is left empty.
    if empty() {
        db.execute_batch("ROLLBACK").map_err(refusal)?;
        return witness.recheck().map_err(|_| Refusal::Unrecognized);
    }
    // A journal which is still here was never synced, and only a committed write
    // removes it.
    if !absent(&journal) {
        let version: i64 = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(refusal)?;
        db.pragma_update(None, "user_version", version)
            .map_err(refusal)?;
    }
    db.execute_batch("COMMIT").map_err(refusal)?;
    witness.recheck().map_err(|_| Refusal::Unrecognized)
}

/// The count of saves which SQLite keeps in the header. A first save leaves one.
pub(crate) fn change_counter(header: &[u8; 72]) -> u32 {
    u32::from_be_bytes([header[24], header[25], header[26], header[27]])
}

/// Whether a synced journal can be what a stopped save of this store left. A save raises
/// the change counter by one, so the store holds the counter which the journal kept, or
/// the next one. A journal of another or a later copy of the store differs. A journal
/// from an empty store keeps no page, so only a first save can have left it.
pub(crate) fn left_by_this_store(journal: &Path, header: &[u8; 72]) -> bool {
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
    let counter = change_counter(header);
    if number(&fields[8..12]) == 0 {
        return counter == 1;
    }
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

pub(crate) fn absent(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(error) if error.kind() == ErrorKind::NotFound)
}

fn refusal(error: rusqlite::Error) -> Refusal {
    match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Refusal::Busy,
        _ => Refusal::Unrecognized,
    }
}
