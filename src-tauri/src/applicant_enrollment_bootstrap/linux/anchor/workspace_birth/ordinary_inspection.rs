//! Existing-only original custody and the one explicitly reserved inspection child.
#[path = "ordinary_passages.rs"]
pub(crate) mod passages;

use super::*;
use crate::campaign_materials::draft_order::saved_binding::{Lookup, OriginalObservation};
use crate::saved_cv_inspection::{
    contract::{AdmissionContinuation, AdmissionReservation, SavedBinding, sha256},
    native_custody::{
        ChildWitnesses, SettledInspection, create_reserved_child, read_settled_child,
    },
};
use ordinary_records::{Endpoint, Inspection, Lifecycle, Publication, Setup};
use std::sync::{Arc, Mutex};

const CHILD: &CStr = c"saved-cv-inspection";
const PROVISION: &CStr = c"saved-cv-inspection-provision.json";
const LEDGER: &CStr = c"saved-cv-inspection-custody.sqlite3";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Status {
    SetupAvailable,
    Uninspected,
    Reserved,
    Recorded,
}

#[derive(Eq, PartialEq)]
enum CheckEvidence {
    SetupAvailable,
    Settled(SettledInspection),
}

impl CheckEvidence {
    fn status(&self) -> Status {
        match self {
            Self::SetupAvailable => Status::SetupAvailable,
            Self::Settled(SettledInspection::Uninspected) => Status::Uninspected,
            Self::Settled(SettledInspection::Reserved(_)) => Status::Reserved,
            Self::Settled(SettledInspection::Recorded(_)) => Status::Recorded,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Failure {
    Workspace,
    OriginalSave,
    Inspection,
}

pub(crate) struct Record {
    pub binding: SavedBinding,
    pub seal: ParentSeal,
    pub state: Status,
}

impl Record {
    pub(crate) fn unpublished_reservation(&self) -> Option<AdmissionReservation> {
        let released = self.seal.released.lock().ok()?;
        let CheckEvidence::Settled(SettledInspection::Reserved(proof)) = &released.evidence else {
            return None;
        };
        Some(proof.reservation().clone())
    }

    fn recorded_reservation(&self) -> Option<AdmissionReservation> {
        let released = self.seal.released.lock().ok()?;
        let CheckEvidence::Settled(SettledInspection::Recorded(proof)) = &released.evidence else {
            return None;
        };
        Some(proof.reservation().clone())
    }
}

pub(crate) trait Consent {
    fn current(&self) -> bool;
    fn reserve(
        &self,
        write: &mut dyn FnMut() -> Result<(), Unconfirmed>,
    ) -> Result<(), Unconfirmed>;
}

/// The child author can consume this grant only after both native reservation
/// frames are durably published. It cannot change the path or generation.
pub(crate) struct ReservedInspectionChild<'a> {
    workspace: &'a File,
    path: &'a Path,
    generation: Uuid,
    current: &'a dyn Fn() -> bool,
    observe_settled: &'a dyn Fn(&File, &File, &File) -> Result<(), Unconfirmed>,
}
impl ReservedInspectionChild<'_> {
    pub(crate) fn workspace(&self) -> &File {
        self.workspace
    }
    pub(crate) fn original_path(&self) -> &Path {
        self.path
    }
    pub(crate) fn generation(&self) -> Uuid {
        self.generation
    }
    pub(crate) fn current(&self) -> bool {
        (self.current)()
    }
    pub(crate) fn observe_settled(
        &self,
        directory: &File,
        provision: &File,
        ledger: &File,
    ) -> bool {
        (self.observe_settled)(directory, provision, ledger).is_ok()
    }
}

/// Keep the same original log content watches from acquisition through final
/// release. Only the exact writer interval accepts modify and close events.
struct LogWrites {
    queue: RefCell<continuity::EventQueue>,
    chain: i32,
    terminal: i32,
    active: Cell<Option<(i32, bool, bool)>>,
    lost: Cell<bool>,
}
impl LogWrites {
    fn open(objects: &Objects) -> Result<Self, Unconfirmed> {
        let queue = continuity::EventQueue::open()?;
        let mask = libc::IN_MODIFY | libc::IN_CLOSE_WRITE;
        let chain = queue.watch(&objects.chain, mask)?;
        let terminal = queue.watch(&objects.terminal, mask)?;
        require(chain != terminal)?;
        Ok(Self {
            queue: RefCell::new(queue),
            chain,
            terminal,
            active: Cell::new(None),
            lost: Cell::new(false),
        })
    }
    fn current(&self) -> Result<(), Unconfirmed> {
        require(!self.lost.get())?;
        let result = self
            .queue
            .borrow_mut()
            .drain_native(|wd, mask, cookie, name| {
                let (expected, modified, closed) = self.active.get().ok_or(Unconfirmed)?;
                require(wd == expected && cookie == 0 && name.is_empty() && !closed)?;
                match mask {
                    libc::IN_MODIFY => self.active.set(Some((expected, true, false))),
                    libc::IN_CLOSE_WRITE if modified => {
                        self.active.set(Some((expected, true, true)))
                    }
                    _ => return Err(Unconfirmed),
                }
                Ok(())
            });
        if result.is_err() {
            self.lost.set(true);
        }
        result
    }
    fn phase(&self, phase: &str) -> Result<(), Unconfirmed> {
        self.current()?;
        if phase.starts_with("before-") && !phase.ends_with("-sync") {
            require(self.active.get().is_none())?;
            let watch = if phase.ends_with("-chain") {
                self.chain
            } else if phase.ends_with("-terminal") {
                self.terminal
            } else {
                return Err(Unconfirmed);
            };
            self.active.set(Some((watch, false, false)));
        } else if phase.starts_with("after-") && !phase.ends_with("-sync") {
            require(
                self.active
                    .get()
                    .is_some_and(|(_, modified, closed)| modified && closed),
            )?;
            self.active.set(None);
        }
        Ok(())
    }
    fn settled(&self) -> Result<(), Unconfirmed> {
        self.current()?;
        require(self.active.get().is_none())
    }
}

struct Held {
    account: Account,
    configuration_lock: File,
    data_lock: File,
    records: HeldRecords,
    configuration: Names,
    data_names: Names,
    entries: Names,
    child_names: Names,
    child_entries: RefCell<Option<Names>>,
    log_writes: LogWrites,
    former: CString,
    materials: MaterialOriginals,
    verified: VerifiedPublication,
}

impl Held {
    fn open(root: &Path, write: bool) -> Result<Self, Unconfirmed> {
        let account = Account::open_paths(Uuid::nil())?;
        let parents = &account.parents;
        require(root.as_os_str() == Path::new(&parents.workspace_path).as_os_str())?;
        let config = parents.config.path.last();
        let data = parents.data.path.last();
        let data_names = Names::new(data, Some(vec![WORKSPACE.to_bytes().into()]))?;
        let configuration = Names::new(config, Some(control_names()))?;
        let configuration_lock = lock_parent(&parents.config, write)?;
        let data_lock = lock_parent(&parents.data, write)?;
        let before = || {
            parents_held(&account, &configuration_lock, &data_lock)?;
            configuration.settled()
        };
        let (objects, entries) =
            open_objects_mode(&account, false, write, &configuration, &before)?;
        exact_names(&objects.control, &[CHAIN, TERMINAL, ORIGIN])?;
        let origin = open_child(&objects.control, ORIGIN, libc::O_RDONLY)?;
        let origin_witness = ObjectWitness::original(&origin, false)?;
        parents.continuity.observe(&origin, true)?;
        let origin_bytes = read_bytes(&objects.control, ORIGIN, &origin_witness, MAX_ORIGIN)?;
        let former = CString::new(Publication::recorded_preparation_name(&origin_bytes)?)
            .map_err(|_| Unconfirmed)?;
        data_names
            .relevant
            .borrow_mut()
            .as_mut()
            .ok_or(Unconfirmed)?
            .push(former.to_bytes().into());
        data_names.settled()?;
        absent(data, &former)?;
        let workspace = open_child(data, WORKSPACE, DIRECTORY)?;
        let workspace_witness = ObjectWitness::original(&workspace, true)?;
        parents.continuity.observe(&workspace, false)?;
        let child_names = Names::new(&workspace, Some(vec![CHILD.to_bytes().into()]))?;
        let log_writes = LogWrites::open(&objects)?;
        let (chain, terminal) = logs(&objects)?;
        let materials = MaterialOriginals::read(&account, &workspace, false)?;
        let verified = Publication::verify(
            &objects.identities(parents),
            &origin_bytes,
            &chain,
            &terminal,
            &workspace_witness,
            &origin_witness,
            &materials.evidence(),
        )?;
        let records = HeldRecords {
            objects,
            origin,
            workspace,
            binding: verified.binding.clone(),
            origin_bytes,
            chain,
            terminal,
        };
        let held = Self {
            account,
            configuration_lock,
            data_lock,
            records,
            configuration,
            data_names,
            entries,
            child_names,
            child_entries: RefCell::new(None),
            log_writes,
            former,
            materials,
            verified,
        };
        held.current()?;
        Ok(held)
    }

