//! A first save which stopped leaves a store which no save may create again.
//! The person's action completes that same creation: it only appends to the
//! owner record and only fills files which are proven empty. Every step reads
//! what is on disk first, so a second stop leaves the same action to continue.
use super::*;
use private_sqlite::restore_prepared_pair;
use std::os::unix::fs::FileExt;

const JOURNAL_HEADER_BYTES: usize = 28;
const JOURNAL_SIGNATURE: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];
// The header names the size of the database before the transaction, in pages.
const ORIGINAL_SIZE: std::ops::Range<usize> = 16..20;
// A first transaction which rolled back leaves at most its one header sector.
const HEADER_SECTOR_BYTES: u64 = 512;
// More steps than any creation needs: a store which asks for more is changing.
const MAX_STEPS: usize = 8;

/// What a page may say about a store which cannot be read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Stopped {
    SetUpAgain,
    FinishSave,
    NoStorage,
    CannotUse,
}

enum Found {
    /// Never used, or complete: there is nothing to offer.
    Ready,
    NoStorage,
    Unusable,
    /// A complete store whose later save stopped inside its transaction.
    Interrupted,
    Unfinished(Step),
}

/// The next write which completes a creation.
enum Step {
    Marker {
        written: Vec<u8>,
        rest: Vec<u8>,
    },
    Record {
        written: Vec<u8>,
        rest: Vec<u8>,
    },
    Files,
    RollBack,
    CutJournal,
    /// Both files are complete and empty: only the tables are missing.
    Tables,
}

/// Why the files of a store could not be classified.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in super::super) enum Failed {
    /// The system was short of something for a moment: the next reading may
    /// succeed, and nothing is known about the files.
    Passing,
    /// What is on disk is not what this store can hold.
    Finding,
}

impl From<io::Error> for Failed {
    fn from(error: io::Error) -> Self {
        match error.raw_os_error() {
            Some(libc::EMFILE | libc::ENFILE | libc::ENOMEM | libc::EINTR | libc::EAGAIN) => {
                Self::Passing
            }
            _ => Self::Finding,
        }
    }
}

impl From<Unconfirmed> for Failed {
    fn from(_: Unconfirmed) -> Self {
        Self::Finding
    }
}

fn opened(parent: &File, name: &CStr, flags: i32) -> io::Result<File> {
    #[cfg(test)]
    passing_failure::next_opening()?;
    open_child(parent, name, flags)
}

