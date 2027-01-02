//! The OS account's private configuration hierarchy locates the first control
//! independently of the proposed applicant workspace. The separate native scope
//! owner supplies current person/review custody and cannot choose a control path.
use super::*;
use std::{
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Component, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

mod allocation;
mod continuity;
pub(crate) mod report_store;
pub(crate) use report_store::exclusion_store;
mod returning;
#[cfg(test)]
pub(crate) mod route_checks;
mod stopped_save;
#[cfg(test)]
pub(crate) mod watch_shortage;
pub(crate) use stopped_save::restore_stopped_saves;
pub(super) mod settlement;
pub(crate) mod writing_store;
use crate::applicant_enrollment_commands::EnrollmentReceipt;
#[cfg(feature = "protected-employer-discovery")]
pub(crate) use allocation::AssessmentWritingOwner;
#[cfg(test)]
pub(crate) use allocation::write_company_follow;
pub(crate) use allocation::{
    ApplicationHistoryWrite, DraftWrite, HeldCompanyPrioritiesOwner, HeldWritingOwner,
    PendingWritingOwner, PriorityWrite, ReviewedPageReader, WritingAccess,
};
pub(crate) use allocation::{with_original_company_writer, with_original_source_writer};
use continuity::AbsentReadNames;
pub(crate) use continuity::OriginalContinuity;
pub(crate) use continuity::PreparedRegistryContent;
pub(super) use continuity::{ExpectedDirectoryCreation, NamespaceContinuity};
pub(crate) use continuity::{forget_watch_shortage, short_of_watches};
pub(crate) use returning::{
    FirstApplicantAuthority, ReturningSnapshot, read_returning, with_protected_writing,
};
use settlement::{PublishedSettlement, PublishedSettlementContinuity};

const CONTROL_DIRECTORY: &CStr = c"applicant-enrollment";
const PENDING: &CStr = c"original.pending";
const ORIGINAL: &CStr = c"original.json";
const DIRECTORY: i32 = libc::O_DIRECTORY | libc::O_RDONLY;
const NEW_FILE: i32 = libc::O_CREAT | libc::O_EXCL | libc::O_RDWR;
const MAX_ORIGINAL_BYTES: u64 = 8192;

/// A live, held Review lease. Callbacks inspect this lease without reopening
/// the consent gate or consulting the renderer's current proposal.
pub(crate) trait PassiveRegistryConsent {
    fn original_review_current(&self) -> bool;
}

/// The person/review owner must rejoin the original workspace and current choice
/// at each physical admission. An existing-only lookup may obtain its original context
/// from the native recovery owner. It must not mint a new scope from absence.
pub(crate) trait HeldApplicantReview {
    fn owner(&self) -> [u8; 16];
    fn reviewed(&self) -> &ReviewedPreparation;
    fn current(&self) -> &ApplicantContext;
    fn recovery_context(&self) -> [u8; 16];
    fn workspace(&self) -> &File;
    fn workspace_witness(&self) -> &ObjectWitness;
    /// Consume the one native first-use grant for this original live review.
    /// A recovered or previously spent review cannot issue another grant,
    /// including when its complete configuration subtree is missing.
    fn take_initialization_grant(&self) -> bool;
    /// The next step may create the first missing folder of the control route.
    /// Until this is told, the confirmation has stored nothing.
    fn note_first_write(&self) {}
    /// The next step may create the control directory. Until this is told, the
    /// confirmation has written nothing into one.
    fn note_control_directory_creation(&self) {}
    fn hold_control_publication(&self) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        Some(Box::new(()))
    }
    fn original_bindings_current(&self) -> bool {
        true
    }
    fn current_for_release(&self) -> bool {
        true
    }
    fn hold_passive_registry(&self) -> Option<Box<dyn PassiveRegistryConsent + '_>> {
        None
    }
    fn hold_named_storage_effect(&self) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        None
    }
    fn observe_original(&self, _original: &File, _immutable: bool) -> Result<(), Unconfirmed> {
        Ok(())
    }
    fn watch_registry_changes(&self, file: &File) -> Result<(), Unconfirmed> {
        self.observe_original(file, false)
    }
    fn watch_original_journal(&self, _file: &File) -> Result<(), Unconfirmed> {
        Ok(())
    }
    /// A native owner may request exclusive allocation under the actual
    /// application data parent for a separately authorized distinct new person.
    fn requires_new_registry_workspace(&self) -> bool {
        false
    }
    fn expects_allocated_registry(&self) -> bool {
        self.requires_new_registry_workspace()
    }
    /// Join the physical originals while native consent authorizes this
    /// individual effect. A subsequent withdrawal holds later effects.
    fn hold_published_effect(
        &self,
        _original: &PublishedControl,
        _bound_registry_child: Option<&ObjectWitness>,
        _effect: ProvisionalEffect,
        _rejoin: &mut dyn FnMut() -> bool,
    ) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        None
    }
}

impl ProvisionalEffectCustody for () {}

pub(crate) trait ApplicantReviewAuthority: Send + Sync {
    fn hold<'a>(
        &'a self,
        app_workspace: &Path,
        operation: [u8; 16],
        context: [u8; 16],
        action: Action,
    ) -> Option<Box<dyn HeldApplicantReview + 'a>>;
}

pub(crate) struct NativeApplicantReviews(pub(crate) Arc<dyn ApplicantReviewAuthority>);

