//! One isolated direction store under freshly held original applicant custody.
//! The immutable account owner binds the prepared pair and its independent history.
use super::*;
use crate::recorded_object::RecordedObject;
use private_sqlite::{
    PreparedPair, PreparedPairCustody, PreparedPairResult, PreparedPairUse, PreparedRows,
    PrivateStore, PrivateStoreUnavailable, read_prepared_pair, write_prepared_pair,
};
use std::os::{
    fd::AsFd,
    unix::fs::{FileExt, OpenOptionsExt},
};

mod direction;
mod finish;
mod history;
mod schema;
mod setup;
use direction::OperationOutcome;
pub(crate) use direction::{
    DirectionAction, DirectionContent, DirectionIntent, DirectionRevision, DirectionRevisionState,
    WritingStoreObservation, WritingStoreSnapshot, WritingStoreState,
};
#[cfg(test)]
pub(crate) use direction::{DirectionActor, DirectionReceipt};
use direction::{Ledger, Query};
use history::{HistoryWitness, LastEntry, Phase};
pub(crate) use setup::{MissingStorage, missing_storage};

const RECORD: &CStr = c"writing-preferences.owner.json";
const HISTORY: &CStr = c"writing-preferences.history";
const NAMESPACE: &CStr = c"writing-preferences";
const MAIN: &CStr = c"direction.sqlite3";
const JOURNAL: &CStr = c"direction.sqlite3-journal";
const WAL: &CStr = c"direction.sqlite3-wal";
const SHM: &CStr = c"direction.sqlite3-shm";
// Version two binds the independent history. A prior owner is held, never upgraded.
const VERSION: u8 = 2;
const MAX_RECORD_BYTES: u64 = 16 * 1024;
const MAX_PAIR_BYTES: u64 = 32 * 1024 * 1024;

pub(crate) enum WritingStoreRequest<'a> {
    Initialize(&'a mut Option<WritingStoreInitialization>),
    /// The current applicant's explicit request for storage that is missing.
    SetUp,
    /// The current applicant's explicit request to finish a save that stopped.
    Finish,
    Open,
    #[cfg(test)]
    Check(Uuid),
    CheckIntent(DirectionIntent),
    Source {
        direction: Uuid,
        revision: u64,
    },
    /// Several recorded revisions from one opening of the store.
    Sources(Vec<(Uuid, u64)>),
    Commit(DirectionIntent),
}

/// A one-use authorization from the fresh, independently verified original
/// setup. Retain the native confirmation and deny-only observations until the
/// same current applicant admits initialization under exclusive custody.
pub(crate) struct WritingStoreInitialization {
    setup: crate::applicant_enrollment_review::FreshWritingSetup,
    owner: PendingWritingOwner,
    principal: u32,
    workspace: ObjectWitness,
    control_parent: ObjectWitness,
    record_absence: NamespaceContinuity,
    namespace_absence: NamespaceContinuity,
}

impl WritingStoreInitialization {
    fn current(&self, owner: &HeldWritingOwner<'_>) -> bool {
        self.setup.current()
            && self.owner.matches(owner)
            && self.setup.receipt() == owner.receipt
            && self.principal == owner.principal
            && &self.workspace == owner.workspace_original
            && &self.control_parent == owner.control_original
            && self.record_absence.current()
            && self.namespace_absence.current()
            && absent(owner.control_parent, RECORD)
            && absent(owner.control_parent, HISTORY)
            && absent(owner.workspace, NAMESPACE)
            && self.record_absence.current()
            && self.namespace_absence.current()
            && self.owner.matches(owner)
            && self.setup.current()
    }
}

/// Only the native proof of a fresh completed setup may issue a first-use
/// permit. An enrollment receipt or the absence of a store is insufficient.
pub(crate) fn issue_confirmed_initialization(
    config: &Path,
    workspace: &Path,
    setup: crate::applicant_enrollment_review::FreshWritingSetup,
) -> Result<WritingStoreInitialization, Unconfirmed> {
    with_protected_writing(config, workspace, WritingAccess::Read, |owner| {
        if setup.receipt() != owner.receipt || !setup.current() || !owner.current() {
            return Err(Unconfirmed);
        }
        let permit = WritingStoreInitialization {
            setup,
            owner: owner.pending_owner(),
            principal: owner.principal,
            workspace: owner.workspace_original.clone(),
            control_parent: owner.control_original.clone(),
            record_absence: NamespaceContinuity::observe(owner.control_parent, &[RECORD, HISTORY])?,
            namespace_absence: NamespaceContinuity::observe(owner.workspace, &[NAMESPACE])?,
        };
        permit.current(owner).then_some(permit).ok_or(Unconfirmed)
    })
}