pub(in super::super) fn probe(parent: &File, name: &CStr) -> Result<Option<File>, Failed> {
    match opened(parent, name, libc::O_PATH) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(in super::super) fn readable(parent: &File, name: &CStr) -> Result<File, Failed> {
    Ok(opened(parent, name, libc::O_RDONLY | libc::O_NONBLOCK)?)
}

/// Lets a test refuse the next opening of a store's file, as a system which is
/// short of file handles would.
#[cfg(test)]
pub(crate) mod passing_failure {
    use std::{cell::Cell, io};

    thread_local! {
        static REFUSE: Cell<bool> = const { Cell::new(false) };
    }

    pub(crate) fn refuse_the_next_opening() {
        REFUSE.set(true);
    }

    pub(crate) fn waiting() -> bool {
        REFUSE.get()
    }

    pub(super) fn next_opening() -> io::Result<()> {
        if REFUSE.replace(false) {
            Err(io::Error::from_raw_os_error(libc::EMFILE))
        } else {
            Ok(())
        }
    }
}

/// The line which `written` is the beginning of. A device number may differ
/// from the one found today, because a restart can renumber the disk, so after
/// each of `free` the digits already written are kept. `None` when `written`
/// cannot be the beginning of this line.
fn continued(written: &[u8], line: &[u8], free: &[&str]) -> Option<Vec<u8>> {
    let mut full = line.to_vec();
    for key in free {
        let start = full
            .windows(key.len())
            .position(|found| found == key.as_bytes())?
            + key.len();
        let digits = |bytes: &[u8]| {
            bytes
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count()
        };
        if written.len() > start {
            let found = digits(&written[start..]);
            if found == 0 {
                return None;
            }
            let end = start + digits(&full[start..]);
            full.splice(start..end, written[start..start + found].iter().copied());
        }
    }
    full.starts_with(written).then_some(full)
}

/// The marker's witness with the device number which its own line holds.
fn marked(witness: ObjectWitness, line: &[u8]) -> Result<ObjectWitness, Unconfirmed> {
    let value: serde_json::Value = serde_json::from_slice(line).map_err(|_| Unconfirmed)?;
    let device = value["marker"]["device"].as_u64().ok_or(Unconfirmed)?;
    Ok(ObjectWitness { device, ..witness })
}

/// An error means that the facts could not be established now.
fn inspect(owner: &HeldWritingOwner<'_>, store: &StoreNames) -> Result<Found, Unconfirmed> {
    if !owner.current() {
        return Err(Unconfirmed);
    }
    let found = classify(owner, store);
    if !owner.current() {
        return Err(Unconfirmed);
    }
    // A file which is not this account's own, linked or replaced is a finding,
    // not a passing failure.
    match found {
        Ok(found) => Ok(found),
        Err(Failed::Finding) => Ok(Found::Unusable),
        Err(Failed::Passing) => Err(Unconfirmed),
    }
}

fn classify(owner: &HeldWritingOwner<'_>, store: &StoreNames) -> Result<Found, Failed> {
    // Only the report and private note stores have no request file.
    if store.requests.is_some() {
        return Err(Failed::Finding);
    }
    let control = owner.control_parent;
    let record = probe(control, store.record)?;
    let spent = probe(control, store.spent)?;
    let main = probe(owner.directory, store.files[0])?;
    let journal = probe(owner.directory, store.files[1])?;
    if probe(owner.directory, store.files[2])?.is_some()
        || probe(owner.directory, store.files[3])?.is_some()
    {
        return Ok(Found::Unusable);
    }
    if record.is_none() {
        return Ok(if spent.is_none() && main.is_none() && journal.is_none() {
            Found::NoStorage
        } else {
            Found::Unusable
        });
    }
    let record = readable(control, store.record)?;
    let bytes = read_record(&record)?;
    let mut lines = bytes.split_inclusive(|byte| *byte == b'\n');
    let first = lines.next().ok_or(Unconfirmed)?;
    let unused = recorded_unused(
        owner,
        store,
        &record,
        first.strip_suffix(b"\n").ok_or(Unconfirmed)?,
    )?;
    if unused.line()? != first {
        return Ok(Found::Unusable);
    }
    let mut whole = Vec::new();
    let mut partial: &[u8] = &[];
    for line in lines {
        if line.ends_with(b"\n") {
            whole.push(line);
        } else {
            partial = line;
        }
    }
    let marker = match &spent {
        Some(file) => {
            let witness = ObjectWitness::original(file, false)?;
            if witness.is_same_object(&unused.record) {
                return Ok(Found::Unusable);
            }
            let reader = readable(control, store.spent)?;
            let written = if reader.metadata()?.len() == 0 {
                Vec::new()
            } else {
                read_record(&reader)?
            };
            Some((witness, written))
        }
        None => None,
    };

    let Some(reserved_line) = whole.first() else {
        let Some((witness, written)) = marker else {
            return Ok(
                if partial.is_empty() && main.is_none() && journal.is_none() {
                    Found::Ready
                } else {
                    Found::Unusable
                },
            );
        };
        let line = spent_line(&unused, &witness)?;
        let Some(full) = continued(&written, &line, &["\"marker\":{\"device\":"]) else {
            return Ok(Found::Unusable);
        };
        if main.is_some() || journal.is_some() {
            return Ok(Found::Unusable);
        }
        if written != full {
            // The record names a marker only after the marker is complete.
            return Ok(if partial.is_empty() {
                Found::Unfinished(Step::Marker {
                    rest: full[written.len()..].to_vec(),
                    written,
                })
            } else {
                Found::Unusable
            });
        }
        let reserved = unused
            .with_phase(Phase::Reserved {
                spent: marked(witness, &full)?,
            })
            .line()?;
        return Ok(match continued(partial, &reserved, &[]) {
            Some(line) => Found::Unfinished(Step::Record {
                rest: line[partial.len()..].to_vec(),
                written: bytes,
            }),
            None => Found::Unusable,
        });
    };

    let reserved: OwnerRecord = serde_json::from_slice(reserved_line).map_err(|_| Unconfirmed)?;
    let Phase::Reserved { spent: recorded } = &reserved.phase else {
        return Ok(Found::Unusable);
    };
    if reserved
        != unused.with_phase(Phase::Reserved {
            spent: recorded.clone(),
        })
        || reserved.line()? != *reserved_line
    {
        return Ok(Found::Unusable);
    }
    let Some((witness, written)) = marker else {
        return Ok(Found::Unusable);
    };
    if !witness.is_same_object(recorded) || written != spent_line(&unused, recorded)? {
        return Ok(Found::Unusable);
    }
    let size = |file: &Option<File>| -> Result<Option<u64>, Failed> {
        file.as_ref()
            .map(|file| {
                ObjectWitness::original(file, false)?;
                Ok(file.metadata()?.len())
            })
            .transpose()
    };
    let main_bytes = size(&main)?;
    let journal_bytes = size(&journal)?;

    let Some(complete_line) = whole.get(1) else {
        if main_bytes.unwrap_or(0) != 0 || journal_bytes.unwrap_or(0) != 0 {
            return Ok(Found::Unusable);
        }
        let (Some(main), Some(journal)) = (&main, &journal) else {
            return Ok(if partial.is_empty() {
                Found::Unfinished(Step::Files)
            } else {
                Found::Unusable
            });
        };
        let line = reserved
            .complete(
                ObjectWitness::original(main, false)?,
                ObjectWitness::original(journal, false)?,
                None,
            )?
            .line()?;
        let free = ["\"main\":{\"device\":", "\"journal\":{\"device\":"];
        return Ok(match continued(partial, &line, &free) {
            Some(line) => Found::Unfinished(Step::Record {
                rest: line[partial.len()..].to_vec(),
                written: bytes,
            }),
            None => Found::Unusable,
        });
    };

    let complete: OwnerRecord = serde_json::from_slice(complete_line).map_err(|_| Unconfirmed)?;
    let Phase::Complete {
        main: original_main,
        journal: original_journal,
        requests: None,
        ..
    } = &complete.phase
    else {
        return Ok(Found::Unusable);
    };
    if whole.len() != 2
        || !partial.is_empty()
        || complete != reserved.complete(original_main.clone(), original_journal.clone(), None)?
        || complete.line()? != *complete_line
    {
        return Ok(Found::Unusable);
    }
    let (Some(main), Some(journal), Some(main_bytes), Some(journal_bytes)) =
        (&main, &journal, main_bytes, journal_bytes)
    else {
        return Ok(Found::Unusable);
    };
    if !matches(main, false, original_main) || !matches(journal, false, original_journal) {
        return Ok(Found::Unusable);
    }
    let mut header = [0; JOURNAL_HEADER_BYTES];
    let read = usize::try_from(journal_bytes)
        .unwrap_or(usize::MAX)
        .min(JOURNAL_HEADER_BYTES);
    readable(owner.directory, store.files[1])?.read_exact_at(&mut header[..read], 0)?;
    let active = header != [0; JOURNAL_HEADER_BYTES];
    // SQLite writes the signature when it syncs the journal; before that the
    // first bytes are zero.
    let signed = header.starts_with(&JOURNAL_SIGNATURE);
    let records_no_pages = read == JOURNAL_HEADER_BYTES
        && (signed || header[..JOURNAL_SIGNATURE.len()] == [0; 8])
        && header[ORIGINAL_SIZE] == [0; 4];
    Ok(match (main_bytes, active) {
        (0, _) if journal_bytes == 0 => Found::Unfinished(Step::Tables),
        (0, false) if journal_bytes <= HEADER_SECTOR_BYTES => Found::Unfinished(Step::CutJournal),
        (0, true) if records_no_pages => Found::Unfinished(Step::CutJournal),
        (0, _) => Found::Unusable,
        (_, true) if records_no_pages && signed => Found::Unfinished(Step::RollBack),
        (_, true) if read == JOURNAL_HEADER_BYTES && header[ORIGINAL_SIZE] != [0; 4] => {
            Found::Interrupted
        }
        (_, true) => Found::Unusable,
        (_, false) => Found::Ready,
    })
}

/// `None` when the store needs no action, so that a read which failed keeps its
/// ordinary answer.
pub(super) fn stopped(
    owner: &HeldWritingOwner<'_>,
    store: &'static StoreNames,
) -> Result<Option<Stopped>, Unconfirmed> {
    Ok(match inspect(owner, store)? {
        Found::Ready => None,
        Found::NoStorage => Some(Stopped::NoStorage),
        Found::Unusable => Some(Stopped::CannotUse),
        Found::Interrupted => Some(Stopped::FinishSave),
        Found::Unfinished(_) => Some(Stopped::SetUpAgain),
    })
}

/// Whether the tables are still missing after the creation was brought as far
/// as two complete, empty files. A store which needs nothing is left alone.
pub(super) fn complete_creation(
    owner: &HeldWritingOwner<'_>,
    store: &'static StoreNames,
    live: &dyn VisitCheck,
) -> Result<bool, Unconfirmed> {
    if !matches!(owner.access, WritingAccess::Write) {
        return Err(Unconfirmed);
    }
    for _ in 0..MAX_STEPS {
        if !live.current() {
            return Err(Unconfirmed);
        }
        match inspect(owner, store)? {
            Found::Ready => return Ok(false),
            Found::Unfinished(Step::Tables) => return Ok(true),
            Found::Unfinished(step) => perform(owner, store, live, step)?,
            _ => return Err(Unconfirmed),
        }
        #[cfg(test)]
        interruption::after_step()?;
    }
    Err(Unconfirmed)
}

/// Undo the transaction of a later save which stopped. A complete store without
/// one is left alone.
pub(super) fn finish_save(
    owner: &HeldWritingOwner<'_>,
    store: &'static StoreNames,
    live: &dyn VisitCheck,
) -> Result<(), Unconfirmed> {
    if !matches!(owner.access, WritingAccess::Write) {
        return Err(Unconfirmed);
    }
    match inspect(owner, store)? {
        Found::Ready => Ok(()),
        Found::Interrupted => end_stopped(owner, store, live),
        _ => Err(Unconfirmed),
    }
}

fn append(
    owner: &HeldWritingOwner<'_>,
    name: &CStr,
    written: &[u8],
    rest: &[u8],
) -> Result<(), Unconfirmed> {
    let file = open_child(owner.control_parent, name, libc::O_RDWR | libc::O_NONBLOCK)?;
    ObjectWitness::original(&file, false)?;
    append_owner(&file, owner.control_parent, written, rest)?;
    Ok(())
}

fn perform(
    owner: &HeldWritingOwner<'_>,
    store: &'static StoreNames,
    live: &dyn VisitCheck,
    step: Step,
) -> Result<(), Unconfirmed> {
    match step {
        Step::Marker { written, rest } => append(owner, store.spent, &written, &rest),
        Step::Record { written, rest } => append(owner, store.record, &written, &rest),
        Step::Files => {
            for name in &store.files[..2] {
                if absent(owner.directory, name) {
                    create_empty(owner.directory, name)?.sync_all()?;
                    owner.directory.sync_all()?;
                }
            }
            Ok(())
        }
        Step::RollBack => with_store(owner, store, live, |pair, custody| {
            let pair = pair.ok_or(Unconfirmed)?;
            if !custody.admit_content_writes() {
                return Err(Unconfirmed);
            }
            restore_prepared_pair(pair.write()?, custody).map_err(|_| Unconfirmed)
        }),
        Step::CutJournal => with_store(owner, store, live, |pair, custody| {
            let pair = pair.ok_or(Unconfirmed)?;
            let journal = pair.write_journal.ok_or(Unconfirmed)?;
            if !custody.admit_content_writes() {
                return Err(Unconfirmed);
            }
            journal.set_len(0)?;
            journal.sync_all()?;
            custody
                .originals_current(PreparedPairUse::AfterClose)
                .then_some(())
                .ok_or(Unconfirmed)
        }),
        Step::Tables => Err(Unconfirmed),
    }
}

/// Ends an action after a chosen number of its writes, as a stop would.
#[cfg(test)]
pub(crate) mod interruption {
    use super::Unconfirmed;
    use std::cell::Cell;

    thread_local! {
        static LEFT: Cell<Option<usize>> = const { Cell::new(None) };
    }

    pub(crate) fn after(writes: usize) {
        LEFT.set(Some(writes));
    }

    pub(super) fn after_step() -> Result<(), Unconfirmed> {
        match LEFT.get() {
            Some(1) => {
                LEFT.set(None);
                Err(Unconfirmed)
            }
            Some(left) => {
                LEFT.set(Some(left - 1));
                Ok(())
            }
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Failed, continued, passing_failure, probe};
    use std::{fs::File, io};

    const FREE: [&str; 1] = ["\"main\":{\"device\":"];

    #[test]
    fn only_a_passing_failure_of_the_system_is_not_a_finding() {
        let failed = |code| Failed::from(io::Error::from_raw_os_error(code));
        for code in [
            libc::EMFILE,
            libc::ENFILE,
            libc::ENOMEM,
            libc::EINTR,
            libc::EAGAIN,
        ] {
            assert_eq!(failed(code), Failed::Passing);
        }
        for code in [libc::ELOOP, libc::EACCES, libc::EIO, libc::ENOTDIR] {
            assert_eq!(failed(code), Failed::Finding);
        }
        let directory = File::open(env!("CARGO_MANIFEST_DIR")).unwrap();
        assert!(probe(&directory, c"no-such-store").unwrap().is_none());
        passing_failure::refuse_the_next_opening();
        assert_eq!(
            probe(&directory, c"Cargo.toml").err(),
            Some(Failed::Passing)
        );
        assert!(probe(&directory, c"Cargo.toml").unwrap().is_some());
    }

    #[test]
    fn a_partly_written_line_is_completed_whatever_device_number_it_holds() {
        let line = b"{\"main\":{\"device\":45,\"inode\":7}}\n";
        for written_device in ["45", "3", "123456"] {
            let written = format!("{{\"main\":{{\"device\":{written_device},\"inode\":7}}}}\n");
            for end in 0..=written.len() {
                let full = continued(&written.as_bytes()[..end], line, &FREE).unwrap();
                assert!(full.starts_with(&written.as_bytes()[..end]));
                assert!(full.ends_with(b",\"inode\":7}}\n"));
            }
        }
        assert_eq!(continued(b"", line, &FREE).unwrap(), line);
        assert!(continued(b"{\"main\":{\"device\":x", line, &FREE).is_none());
        assert!(continued(b"{\"main\":{\"device\":45,\"inode\":8", line, &FREE).is_none());
        assert!(continued(b"{\"other\"", line, &FREE).is_none());
    }
}