pub(crate) struct AccountControlOwner {
    pub(crate) app_config: PathBuf,
    pub(crate) reviews: Arc<dyn ApplicantReviewAuthority>,
}

fn system_home() -> Result<PathBuf, Unconfirmed> {
    let uid = unsafe { libc::geteuid() };
    if uid == 0 {
        return Err(Unconfirmed);
    }
    let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut result = std::ptr::null_mut();
    let mut buffer = vec![0u8; 65536];
    let status = unsafe {
        libc::getpwuid_r(
            uid,
            entry.as_mut_ptr(),
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            &mut result,
        )
    };
    if status != 0 || result.is_null() || result != entry.as_mut_ptr() {
        return Err(Unconfirmed);
    }
    let entry = unsafe { entry.assume_init() };
    if entry.pw_uid != uid || entry.pw_dir.is_null() {
        return Err(Unconfirmed);
    }
    let path = PathBuf::from(OsStr::from_bytes(
        unsafe { CStr::from_ptr(entry.pw_dir) }.to_bytes(),
    ));
    Ok(path)
}

fn absolute_components(path: &Path) -> Result<Vec<CString>, Unconfirmed> {
    if !path.is_absolute()
        || path
            .as_os_str()
            .as_bytes()
            .split(|b| *b == b'/')
            .any(|part| part == b"." || part == b"..")
    {
        return Err(Unconfirmed);
    }
    let mut components = path.components();
    if components.next() != Some(Component::RootDir) {
        return Err(Unconfirmed);
    }
    components
        .map(|part| match part {
            Component::Normal(name) => CString::new(name.as_bytes()).map_err(|_| Unconfirmed),
            _ => Err(Unconfirmed),
        })
        .collect()
}

fn same_object(left: &File, right: &File) -> io::Result<bool> {
    let (a, b) = (left.metadata()?, right.metadata()?);
    Ok((a.dev(), a.ino()) == (b.dev(), b.ino()))
}

fn root_owned_directory(dir: &File) -> Result<(), Unconfirmed> {
    let meta = dir.metadata()?;
    // In a POSIX ACL, the group mask bounds the permissions of named users
    // and groups as well. A root-owned, non-writable ancestor only supplies a
    // route to the private account home, never an applicant identity.
    if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
        return Err(Unconfirmed);
    }
    Ok(())
}

fn contains(directory: &File, object: &File) -> Result<bool, Unconfirmed> {
    let mut child = object.try_clone()?;
    for _ in 0..256 {
        if same_object(&child, directory)? {
            return Ok(true);
        }
        let parent = open_child(&child, c"..", DIRECTORY)?;
        if same_object(&parent, &child)? {
            return Ok(false);
        }
        child = parent;
    }
    Err(Unconfirmed)
}

struct HeldPath {
    directories: Vec<File>,
    edges: Vec<CString>,
    private_from: usize,
}

impl HeldPath {
    fn account_home(home: &Path) -> Result<Self, Unconfirmed> {
        let names = absolute_components(home)?;
        if names.is_empty() {
            return Err(Unconfirmed);
        }
        let mut path = Self {
            directories: vec![File::open("/")?],
            edges: Vec::new(),
            private_from: names.len(),
        };
        root_owned_directory(path.last())?;
        for name in names {
            let next = open_child(path.last(), &name, DIRECTORY)?;
            path.push(name, next);
            path.verify_node(path.directories.len() - 1)?;
        }
        Ok(path)
    }

    fn last(&self) -> &File {
        self.directories.last().expect("held root")
    }
    fn push(&mut self, name: CString, file: File) {
        self.edges.push(name);
        self.directories.push(file);
    }
    fn verify_node(&self, index: usize) -> Result<(), Unconfirmed> {
        if index < self.private_from {
            root_owned_directory(&self.directories[index])
        } else {
            require_owner_only(&self.directories[index], true)
        }
    }
    fn recheck(&self) -> Result<(), Unconfirmed> {
        self.verify_node(0)?;
        for (index, edge) in self.edges.iter().enumerate() {
            self.verify_node(index + 1)?;
            if !same_object(
                &open_child(&self.directories[index], edge, DIRECTORY)?,
                &self.directories[index + 1],
            )? {
                return Err(Unconfirmed);
            }
        }
        Ok(())
    }