#[cfg(test)]
pub(crate) fn issue_fixture_initialization(
    config: &Path,
    workspace: &Path,
    setup: crate::applicant_enrollment_review::FreshWritingSetup,
) -> Result<WritingStoreInitialization, Unconfirmed> {
    issue_confirmed_initialization(config, workspace, setup)
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum WritingStorePoint {
    ReservationDurable,
    PairDurable,
    GenesisClosed,
    ReadOriginalClosed,
    IntentStarted,
    IntentPairClosed,
    IntentDurable,
    SuccessorStarted,
    SuccessorPairClosed,
    SuccessorClosed,
}

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RecordState {
    Reserved,
    Complete,
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnerRecord {
    version: u8,
    state: RecordState,
    principal: u32,
    receipt: EnrollmentReceipt,
    record: ObjectWitness,
    control_parent: ObjectWitness,
    workspace: ObjectWitness,
    writing_directory: ObjectWitness,
    settlement: ObjectWitness,
    #[serde(skip_serializing_if = "Option::is_none")]
    namespace: Option<ObjectWitness>,
    #[serde(skip_serializing_if = "Option::is_none")]
    main: Option<ObjectWitness>,
    #[serde(skip_serializing_if = "Option::is_none")]
    journal: Option<ObjectWitness>,
    #[serde(skip_serializing_if = "Option::is_none")]
    history: Option<ObjectWitness>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reservation_digest: Option<[u8; 32]>,
}

struct StoreObjects<'a> {
    namespace: &'a ObjectWitness,
    main: &'a ObjectWitness,
    journal: &'a ObjectWitness,
    history: &'a ObjectWitness,
}

impl OwnerRecord {
    fn reservation(owner: &HeldWritingOwner<'_>, record: ObjectWitness) -> Self {
        Self {
            version: VERSION,
            state: RecordState::Reserved,
            principal: owner.principal,
            receipt: owner.receipt.clone(),
            record,
            control_parent: owner.control_original.clone(),
            workspace: owner.workspace_original.clone(),
            writing_directory: owner.original.clone(),
            settlement: owner.settlement.clone(),
            namespace: None,
            main: None,
            journal: None,
            history: None,
            reservation_digest: None,
        }
    }

    fn complete(&self, pair: StoreObjects<'_>) -> Result<Self, Unconfirmed> {
        Ok(Self {
            state: RecordState::Complete,
            namespace: Some(pair.namespace.clone()),
            main: Some(pair.main.clone()),
            journal: Some(pair.journal.clone()),
            history: Some(pair.history.clone()),
            reservation_digest: Some(digest(&record_line(self)?)),
            ..self.clone()
        })
    }

    fn objects(&self) -> Result<StoreObjects<'_>, Unconfirmed> {
        let pair = StoreObjects {
            namespace: self.namespace.as_ref().ok_or(Unconfirmed)?,
            main: self.main.as_ref().ok_or(Unconfirmed)?,
            journal: self.journal.as_ref().ok_or(Unconfirmed)?,
            history: self.history.as_ref().ok_or(Unconfirmed)?,
        };
        if pair.main.is_same_object(pair.journal)
            || pair.main.is_same_object(&self.record)
            || pair.journal.is_same_object(&self.record)
            || pair.history.is_same_object(&self.record)
            || pair.history.is_same_object(pair.main)
            || pair.history.is_same_object(pair.journal)
            || pair.namespace.is_same_object(&self.workspace)
            || pair.namespace.is_same_object(&self.writing_directory)
            || pair.namespace.is_same_object(&self.control_parent)
        {
            return Err(Unconfirmed);
        }
        Ok(pair)
    }

    fn scope(&self) -> Result<[u8; 32], Unconfirmed> {
        Ok(digest(&record_line(self)?))
    }
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn record_line(record: &OwnerRecord) -> Result<Vec<u8>, Unconfirmed> {
    let mut line = serde_json::to_vec(record).map_err(|_| Unconfirmed)?;
    line.push(b'\n');
    Ok(line)
}

pub(super) fn read_record(file: &File) -> Result<Vec<u8>, Unconfirmed> {
    let size = file.metadata()?.len();
    if size == 0 || size > MAX_RECORD_BYTES {
        return Err(Unconfirmed);
    }
    let mut bytes = vec![0; usize::try_from(size).map_err(|_| Unconfirmed)?];
    file.read_exact_at(&mut bytes, 0)?;
    if file.metadata()?.len() != size {
        return Err(Unconfirmed);
    }
    Ok(bytes)
}

fn parse_complete(
    bytes: &[u8],
    owner: &HeldWritingOwner<'_>,
    file: &File,
) -> Result<OwnerRecord, Unconfirmed> {
    let contents = bytes.strip_suffix(b"\n").ok_or(Unconfirmed)?;
    let mut lines = contents.split(|byte| *byte == b'\n');
    let reserved: OwnerRecord =
        serde_json::from_slice(lines.next().ok_or(Unconfirmed)?).map_err(|_| Unconfirmed)?;
    let complete: OwnerRecord =
        serde_json::from_slice(lines.next().ok_or(Unconfirmed)?).map_err(|_| Unconfirmed)?;
    // Later comparisons and the storage scope use the recorded witness.
    let record = reserved.record.rejoin(file, false)?.clone();
    let expected = OwnerRecord::reservation(owner, record);
    if lines.next().is_some()
        || reserved != expected
        || complete != reserved.complete(complete.objects()?)?
    {
        return Err(Unconfirmed);
    }
    let mut canonical = record_line(&reserved)?;
    canonical.extend(record_line(&complete)?);
    if bytes != canonical.as_slice() {
        return Err(Unconfirmed);
    }
    Ok(complete)
}

pub(super) fn matches(file: &File, directory: bool, expected: &ObjectWitness) -> bool {
    expected.rejoin(file, directory).is_ok()
}

pub(super) fn named(parent: &File, name: &CStr, directory: bool, expected: &ObjectWitness) -> bool {
    let flags = libc::O_PATH | if directory { libc::O_DIRECTORY } else { 0 };
    open_child(parent, name, flags).is_ok_and(|file| matches(&file, directory, expected))
}

pub(super) fn absent(parent: &File, name: &CStr) -> bool {
    matches!(
        open_child(parent, name, libc::O_PATH),
        Err(error) if error.kind() == io::ErrorKind::NotFound
    )
}

fn exact_pair_names(directory: &File) -> Result<bool, Unconfirmed> {
    let entries = std::fs::read_dir(descriptor_path(directory))?;
    let mut main = false;
    let mut journal = false;
    for entry in entries {
        let entry = entry?;
        match entry.file_name().as_encoded_bytes() {
            name if name == MAIN.to_bytes() && !main => main = true,
            name if name == JOURNAL.to_bytes() && !journal => journal = true,
            _ => return Ok(false),
        }
    }
    Ok(main && journal)
}

// Only monitor queues survive the bounded native callback. In particular no
// held account, writing directory, SQLite or rollback journal descriptor does.
#[derive(Clone)]
struct StoreContinuity {
    record_name: NamespaceContinuity,
    history_name: NamespaceContinuity,
    namespace_name: NamespaceContinuity,
    leaf_names: NamespaceContinuity,
    originals: OriginalContinuity,
}

impl StoreContinuity {
    fn current(&self) -> bool {
        self.record_name.current()
            && self.history_name.current()
            && self.namespace_name.current()
            && self.leaf_names.current()
            && self.originals.current()
    }
}

#[derive(Clone)]
struct StoreProof {
    routes: StoreContinuity,
    record_contents: OriginalContinuity,
    history_contents: OriginalContinuity,
    pair_contents: OriginalContinuity,
}

impl StoreProof {
    fn current(&self) -> bool {
        self.routes.current()
            && self.record_contents.current()
            && self.history_contents.current()
            && self.pair_contents.current()
            && self.routes.current()
    }
}

struct PairCustody<'a> {
    owner: &'a HeldWritingOwner<'a>,
    identity: &'a OwnerRecord,
    expected_record: &'a [u8],
    record: &'a File,
    history: &'a HistoryWitness,
    directory: &'a File,
    main: &'a File,
    journal: &'a File,
    routes: &'a StoreContinuity,
    record_content: &'a OriginalContinuity,
    pair_content: PairContent<'a>,
}

