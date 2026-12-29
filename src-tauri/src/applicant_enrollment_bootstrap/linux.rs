//! Non-authorizing first-use reservations in an independently admitted control file.
//! A held native owner supplies the reviewed scope, original objects and current
//! context. The control file is separate from the registry and its rollback journal.
use crate::recorded_object::RecordedObject;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::{CStr, CString},
    fs::{File, OpenOptions},
    io::{self, Read, Seek, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::MetadataExt,
    },
    path::Path,
};

pub(crate) mod anchor;
pub(crate) mod company_consent;
pub(crate) mod company_lifecycle;
pub(crate) mod company_shelf;

thread_local! {
    static LOCK_CONTENDED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Take a lock or decline at once. Remember on this thread that another holder
/// was the reason, so a caller can tell a busy store from an unverified one.
fn lock_without_waiting(file: &File, mode: libc::c_int) -> Result<(), Unconfirmed> {
    if unsafe { libc::flock(file.as_raw_fd(), mode | libc::LOCK_NB) } == 0 {
        return Ok(());
    }
    if std::io::Error::last_os_error().kind() == std::io::ErrorKind::WouldBlock {
        LOCK_CONTENDED.set(true);
    }
    Err(Unconfirmed)
}

/// Whether a lock on this thread was held elsewhere since the last call.
pub(crate) fn take_lock_contention() -> bool {
    LOCK_CONTENDED.replace(false)
}
mod registry;
#[cfg(test)]
pub(crate) mod binding_fault {
    use private_sqlite::PreparedPairUse;
    use std::cell::RefCell;

    type Observer = Box<dyn FnMut(PreparedPairUse)>;
    thread_local! {
        static OBSERVER: RefCell<Option<Observer>> = const { RefCell::new(None) };
    }

    pub(crate) fn install(observer: impl FnMut(PreparedPairUse) + 'static) {
        OBSERVER.with(|slot| {
            assert!(slot.replace(Some(Box::new(observer))).is_none());
        });
    }

    pub(crate) fn clear() {
        OBSERVER.with(|slot| slot.replace(None));
    }

    pub(super) fn observe(point: PreparedPairUse) {
        OBSERVER.with(|slot| {
            if let Some(observer) = slot.borrow_mut().as_mut() {
                observer(point);
            }
        });
    }
}

const CONTROL: &CStr = c"applicant-preparation.log";
const REGISTRY: &CStr = c"applicant-registry.sqlite3";
const JOURNAL: &CStr = c"applicant-registry.sqlite3-journal";
const MAX_CONTROL_BYTES: u64 = 16 * 1024;

#[derive(Debug)]
pub(crate) struct Unconfirmed;
impl From<io::Error> for Unconfirmed {
    fn from(_: io::Error) -> Self {
        Self
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ObjectWitness {
    device: u64,
    inode: u64,
    handle_type: i32,
    handle: Vec<u8>,
}

fn descriptor_path(file: &File) -> String {
    format!("/proc/self/fd/{}", file.as_raw_fd())
}

fn require_owner_only(file: &File, directory: bool) -> Result<(), Unconfirmed> {
    let meta = file.metadata()?;
    let uid = unsafe { libc::geteuid() };
    if uid == 0
        || meta.uid() != uid
        || meta.mode() & 0o7777 != if directory { 0o700 } else { 0o600 }
        || if directory {
            !meta.is_dir()
        } else {
            !meta.is_file() || meta.nlink() != 1
        }
    {
        return Err(Unconfirmed);
    }
    let path = CString::new(descriptor_path(file)).map_err(|_| Unconfirmed)?;
    let names = [c"system.posix_acl_access", c"system.posix_acl_default"];
    for name in &names[..if directory { 2 } else { 1 }] {
        let n = unsafe { libc::getxattr(path.as_ptr(), name.as_ptr(), std::ptr::null_mut(), 0) };
        if n >= 0
            || !matches!(
                io::Error::last_os_error().raw_os_error(),
                Some(libc::ENODATA | libc::ENOTSUP)
            )
        {
            return Err(Unconfirmed);
        }
    }
    Ok(())
}

impl ObjectWitness {
    /// The kernel's opaque export handle adds filesystem generation to the
    /// device/inode comparison. Other filesystems require their own positive proof.
    pub(crate) fn original(file: &File, directory: bool) -> Result<Self, Unconfirmed> {
        require_owner_only(file, directory)?;
        #[repr(C)]
        struct NativeHandle {
            length: u32,
            kind: i32,
            bytes: [u8; 128],
        }
        let mut handle = NativeHandle {
            length: 128,
            kind: 0,
            bytes: [0; 128],
        };
        let mut mount = 0i32;
        let path = CString::new(descriptor_path(file)).map_err(|_| Unconfirmed)?;
        let rc = unsafe {
            libc::syscall(
                libc::SYS_name_to_handle_at,
                libc::AT_FDCWD,
                path.as_ptr(),
                &mut handle,
                &mut mount,
                libc::AT_SYMLINK_FOLLOW,
            )
        };
        if rc != 0 || !(1..=128).contains(&handle.length) {
            return Err(Unconfirmed);
        }
        let meta = file.metadata()?;
        let device = meta.dev();
        #[cfg(test)]
        let device = crate::recorded_object::renumbered_disk::device(device);
        Ok(Self {
            device,
            inode: meta.ino(),
            handle_type: handle.kind,
            handle: handle.bytes[..handle.length as usize].to_vec(),
        })
    }
}

impl ObjectWitness {
    /// The device number as recorded, for a digest which must not change when
    /// the disk is renumbered.
    pub(crate) fn device(&self) -> u64 {
        self.device
    }
}

impl RecordedObject for ObjectWitness {
    fn is_same_object(&self, other: &Self) -> bool {
        (self.inode, self.handle_type, &self.handle)
            == (other.inode, other.handle_type, &other.handle)
    }
}

impl ObjectWitness {
    /// Admit the held file as the object this record names, and return the
    /// record, which later digests and stored comparisons must use.
    pub(crate) fn rejoin(&self, file: &File, directory: bool) -> Result<&Self, Unconfirmed> {
        self.is_same_object(&Self::original(file, directory)?)
            .then_some(self)
            .ok_or(Unconfirmed)
    }
}

/// Whether a name holds the recorded leaf, or is absent where none was recorded.
fn is_recorded_leaf(recorded: Option<&ObjectWitness>, found: Option<ObjectWitness>) -> bool {
    match (recorded, found) {
        (Some(recorded), Some(found)) => recorded.is_same_object(&found),
        (None, None) => true,
        _ => false,
    }
}

/// Supplied by an independent native authority, including on cold recovery.
/// These originals cannot be inferred by opening an apparent registry pair.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ControlOrigin {
    pub(crate) owner: [u8; 16],
    pub(crate) principal: u32,
    pub(crate) control: ObjectWitness,
    pub(crate) control_parent: ObjectWitness,
    pub(crate) workspace: ObjectWitness,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ApplicantContext {
    DistinctNew {
        proof_generation: [u8; 16],
    },
    Existing {
        applicant: [u8; 16],
        enrollment: [u8; 16],
        selection: [u8; 16],
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReviewedPreparation {
    pub(crate) operation: [u8; 16],
    pub(crate) review: [u8; 16],
    pub(crate) applicant: [u8; 16],
    pub(crate) intent_digest: [u8; 32],
    pub(crate) expected: ApplicantContext,
}

/// Keep the native authority's selection/new-scope guard alive across every
/// filesystem effect. The independently supplied files include the original
/// durable control file, its parent, and the distinctly new workspace.
pub(crate) struct HeldObjects<'a> {
    pub(crate) control: &'a File,
    pub(crate) control_parent: &'a File,
    pub(crate) workspace: &'a File,
    pub(crate) origin: &'a ControlOrigin,
    pub(crate) reviewed: &'a ReviewedPreparation,
    pub(crate) current: &'a ApplicantContext,
}

/// A held admission serializes loss of the original account and consent with
/// one complete provisional effect, including the original attribution record.
/// Implementations must fence their namespace and consent owners through drop.
pub(crate) trait ProvisionalEffectCustody {}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum ProvisionalEffect {
    CreateRegistryWorkspace,
    Reserve,
    CreateRegistry,
    CreateJournal,
}

pub(crate) struct PreparedLeaf {
    file: File,
    original: ObjectWitness,
}

impl PreparedLeaf {
    fn verify_named(&self, parent: &File, name: &CStr) -> Result<(), Unconfirmed> {
        if self.file.metadata()?.len() != 0
            || !is_recorded_leaf(Some(&self.original), observed_leaf(parent, name)?)
        {
            return Err(Unconfirmed);
        }
        self.original.rejoin(&self.file, false)?;
        Ok(())
    }
}
pub(crate) trait HeldPreparation {
    /// The owner's actual validated context for this action (live review for
    /// Confirm, original recovery context for Check or deliberate Continue).
    fn authorized_context(&self) -> [u8; 16];
    fn objects(&self) -> HeldObjects<'_>;
    fn admit_effect(
        &self,
        effect: ProvisionalEffect,
        prior_registry: Option<&PreparedLeaf>,
    ) -> Result<Box<dyn ProvisionalEffectCustody + '_>, Unconfirmed>;
    fn watch_prepared_registry(&self, _file: &File) -> Result<(), Unconfirmed> {
        Ok(())
    }
    fn watch_prepared_journal(&self, _file: &File) -> Result<(), Unconfirmed> {
        Ok(())
    }
    fn registry_record_offset(&self, _records: &[Record]) -> Result<usize, Unconfirmed> {
        Ok(0)
    }
    fn perform(&self, action: Action) -> Result<PreparationStatus, Unconfirmed> {
        prepare(self, action, |_| {})
    }
    fn can_release(&self) -> bool {
        self.still_current()
    }
    fn still_current(&self) -> bool {
        true
    }
}

/// The implementation must resolve this exact application's physical workspace,
/// original control and reviewed operation independently of the files to be
/// prepared. Confirm resolves a native review. Check and Continue resolve the
/// original recovery context. The returned guard stabilizes the live selection
/// or positive distinct-new scope until drop, including through file/directory sync.
pub(crate) trait PreparationOwner: Send + Sync {
    fn hold<'a>(
        &'a self,
        application_workspace: &Path,
        operation: [u8; 16],
        review: [u8; 16],
        action: Action,
    ) -> Option<Box<dyn HeldPreparation + 'a>>;
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Action {
    Check,
    Confirm,
    Continue,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PreparationStatus {
    OriginalWorkspaceReserved,
    OriginalWorkspaceCreated,
    OriginalReserved,
    OriginalRegistryCreated,
    OriginalPairCreated,
    Unconfirmed,
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Record {
    WorkspaceReserved {
        version: u8,
        parent_origin: ControlOrigin,
        reviewed: ReviewedPreparation,
        child: [u8; 16],
    },
    CreatingWorkspace,
    WorkspaceDurable {
        original: ObjectWitness,
    },
    Reserved {
        version: u8,
        origin: ControlOrigin,
        reviewed: ReviewedPreparation,
    },
    CreatingRegistry,
    RegistryDurable {
        original: ObjectWitness,
    },
    CreatingJournal,
    JournalDurable {
        original: ObjectWitness,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Cut {
    ConfigurationDirectoryDurable,
    BeforeControlDirectory,
    ControlDirectoryDurable,
    BeforeBindingAdmission,
    BindingAdmitted,
    BeforeSettlementStaging,
    SettlementStagingAdmitted,
    SettlementBodyWritten,
    SettlementStaged,
    SettlementPublicationAdmitted,
    SettlementNameVisible,
    SettlementParentSynced,
    SettlementCompletionAdmitted,
    SettlementCompletionStarted,
    SettlementCompletionVisible,
    SettlementComplete,
    BeforeRegistryEffect,
    BeforeJournalEffect,
    Reserved,
    RegistryStarted,
    RegistryCreated,
    RegistryDurable,
    JournalStarted,
    JournalCreated,
    PairDurable,
}

fn open_child(parent: &File, name: &CStr, flags: i32) -> io::Result<File> {
    let descriptor = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        )
    };
    if descriptor < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(descriptor) })
}

fn observed_leaf(parent: &File, name: &CStr) -> Result<Option<ObjectWitness>, Unconfirmed> {
    match open_child(parent, name, libc::O_PATH) {
        Ok(file) => Ok(Some(ObjectWitness::original(&file, false)?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Unconfirmed),
    }
}

fn verify(held: &HeldObjects<'_>) -> Result<(), Unconfirmed> {
    let control = observed_leaf(held.control_parent, CONTROL)?;
    if !is_recorded_leaf(Some(&held.origin.control), control) {
        return Err(Unconfirmed);
    }
    verify_original_handles(held)
}

fn verify_original_handles(held: &HeldObjects<'_>) -> Result<(), Unconfirmed> {
    if held.origin.owner == [0; 16]
        || held.origin.principal != unsafe { libc::geteuid() }
        || held.reviewed.operation == [0; 16]
        || held.reviewed.review == [0; 16]
        || held.reviewed.applicant == [0; 16]
        || held.reviewed.intent_digest == [0; 32]
        || held.current != &held.reviewed.expected
        || !matches!(held.current, ApplicantContext::DistinctNew { proof_generation } if *proof_generation != [0; 16])
        || held
            .origin
            .workspace
            .is_same_object(&held.origin.control_parent)
    {
        return Err(Unconfirmed);
    }
    held.origin.control.rejoin(held.control, false)?;
    held.origin
        .control_parent
        .rejoin(held.control_parent, true)?;
    held.origin.workspace.rejoin(held.workspace, true)?;
    Ok(())
}

fn append_record(control: &mut File, record: &Record) -> Result<(), Unconfirmed> {
    let payload = serde_json::to_vec(record).map_err(|_| Unconfirmed)?;
    let mut frame = Vec::with_capacity(36 + payload.len());
    frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    frame.extend_from_slice(&Sha256::digest(&payload));
    frame.extend(payload);
    control.write_all(&frame)?;
    control.sync_all()?;
    Ok(())
}

fn history(control: &mut File) -> Result<Vec<Record>, Unconfirmed> {
    let mut bytes = Vec::new();
    control
        .take(MAX_CONTROL_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_CONTROL_BYTES {
        return Err(Unconfirmed);
    }
    let mut records = Vec::new();
    let mut tail = bytes.as_slice();
    while !tail.is_empty() {
        if records.len() >= 8 {
            return Err(Unconfirmed);
        }
        let (payload, rest) = read_frame(tail)?;
        records.push(serde_json::from_slice(payload).map_err(|_| Unconfirmed)?);
        tail = rest;
    }
    Ok(records)
}

fn read_frame(bytes: &[u8]) -> Result<(&[u8], &[u8]), Unconfirmed> {
    let header = bytes.get(..36).ok_or(Unconfirmed)?;
    let length = u32::from_le_bytes(header[..4].try_into().map_err(|_| Unconfirmed)?) as usize;
    let (payload, rest) = bytes[36..].split_at_checked(length).ok_or(Unconfirmed)?;
    if header[4..] != Sha256::digest(payload)[..] {
        return Err(Unconfirmed);
    }
    Ok((payload, rest))
}

fn create_leaf<G: HeldPreparation + ?Sized>(
    guard: &G,
    control: &mut File,
    prior_registry: Option<&PreparedLeaf>,
    observe: &mut impl FnMut(Cut),
) -> Result<PreparedLeaf, Unconfirmed> {
    let registry = prior_registry.is_none();
    let effect = if registry {
        ProvisionalEffect::CreateRegistry
    } else {
        ProvisionalEffect::CreateJournal
    };
    observe(if registry {
        Cut::BeforeRegistryEffect
    } else {
        Cut::BeforeJournalEffect
    });
    let _admitted = guard.admit_effect(effect, prior_registry)?;
    let held = guard.objects();
    let (leaf, starting, started, created) = if registry {
        (
            REGISTRY,
            Record::CreatingRegistry,
            Cut::RegistryStarted,
            Cut::RegistryCreated,
        )
    } else {
        (
            JOURNAL,
            Record::CreatingJournal,
            Cut::JournalStarted,
            Cut::JournalCreated,
        )
    };
    verify_original_handles(&held)?;
    append_record(control, &starting)?;
    // The durable start brackets admission. If custody changed while that
    // boundary was being established, leave the original attempt uncertain.
    if !guard.can_release() {
        return Err(Unconfirmed);
    }
    observe(started);
    if let Some(prior) = prior_registry {
        prior.verify_named(held.workspace, REGISTRY)?;
    }
    verify_original_handles(&held)?;
    let file = open_child(
        held.workspace,
        leaf,
        libc::O_RDWR | libc::O_CREAT | libc::O_EXCL,
    )?;
    let original = ObjectWitness::original(&file, false)?;
    if registry {
        guard.watch_prepared_registry(&file)?;
    } else {
        guard.watch_prepared_journal(&file)?;
    }
    file.sync_all()?;
    held.workspace.sync_all()?;
    observe(created);
    verify_original_handles(&held)?;
    if observed_leaf(held.workspace, leaf)?.as_ref() != Some(&original) {
        return Err(Unconfirmed);
    }
    if let Some(prior) = prior_registry {
        prior.verify_named(held.workspace, REGISTRY)?;
        if !guard.can_release() {
            return Err(Unconfirmed);
        }
    }
    let complete = if registry {
        Record::RegistryDurable {
            original: original.clone(),
        }
    } else {
        Record::JournalDurable {
            original: original.clone(),
        }
    };
    append_record(control, &complete)?;
    observe(if registry {
        Cut::RegistryDurable
    } else {
        Cut::PairDurable
    });
    Ok(PreparedLeaf { file, original })
}

fn compare_originals(
    held: &HeldObjects<'_>,
    records: &[Record],
) -> Result<PreparationStatus, Unconfirmed> {
    use Record::*;
    let (expected_main, expected_journal, status) = match records {
        [Reserved { .. }] => (None, None, PreparationStatus::OriginalReserved),
        [
            Reserved { .. },
            CreatingRegistry,
            RegistryDurable { original },
        ] => (
            Some(original),
            None,
            PreparationStatus::OriginalRegistryCreated,
        ),
        [
            Reserved { .. },
            CreatingRegistry,
            RegistryDurable { original },
            CreatingJournal,
            JournalDurable { original: peer },
        ] => (
            Some(original),
            Some(peer),
            PreparationStatus::OriginalPairCreated,
        ),
        _ => return Err(Unconfirmed),
    };
    if !is_recorded_leaf(expected_main, observed_leaf(held.workspace, REGISTRY)?)
        || !is_recorded_leaf(expected_journal, observed_leaf(held.workspace, JOURNAL)?)
    {
        return Err(Unconfirmed);
    }
    Ok(status)
}

fn prepare<G: HeldPreparation + ?Sized>(
    guard: &G,
    action: Action,
    observe: impl FnMut(Cut),
) -> Result<PreparationStatus, Unconfirmed> {
    let held = guard.objects();
    verify(&held)?;
    // A fresh file description keeps one caller's flock independent of another
    // caller in this process and of the authority owner's original descriptor.
    let mut control = OpenOptions::new()
        .read(true)
        .append(action != Action::Check)
        .open(descriptor_path(held.control))?;
    let lock = if action == Action::Check {
        libc::LOCK_SH
    } else {
        libc::LOCK_EX
    };
    if unsafe { libc::flock(control.as_raw_fd(), lock | libc::LOCK_NB) } != 0 {
        return Err(Unconfirmed);
    }
    held.origin.control.rejoin(&control, false)?;
    prepare_locked(guard, action, &mut control, observe)
}

fn prepare_locked<G: HeldPreparation + ?Sized>(
    guard: &G,
    action: Action,
    control: &mut File,
    observe: impl FnMut(Cut),
) -> Result<PreparationStatus, Unconfirmed> {
    prepare_locked_with_created_leaves(guard, action, control, observe, |_, _, _| Ok(()))
}

fn prepare_locked_with_created_leaves<G: HeldPreparation + ?Sized>(
    guard: &G,
    action: Action,
    control: &mut File,
    mut observe: impl FnMut(Cut),
    completed: impl FnOnce(&mut File, PreparedLeaf, PreparedLeaf) -> Result<(), Unconfirmed>,
) -> Result<PreparationStatus, Unconfirmed> {
    let held = guard.objects();
    verify(&held)?;
    held.origin.control.rejoin(control, false)?;
    control.rewind()?;
    let mut full_history = history(control)?;
    let offset = guard.registry_record_offset(&full_history)?;
    let mut records = full_history.split_off(offset);
    let new = records.is_empty();
    for sidecar in [
        c"applicant-registry.sqlite3-wal",
        c"applicant-registry.sqlite3-shm",
    ] {
        if observed_leaf(held.workspace, sidecar)?.is_some() {
            return Err(Unconfirmed);
        }
    }
    if new {
        if action != Action::Confirm
            || observed_leaf(held.workspace, REGISTRY)?.is_some()
            || observed_leaf(held.workspace, JOURNAL)?.is_some()
        {
            return Err(Unconfirmed);
        }
        let _admitted = guard.admit_effect(ProvisionalEffect::Reserve, None)?;
        verify(&held)?;
        // Both components are synced before any effect in the new workspace.
        let record = Record::Reserved {
            version: 1,
            origin: held.origin.clone(),
            reviewed: held.reviewed.clone(),
        };
        append_record(control, &record)?;
        held.control_parent.sync_all()?;
        records.push(record);
        observe(Cut::Reserved);
    }
    match records.first() {
        Some(Record::Reserved {
            version: 1,
            origin,
            reviewed,
        }) if origin == held.origin && reviewed == held.reviewed => (),
        _ => return Err(Unconfirmed),
    }
    let status = compare_originals(&held, &records)?;
    if action == Action::Check
        || (action == Action::Confirm && !new)
        || status == PreparationStatus::OriginalPairCreated
    {
        verify(&held)?;
        return Ok(status);
    }
    // A complete recorded registry and no journal-start record prove the
    // peer was never attempted by this original. A started-only record holds.
    let registry = if status == PreparationStatus::OriginalReserved {
        create_leaf(guard, control, None, &mut observe)?
    } else if let Some(Record::RegistryDurable { original }) = records.last() {
        let file = open_child(held.workspace, REGISTRY, libc::O_PATH)?;
        guard.watch_prepared_registry(&file)?;
        PreparedLeaf {
            file,
            original: original.clone(),
        }
    } else {
        return Err(Unconfirmed);
    };
    registry.verify_named(held.workspace, REGISTRY)?;
    if observed_leaf(held.workspace, JOURNAL)?.is_some() {
        return Err(Unconfirmed);
    }
    // The control lock and native owner guard cover both operations, including
    // an explicit cold continuation of the recorded original.
    let journal = create_leaf(guard, control, Some(&registry), &mut observe)?;
    verify(&held)?;
    // A continued registry leaf carries the witness its preparation recorded.
    if !is_recorded_leaf(
        Some(&registry.original),
        observed_leaf(held.workspace, REGISTRY)?,
    ) || !is_recorded_leaf(
        Some(&journal.original),
        observed_leaf(held.workspace, JOURNAL)?,
    ) {
        return Err(Unconfirmed);
    }
    completed(control, registry, journal)?;
    Ok(PreparationStatus::OriginalPairCreated)
}

pub(crate) fn apply(
    owner: &dyn PreparationOwner,
    workspace: &Path,
    operation: [u8; 16],
    review: [u8; 16],
    action: Action,
) -> PreparationStatus {
    let Some(guard) = owner.hold(workspace, operation, review, action) else {
        return PreparationStatus::Unconfirmed;
    };
    let objects = guard.objects();
    if !guard.can_release()
        || objects.reviewed.operation != operation
        || guard.authorized_context() != review
        || (action == Action::Confirm && objects.reviewed.review != review)
    {
        return PreparationStatus::Unconfirmed;
    }
    let status = guard
        .perform(action)
        .unwrap_or(PreparationStatus::Unconfirmed);
    if guard.can_release() {
        status
    } else {
        PreparationStatus::Unconfirmed
    }
}

#[cfg(test)]
mod tests;