    fn descend(
        &mut self,
        name: &CStr,
        allow_new: bool,
        preprovisioned_workspace: Option<&File>,
        scope: &dyn HeldApplicantReview,
        claim: &mut impl FnMut() -> Result<(), Unconfirmed>,
    ) -> Result<bool, Unconfirmed> {
        let (file, created) = match open_child(self.last(), name, DIRECTORY) {
            Ok(file) => (file, false),
            Err(e) if allow_new && e.kind() == io::ErrorKind::NotFound => {
                if let Some(workspace) = preprovisioned_workspace {
                    for leaf in [
                        REGISTRY,
                        JOURNAL,
                        c"applicant-registry.sqlite3-wal",
                        c"applicant-registry.sqlite3-shm",
                    ] {
                        if observed_leaf(workspace, leaf)?.is_some() {
                            return Err(Unconfirmed);
                        }
                    }
                }
                let _admitted = scope.hold_control_publication().ok_or(Unconfirmed)?;
                self.recheck()?;
                ObjectWitness::original(self.last(), true)?;
                claim()?;
                if unsafe { libc::mkdirat(self.last().as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
                    return Err(Unconfirmed);
                }
                let file = open_child(self.last(), name, DIRECTORY)?;
                require_owner_only(&file, true)?;
                file.sync_all()?;
                self.last().sync_all()?;
                (file, true)
            }
            Err(_) => return Err(Unconfirmed),
        };
        require_owner_only(&file, true)?;
        self.push(name.to_owned(), file);
        Ok(created)
    }
}

/// Existing-only custody of the running application's workspace for a passive
/// Review. This verifies the physical containing directory, not its applicant.
pub(crate) struct ReviewWorkspace {
    location: PathBuf,
    path: HeldPath,
    principal: u32,
    original: ObjectWitness,
    continuity: OriginalContinuity,
}

impl ReviewWorkspace {
    pub(crate) fn open(location: &Path) -> Result<Self, Unconfirmed> {
        let home = system_home()?;
        Self::below_home(location, &home, HeldPath::account_home(&home)?)
    }
    fn below_home(location: &Path, home: &Path, mut path: HeldPath) -> Result<Self, Unconfirmed> {
        let home_parts = absolute_components(home)?;
        let location_parts = absolute_components(location)?;
        let relative = location_parts
            .strip_prefix(home_parts.as_slice())
            .ok_or(Unconfirmed)?;
        if relative.last().map(|name| name.as_c_str()) != Some(c"com.ejupilabs.kareero") {
            return Err(Unconfirmed);
        }
        for name in relative {
            let next = open_child(path.last(), name, DIRECTORY)?;
            require_owner_only(&next, true)?;
            path.push(name.clone(), next);
        }
        let continuity = OriginalContinuity::new()?;
        for directory in &path.directories {
            continuity.observe(directory, false)?;
        }
        path.recheck()?;
        let original = ObjectWitness::original(path.last(), true)?;
        if !continuity.current() {
            return Err(Unconfirmed);
        }
        Ok(Self {
            continuity,
            location: location.to_path_buf(),
            path,
            principal: unsafe { libc::geteuid() },
            original,
        })
    }
    pub(crate) fn observe_original(
        &self,
        original: &File,
        immutable: bool,
    ) -> Result<(), Unconfirmed> {
        self.continuity.observe(original, immutable)
    }
    pub(crate) fn watch_registry_changes(&self, file: &File) -> Result<(), Unconfirmed> {
        self.continuity.observe_changes(file, libc::IN_MODIFY)
    }
    #[cfg(test)]
    pub(crate) fn remove_original_watch(&self, file: &File) -> Result<(), Unconfirmed> {
        self.continuity.remove_original_watch(file)
    }
    pub(crate) fn original_route_is_current(&self) -> bool {
        self.is_current(&self.location)
    }
    pub(crate) fn original_directory(&self) -> &File {
        self.path.last()
    }
    pub(crate) fn original_identity(&self) -> &ObjectWitness {
        &self.original
    }
    pub(crate) fn principal(&self) -> u32 {
        self.principal
    }
    pub(crate) fn is_current(&self, location: &Path) -> bool {
        location == self.location
            && self.principal == unsafe { libc::geteuid() }
            && self.path.recheck().is_ok()
            && ObjectWitness::original(self.path.last(), true)
                .ok()
                .as_ref()
                == Some(&self.original)
            && self.continuity.current()
    }
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PublishedControl {
    pub(crate) version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) child_reservation: Option<[u8; 16]>,
    pub(crate) account_home: ObjectWitness,
    pub(crate) application_config: ObjectWitness,
    pub(crate) receipt: ObjectWitness,
    pub(crate) origin: ControlOrigin,
    pub(crate) reviewed: ReviewedPreparation,
    pub(crate) recovery_context: [u8; 16],
}

struct HeldControl<'a> {
    data_parent: Option<ReviewWorkspace>,
    fresh: bool,
    path: HeldPath,
    control: File,
    original: PublishedControl,
    publication_bytes: Vec<u8>,
    review: Box<dyn HeldApplicantReview + 'a>,
    context: [u8; 16],
}

struct AdmittedOriginalEffect<'a> {
    _cooperating_locks: Vec<File>,
    _person: Box<dyn ProvisionalEffectCustody + 'a>,
}
impl ProvisionalEffectCustody for AdmittedOriginalEffect<'_> {}

fn lock_original(file: &File) -> Result<File, Unconfirmed> {
    lock_original_with_mode(file, libc::LOCK_EX)
}

fn lock_original_with_mode(file: &File, mode: i32) -> Result<File, Unconfirmed> {
    let held = File::open(descriptor_path(file))?;
    if !same_object(file, &held)?
        || unsafe { libc::flock(held.as_raw_fd(), mode | libc::LOCK_NB) } != 0
    {
        return Err(Unconfirmed);
    }
    Ok(held)
}