#[derive(Clone, Copy)]
enum PairContent<'a> {
    Passive(&'a OriginalContinuity),
    Writing(&'a PreparedRegistryContent),
}

impl PairCustody<'_> {
    fn current(&self) -> bool {
        self.owner.current() && self.pair_facts_current() && self.owner.current()
    }

    /// Everything this store proves, without the owner who lent it.
    fn pair_facts_current(&self) -> bool {
        let Ok(pair) = self.identity.objects() else {
            return false;
        };
        self.routes.current()
            && self.record_content.current()
            && matches(self.record, false, &self.identity.record)
            && named(
                self.owner.control_parent,
                RECORD,
                false,
                &self.identity.record,
            )
            && read_record(self.record).is_ok_and(|bytes| bytes.as_slice() == self.expected_record)
            && matches(&self.history.file, false, pair.history)
            && named(self.owner.control_parent, HISTORY, false, pair.history)
            && self.history.current()
            && matches(self.directory, true, pair.namespace)
            && named(self.owner.workspace, NAMESPACE, true, pair.namespace)
            && matches(self.main, false, pair.main)
            && named(self.directory, MAIN, false, pair.main)
            && matches(self.journal, false, pair.journal)
            && named(self.directory, JOURNAL, false, pair.journal)
            && self
                .main
                .metadata()
                .is_ok_and(|meta| meta.len() <= MAX_PAIR_BYTES)
            && self
                .journal
                .metadata()
                .is_ok_and(|meta| meta.len() <= MAX_PAIR_BYTES)
            && exact_pair_names(self.directory).unwrap_or(false)
            && self.watches_current()
    }

    /// Every armed watch of this store. A watch keeps a change which it has
    /// seen, so this also refuses an object that was put back.
    fn watches_current(&self) -> bool {
        (match self.pair_content {
            PairContent::Passive(proof) => proof.current(),
            PairContent::Writing(content) => content.current(),
        }) && self.record_content.current()
            && self.history.current()
            && self.routes.current()
    }

    /// Answer one file operation. `change` moves the content watches to the
    /// next stage of a write between two readings of all own facts.
    fn answer(&self, change: Option<&dyn Fn() -> bool>) -> bool {
        let facts = || self.owner.own_facts_current() && self.pair_facts_current();
        self.owner.verify_around(
            || facts() && change.is_none_or(|change| change() && facts()),
            || self.watches_current(),
        )
    }

    fn prepared<'a>(&'a self, journal: &'a File) -> PreparedPair<'a> {
        PreparedPair {
            main: PrivateStore {
                root_path: &self.owner.workspace_location,
                root: self.owner.workspace.as_fd(),
                directory_name: NAMESPACE.to_str().expect("fixed namespace"),
                directory: self.directory.as_fd(),
                leaf_name: MAIN.to_str().expect("fixed main name"),
                leaf: self.main.as_fd(),
            },
            journal: journal.as_fd(),
        }
    }
}

impl PreparedPairCustody for PairCustody<'_> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        match self.pair_content {
            PairContent::Writing(content) if at == PreparedPairUse::BeforeClose => {
                self.answer(Some(&|| {
                    content.finish_pager_write(self.main, self.journal)
                }))
            }
            _ => self.answer(None),
        }
    }

    fn admit_content_writes(&self) -> bool {
        let PairContent::Writing(content) = self.pair_content else {
            return false;
        };
        matches!(self.owner.access, WritingAccess::Write)
            && self.answer(Some(&|| content.begin_pager_write()))
    }
}

pub(crate) struct PendingWritingStore {
    result: WritingStoreObservation,
    query: Query,
    identity: OwnerRecord,
    proof: StoreProof,
}

pub(crate) struct ReleasedWritingStore {
    result: WritingStoreObservation,
    prior: StoreProof,
    fresh: StoreProof,
    // Kept private: only a purpose- and input-specific binding may leave the
    // original protected store. Staged local preparation has no ordinary caller yet.
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "protected local preparation has no ordinary caller yet"
        )
    )]
    identity: OwnerRecord,
}