    fn owner<'a>(&'a self, guard: &'a dyn Fn() -> Result<(), Unconfirmed>) -> MaterialsOwner<'a> {
        self.records.owner(
            &self.account,
            Path::new(&self.account.parents.workspace_path),
            false,
            guard,
        )
    }

    fn original_watches(&self) -> Result<(), Unconfirmed> {
        parents_held(&self.account, &self.configuration_lock, &self.data_lock)?;
        self.configuration.settled()?;
        self.data_names.settled()?;
        self.entries.settled()?;
        self.child_names.current()?;
        self.log_writes.current()?;
        if let Some(entries) = self.child_entries.borrow().as_ref() {
            entries.settled()?;
        }
        absent(self.account.parents.data.path.last(), &self.former)
    }

    // This also guards an authorized append, where append_pair checks the
    // independent exact old and new log bytes at each write boundary.
    fn originals(&self) -> Result<MaterialOriginals, Unconfirmed> {
        self.original_watches()?;
        self.records.objects.current(&self.account.parents)?;
        current_leaf(
            self.account.parents.data.path.last(),
            WORKSPACE,
            &self.records.workspace,
            &self.records.binding.workspace,
            true,
        )?;
        require(
            read_bytes(
                &self.records.objects.control,
                ORIGIN,
                &self.records.binding.origin,
                MAX_ORIGIN,
            )? == self.records.origin_bytes,
        )?;
        let materials = MaterialOriginals::read(&self.account, &self.records.workspace, false)?;
        require(materials == self.materials)?;
        Ok(materials)
    }