impl HeldControl<'_> {
    fn admit_original_effect(
        &self,
        effect: ProvisionalEffect,
        bound_child: Option<(&File, &ObjectWitness)>,
        prior_registry: Option<&PreparedLeaf>,
    ) -> Result<Box<dyn ProvisionalEffectCustody + '_>, Unconfirmed> {
        if (effect == ProvisionalEffect::CreateJournal) != prior_registry.is_some() {
            return Err(Unconfirmed);
        }
        let receipt = open_child(
            self.path.last(),
            ORIGINAL,
            libc::O_RDONLY | libc::O_NONBLOCK,
        )?;
        let mut locks = vec![
            lock_original(self.review.workspace())?,
            lock_original(&receipt)?,
        ];
        self.review.observe_original(&receipt, true)?;
        if let Some((child, _)) = bound_child {
            self.review.observe_original(child, false)?;
            locks.push(lock_original(child)?);
        }
        let registry_parent = bound_child.map_or_else(|| self.review.workspace(), |(file, _)| file);
        if let Some(registry) = prior_registry {
            self.review.watch_registry_changes(&registry.file)?;
            locks.push(lock_original(&registry.file)?);
        }
        let rejoin = || -> Result<(), Unconfirmed> {
            self.path.recheck()?;
            let (control, publication, _) = recover(&self.path, self.review.as_ref())?;
            if publication != self.original
                || !same_object(&self.control, &control)?
                || self.original.receipt.rejoin(&receipt, false).is_err()
                || !self.still_current()
            {
                return Err(Unconfirmed);
            }
            if let Some((held, expected)) = bound_child {
                let name = allocation::reserved_name(&self.original)?;
                let current = open_child(self.review.workspace(), &name, DIRECTORY)?;
                if !same_object(held, &current)? || expected.rejoin(&current, true).is_err() {
                    return Err(Unconfirmed);
                }
            }
            if let Some(registry) = prior_registry {
                registry.verify_named(registry_parent, REGISTRY)?;
            }
            verify(&self.objects())
        };
        let admitted = self
            .review
            .hold_published_effect(
                &self.original,
                bound_child.map(|(_, w)| w),
                effect,
                &mut || rejoin().is_ok(),
            )
            .ok_or(Unconfirmed)?;
        Ok(Box::new(AdmittedOriginalEffect {
            _cooperating_locks: locks,
            _person: admitted,
        }))
    }
}

impl HeldPreparation for HeldControl<'_> {
    fn perform(&self, action: Action) -> Result<PreparationStatus, Unconfirmed> {
        if self.original.child_reservation.is_some() {
            allocation::perform(self, action, |_| {})
        } else {
            prepare(self, action, |_| {})
        }
    }
    fn admit_effect(
        &self,
        effect: ProvisionalEffect,
        prior_registry: Option<&PreparedLeaf>,
    ) -> Result<Box<dyn ProvisionalEffectCustody + '_>, Unconfirmed> {
        self.admit_original_effect(effect, None, prior_registry)
    }
    fn watch_prepared_registry(&self, file: &File) -> Result<(), Unconfirmed> {
        self.review.watch_registry_changes(file)
    }
    fn watch_prepared_journal(&self, file: &File) -> Result<(), Unconfirmed> {
        self.review.watch_original_journal(file)
    }
    fn objects(&self) -> HeldObjects<'_> {
        HeldObjects {
            control: &self.control,
            control_parent: self.path.last(),
            workspace: self.review.workspace(),
            origin: &self.original.origin,
            reviewed: self.review.reviewed(),
            current: self.review.current(),
        }
    }
    fn authorized_context(&self) -> [u8; 16] {
        self.context
    }
    fn can_release(&self) -> bool {
        self.review.current_for_release() && self.still_current()
    }
    fn still_current(&self) -> bool {
        self.data_parent
            .as_ref()
            .is_none_or(|parent| parent.is_current(&parent.location))
            && self.path.recheck().is_ok()
            && is_recorded_leaf(
                Some(&self.original.receipt),
                observed_leaf(self.path.last(), ORIGINAL).ok().flatten(),
            )
    }
}