impl PendingWritingStore {
    // Rejoin the entire original store under the fresh applicant and writing
    // lock. A momentary name or content change while the result waited is held.
    pub(crate) fn release(
        self,
        owner: &HeldWritingOwner<'_>,
    ) -> Result<ReleasedWritingStore, Unconfirmed> {
        if !self.proof.current() {
            return Err(Unconfirmed);
        }
        // Release repeats only the exact passive query, including the original
        // operation and its current head. It never repeats a mutation.
        let fresh = read_ready(owner, self.query, &mut |_| Ok(()))?;
        if self.identity != fresh.identity
            || self.result != fresh.result
            || !self.proof.current()
            || !fresh.proof.current()
        {
            return Err(Unconfirmed);
        }
        Ok(ReleasedWritingStore {
            identity: self.identity,
            result: self.result,
            prior: self.proof,
            fresh: fresh.proof,
        })
    }
}

impl ReleasedWritingStore {
    pub(crate) fn current(&self) -> bool {
        self.prior.current() && self.fresh.current()
    }

    pub(crate) fn outcome(self) -> Result<WritingStoreObservation, Unconfirmed> {
        self.current().then_some(self.result).ok_or(Unconfirmed)
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "protected local preparation has no ordinary caller yet"
        )
    )]
    pub(crate) fn observation(&self) -> Result<&WritingStoreObservation, Unconfirmed> {
        self.current().then_some(&self.result).ok_or(Unconfirmed)
    }

    /// A fixed-length, domain-specific commitment for one exact preparation.
    /// The private store-scope digest includes the original applicant and
    /// physical storage witness. It is never a separate value in a reply.
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "protected local preparation has no ordinary caller yet"
        )
    )]
    pub(crate) fn local_preparation_binding(&self, input: &[u8]) -> Result<String, Unconfirmed> {
        if !self.current() {
            return Err(Unconfirmed);
        }
        let mut hash = Sha256::new();
        hash.update(b"kareero-writing-local-letter-preparation-v1");
        hash.update(self.identity.scope()?);
        hash.update(Sha256::digest(input));
        let binding = format!("{:x}", hash.finalize());
        self.current().then_some(binding).ok_or(Unconfirmed)
    }
}

pub(crate) fn prepare(
    owner: &HeldWritingOwner<'_>,
    request: WritingStoreRequest<'_>,
    mut observe: impl FnMut(WritingStorePoint) -> Result<(), Unconfirmed>,
) -> Result<PendingWritingStore, Unconfirmed> {
    let query = match request {
        WritingStoreRequest::Initialize(permit) => return initialize(owner, permit, &mut observe),
        WritingStoreRequest::SetUp => return setup::set_up(owner, &mut observe),
        WritingStoreRequest::Finish => return finish::finish(owner, &mut observe),
        WritingStoreRequest::Commit(intent) => return commit(owner, intent, &mut observe),
        WritingStoreRequest::Open => Query::Open,
        WritingStoreRequest::Sources(wanted) => Query::Sources(wanted),
        #[cfg(test)]
        WritingStoreRequest::Check(operation) if !operation.is_nil() => Query::Check(operation),
        WritingStoreRequest::CheckIntent(intent) if intent.valid() => Query::Replay(intent),
        WritingStoreRequest::Source {
            direction,
            revision,
        } if !direction.is_nil() && revision > 0 => Query::Source {
            direction,
            revision,
        },
        _ => return Err(Unconfirmed),
    };
    read_ready(owner, query, &mut observe)
}

struct ReadyStore<'a> {
    owner: &'a HeldWritingOwner<'a>,
    identity: OwnerRecord,
    expected_record: Vec<u8>,
    record: File,
    history: HistoryWitness,
    directory: File,
    main: File,
    journal: File,
    routes: StoreContinuity,
    record_contents: OriginalContinuity,
    pair_contents: OriginalContinuity,
}

impl<'a> ReadyStore<'a> {
    fn open(owner: &'a HeldWritingOwner<'a>) -> Result<Self, Unconfirmed> {
        #[cfg(test)]
        store_openings::count();
        Self::open_with(owner, HistoryWitness::open)
    }

    fn open_with(
        owner: &'a HeldWritingOwner<'a>,
        hold_history: impl FnOnce(File, &[u8; 32]) -> Result<HistoryWitness, Unconfirmed>,
    ) -> Result<Self, Unconfirmed> {
        if !owner.current() {
            return Err(Unconfirmed);
        }
        let record_name = NamespaceContinuity::observe(owner.control_parent, &[RECORD])?;
        let history_name = NamespaceContinuity::observe(owner.control_parent, &[HISTORY])?;
        let namespace_name = NamespaceContinuity::observe(owner.workspace, &[NAMESPACE])?;
        let originals = OriginalContinuity::new()?;
        let record_contents = OriginalContinuity::new()?;
        let pair_contents = OriginalContinuity::new()?;
        let record_pin = open_child(owner.control_parent, RECORD, libc::O_PATH)?;
        let record_original = ObjectWitness::original(&record_pin, false)?;
        originals.observe(&record_pin, false)?;
        record_contents.observe(&record_pin, true)?;
        let record = File::open(descriptor_path(&record_pin))?;
        if !matches(&record, false, &record_original)
            || !record_name.current()
            || !record_contents.current()
        {
            return Err(Unconfirmed);
        }
        let expected_record = read_record(&record)?;
        let identity = parse_complete(&expected_record, owner, &record)?;
        let pair = identity.objects()?;
        let history_pin = open_child(owner.control_parent, HISTORY, libc::O_PATH)?;
        if !matches(&history_pin, false, pair.history) || !history_name.current() {
            return Err(Unconfirmed);
        }
        originals.observe(&history_pin, false)?;
        let history_file = File::open(descriptor_path(&history_pin))?;
        if !matches(&history_file, false, pair.history) {
            return Err(Unconfirmed);
        }
        let history = hold_history(history_file, &identity.scope()?)?;
        let directory = open_child(owner.workspace, NAMESPACE, DIRECTORY)?;
        if !matches(&directory, true, pair.namespace) || !namespace_name.current() {
            return Err(Unconfirmed);
        }
        originals.observe(&directory, false)?;
        let leaf_names = NamespaceContinuity::observe_all(&directory)?;
        let main = open_child(&directory, MAIN, libc::O_PATH)?;
        let journal_pin = open_child(&directory, JOURNAL, libc::O_PATH)?;
        if !matches(&main, false, pair.main) || !matches(&journal_pin, false, pair.journal) {
            return Err(Unconfirmed);
        }
        for file in [&main, &journal_pin] {
            originals.observe(file, false)?;
            pair_contents.observe(file, true)?;
        }
        let journal = File::open(descriptor_path(&journal_pin))?;
        let routes = StoreContinuity {
            record_name,
            history_name,
            namespace_name,
            leaf_names,
            originals,
        };
        let ready = Self {
            owner,
            identity,
            expected_record,
            record,
            history,
            directory,
            main,
            journal,
            routes,
            record_contents,
            pair_contents,
        };
        ready
            .current(&ready.pair_contents)
            .then_some(ready)
            .ok_or(Unconfirmed)
    }