    fn current(&self) -> Result<(), Unconfirmed> {
        let materials = self.originals()?;
        self.log_writes.settled()?;
        let bytes = self
            .records
            .checked_bytes(&self.account, WORKSPACE, &self.entries)?;
        let verified = self
            .records
            .verify_publication(&self.account, &materials, &bytes)?;
        require(
            verified.endpoint == self.verified.endpoint
                && verified.lifecycle == self.verified.lifecycle,
        )?;
        // The freshly compared bytes stay inside one synchronous check. All
        // the original name and content watches cover canonical verification.
        self.records
            .current_names(&self.account, WORKSPACE, &self.entries)?;
        self.original_watches()?;
        self.log_writes.settled()?;
        self.entries.settled()?;
        self.account.current()
    }

    #[cfg(test)]
    fn require_fresh_publication_reads(&self) {
        for _ in 0..2 {
            PUBLICATION_READ_COUNTS.with(|counts| {
                assert_eq!(counts.replace(Some([0; 5])), None);
                let result = self.current();
                let observed = counts.replace(None);
                assert!(result.is_ok());
                // Independent origin and Materials checks plus one fresh
                // publication byte triple on each synchronous checkpoint.
                assert_eq!(observed, Some([2, 1, 1, 1, 1]));
            });
        }
    }

    fn read_source(&self, lookup: &Lookup) -> Result<OriginalObservation, Failure> {
        let guard = || self.current();
        let owner = self.owner(&guard);
        original_export::check_ordinary_origin(&owner, ExportUse::Existing)
            .map_err(|_| Failure::OriginalSave)?;
        lookup
            .observe_original(&owner)
            .map_err(|_| Failure::OriginalSave)
    }

    fn source_current(
        &self,
        source: &OriginalObservation,
        complete: bool,
    ) -> Result<(), Unconfirmed> {
        let guard = || {
            if complete {
                self.current()
            } else {
                self.originals().map(|_| ())
            }
        };
        source.recheck(&self.owner(&guard)).map_err(|_| Unconfirmed)
    }

    fn source_physical(&self, source: &OriginalObservation) -> Result<(), Unconfirmed> {
        let guard = || self.current();
        source
            .physical_current(&self.owner(&guard))
            .map_err(|_| Unconfirmed)
    }

    fn observe_settled(
        &self,
        directory: &File,
        provision: &File,
        ledger: &File,
    ) -> Result<(), Unconfirmed> {
        self.current()?;
        self.account.parents.continuity.observe(directory, false)?;
        self.account.parents.continuity.observe(provision, true)?;
        self.account.parents.continuity.observe(ledger, true)?;
        if self.child_entries.borrow().is_none() {
            *self.child_entries.borrow_mut() = Some(Names::new(directory, None)?);
        }
        self.current()
    }

    fn access_for_setup(&self) -> Result<(), Unconfirmed> {
        setup_access(
            &self.records.workspace,
            &self.records.objects.chain,
            &self.records.objects.terminal,
        )
    }