fn check_scope(
    scope: &dyn HeldApplicantReview,
    operation: [u8; 16],
    context: [u8; 16],
    action: Action,
) -> Result<(), Unconfirmed> {
    let r = scope.reviewed();
    if scope.owner() == [0; 16]
        || r.operation != operation
        || r.operation == [0; 16]
        || r.review == [0; 16]
        || r.applicant == [0; 16]
        || r.intent_digest == [0; 32]
        || scope.recovery_context() == [0; 16]
        || scope.recovery_context() == r.review
        || context
            != if action == Action::Confirm {
                r.review
            } else {
                scope.recovery_context()
            }
        || scope.current() != &r.expected
        || !matches!(scope.current(), ApplicantContext::DistinctNew { proof_generation } if *proof_generation != [0;16])
        || &ObjectWitness::original(scope.workspace(), true)? != scope.workspace_witness()
    {
        return Err(Unconfirmed);
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Progress {
    ConfigurationDirectoryDurable,
    BeforeControlDirectory,
    ParentCreated,
    ControlCreated,
    ControlDurable,
    ReceiptDurable,
    Published,
}

fn initialize(
    path: &HeldPath,
    scope: &dyn HeldApplicantReview,
    mut observe: impl FnMut(Progress),
) -> Result<(), Unconfirmed> {
    let check_bindings = || -> Result<(), Unconfirmed> {
        path.recheck()?;
        if !scope.original_bindings_current() {
            return Err(Unconfirmed);
        }
        Ok(())
    };
    let parent = path.last();
    observe(Progress::ParentCreated);
    let reservation_admission = scope.hold_control_publication().ok_or(Unconfirmed)?;
    check_bindings()?;
    let mut control = open_child(parent, CONTROL, NEW_FILE)?;
    observe(Progress::ControlCreated);
    let origin = ControlOrigin {
        owner: scope.owner(),
        principal: unsafe { libc::geteuid() },
        control: ObjectWitness::original(&control, false)?,
        control_parent: ObjectWitness::original(parent, true)?,
        workspace: scope.workspace_witness().clone(),
    };
    // Publish the original non-authorizing reservation before a cold reader
    // can discover this control. Duplicate Confirm now reads that reservation,
    // while deliberate Continue owns the first separate registry operation.
    let child_reservation = scope
        .requires_new_registry_workspace()
        .then(|| *uuid::Uuid::new_v4().as_bytes());
    let reservation = match child_reservation {
        Some(child) => Record::WorkspaceReserved {
            version: 1,
            parent_origin: origin.clone(),
            reviewed: scope.reviewed().clone(),
            child,
        },
        None => Record::Reserved {
            version: 1,
            origin: origin.clone(),
            reviewed: scope.reviewed().clone(),
        },
    };
    append_record(&mut control, &reservation)?;
    parent.sync_all()?;
    drop(reservation_admission);
    observe(Progress::ControlDurable);
    let receipt_admission = scope.hold_control_publication().ok_or(Unconfirmed)?;
    check_bindings()?;
    let mut pending = open_child(parent, PENDING, NEW_FILE)?;
    let original = PublishedControl {
        version: if child_reservation.is_some() { 2 } else { 1 },
        child_reservation,
        account_home: ObjectWitness::original(&path.directories[path.private_from], true)?,
        application_config: ObjectWitness::original(
            &path.directories[path.directories.len() - 2],
            true,
        )?,
        receipt: ObjectWitness::original(&pending, false)?,
        origin,
        reviewed: scope.reviewed().clone(),
        recovery_context: scope.recovery_context(),
    };
    let bytes = serde_json::to_vec(&original).map_err(|_| Unconfirmed)?;
    if bytes.len() as u64 > MAX_ORIGINAL_BYTES {
        return Err(Unconfirmed);
    }
    pending.write_all(&bytes)?;
    pending.sync_all()?;
    parent.sync_all()?;
    drop(receipt_admission);
    observe(Progress::ReceiptDurable);
    let publication_admission = scope.hold_control_publication().ok_or(Unconfirmed)?;
    check_bindings()?;
    if observed_leaf(parent, CONTROL)?.as_ref() != Some(&original.origin.control)
        || observed_leaf(parent, PENDING)?.as_ref() != Some(&original.receipt)
    {
        return Err(Unconfirmed);
    }
    if unsafe {
        libc::renameat2(
            parent.as_raw_fd(),
            PENDING.as_ptr(),
            parent.as_raw_fd(),
            ORIGINAL.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(Unconfirmed);
    }
    parent.sync_all()?;
    drop(publication_admission);
    observe(Progress::Published);
    Ok(())
}

fn recover(
    path: &HeldPath,
    scope: &dyn HeldApplicantReview,
) -> Result<(File, PublishedControl, Vec<u8>), Unconfirmed> {
    let receipt = open_child(path.last(), ORIGINAL, libc::O_RDONLY | libc::O_NONBLOCK)?;
    let (control, original, bytes) = read_published_control(path, &receipt)?;
    require_original_scope(&original, scope)?;
    Ok((control, original, bytes))
}

fn require_original_scope(
    original: &PublishedControl,
    scope: &dyn HeldApplicantReview,
) -> Result<(), Unconfirmed> {
    if scope.expects_allocated_registry() != (original.version == 2)
        || original.reviewed != *scope.reviewed()
        || original.recovery_context != scope.recovery_context()
        || original.origin.owner != scope.owner()
        || !original
            .origin
            .workspace
            .is_same_object(scope.workspace_witness())
    {
        return Err(Unconfirmed);
    }
    Ok(())
}

fn publication_witness(path: &HeldPath, receipt: &File) -> Result<ObjectWitness, Unconfirmed> {
    if observed_leaf(path.last(), PENDING)?.is_some() {
        return Err(Unconfirmed);
    }
    ObjectWitness::original(receipt, false)
}

fn read_published_control(
    path: &HeldPath,
    receipt: &File,
) -> Result<(File, PublishedControl, Vec<u8>), Unconfirmed> {
    let fingerprint = publication_witness(path, receipt)?;
    let mut bytes = Vec::new();
    receipt
        .take(MAX_ORIGINAL_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_ORIGINAL_BYTES {
        return Err(Unconfirmed);
    }
    let original: PublishedControl = serde_json::from_slice(&bytes).map_err(|_| Unconfirmed)?;
    let control = open_original_control(path, fingerprint, &original)?;
    Ok((control, original, bytes))
}

fn open_original_control(
    path: &HeldPath,
    fingerprint: ObjectWitness,
    original: &PublishedControl,
) -> Result<File, Unconfirmed> {
    let parent = path.last();
    if !matches!(original.version, 1 | 2)
        || (original.version == 2) != original.child_reservation.is_some()
        || original.child_reservation == Some([0; 16])
        || original.origin.principal != unsafe { libc::geteuid() }
    {
        return Err(Unconfirmed);
    }
    original
        .account_home
        .rejoin(&path.directories[path.private_from], true)?;
    original
        .application_config
        .rejoin(&path.directories[path.directories.len() - 2], true)?;
    if !original.receipt.is_same_object(&fingerprint) {
        return Err(Unconfirmed);
    }
    original.origin.control_parent.rejoin(parent, true)?;
    let control = open_child(parent, CONTROL, libc::O_RDONLY | libc::O_NONBLOCK)?;
    original.origin.control.rejoin(&control, false)?;
    Ok(control)
}

// SQLite can ask for custody on every page. Re-read all the original
// bytes including EOF, without moving an append owner's shared offset or
// decoding a second copy of a publication we have already verified.
fn matches_original_bytes(file: &File, expected: &[u8]) -> bool {
    use std::os::unix::fs::FileExt;
    let mut buffer = [0u8; 4096];
    let mut offset = 0u64;
    for chunk in expected.chunks(buffer.len()) {
        let current = &mut buffer[..chunk.len()];
        if file.read_exact_at(current, offset).is_err() || current != chunk {
            return false;
        }
        offset += chunk.len() as u64;
    }
    matches!(file.read_at(&mut buffer[..1], offset), Ok(0))
}

impl HeldControl<'_> {
    fn rejoin_publication(&self) -> Result<File, Unconfirmed> {
        let receipt = open_child(
            self.path.last(),
            ORIGINAL,
            libc::O_RDONLY | libc::O_NONBLOCK,
        )?;
        let fingerprint = publication_witness(&self.path, &receipt)?;
        if !matches_original_bytes(&receipt, &self.publication_bytes) {
            return Err(Unconfirmed);
        }
        let current = open_original_control(&self.path, fingerprint, &self.original)?;
        require_original_scope(&self.original, self.review.as_ref())?;
        Ok(current)
    }
}

struct ControlRequest {
    operation: [u8; 16],
    context: [u8; 16],
    action: Action,
}

fn hold_below_home<'a>(
    data_parent: Option<ReviewWorkspace>,
    mut path: HeldPath,
    config_parts: &[CString],
    scope: Box<dyn HeldApplicantReview + 'a>,
    request: ControlRequest,
    mut observe: impl FnMut(Progress),
) -> Result<HeldControl<'a>, Unconfirmed> {
    let ControlRequest {
        operation,
        context,
        action,
    } = request;
    check_scope(scope.as_ref(), operation, context, action)?;
    if !scope.current_for_release() {
        return Err(Unconfirmed);
    }
    if scope.requires_new_registry_workspace() != data_parent.is_some()
        || data_parent.as_ref().is_some_and(|parent| {
            !parent.is_current(&parent.location) || &parent.original != scope.workspace_witness()
        })
    {
        return Err(Unconfirmed);
    }
    path.recheck()?;
    let preprovisioned_workspace =
        (!scope.requires_new_registry_workspace()).then(|| scope.workspace());
    let allow_new = action == Action::Confirm;
    let mut claimed = false;
    let mut claim = || {
        if !scope.original_bindings_current() {
            return Err(Unconfirmed);
        }
        if !claimed {
            if !allow_new || !scope.take_initialization_grant() {
                return Err(Unconfirmed);
            }
            claimed = true;
        }
        scope.note_first_write();
        Ok(())
    };
    // Reject a writing root which encloses the proposed config route before
    // creating any directories. Distinct scopes may share the same account home.
    for directory in &path.directories {
        scope.observe_original(directory, false)?;
    }
    for part in config_parts {
        if contains(scope.workspace(), path.last())? {
            return Err(Unconfirmed);
        }
        let created = path.descend(
            part,
            allow_new,
            preprovisioned_workspace,
            scope.as_ref(),
            &mut claim,
        )?;
        scope.observe_original(path.last(), false)?;
        if created && part.as_c_str() == c"com.ejupilabs.kareero" {
            observe(Progress::ConfigurationDirectoryDurable);
        }
    }
    if contains(scope.workspace(), path.last())? || contains(path.last(), scope.workspace())? {
        return Err(Unconfirmed);
    }
    path.recheck()?;
    let lock = if allow_new {
        libc::LOCK_EX
    } else {
        libc::LOCK_SH
    };
    observe(Progress::BeforeControlDirectory);
    super::lock_without_waiting(path.last(), lock)?;
    let fresh = path.descend(
        CONTROL_DIRECTORY,
        allow_new,
        preprovisioned_workspace,
        scope.as_ref(),
        &mut || {
            claim()?;
            scope.note_control_directory_creation();
            Ok(())
        },
    )?;
    path.recheck()?;
    scope.observe_original(path.last(), false)?;
    if fresh {
        initialize(&path, scope.as_ref(), observe)?;
    }
    let receipt = open_child(path.last(), ORIGINAL, libc::O_RDONLY | libc::O_NONBLOCK)?;
    scope.observe_original(&receipt, true)?;
    let (control, original, publication_bytes) = recover(&path, scope.as_ref())?;
    original.receipt.rejoin(&receipt, false)?;
    scope.observe_original(&control, false)?;
    let held = HeldControl {
        data_parent,
        fresh,
        path,
        control,
        original,
        publication_bytes,
        review: scope,
        context,
    };
    if !held.still_current() {
        return Err(Unconfirmed);
    }
    Ok(held)
}

impl AccountControlOwner {
    /// A current-process original Review can passively read its initialized
    /// registry. This grants no applicant or new provisional namespace.
    #[cfg(test)]
    #[allow(
        dead_code,
        reason = "The account-level passive check has no registered caller yet"
    )]
    pub(crate) fn read_initialized_registry(
        &self,
        workspace: &Path,
        operation: [u8; 16],
        recovery_context: [u8; 16],
    ) -> Result<bool, Unconfirmed> {
        let held = self
            .hold_original(workspace, operation, recovery_context, Action::Check)
            .ok_or(Unconfirmed)?;
        allocation::read_initialized_registry(&held)
    }

    fn hold_original<'a>(
        &'a self,
        app_workspace: &Path,
        operation: [u8; 16],
        context: [u8; 16],
        action: Action,
    ) -> Option<HeldControl<'a>> {
        let scope = self
            .reviews
            .hold(app_workspace, operation, context, action)?;
        hold_account_scope(
            &self.app_config,
            app_workspace,
            scope,
            operation,
            context,
            action,
            |_| {},
        )
        .ok()
    }
}