    fn custody<'b>(&'b self, journal: &'b File, pair_content: PairContent<'b>) -> PairCustody<'b> {
        PairCustody {
            owner: self.owner,
            identity: &self.identity,
            expected_record: &self.expected_record,
            record: &self.record,
            history: &self.history,
            directory: &self.directory,
            main: &self.main,
            journal,
            routes: &self.routes,
            record_content: &self.record_contents,
            pair_content,
        }
    }

    fn current(&self, contents: &OriginalContinuity) -> bool {
        self.custody(&self.journal, PairContent::Passive(contents))
            .current()
    }

    fn record_effect(
        &mut self,
        pair_content: PairContent<'_>,
        phase: Phase,
        state: Option<[u8; 32]>,
        intent: &DirectionIntent,
    ) -> Result<(), Unconfirmed> {
        if !self.custody(&self.journal, pair_content).current() {
            return Err(Unconfirmed);
        }
        self.history
            .record(self.owner.control_parent, phase, state, intent)?;
        self.custody(&self.journal, pair_content)
            .current()
            .then_some(())
            .ok_or(Unconfirmed)
    }

    fn read_ledger(&self, pair_content: PairContent<'_>) -> Result<Ledger, Unconfirmed> {
        let custody = self.custody(&self.journal, pair_content);
        let scope = self.identity.scope()?;
        let ledger = read_prepared_pair(custody.prepared(&self.journal), &custody, |rows| {
            direction::load(rows, &scope, self.owner.principal, self.owner.receipt)
        })
        .map_err(|_| Unconfirmed)?;
        custody.current().then_some(ledger).ok_or(Unconfirmed)
    }

    fn observation(
        &self,
        ledger: &Ledger,
        query: &Query,
    ) -> Result<WritingStoreObservation, Unconfirmed> {
        let snapshot = self.history.qualify(ledger, &self.identity.scope()?)?;
        Ok(WritingStoreObservation {
            applicant_label: self.owner.applicant_label.to_owned(),
            outcome: ledger.project(query).map_err(|_| Unconfirmed)?,
            snapshot,
        })
    }

    fn read(
        &self,
        query: &Query,
        contents: &OriginalContinuity,
        observe: &mut impl FnMut(WritingStorePoint) -> Result<(), Unconfirmed>,
    ) -> Result<WritingStoreObservation, Unconfirmed> {
        if !self.current(contents) {
            return Err(Unconfirmed);
        }
        let ledger = self.read_ledger(PairContent::Passive(contents))?;
        let result = self.observation(&ledger, query)?;
        observe(WritingStorePoint::ReadOriginalClosed)?;
        self.current(contents).then_some(result).ok_or(Unconfirmed)
    }

    fn pending(
        &self,
        query: Query,
        result: WritingStoreObservation,
        contents: &OriginalContinuity,
    ) -> Result<PendingWritingStore, Unconfirmed> {
        if !self.current(contents) {
            return Err(Unconfirmed);
        }
        Ok(PendingWritingStore {
            result,
            query,
            identity: self.identity.clone(),
            proof: StoreProof {
                routes: self.routes.clone(),
                record_contents: self.record_contents.clone(),
                history_contents: self.history.contents.clone(),
                pair_contents: contents.clone(),
            },
        })
    }
}

fn read_ready(
    owner: &HeldWritingOwner<'_>,
    query: Query,
    observe: &mut impl FnMut(WritingStorePoint) -> Result<(), Unconfirmed>,
) -> Result<PendingWritingStore, Unconfirmed> {
    let ready = ReadyStore::open(owner)?;
    let result = ready.read(&query, &ready.pair_contents, observe)?;
    ready.pending(query, result, &ready.pair_contents)
}