    fn child_absent(&self) -> Result<(), Unconfirmed> {
        self.child_names.settled()?;
        absent(&self.records.workspace, CHILD)?;
        self.child_names.settled()
    }

    fn reconstruct(&self) -> Result<Publication, Unconfirmed> {
        Publication::reconstruct(
            &self.records.objects.identities(&self.account.parents),
            &self.records.origin_bytes,
            &self.records.chain,
            &self.records.terminal,
            &self.records.binding.workspace,
            &self.records.binding.origin,
            &self.materials.evidence(),
        )
    }

    fn append(
        &mut self,
        publication: Publication,
        source: &OriginalObservation,
        consent: &dyn Consent,
        name: &str,
    ) -> Result<(), Unconfirmed> {
        self.current()?;
        let phase = |name: &str| {
            require(consent.current())?;
            self.log_writes.phase(name)?;
            self.originals()?;
            self.source_current(source, false)
        };
        append_pair(
            &self.records.objects,
            (&self.records.chain, &self.records.terminal),
            &publication,
            name,
            &phase,
        )?;
        self.records.chain = publication.chain;
        self.records.terminal = publication.terminal;
        self.verified = self.records.read_full(&self.account, &self.materials)?;
        self.current()
    }

    fn release(
        self,
        source: OriginalObservation,
        evidence: CheckEvidence,
    ) -> Result<Record, Failure> {
        let status = evidence.status();
        self.current().map_err(|_| Failure::Workspace)?;
        self.source_current(&source, true)
            .map_err(|_| Failure::OriginalSave)?;
        self.child_names
            .settled()
            .map_err(|_| Failure::Inspection)?;
        let binding = source.version().binding().clone();
        let identity = SealIdentity {
            workspace: self.verified.binding.clone(),
            endpoint: self.verified.endpoint.clone(),
            lifecycle: self.verified.lifecycle.clone(),
        };
        let records = (
            self.records.origin_bytes.clone(),
            self.records.chain.clone(),
            self.records.terminal.clone(),
        );
        // Watch immutable final log bytes after any authorized append. The
        // earlier physical/name watches remain active through final release.
        self.account
            .parents
            .continuity
            .observe(&self.records.objects.chain, true)
            .map_err(|_| Failure::Workspace)?;
        self.account
            .parents
            .continuity
            .observe(&self.records.objects.terminal, true)
            .map_err(|_| Failure::Workspace)?;
        let actual = release(self.records, self.data_lock, self.configuration_lock, None)
            .map_err(|_| Failure::Workspace)?;
        if actual != identity.workspace {
            return Err(Failure::Workspace);
        }
        let released = Released {
            account: self.account,
            configuration: self.configuration,
            data_names: self.data_names,
            entries: self.entries,
            child_names: self.child_names,
            child_entries: self.child_entries,
            log_writes: self.log_writes,
            former: self.former,
            materials: self.materials,
            verified: self.verified,
            records,
            source,
            evidence,
            lost: false,
        };
        let seal = ParentSeal {
            identity,
            binding: binding.clone(),
            released: Arc::new(Mutex::new(released)),
        };
        if !seal.current() {
            return Err(Failure::Workspace);
        }
        Ok(Record {
            binding,
            seal,
            state: status,
        })
    }
}

#[derive(Clone, Eq, PartialEq)]
struct SealIdentity {
    workspace: MaterialsWorkspace,
    endpoint: Endpoint,
    lifecycle: Lifecycle,
}

/// No cooperative lock or open SQLite store survives this seal. Its native
/// continuity observers remain live across the pending result.
#[derive(Clone)]
pub(crate) struct ParentSeal {
    identity: SealIdentity,
    binding: SavedBinding,
    released: Arc<Mutex<Released>>,
}
impl PartialEq for ParentSeal {
    fn eq(&self, other: &Self) -> bool {
        self.identity == other.identity
    }
}
impl Eq for ParentSeal {}
impl ParentSeal {
    pub(crate) fn current(&self) -> bool {
        let Ok(mut released) = self.released.lock() else {
            return false;
        };
        if released.lost {
            return false;
        }
        if released.current().is_err() {
            released.lost = true;
            return false;
        }
        true
    }
}

struct Released {
    account: Account,
    configuration: Names,
    data_names: Names,
    entries: Names,
    child_names: Names,
    child_entries: RefCell<Option<Names>>,
    log_writes: LogWrites,
    former: CString,
    materials: MaterialOriginals,
    verified: VerifiedPublication,
    records: (Vec<u8>, Vec<u8>, Vec<u8>),
    source: OriginalObservation,
    evidence: CheckEvidence,
    lost: bool,
}
impl Released {
    // The pending confirmation retained no writable log or cooperative lock.
    // Reopen only the attested originals, read-only, before showing that choice.
    fn access_for_setup(&self, workspace: &File) -> Result<(), Unconfirmed> {
        let binding = &self.verified.binding;
        let config = self.account.parents.config.path.last();
        let control = open_child(config, CONTROL, DIRECTORY)?;
        current_leaf(config, CONTROL, &control, &binding.control, true)?;
        let chain = open_child(&control, CHAIN, libc::O_RDONLY)?;
        let terminal = open_child(&control, TERMINAL, libc::O_RDONLY)?;
        current_leaf(&control, CHAIN, &chain, &binding.chain, false)?;
        current_leaf(&control, TERMINAL, &terminal, &binding.terminal, false)?;
        let result = setup_access(workspace, &chain, &terminal);
        checked_close(terminal)?;
        checked_close(chain)?;
        checked_close(control)?;
        result
    }