fn account_config_path(config: &Path) -> Result<(HeldPath, Vec<CString>), Unconfirmed> {
    let home = system_home()?;
    let home_parts = absolute_components(&home)?;
    let config_parts = absolute_components(config)?;
    let relative = config_parts
        .strip_prefix(home_parts.as_slice())
        .ok_or(Unconfirmed)?;
    if relative.last().map(|name| name.as_c_str()) != Some(c"com.ejupilabs.kareero") {
        return Err(Unconfirmed);
    }
    Ok((HeldPath::account_home(&home)?, relative.to_vec()))
}

/// Whether an original enrollment receipt was published for this account. A
/// missing route or receipt is an answer; any other failure is not.
pub(crate) fn original_receipt_recorded(config: &Path) -> Result<bool, Unconfirmed> {
    let (mut path, mut parts) = account_config_path(config)?;
    parts.push(CONTROL_DIRECTORY.to_owned());
    for part in parts {
        match open_child(path.last(), &part, DIRECTORY) {
            Ok(file) => path.push(part, file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(_) => return Err(Unconfirmed),
        }
    }
    match open_child(path.last(), ORIGINAL, libc::O_RDONLY | libc::O_NONBLOCK) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Unconfirmed),
    }
}

/// Whether the control directory of an enrollment exists for this account. An
/// empty folder on the way there stores nothing. A missing one is an answer;
/// any other failure is not.
pub(crate) fn enrollment_directory_recorded(config: &Path) -> Result<bool, Unconfirmed> {
    let (mut path, mut parts) = account_config_path(config)?;
    parts.push(CONTROL_DIRECTORY.to_owned());
    for part in parts {
        match open_child(path.last(), &part, DIRECTORY) {
            Ok(file) => path.push(part, file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(_) => return Err(Unconfirmed),
        }
    }
    Ok(true)
}

/// The existing verified parent of the first missing component remains held
/// across Review. Confirm must see the same route before it can create anything.
pub(crate) struct FirstUseAnchor {
    path: HeldPath,
    missing: CString,
}

impl FirstUseAnchor {
    pub(crate) fn open(config: &Path, workspace: &ReviewWorkspace) -> Result<Self, Unconfirmed> {
        let (mut path, mut parts) = account_config_path(config)?;
        parts.push(CONTROL_DIRECTORY.to_owned());
        for part in parts {
            if contains(workspace.original_directory(), path.last())?
                || (part.as_c_str() == CONTROL_DIRECTORY
                    && contains(path.last(), workspace.original_directory())?)
            {
                return Err(Unconfirmed);
            }
            match open_child(path.last(), &part, DIRECTORY) {
                Ok(file) => {
                    require_owner_only(&file, true)?;
                    workspace.observe_original(&file, false)?;
                    path.push(part, file);
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    let anchor = Self {
                        path,
                        missing: part,
                    };
                    ObjectWitness::original(anchor.path.last(), true)?;
                    if anchor.available() && workspace.original_route_is_current() {
                        return Ok(anchor);
                    }
                    return Err(Unconfirmed);
                }
                Err(_) => return Err(Unconfirmed),
            }
        }
        Err(Unconfirmed)
    }

    pub(crate) fn available(&self) -> bool {
        self.path.recheck().is_ok()
            && matches!(
                open_child(self.path.last(), &self.missing, DIRECTORY),
                Err(error) if error.kind() == io::ErrorKind::NotFound
            )
    }
}

fn hold_account_scope<'a>(
    app_config: &Path,
    app_workspace: &Path,
    scope: Box<dyn HeldApplicantReview + 'a>,
    operation: [u8; 16],
    context: [u8; 16],
    action: Action,
    observe: impl FnMut(Progress),
) -> Result<HeldControl<'a>, Unconfirmed> {
    let data_parent = if scope.requires_new_registry_workspace() {
        Some(ReviewWorkspace::open(app_workspace)?)
    } else {
        None
    };
    let (path, relative) = account_config_path(app_config)?;
    hold_below_home(
        data_parent,
        path,
        &relative,
        scope,
        ControlRequest {
            operation,
            context,
            action,
        },
        observe,
    )
}