fn commit(
    owner: &HeldWritingOwner<'_>,
    intent: DirectionIntent,
    observe: &mut impl FnMut(WritingStorePoint) -> Result<(), Unconfirmed>,
) -> Result<PendingWritingStore, Unconfirmed> {
    if !matches!(owner.access, WritingAccess::Write) || !owner.current() || !intent.valid() {
        return Err(Unconfirmed);
    }
    let mut ready = ReadyStore::open(owner)?;
    let query = Query::Replay(intent.clone());
    // Compare the original exact intent first. Known pending or closed replay
    // is passive and another mutation cannot displace an unresolved operation.
    let previous = ready.read(&query, &ready.pair_contents, observe)?;
    if previous.outcome != WritingStoreState::OperationUnconfirmed {
        return ready.pending(query, previous, &ready.pair_contents);
    }
    if previous.snapshot.pending.is_some() || !ready.history.room_for_change() {
        return Err(Unconfirmed);
    }
    let PairWriter { content, journal } = PairWriter::open(&ready)?;
    let pager = PairContent::Writing(&content);
    if !ready.custody(&journal, pager).current() {
        return Err(Unconfirmed);
    }
    let scope = ready.identity.scope()?;
    // A durable start precedes every potential SQLite change. The pair's
    // native pager fence and the independent witness stay under the same held
    // account and writing directory from this point through release.
    ready.record_effect(pager, Phase::IntentStarted, None, &intent)?;
    observe(WritingStorePoint::IntentStarted)?;
    let custody = ready.custody(&journal, pager);
    let PreparedPairResult::CommittedCandidate(reserved_fingerprint) =
        write_prepared_pair(custody.prepared(&journal), &custody, |rows| {
            direction::reserve(rows, &scope, owner.principal, owner.receipt, &intent)
        })
    else {
        return Err(Unconfirmed);
    };
    if !custody.current() {
        return Err(Unconfirmed);
    }
    let reserved = ready.read_ledger(pager)?;
    if reserved.fingerprint(&scope).map_err(|_| Unconfirmed)? != reserved_fingerprint
        || reserved.project(&query).map_err(|_| Unconfirmed)?
            != (WritingStoreState::Pending {
                intent: intent.clone(),
                current: previous.snapshot.current,
            })
    {
        return Err(Unconfirmed);
    }
    observe(WritingStorePoint::IntentPairClosed)?;
    ready.record_effect(
        pager,
        Phase::IntentClosed,
        Some(reserved_fingerprint),
        &intent,
    )?;
    ready.observation(&reserved, &query)?;
    observe(WritingStorePoint::IntentDurable)?;

    ready.record_effect(pager, Phase::SuccessorStarted, None, &intent)?;
    observe(WritingStorePoint::SuccessorStarted)?;
    let witnessed = settle(&mut ready, &journal, pager, &intent, &query, observe)?;
    finish_writing(ready, content, journal, query, witnessed, observe)
}

/// The writable journal and content watches of one admitted change.
struct PairWriter {
    content: PreparedRegistryContent,
    journal: File,
}

impl PairWriter {
    fn open(ready: &ReadyStore<'_>) -> Result<Self, Unconfirmed> {
        let content = PreparedRegistryContent::new()?;
        content.watch(&ready.main)?;
        content.watch(&ready.journal)?;
        let journal = OpenOptions::new()
            .read(true)
            .write(true)
            .open(descriptor_path(&ready.journal))?;
        ready
            .current(&ready.pair_contents)
            .then_some(Self { content, journal })
            .ok_or(Unconfirmed)
    }
}

/// Apply the pending intent after its durable successor start, then witness it.
fn settle(
    ready: &mut ReadyStore<'_>,
    journal: &File,
    pager: PairContent<'_>,
    intent: &DirectionIntent,
    query: &Query,
    observe: &mut impl FnMut(WritingStorePoint) -> Result<(), Unconfirmed>,
) -> Result<WritingStoreObservation, Unconfirmed> {
    let owner = ready.owner;
    let scope = ready.identity.scope()?;
    let custody = ready.custody(journal, pager);
    let PreparedPairResult::CommittedCandidate((expected, settled_fingerprint)) =
        write_prepared_pair(custody.prepared(journal), &custody, |rows| {
            direction::settle(rows, &scope, owner.principal, owner.receipt, intent)
        })
    else {
        return Err(Unconfirmed);
    };
    if !custody.current() {
        return Err(Unconfirmed);
    }
    let settled = ready.read_ledger(pager)?;
    if settled.fingerprint(&scope).map_err(|_| Unconfirmed)? != settled_fingerprint
        || settled.project(query).map_err(|_| Unconfirmed)? != expected
    {
        return Err(Unconfirmed);
    }
    observe(WritingStorePoint::SuccessorPairClosed)?;
    let phase = match expected {
        WritingStoreState::Settled { .. } => Phase::Settled,
        WritingStoreState::Conflict { .. } => Phase::Conflict,
        _ => return Err(Unconfirmed),
    };
    ready.record_effect(pager, phase, Some(settled_fingerprint), intent)?;
    let witnessed = ready.observation(&settled, query)?;
    observe(WritingStorePoint::SuccessorClosed)?;
    if !ready.custody(journal, pager).current() {
        return Err(Unconfirmed);
    }
    Ok(witnessed)
}

// Close the writable descriptor, keep the monitored original pair, then repeat
// the passive observation before permitting a positive release.
fn finish_writing(
    ready: ReadyStore<'_>,
    content: PreparedRegistryContent,
    journal: File,
    query: Query,
    witnessed: WritingStoreObservation,
    observe: &mut impl FnMut(WritingStorePoint) -> Result<(), Unconfirmed>,
) -> Result<PendingWritingStore, Unconfirmed> {
    drop(journal);
    let contents = OriginalContinuity::new()?;
    contents.observe(&ready.main, true)?;
    contents.observe(&ready.journal, true)?;
    if !content.current() || !ready.current(&contents) {
        return Err(Unconfirmed);
    }
    let result = ready.read(&query, &contents, observe)?;
    if witnessed != result || !content.current() {
        return Err(Unconfirmed);
    }
    ready.pending(query, result, &contents)
}

pub(super) fn create_empty(parent: &File, name: &CStr) -> Result<File, Unconfirmed> {
    let file = open_child(parent, name, NEW_FILE)?;
    let original = ObjectWitness::original(&file, false)?;
    if file.metadata()?.len() != 0 || !named(parent, name, false, &original) {
        return Err(Unconfirmed);
    }
    Ok(file)
}