    fn parent_current(&self) -> Result<(), Unconfirmed> {
        self.configuration.settled()?;
        self.data_names.settled()?;
        self.entries.settled()?;
        self.child_names.settled()?;
        self.log_writes.settled()?;
        if let Some(entries) = self.child_entries.borrow().as_ref() {
            entries.settled()?;
        }
        after_release(
            &self.account,
            &self.verified.binding,
            (&self.records.0, &self.records.1, &self.records.2),
            &self.former,
            &self.materials,
            &self.verified,
        )
    }
    fn current(&self) -> Result<(), Unconfirmed> {
        self.parent_current()?;
        #[cfg(test)]
        released_read_tests::observe(released_read_tests::Cut::ParentBefore);
        let workspace = open_child(self.account.parents.data.path.last(), WORKSPACE, DIRECTORY)?;
        require(ObjectWitness::original(&workspace, true)? == self.verified.binding.workspace)?;
        let guard = || self.parent_current();
        let owner = MaterialsOwner {
            workspace: Path::new(&self.account.parents.workspace_path),
            configuration: self.account.parents.config.path.last(),
            directory: &workspace,
            binding: &self.verified.binding,
            continuity: &self.account.parents.continuity,
            verify: &guard,
            writable: false,
            refused: Cell::new(false),
        };
        self.source.recheck(&owner).map_err(|_| Unconfirmed)?;
        #[cfg(test)]
        released_read_tests::observe(released_read_tests::Cut::SourceBefore);
        let current = verify_child(
            &workspace,
            &self.verified.lifecycle,
            (&self.source, &self.verified.binding),
            owner.workspace(),
            &|| {
                #[cfg(test)]
                {
                    released_read_tests::child(self, &owner)
                }
                #[cfg(not(test))]
                {
                    self.source.physical_current(&owner).is_ok()
                }
            },
            &|lock| self.account.parents.continuity.observe(lock, true).is_ok(),
        )?;
        require(current == self.evidence)?;
        self.source.recheck(&owner).map_err(|_| Unconfirmed)?;
        #[cfg(test)]
        released_read_tests::observe(released_read_tests::Cut::SourceAfter);
        if self.verified.lifecycle == Lifecycle::Published {
            self.access_for_setup(&workspace)?;
        }
        checked_close(workspace)?;
        #[cfg(test)]
        {
            let current = self.parent_current();
            released_read_tests::observe(released_read_tests::Cut::ParentAfter);
            current
        }
        #[cfg(not(test))]
        {
            self.parent_current()
        }
    }
}

#[cfg(test)]
#[path = "ordinary_inspection_released_read_tests.rs"]
pub(crate) mod released_read_tests;

// Check effective access on the already identified objects. The kernel also
// accounts for mount permissions. No speculative directory, log open for
// append, or test write is part of a passive offer.
fn setup_access(workspace: &File, chain: &File, terminal: &File) -> Result<(), Unconfirmed> {
    for (file, mode, owner_bits) in [
        (workspace, libc::W_OK | libc::X_OK, 0o300),
        (chain, libc::W_OK, 0o200),
        (terminal, libc::W_OK, 0o200),
    ] {
        require(file.metadata()?.mode() & owner_bits == owner_bits)?;
        // SAFETY: the empty path and live descriptor identify only this held
        // object. An unavailable syscall or unsupported flags deny the offer.
        let access = unsafe {
            libc::syscall(
                libc::SYS_faccessat2,
                file.as_raw_fd(),
                c"".as_ptr(),
                mode,
                libc::AT_EMPTY_PATH | libc::AT_EACCESS,
            )
        };
        require(access == 0)?;
    }
    Ok(())
}

fn child_witnesses(value: &Inspection) -> ChildWitnesses {
    ChildWitnesses {
        child: value.child.clone(),
        provision: value.provision.clone(),
        ledger: value.ledger.clone(),
    }
}

fn verify_child(
    workspace: &File,
    lifecycle: &Lifecycle,
    (source, owner): (&OriginalObservation, &MaterialsWorkspace),
    path: &Path,
    current: &dyn Fn() -> bool,
    observe_lock: &dyn Fn(&File) -> bool,
) -> Result<CheckEvidence, Unconfirmed> {
    require(current())?;
    match lifecycle {
        Lifecycle::Published => {
            absent(workspace, CHILD)?;
            require(current())?;
            Ok(CheckEvidence::SetupAvailable)
        }
        Lifecycle::SetupSettled(setup, inspection) => {
            let matched = passages::compare(owner, source, setup.generation).ok();
            let proof = read_settled_child(
                workspace,
                path,
                setup.generation,
                &child_witnesses(inspection),
                (source.version(), matched.as_ref()),
                current,
                observe_lock,
            )
            .map_err(|_| Unconfirmed)?;
            require(current())?;
            Ok(CheckEvidence::Settled(proof))
        }
        _ => Err(Unconfirmed),
    }
}

fn observe_child(held: &Held) -> Result<(), Unconfirmed> {
    let Lifecycle::SetupSettled(_, inspection) = &held.verified.lifecycle else {
        return Ok(());
    };
    let child = open_child(&held.records.workspace, CHILD, DIRECTORY)?;
    require(ObjectWitness::original(&child, true)? == inspection.child)?;
    let provision = open_child(&child, PROVISION, libc::O_PATH)?;
    let ledger = open_child(&child, LEDGER, libc::O_PATH)?;
    require(
        ObjectWitness::original(&provision, false)? == inspection.provision
            && ObjectWitness::original(&ledger, false)? == inspection.ledger,
    )?;
    held.observe_settled(&child, &provision, &ledger)?;
    checked_close(ledger)?;
    checked_close(provision)?;
    checked_close(child)?;
    held.current()
}

#[cfg(test)]
pub(in super::super) fn exercise_held_publication_reads(root: &Path) -> Result<(), Unconfirmed> {
    let held = Held::open(root, false)?;
    held.require_fresh_publication_reads();
    let expected = (
        held.records.origin_bytes.clone(),
        held.records.chain.clone(),
        held.records.terminal.clone(),
    );
    let binding = release(held.records, held.data_lock, held.configuration_lock, None)?;
    PUBLICATION_READ_COUNTS.with(|counts| {
        assert_eq!(counts.replace(Some([0; 5])), None);
        let result = after_release(
            &held.account,
            &binding,
            (&expected.0, &expected.1, &expected.2),
            &held.former,
            &held.materials,
            &held.verified,
        );
        let observed = counts.replace(None);
        result?;
        assert_eq!(observed, Some([1, 1, 1, 1, 1]));
        Ok(())
    })
}

pub(crate) fn check(
    root: &Path,
    lookup: &Lookup,
    live: &dyn Fn() -> bool,
) -> Result<Record, Failure> {
    if !live() {
        return Err(Failure::Workspace);
    }
    let held = Held::open(root, false).map_err(|_| Failure::Workspace)?;
    let source = held.read_source(lookup)?;
    observe_child(&held).map_err(|_| Failure::Inspection)?;
    let evidence = verify_child(
        &held.records.workspace,
        &held.verified.lifecycle,
        (&source, &held.verified.binding),
        root,
        &|| live() && held.source_physical(&source).is_ok(),
        &|lock| held.account.parents.continuity.observe(lock, true).is_ok(),
    )
    .map_err(|_| Failure::Inspection)?;
    held.source_current(&source, true)
        .map_err(|_| Failure::OriginalSave)?;
    if evidence == CheckEvidence::SetupAvailable {
        held.access_for_setup().map_err(|_| Failure::Workspace)?;
    }
    let record = held.release(source, evidence)?;
    if !live() {
        return Err(Failure::Workspace);
    }
    Ok(record)
}

/// Rejoin an exact passive claim with its original unpublished reservation.
pub(crate) fn check_bound_reservation(
    root: &Path,
    lookup: &Lookup,
    expected: &AdmissionContinuation,
    live: &dyn Fn() -> bool,
) -> Result<Record, Failure> {
    let record = check(root, lookup, live)?;
    let reservation = record
        .unpublished_reservation()
        .ok_or(Failure::Inspection)?;
    if reservation.passage_commitment.is_none()
        || reservation
            .continuation()
            .map_err(|_| Failure::Inspection)?
            != *expected
        || !record.seal.current()
        || !live()
    {
        return Err(Failure::Inspection);
    }
    Ok(record)
}

pub(crate) fn setup(
    root: &Path,
    lookup: &Lookup,
    expected: &ParentSeal,
    binding: &SavedBinding,
    consent: &dyn Consent,
) -> Result<Record, Failure> {
    if !consent.current() || !expected.current() {
        return Err(Failure::Workspace);
    }
    if &expected.binding != binding {
        return Err(Failure::OriginalSave);
    }
    let mut held = Held::open(root, true).map_err(|_| Failure::Workspace)?;
    if held.verified.binding != expected.identity.workspace
        || held.verified.endpoint != expected.identity.endpoint
        || held.verified.lifecycle != Lifecycle::Published
    {
        return Err(Failure::Inspection);
    }
    let source = held.read_source(lookup)?;
    if source.version().binding() != binding {
        return Err(Failure::OriginalSave);
    }
    held.child_absent().map_err(|_| Failure::Inspection)?;
    held.access_for_setup().map_err(|_| Failure::Workspace)?;
    let generation = Uuid::new_v4();
    let operation = Uuid::new_v4();
    let binding_digest = sha256(&serde_json::to_vec(binding).map_err(|_| Failure::OriginalSave)?);
    let mut publication = held.reconstruct().map_err(|_| Failure::Workspace)?;
    publication
        .reserve_setup(Setup {
            operation_id: operation,
            generation,
            binding_digest,
        })
        .map_err(|_| Failure::Inspection)?;
    // The consent guard is responsible for making cancellation and the first
    // durable parent reservation mutually exclusive.
    let mut publication = Some(publication);
    consent
        .reserve(&mut || {
            require(consent.current())?;
            held.child_absent()?;
            held.source_current(&source, true)?;
            // Drain the consent-time witnesses after every fresh witness is
            // active. A child created and removed in the handoff still retires
            // this offer. Do not compare the old endpoint after our own append.
            require(expected.current())?;
            held.access_for_setup()?;
            held.append(
                publication.take().ok_or(Unconfirmed)?,
                &source,
                consent,
                "setup-reserved",
            )
        })
        .map_err(|_| Failure::Inspection)?;
    require(matches!(&held.verified.lifecycle, Lifecycle::SetupReserved(value) if value.generation == generation && value.operation_id == operation)).map_err(|_| Failure::Inspection)?;
    held.child_absent().map_err(|_| Failure::Inspection)?;
    held.child_names
        .allow(libc::IN_CREATE | libc::IN_ISDIR, CHILD)
        .map_err(|_| Failure::Inspection)?;
    let current = || consent.current() && held.source_physical(&source).is_ok();
    let observe_settled = |directory: &File, provision: &File, ledger: &File| {
        held.observe_settled(directory, provision, ledger)
    };
    let witness = create_reserved_child(ReservedInspectionChild {
        workspace: &held.records.workspace,
        path: root,
        generation,
        current: &current,
        observe_settled: &observe_settled,
    })
    .map_err(|_| Failure::Inspection)?;
    held.source_current(&source, true)
        .map_err(|_| Failure::OriginalSave)?;
    held.child_names
        .settled()
        .map_err(|_| Failure::Inspection)?;
    let mut publication = held.reconstruct().map_err(|_| Failure::Workspace)?;
    publication
        .settle_setup(Inspection {
            child: witness.child,
            provision: witness.provision,
            ledger: witness.ledger,
        })
        .map_err(|_| Failure::Inspection)?;
    held.append(publication, &source, consent, "setup-settled")
        .map_err(|_| Failure::Inspection)?;
    observe_child(&held).map_err(|_| Failure::Inspection)?;
    let evidence = verify_child(
        &held.records.workspace,
        &held.verified.lifecycle,
        (&source, &held.verified.binding),
        root,
        &|| consent.current() && held.source_physical(&source).is_ok(),
        &|lock| held.account.parents.continuity.observe(lock, true).is_ok(),
    )
    .map_err(|_| Failure::Inspection)?;
    held.source_current(&source, true)
        .map_err(|_| Failure::OriginalSave)?;
    if evidence != CheckEvidence::Settled(SettledInspection::Uninspected) {
        return Err(Failure::Inspection);
    }
    let record = held.release(source, evidence)?;
    if !consent.current() {
        return Err(Failure::Workspace);
    }
    Ok(record)
}

#[cfg(test)]
#[path = "ordinary_inspection_access_tests.rs"]
mod access_tests;

fn observe_custody_child(
    held: &Held,
    inspection: &Inspection,
    passive: bool,
) -> Result<(), Unconfirmed> {
    let child = open_child(&held.records.workspace, CHILD, DIRECTORY)?;
    require(ObjectWitness::original(&child, true)? == inspection.child)?;
    let provision = open_child(&child, PROVISION, libc::O_PATH)?;
    let ledger = open_child(&child, LEDGER, libc::O_PATH)?;
    require(
        ObjectWitness::original(&provision, false)? == inspection.provision
            && ObjectWitness::original(&ledger, false)? == inspection.ledger,
    )?;
    held.account.parents.continuity.observe(&child, false)?;
    held.account.parents.continuity.observe(&provision, true)?;
    // The active custody writer alone owns the allowed journal/ledger transition.
    held.account.parents.continuity.observe(&ledger, passive)?;
    if passive {
        *held.child_entries.borrow_mut() = Some(Names::new(&child, None)?);
    }
    checked_close(ledger)?;
    checked_close(provision)?;
    checked_close(child)?;
    held.current()
}

fn release_custody(held: Held, source: &OriginalObservation) -> Result<(), Unconfirmed> {
    let verified = &held.verified;
    let records = (
        held.records.origin_bytes.clone(),
        held.records.chain.clone(),
        held.records.terminal.clone(),
    );
    let mut result = held.source_current(source, true);
    if held.child_names.settled().is_err() || held.current().is_err() {
        result = Err(Unconfirmed);
    }
    let actual = release(held.records, held.data_lock, held.configuration_lock, None);
    require(actual? == verified.binding)?;
    held.child_names.settled()?;
    held.log_writes.settled()?;
    if let Some(entries) = held.child_entries.borrow().as_ref() {
        entries.settled()?;
    }
    after_release(
        &held.account,
        &verified.binding,
        (&records.0, &records.1, &records.2),
        &held.former,
        &held.materials,
        verified,
    )?;
    result
}

#[cfg(test)]
pub(crate) fn qualify_first_reservation(
    root: &Path,
    lookup: &Lookup,
    proposal: impl FnOnce(
        &SavedBinding,
        crate::saved_cv_inspection::contract::AdmissionLockWitness,
    ) -> crate::saved_cv_inspection::contract::AdmissionReservation,
    boundary: &dyn Fn(&str),
) -> crate::saved_cv_inspection::contract::ReservationResult {
    use crate::saved_cv_inspection::{
        contract::ReservationResult::*, native_custody::reserve_first_child,
    };
    let Ok(held) = Held::open(root, false) else {
        return Refused;
    };
    let Ok(source) = held.read_source(lookup) else {
        return Refused;
    };
    let Lifecycle::SetupSettled(setup, inspection) = &held.verified.lifecycle else {
        return Refused;
    };
    if observe_custody_child(&held, inspection, false).is_err() {
        return Refused;
    }
    let result = {
        let parent = || held.current();
        let owner = held.owner(&parent);
        let Ok(proof) = source.prepare_first_reservation(&owner) else {
            return Refused;
        };
        let current = || source.physical_current(&owner).is_ok();
        reserve_first_child(
            &owner,
            (&child_witnesses(inspection), setup.generation),
            source.version(),
            &proof,
            &current,
            proposal,
            boundary,
        )
    };
    if release_custody(held, &source).is_ok() {
        result
    } else {
        Uncertain
    }
}

#[cfg(test)]
pub(crate) fn read_first_reservation(
    root: &Path,
    lookup: &Lookup,
    operation: &str,
) -> Option<crate::saved_cv_inspection::contract::AdmissionCustody> {
    let held = Held::open(root, false).ok()?;
    let source = held.read_source(lookup).ok()?;
    let Lifecycle::SetupSettled(setup, inspection) = &held.verified.lifecycle else {
        return None;
    };
    // A cold observer has no authorized writer. Preserve the exact ledger bytes.
    observe_custody_child(&held, inspection, true).ok()?;
    let value = {
        let guard = || held.current();
        let owner = held.owner(&guard);
        let current = || source.physical_current(&owner).is_ok();
        crate::saved_cv_inspection::native_custody::read_first_child(
            &owner,
            &child_witnesses(inspection),
            setup.generation,
            source.version(),
            operation,
            &current,
        )
        .ok()?
    };
    release_custody(held, &source).ok()?;
    Some(value)
}
