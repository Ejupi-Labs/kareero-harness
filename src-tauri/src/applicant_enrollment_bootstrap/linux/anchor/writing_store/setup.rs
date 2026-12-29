//! Missing storage, created at the current applicant's explicit request after
//! enrollment. Only what an interrupted creation can leave is ever removed.
use super::*;

const JOURNAL_MAGIC: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MissingStorage {
    /// Setup can create an empty store without losing anything saved.
    NotSetUp,
    /// A save stopped before its history was closed. Finishing it loses nothing.
    Interrupted,
    /// Something else occupies the storage names. It stays as it is.
    Refused,
}

/// One private, singly linked object found under a fixed name.
struct Found {
    pin: File,
    witness: ObjectWitness,
}

impl Found {
    fn under(parent: &File, name: &CStr, directory: bool) -> Result<Option<Self>, Unconfirmed> {
        let flags = libc::O_PATH | if directory { libc::O_DIRECTORY } else { 0 };
        match open_child(parent, name, flags) {
            Ok(pin) => {
                let witness = ObjectWitness::original(&pin, directory)?;
                Ok(Some(Self { pin, witness }))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Unconfirmed),
        }
    }

    fn bytes(&self, limit: u64) -> Result<Vec<u8>, Unconfirmed> {
        let file = File::open(descriptor_path(&self.pin))?;
        let size = file.metadata()?.len();
        if size > limit {
            return Err(Unconfirmed);
        }
        let mut bytes = vec![0; usize::try_from(size).map_err(|_| Unconfirmed)?];
        file.read_exact_at(&mut bytes, 0)?;
        Ok(bytes)
    }
}

/// The objects of a creation that stopped before any direction could be saved.
#[derive(Default)]
struct Unfinished {
    record: Option<(Found, u64)>,
    history: Option<Found>,
    namespace: Option<(Found, File)>,
    main: Option<Found>,
    journal: Option<Found>,
}

pub(super) fn set_up(
    owner: &HeldWritingOwner<'_>,
    observe: &mut impl FnMut(WritingStorePoint) -> Result<(), Unconfirmed>,
) -> Result<PendingWritingStore, Unconfirmed> {
    if !matches!(owner.access, WritingAccess::Write) || !owner.current() {
        return Err(Unconfirmed);
    }
    // A completed store is opened as it is, whatever it already holds.
    if let Ok(existing) = read_ready(owner, Query::Open, observe) {
        return Ok(existing);
    }
    discard(owner, unfinished(owner)?)?;
    create(owner, || owner.current(), || owner.current(), observe)
}

/// What to say when the current applicant's store does not open. This reads
/// only. An error means that no statement about the storage can be made now.
pub(crate) fn missing_storage(owner: &HeldWritingOwner<'_>) -> Result<MissingStorage, Unconfirmed> {
    if !owner.current() || read_ready(owner, Query::Open, &mut |_| Ok(())).is_ok() {
        return Err(Unconfirmed);
    }
    let found = if finish::interrupted(owner).unwrap_or(false) {
        MissingStorage::Interrupted
    } else if unfinished(owner).is_ok() {
        MissingStorage::NotSetUp
    } else {
        MissingStorage::Refused
    };
    owner.current().then_some(found).ok_or(Unconfirmed)
}