pub(super) fn append_owner(
    file: &File,
    parent: &File,
    previous: &[u8],
    line: &[u8],
) -> Result<OriginalContinuity, Unconfirmed> {
    let end = previous.len() as u64;
    if end.checked_add(line.len() as u64).ok_or(Unconfirmed)? > MAX_RECORD_BYTES
        || file.metadata()?.len() != end
        || (!previous.is_empty() && read_record(file)?.as_slice() != previous)
    {
        return Err(Unconfirmed);
    }
    file.write_all_at(line, end)?;
    let content = OriginalContinuity::new()?;
    content.observe_database(file)?;
    let mut expected = previous.to_vec();
    expected.extend(line);
    if read_record(file)? != expected || !content.current() {
        return Err(Unconfirmed);
    }
    file.sync_all()?;
    parent.sync_all()?;
    if read_record(file)? != expected || !content.current() {
        return Err(Unconfirmed);
    }
    Ok(content)
}

// The first enrollment's preparation. It spends its one-use permit and never
// resumes a reservation, adopts an existing namespace, or resets a pair.
fn initialize(
    owner: &HeldWritingOwner<'_>,
    permit: &mut Option<WritingStoreInitialization>,
    observe: &mut impl FnMut(WritingStorePoint) -> Result<(), Unconfirmed>,
) -> Result<PendingWritingStore, Unconfirmed> {
    if !matches!(owner.access, WritingAccess::Write) || !owner.current() {
        return Err(Unconfirmed);
    }
    // Consume on the first attempt under exclusive, current custody, even if
    // later admission or persistence fails. A new visit can never retry birth.
    let permit = permit.take().ok_or(Unconfirmed)?;
    create(
        owner,
        || permit.current(owner),
        || permit.setup.current(),
        observe,
    )
}