/// Prepare the original pair from consent already held by the named native
/// action. This bypasses the separately registered generic preparation owner.
#[cfg(test)]
pub(crate) fn prepare_named_registry(
    app_config: &Path,
    app_workspace: &Path,
    scope: crate::applicant_enrollment_review::NamedRegistryPreparation<'_, '_>,
    observe: impl FnMut(Cut),
) -> Result<PreparationStatus, Unconfirmed> {
    let ReviewedPreparation {
        operation, review, ..
    } = *scope.reviewed();
    let held = hold_account_scope(
        app_config,
        app_workspace,
        Box::new(scope),
        operation,
        review,
        Action::Confirm,
        |_| {},
    )?;
    allocation::prepare_named_fresh_pair(&held, observe)
}

pub(crate) struct SettledNamedEnrollment {
    pub(crate) receipt: EnrollmentReceipt,
    preparation_digest: Option<[u8; 32]>,
    publication: Option<PublishedSettlement>,
}

pub(crate) fn enroll_named_registry(
    app_config: &Path,
    app_workspace: &Path,
    scope: crate::applicant_enrollment_review::NamedRegistryPreparation<'_, '_>,
    mut observe: impl FnMut(Cut),
    retain_root: impl FnOnce(Uuid, File) -> Result<(), Unconfirmed>,
) -> Result<SettledNamedEnrollment, Unconfirmed> {
    let ReviewedPreparation {
        operation, review, ..
    } = *scope.reviewed();
    let (content, presentation) = scope.original_enrollment_inputs();
    let held = hold_account_scope(
        app_config,
        app_workspace,
        Box::new(scope),
        operation,
        review,
        Action::Confirm,
        |phase| match phase {
            Progress::ConfigurationDirectoryDurable => observe(Cut::ConfigurationDirectoryDurable),
            Progress::BeforeControlDirectory => observe(Cut::BeforeControlDirectory),
            Progress::ParentCreated => observe(Cut::ControlDirectoryDurable),
            _ => {}
        },
    )?;
    allocation::enroll_named_fresh_pair(&held, content, presentation, observe, retain_root)
}