// Creation order is record, directory, database, journal, history, the first
// database transaction, the first history entry and the completed record line.
fn unfinished(owner: &HeldWritingOwner<'_>) -> Result<Unfinished, Unconfirmed> {
    let mut found = Unfinished {
        history: Found::under(owner.control_parent, HISTORY, false)?,
        ..Unfinished::default()
    };
    let directory = Found::under(owner.workspace, NAMESPACE, true)?;
    let Some(record) = Found::under(owner.control_parent, RECORD, false)? else {
        return (found.history.is_none() && directory.is_none())
            .then_some(found)
            .ok_or(Unconfirmed);
    };
    let recorded = record.bytes(MAX_RECORD_BYTES)?;
    // A complete first line carries the numbers this creation was recorded
    // with. The creation's other objects were recorded with the same ones.
    let written = recorded
        .split_inclusive(|byte| *byte == b'\n')
        .next()
        .filter(|line| line.ends_with(b"\n"))
        .and_then(|line| serde_json::from_slice::<OwnerRecord>(line).ok())
        .map(|first| first.record)
        .filter(|first| first.is_same_object(&record.witness));
    let found_record = record.witness.clone();
    let as_recorded = |witness: &ObjectWitness| match &written {
        Some(written) if witness.device == found_record.device => ObjectWitness {
            device: written.device,
            ..witness.clone()
        },
        _ => witness.clone(),
    };
    let reservation = OwnerRecord::reservation(owner, as_recorded(&record.witness));
    let reserved = record_line(&reservation)?;
    found.record = Some((record, reserved.len().min(recorded.len()) as u64));
    if recorded.len() < reserved.len() {
        return (reserved.starts_with(&recorded) && found.history.is_none() && directory.is_none())
            .then_some(found)
            .ok_or(Unconfirmed);
    }
    let completion = recorded
        .strip_prefix(reserved.as_slice())
        .filter(|rest| !rest.contains(&b'\n'))
        .ok_or(Unconfirmed)?;
    let Some(directory) = directory else {
        return (found.history.is_none() && completion.is_empty())
            .then_some(found)
            .ok_or(Unconfirmed);
    };
    let held = open_child(owner.workspace, NAMESPACE, DIRECTORY)?;
    if !matches(&held, true, &directory.witness) {
        return Err(Unconfirmed);
    }
    for entry in std::fs::read_dir(descriptor_path(&held))? {
        let name = entry?.file_name();
        let name = name.as_encoded_bytes();
        if name != MAIN.to_bytes() && name != JOURNAL.to_bytes() {
            return Err(Unconfirmed);
        }
    }
    found.main = Found::under(&held, MAIN, false)?;
    found.journal = Found::under(&held, JOURNAL, false)?;
    let identity = match (&found.main, &found.journal, &found.history) {
        (Some(main), Some(journal), Some(history)) => Some(reservation.complete(StoreObjects {
            namespace: &as_recorded(&directory.witness),
            main: &as_recorded(&main.witness),
            journal: &as_recorded(&journal.witness),
            history: &as_recorded(&history.witness),
        })?),
        _ => None,
    };
    if !completion.is_empty()
        && !record_line(identity.as_ref().ok_or(Unconfirmed)?)?.starts_with(completion)
    {
        return Err(Unconfirmed);
    }
    let history = match &found.history {
        Some(history) => history.bytes(MAX_PAIR_BYTES)?,
        None => Vec::new(),
    };
    if !history.is_empty()
        && !history::holds_at_most_genesis(
            &history,
            &identity.as_ref().ok_or(Unconfirmed)?.scope()?,
        )
    {
        return Err(Unconfirmed);
    }
    let journal = match &found.journal {
        Some(journal) => journal.bytes(MAX_PAIR_BYTES)?,
        None => Vec::new(),
    };
    let database = match &found.main {
        Some(main) => main.bytes(MAX_PAIR_BYTES)?,
        None => Vec::new(),
    };
    found.namespace = Some((directory, held));
    if database.is_empty() {
        // SQLite's own journal is either cleared or starts with its signature.
        let start = &journal[..journal.len().min(JOURNAL_MAGIC.len())];
        if !start.iter().all(|byte| *byte == 0) && !JOURNAL_MAGIC.starts_with(start) {
            return Err(Unconfirmed);
        }
    } else if unfinished_first_transaction(&journal) {
        // The journal restores an empty database, so nothing was ever saved.
        if !history.is_empty() || identity.is_none() {
            return Err(Unconfirmed);
        }
    } else {
        require_empty_genesis(
            owner,
            identity.as_ref().ok_or(Unconfirmed)?,
            &recorded,
            &found,
        )?;
    }
    Ok(found)
}

// A rollback journal records the database size before its transaction. Only the
// very first transaction of a store starts from no pages.
fn unfinished_first_transaction(journal: &[u8]) -> bool {
    journal.starts_with(&JOURNAL_MAGIC) && journal.get(16..20) == Some([0; 4].as_slice())
}