// Create one complete empty store where all three fixed names are absent. The
// caller supplies its admission and has checked that this is exclusive custody.
fn create(
    owner: &HeldWritingOwner<'_>,
    may_begin: impl FnOnce() -> bool,
    still_admitted: impl Fn() -> bool,
    observe: &mut impl FnMut(WritingStorePoint) -> Result<(), Unconfirmed>,
) -> Result<PendingWritingStore, Unconfirmed> {
    let mut record_creation =
        ExpectedDirectoryCreation::observe_file(owner.control_parent, RECORD)?;
    let mut namespace_creation = ExpectedDirectoryCreation::observe(owner.workspace, NAMESPACE)?;
    let mut history_creation =
        ExpectedDirectoryCreation::observe_file(owner.control_parent, HISTORY)?;
    let record_absence = NamespaceContinuity::observe(owner.control_parent, &[RECORD])?;
    let history_absence = NamespaceContinuity::observe(owner.control_parent, &[HISTORY])?;
    let namespace_absence = NamespaceContinuity::observe(owner.workspace, &[NAMESPACE])?;
    if !may_begin()
        || !absent(owner.control_parent, RECORD)
        || !absent(owner.control_parent, HISTORY)
        || !absent(owner.workspace, NAMESPACE)
        || !record_absence.current()
        || !history_absence.current()
        || !namespace_absence.current()
        || !owner.current()
        || !still_admitted()
    {
        return Err(Unconfirmed);
    }
    let record = create_empty(owner.control_parent, RECORD)?;
    let record_original = ObjectWitness::original(&record, false)?;
    let originals = OriginalContinuity::new()?;
    originals.observe(&record, false)?;
    record_creation.confirm()?;
    let record_name = NamespaceContinuity::observe(owner.control_parent, &[RECORD])?;
    let reservation = OwnerRecord::reservation(owner, record_original);
    let reserved_bytes = record_line(&reservation)?;
    if !owner.current()
        || !originals.current()
        || !record_name.current()
        || !history_absence.current()
        || !namespace_absence.current()
    {
        return Err(Unconfirmed);
    }
    let record_content = append_owner(&record, owner.control_parent, &[], &reserved_bytes)?;
    let reserved_current = || {
        owner.current()
            && originals.current()
            && record_name.current()
            && record_content.current()
            && matches(&record, false, &reservation.record)
            && named(owner.control_parent, RECORD, false, &reservation.record)
            && read_record(&record).is_ok_and(|bytes| bytes == reserved_bytes)
            && record_content.current()
            && record_name.current()
    };
    if !reserved_current() {
        return Err(Unconfirmed);
    }
    observe(WritingStorePoint::ReservationDurable)?;
    if !reserved_current()
        || !absent(owner.workspace, NAMESPACE)
        || !namespace_absence.current()
        || !absent(owner.control_parent, HISTORY)
        || !history_absence.current()
    {
        return Err(Unconfirmed);
    }
    if unsafe { libc::mkdirat(owner.workspace.as_raw_fd(), NAMESPACE.as_ptr(), 0o700) } != 0 {
        return Err(Unconfirmed);
    }
    let directory = open_child(owner.workspace, NAMESPACE, DIRECTORY)?;
    let directory_original = ObjectWitness::original(&directory, true)?;
    originals.observe(&directory, false)?;
    namespace_creation.confirm()?;
    let namespace_name = NamespaceContinuity::observe(owner.workspace, &[NAMESPACE])?;
    directory.sync_all()?;
    owner.workspace.sync_all()?;
    if !reserved_current()
        || !namespace_name.current()
        || !named(owner.workspace, NAMESPACE, true, &directory_original)
        || std::fs::read_dir(descriptor_path(&directory))?
            .next()
            .is_some()
    {
        return Err(Unconfirmed);
    }
    let mut main_creation = ExpectedDirectoryCreation::observe_file(&directory, MAIN)?;
    let mut journal_creation = ExpectedDirectoryCreation::observe_file(&directory, JOURNAL)?;
    let sidecars = NamespaceContinuity::observe(&directory, &[WAL, SHM])?;
    let content = PreparedRegistryContent::new()?;
    let main = create_empty(&directory, MAIN)?;
    let main_original = ObjectWitness::original(&main, false)?;
    originals.observe(&main, false)?;
    content.watch(&main)?;
    main_creation.confirm()?;
    main.sync_all()?;
    directory.sync_all()?;
    if !reserved_current() || !namespace_name.current() || !content.current() || !sidecars.current()
    {
        return Err(Unconfirmed);
    }
    let journal = create_empty(&directory, JOURNAL)?;
    let journal_original = ObjectWitness::original(&journal, false)?;
    originals.observe(&journal, false)?;
    content.watch(&journal)?;
    journal_creation.confirm()?;
    journal.sync_all()?;
    directory.sync_all()?;
    let leaf_names = NamespaceContinuity::observe_all(&directory)?;
    let main_pin = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(descriptor_path(&main))?;
    let read_journal = File::open(descriptor_path(&journal))?;
    if !matches(&main_pin, false, &main_original)
        || !matches(&read_journal, false, &journal_original)
        || main.metadata()?.len() != 0
        || journal.metadata()?.len() != 0
    {
        return Err(Unconfirmed);
    }
    // Closing a second ordinary main fd during the pager's transaction could
    // release SQLite POSIX locks. Only the metadata handle survives admission.
    drop(main);
    record_creation.confirm()?;
    namespace_creation.confirm()?;
    main_creation.confirm()?;
    journal_creation.confirm()?;
    if !sidecars.current() || !reserved_current() || !content.current() {
        return Err(Unconfirmed);
    }
    if !absent(owner.control_parent, HISTORY) || !history_absence.current() {
        return Err(Unconfirmed);
    }
    let history_file = create_empty(owner.control_parent, HISTORY)?;
    let history_original = ObjectWitness::original(&history_file, false)?;
    originals.observe(&history_file, false)?;
    history_creation.confirm()?;
    let history_name = NamespaceContinuity::observe(owner.control_parent, &[HISTORY])?;
    let mut history = HistoryWitness::fresh(history_file)?;
    history.file.sync_all()?;
    owner.control_parent.sync_all()?;
    history_creation.confirm()?;
    let identity = reservation.complete(StoreObjects {
        namespace: &directory_original,
        main: &main_original,
        journal: &journal_original,
        history: &history_original,
    })?;
    let routes = StoreContinuity {
        record_name,
        history_name,
        namespace_name,
        leaf_names,
        originals,
    };
    let custody = PairCustody {
        owner,
        identity: &identity,
        expected_record: &reserved_bytes,
        record: &record,
        history: &history,
        directory: &directory,
        main: &main_pin,
        journal: &journal,
        routes: &routes,
        record_content: &record_content,
        pair_content: PairContent::Writing(&content),
    };
    if !custody.current() {
        return Err(Unconfirmed);
    }
    observe(WritingStorePoint::PairDurable)?;
    if !custody.current() {
        return Err(Unconfirmed);
    }
    let scope = identity.scope()?;
    if !matches!(
        write_prepared_pair(custody.prepared(&journal), &custody, |rows| {
            schema::initialize(rows, &scope, owner.principal, owner.receipt)
        }),
        PreparedPairResult::CommittedCandidate(())
    ) {
        return Err(Unconfirmed);
    }
    // Independently read the closed genesis and establish its witness before
    // the owner record can become complete or report a positive first use.
    let genesis = read_prepared_pair(custody.prepared(&read_journal), &custody, |rows| {
        schema::require_genesis(rows, &scope, owner.principal, owner.receipt)?;
        direction::load(rows, &scope, owner.principal, owner.receipt)
    })
    .map_err(|_| Unconfirmed)?;
    if !custody.current() {
        return Err(Unconfirmed);
    }
    history.establish_genesis(owner.control_parent, &scope, &genesis)?;
    let custody = PairCustody {
        owner,
        identity: &identity,
        expected_record: &reserved_bytes,
        record: &record,
        history: &history,
        directory: &directory,
        main: &main_pin,
        journal: &journal,
        routes: &routes,
        record_content: &record_content,
        pair_content: PairContent::Writing(&content),
    };
    history_creation.confirm()?;
    if !custody.current() {
        return Err(Unconfirmed);
    }
    observe(WritingStorePoint::GenesisClosed)?;
    if !custody.current() {
        return Err(Unconfirmed);
    }
    let complete_line = record_line(&identity)?;
    let settled_content = append_owner(
        &record,
        owner.control_parent,
        &reserved_bytes,
        &complete_line,
    )?;
    let mut settled_bytes = reserved_bytes;
    settled_bytes.extend(complete_line);
    if !owner.current()
        || !routes.current()
        || !content.current()
        || !settled_content.current()
        || !history.current()
        || read_record(&record)? != settled_bytes
        || parse_complete(&settled_bytes, owner, &record)? != identity
    {
        return Err(Unconfirmed);
    }
    drop(record);
    drop(journal);
    if !routes.current()
        || !content.current()
        || !settled_content.current()
        || !history.current()
        || !owner.current()
    {
        return Err(Unconfirmed);
    }
    // The full settled existing-only path must qualify before the native
    // authorization can yield a positive first-use result.
    let confirmed = read_ready(owner, Query::Open, observe)?;
    if confirmed.result.outcome != WritingStoreState::Open
        || confirmed.result.snapshot.current.is_some()
        || !confirmed.result.snapshot.previous.is_empty()
        || confirmed.result.snapshot.pending.is_some()
        || confirmed.result.snapshot.recent_change.is_some()
        || confirmed.identity != identity
        || !routes.current()
        || !content.current()
        || !settled_content.current()
        || !history.current()
        || !confirmed.proof.current()
        || !still_admitted()
    {
        return Err(Unconfirmed);
    }
    Ok(confirmed)
}

/// How often this thread opened the writing store.
#[cfg(test)]
pub(crate) mod store_openings {
    use std::cell::Cell;
    thread_local!(static COUNT: Cell<usize> = const { Cell::new(0) });
    pub(super) fn count() {
        COUNT.with(|count| count.set(count.get() + 1));
    }
    pub(crate) fn taken() -> usize {
        COUNT.with(Cell::take)
    }
}