/// A computed receipt and the read-only event watches which can withhold it.
/// No database, file lock or consent lease accompanies the pending reply.
pub(crate) struct PendingNamedReceipt {
    receipt: EnrollmentReceipt,
    registry: OriginalContinuity,
    control_names: AbsentReadNames,
    registry_names: AbsentReadNames,
    publication: Option<PublishedSettlementContinuity>,
    extension_settlement: Option<OriginalContinuity>,
}

impl PendingNamedReceipt {
    pub(crate) fn release(self) -> Option<(EnrollmentReceipt, bool)> {
        let current = self.registry.current()
            && self.control_names.current()
            && self.registry_names.current()
            && self
                .publication
                .as_ref()
                .is_none_or(PublishedSettlementContinuity::current)
            && self
                .extension_settlement
                .as_ref()
                .is_none_or(OriginalContinuity::current)
            && self.registry.current();
        current.then_some((self.receipt, self.publication.is_some()))
    }
}

pub(crate) fn read_named_receipt(
    app_config: &Path,
    app_workspace: &Path,
    scope: impl HeldApplicantReview,
    writing_id: Uuid,
    writing_root: &File,
    presentation: &crate::applicant_enrollment_review::ApplicantReviewPresentation,
    settled: &SettledNamedEnrollment,
) -> Result<PendingNamedReceipt, Unconfirmed> {
    let operation = scope.reviewed().operation;
    let context = scope.recovery_context();
    let held = hold_account_scope(
        app_config,
        app_workspace,
        Box::new(scope),
        operation,
        context,
        Action::Check,
        |_| {},
    )?;
    allocation::read_named_receipt(&held, writing_id, writing_root, presentation, settled)
}

impl PreparationOwner for AccountControlOwner {
    fn hold<'a>(
        &'a self,
        workspace: &Path,
        operation: [u8; 16],
        context: [u8; 16],
        action: Action,
    ) -> Option<Box<dyn HeldPreparation + 'a>> {
        Some(Box::new(
            self.hold_original(workspace, operation, context, action)?,
        ))
    }
}

#[cfg(test)]
impl AccountControlOwner {
    pub(crate) fn compare_registry_effect(
        &self,
        workspace: &Path,
        operation: [u8; 16],
        context: [u8; 16],
        observe: impl FnMut(Cut),
    ) -> PreparationStatus {
        let Some(held) = self.hold_original(workspace, operation, context, Action::Continue) else {
            return PreparationStatus::Unconfirmed;
        };
        let outcome = allocation::perform_observed(&held, Action::Continue, |_| {}, observe);
        if held.can_release() {
            outcome.unwrap_or(PreparationStatus::Unconfirmed)
        } else {
            PreparationStatus::Unconfirmed
        }
    }
}
#[cfg(test)]
mod tests;

/// Join an exclusively created private directory to the exact observed native
/// mkdir event, using the same absence-to-open guard as workspace birth.
pub(crate) struct MaterialsDirectoryCreation(ExpectedDirectoryCreation);
impl MaterialsDirectoryCreation {
    pub(crate) fn observe(parent: &File, name: &CStr) -> Result<Self, Unconfirmed> {
        Ok(Self(ExpectedDirectoryCreation::observe(parent, name)?))
    }

    pub(crate) fn confirm(&mut self) -> Result<(), Unconfirmed> {
        self.0.confirm()
    }
}

#[cfg(any(test, feature = "cv-inspection-workspace"))]
pub(crate) mod workspace_birth;

#[cfg(any(test, feature = "cv-inspection-workspace"))]
pub(crate) use workspace_birth::ordinary::PreparedWorkspace;