/// The closed database is this applicant's empty store and nothing more.
fn require_empty_genesis(
    owner: &HeldWritingOwner<'_>,
    identity: &OwnerRecord,
    recorded: &[u8],
    found: &Unfinished,
) -> Result<(), Unconfirmed> {
    let (Some((record, _)), Some(history), Some((_, directory)), Some(main), Some(journal)) = (
        &found.record,
        &found.history,
        &found.namespace,
        &found.main,
        &found.journal,
    ) else {
        return Err(Unconfirmed);
    };
    let originals = OriginalContinuity::new()?;
    let record_content = OriginalContinuity::new()?;
    let pair_contents = OriginalContinuity::new()?;
    originals.observe(&record.pin, false)?;
    record_content.observe(&record.pin, true)?;
    originals.observe(&history.pin, false)?;
    originals.observe(directory, false)?;
    for leaf in [&main.pin, &journal.pin] {
        originals.observe(leaf, false)?;
        pair_contents.observe(leaf, true)?;
    }
    let routes = StoreContinuity {
        record_name: NamespaceContinuity::observe(owner.control_parent, &[RECORD])?,
        history_name: NamespaceContinuity::observe(owner.control_parent, &[HISTORY])?,
        namespace_name: NamespaceContinuity::observe(owner.workspace, &[NAMESPACE])?,
        leaf_names: NamespaceContinuity::observe_all(directory)?,
        originals,
    };
    let record = File::open(descriptor_path(&record.pin))?;
    let history = HistoryWitness::held(File::open(descriptor_path(&history.pin))?)?;
    let read_journal = File::open(descriptor_path(&journal.pin))?;
    let custody = PairCustody {
        owner,
        identity,
        expected_record: recorded,
        record: &record,
        history: &history,
        directory,
        main: &main.pin,
        journal: &read_journal,
        routes: &routes,
        record_content: &record_content,
        pair_content: PairContent::Passive(&pair_contents),
    };
    let scope = identity.scope()?;
    read_prepared_pair(custody.prepared(&read_journal), &custody, |rows| {
        schema::require_genesis(rows, &scope, owner.principal, owner.receipt)
    })
    .map_err(|_| Unconfirmed)?;
    custody.current().then_some(()).ok_or(Unconfirmed)
}

// Each step leaves a state that `unfinished` accepts, so an interrupted removal
// is finished by the same action. The record goes last.
fn discard(owner: &HeldWritingOwner<'_>, found: Unfinished) -> Result<(), Unconfirmed> {
    if !owner.current() {
        return Err(Unconfirmed);
    }
    if let Some((record, reserved)) = &found.record {
        shorten(record, *reserved)?;
    }
    if let Some(main) = &found.main {
        shorten(main, 0)?;
    }
    if let Some(history) = &found.history {
        remove(owner.control_parent, HISTORY, history, false)?;
    }
    if let Some((namespace, directory)) = &found.namespace {
        if let Some(journal) = &found.journal {
            remove(directory, JOURNAL, journal, false)?;
        }
        if let Some(main) = &found.main {
            remove(directory, MAIN, main, false)?;
        }
        remove(owner.workspace, NAMESPACE, namespace, true)?;
    }
    if let Some((record, _)) = &found.record {
        remove(owner.control_parent, RECORD, record, false)?;
    }
    owner.current().then_some(()).ok_or(Unconfirmed)
}

fn shorten(found: &Found, length: u64) -> Result<(), Unconfirmed> {
    let file = OpenOptions::new()
        .write(true)
        .open(descriptor_path(&found.pin))?;
    if !matches(&file, false, &found.witness) {
        return Err(Unconfirmed);
    }
    if file.metadata()?.len() > length {
        file.set_len(length)?;
        file.sync_all()?;
    }
    Ok(())
}

fn remove(parent: &File, name: &CStr, found: &Found, directory: bool) -> Result<(), Unconfirmed> {
    let flags = if directory { libc::AT_REMOVEDIR } else { 0 };
    if !named(parent, name, directory, &found.witness)
        || unsafe { libc::unlinkat(parent.as_raw_fd(), name.as_ptr(), flags) } != 0
    {
        return Err(Unconfirmed);
    }
    parent.sync_all()?;
    Ok(())
}
