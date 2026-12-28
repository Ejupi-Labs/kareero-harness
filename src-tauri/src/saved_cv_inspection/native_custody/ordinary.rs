//! The ordinary Linux setup owns a single empty, native inspection destination.
use super::{
    APPLICATION, BINDING_INDEX, Checked, CustodyUnavailable, LEAF, PROFILE_SCHEMA, PROVISION,
    ProvisionRecord, RESERVATION_SCHEMA, Result, VERSION, passages, v4, verify_version_schema,
};
#[cfg(test)]
use crate::saved_cv_inspection::contract::{AdmissionReservation, ReservationResult};
use crate::{
    applicant_enrollment_bootstrap::linux::{
        ObjectWitness,
        anchor::workspace_birth::{
            MaterialsDirectoryCreation, ordinary::inspection::ReservedInspectionChild,
        },
    },
    campaign_materials::draft_order::saved_binding::required_passages::MatchedPassages,
    career_document_db,
    saved_cv_inspection::contract::{
        AdmissionCheck, AdmissionCustody, AdmissionHistory, AdmissionProvenance, AdmissionReadback,
        PageSet, SavedBinding, SavedLineage, TextEvidence, VerifiedSavedVersion,
    },
    state::{ArtifactAccess, InspectionStore},
    store_file::StoreFile,
};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use std::{
    cell::Cell,
    ffi::{CStr, CString},
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, IntoRawFd},
        unix::fs::OpenOptionsExt,
    },
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

pub(super) const CHILD: &str = "saved-cv-inspection";
const CHILD_NAME: &CStr = c"saved-cv-inspection";
const PROVISION_NAME: &CStr = c"saved-cv-inspection-provision.json";
const LEDGER_NAME: &CStr = c"saved-cv-inspection-custody.sqlite3";
const JOURNAL: &[u8] = b"saved-cv-inspection-custody.sqlite3-journal";
const LEDGER_LIMIT: u64 = 1024 * 1024;
const DIRECTORY: i32 = libc::O_RDONLY | libc::O_DIRECTORY;
const EVENTS: u32 = libc::IN_CREATE
    | libc::IN_DELETE
    | libc::IN_MOVED_FROM
    | libc::IN_MOVED_TO
    | libc::IN_MOVE_SELF
    | libc::IN_DELETE_SELF
    | libc::IN_ATTRIB
    | libc::IN_MODIFY
    | libc::IN_CLOSE_WRITE;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ChildWitnesses {
    pub(crate) child: ObjectWitness,
    pub(crate) provision: ObjectWitness,
    pub(crate) ledger: ObjectWitness,
}

fn require(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or(CustodyUnavailable)
}

fn close(file: File) -> Result<()> {
    // Never retry an uncertain close, whose descriptor may already be reused.
    let fd = file.into_raw_fd();
    require(unsafe { libc::close(fd) } == 0)
}

fn with_file<T>(file: File, action: impl FnOnce(&File) -> Result<T>) -> Result<T> {
    let outcome = action(&file);
    let closed = close(file);
    let value = outcome?;
    closed?;
    Ok(value)
}

fn open_at(parent: &File, name: &CStr, flags: i32) -> std::io::Result<File> {
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
            0o600,
        )
    };
    if fd < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}

fn require_absent(parent: &File, name: &CStr) -> Result<()> {
    match open_at(parent, name, libc::O_PATH) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Ok(file) => {
            close(file)?;
            Err(CustodyUnavailable)
        }
        Err(_) => Err(CustodyUnavailable),
    }
}

fn directory(path: &Path) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(path)
        .checked()
}

fn original(file: &File, is_dir: bool) -> Result<ObjectWitness> {
    ObjectWitness::original(file, is_dir).checked()
}

fn named(parent: &File, leaf: &CStr, expected: &ObjectWitness, is_dir: bool) -> Result<()> {
    // O_PATH avoids closing a second data descriptor for an active SQLite inode.
    let file = open_at(parent, leaf, libc::O_PATH).checked()?;
    with_file(file, |file| require(original(file, is_dir)? == *expected))
}

fn workspace_current(workspace: &File, path: &Path, expected: &ObjectWitness) -> Result<()> {
    require(original(workspace, true)? == *expected)?;
    with_file(directory(path)?, |file| {
        require(original(file, true)? == *expected)
    })
}

fn exact_names(child: &File, expected: &[&str]) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let mut names = Vec::new();
    for entry in fs::read_dir(format!("/proc/self/fd/{}", child.as_raw_fd())).checked()? {
        let entry = entry.checked()?;
        names.push(entry.file_name());
        require(names.len() <= expected.len())?;
    }
    let mut names: Vec<_> = names.iter().map(|name| name.as_bytes()).collect();
    names.sort_unstable();
    let mut expected: Vec<_> = expected.iter().map(|name| name.as_bytes()).collect();
    expected.sort_unstable();
    require(names == expected)
}

struct Watch {
    queue: File,
    id: i32,
}

impl Watch {
    fn new(directory: &File) -> Result<Self> {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        require(fd >= 0)?;
        let queue = unsafe { File::from_raw_fd(fd) };
        let path = CString::new(format!("/proc/self/fd/{}", directory.as_raw_fd())).checked()?;
        let id = unsafe { libc::inotify_add_watch(queue.as_raw_fd(), path.as_ptr(), EVENTS) };
        if id < 0 {
            close(queue)?;
            return Err(CustodyUnavailable);
        }
        Ok(Self { queue, id })
    }

    fn drain(&self, mut inspect: impl FnMut(u32, u32, &[u8]) -> bool) -> Result<()> {
        let mut bytes = [0u8; 8192];
        let mut queue = &self.queue;
        loop {
            let count = match queue.read(&mut bytes) {
                Ok(0) => return Err(CustodyUnavailable),
                Ok(count) => count,
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Err(CustodyUnavailable),
            };
            let mut events = &bytes[..count];
            while !events.is_empty() {
                let size = std::mem::size_of::<libc::inotify_event>();
                let header = events.get(..size).ok_or(CustodyUnavailable)?;
                let event = unsafe {
                    std::ptr::read_unaligned(header.as_ptr().cast::<libc::inotify_event>())
                };
                let length = size
                    .checked_add(event.len as usize)
                    .ok_or(CustodyUnavailable)?;
                let name = events.get(size..length).ok_or(CustodyUnavailable)?;
                let name = name.split(|byte| *byte == 0).next().unwrap_or_default();
                require(
                    event.wd == self.id
                        && event.mask & (libc::IN_Q_OVERFLOW | libc::IN_IGNORED | libc::IN_UNMOUNT)
                            == 0
                        && !name.is_empty()
                        && inspect(event.mask, event.cookie, name),
                )?;
                events = &events[length..];
            }
        }
    }

    fn close(self) -> Result<()> {
        close(self.queue)
    }
}

#[derive(Default)]
struct CreatedLeaves {
    provision: bool,
    ledger: bool,
    journal: bool,
}

impl CreatedLeaves {
    fn observe(&mut self, mask: u32, name: &[u8]) -> bool {
        if name == PROVISION_NAME.to_bytes()
            && mask == libc::IN_CREATE
            && !self.provision
            && !self.ledger
        {
            self.provision = true;
            true
        } else if name == LEDGER_NAME.to_bytes()
            && mask == libc::IN_CREATE
            && self.provision
            && !self.ledger
        {
            self.ledger = true;
            true
        } else if name == JOURNAL && self.ledger && mask == libc::IN_CREATE && !self.journal {
            self.journal = true;
            true
        } else if name == JOURNAL && mask == libc::IN_DELETE && self.journal {
            self.journal = false;
            true
        } else {
            let known = (name == PROVISION_NAME.to_bytes() && self.provision)
                || (name == LEDGER_NAME.to_bytes() && self.ledger)
                || (name == JOURNAL && self.journal);
            known
                && matches!(
                    mask,
                    libc::IN_MODIFY | libc::IN_ATTRIB | libc::IN_CLOSE_WRITE
                )
        }
    }

    fn complete(&self) -> bool {
        self.provision && self.ledger && !self.journal
    }
}

fn initialize_ledger_checked(
    tx: &Transaction<'_>,
    generation: Uuid,
    version: i64,
    current: &dyn Fn() -> Result<()>,
) -> Result<()> {
    require(v4(generation))?;
    let initial: (i64, i64, i64) = tx.query_row(
        "SELECT application_id,user_version,(SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL) FROM pragma_application_id,pragma_user_version",
        [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).checked()?;
    require(initial == (0, 0, 0))?;
    for schema in [PROFILE_SCHEMA, RESERVATION_SCHEMA, BINDING_INDEX] {
        current()?;
        tx.execute(schema, []).checked()?;
    }
    current()?;
    tx.pragma_update(None, "application_id", APPLICATION)
        .checked()?;
    current()?;
    tx.pragma_update(None, "user_version", version).checked()?;
    current()?;
    tx.execute(
        "INSERT INTO inspection_profile VALUES(1,?1,0,NULL)",
        [generation.to_string()],
    )
    .checked()?;
    if version == passages::VERSION {
        current()?;
        passages::initialize_head(tx, generation)?;
    }
    current()?;
    verify_empty_ledger_version(tx, generation, version)
}

#[cfg(test)]
pub(super) fn initialize_ledger(tx: &Transaction<'_>, generation: Uuid) -> Result<()> {
    initialize_ledger_checked(tx, generation, VERSION, &|| Ok(()))
}

#[cfg(test)]
pub(super) fn initialize_passage_ledger(tx: &Transaction<'_>, generation: Uuid) -> Result<()> {
    initialize_ledger_checked(tx, generation, passages::VERSION, &|| Ok(()))
}

#[cfg(test)]
pub(super) fn verify_empty_ledger(db: &Connection, generation: Uuid) -> Result<()> {
    verify_empty_ledger_version(db, generation, VERSION)
}

fn verify_empty_ledger_version(db: &Connection, generation: Uuid, version: i64) -> Result<()> {
    require(v4(generation))?;
    verify_version_schema(db, version)?;
    if version == passages::VERSION {
        require(passages::read_ledger(db, generation)?.is_empty())?;
    }
    let profile: (String, i64, Option<String>) = db.query_row(
        "SELECT generation,reservations,first_operation FROM inspection_profile WHERE singleton=1",
        [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).checked()?;
    require(profile == (generation.to_string(), 0, None))?;
    let (profiles, attempts): (i64, i64) = db.query_row(
        "SELECT (SELECT count(*) FROM inspection_profile),(SELECT count(*) FROM inspection_reservations)",
        [], |row| Ok((row.get(0)?, row.get(1)?)),
    ).checked()?;
    require((profiles, attempts) == (1, 0))?;
    let integrity: String = db
        .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
        .checked()?;
    require(integrity == "ok")
}

fn initialize_files(
    workspace: &File,
    path: &Path,
    child: &File,
    child_witness: &ObjectWitness,
    generation: Uuid,
    version: i64,
    current: &dyn Fn() -> bool,
) -> Result<ChildWitnesses> {
    let root = path.join(CHILD);
    let check_child = || {
        require(current())?;
        named(workspace, CHILD_NAME, child_witness, true)?;
        require(original(child, true)? == *child_witness)
    };
    check_child()?;
    let manifest = open_at(
        child,
        PROVISION_NAME,
        libc::O_RDWR | libc::O_CREAT | libc::O_EXCL,
    )
    .checked()?;
    with_file(manifest, |manifest| {
        let provision = original(manifest, false)?;
        check_child()?;
        named(child, PROVISION_NAME, &provision, false)?;
        manifest.sync_all().checked()?;
        check_child()?;
        child.sync_all().checked()?;
        check_child()?;
        let ledger = open_at(
            child,
            LEDGER_NAME,
            libc::O_RDWR | libc::O_CREAT | libc::O_EXCL,
        )
        .checked()?;
        with_file(ledger, |ledger| {
            let ledger_witness = original(ledger, false)?;
            let check_objects = || {
                check_child()?;
                named(child, PROVISION_NAME, &provision, false)?;
                named(child, LEDGER_NAME, &ledger_witness, false)?;
                require(
                    original(manifest, false)? == provision
                        && original(ledger, false)? == ledger_witness,
                )
            };
            check_objects()?;
            require(ledger.metadata().checked()?.len() == 0)?;
            let mut bound = career_document_db::connect_new_inspection_custody(&root, LEAF, ledger)
                .checked()?;
            let initialize = (|| {
                let witness = &bound.witness;
                let intact = |db: &Connection| {
                    check_objects()?;
                    require(
                        career_document_db::original_handle(db)
                            && witness.matches_handle(ledger).checked()?,
                    )?;
                    career_document_db::check_binding(witness, &root, LEAF).checked()
                };
                intact(&bound.db)?;
                let tx = bound
                    .db
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .checked()?;
                let (_, id) = witness.witness().checked()?;
                require(
                    !tx.is_autocommit()
                        && career_document_db::reserved_byte_held(id)
                        && ledger.metadata().checked()?.len() == 0,
                )?;
                initialize_ledger_checked(&tx, generation, version, &|| intact(&tx))?;
                intact(&tx)?;
                require(!tx.is_autocommit() && career_document_db::reserved_byte_held(id))?;
                tx.commit().checked()?;
                require(bound.db.is_autocommit())?;
                bound.recheck().checked()?;
                verify_empty_ledger_version(&bound.db, generation, version)?;
                intact(&bound.db)
            })();
            let closed = bound.db.close().checked();
            initialize.and(closed)?;
            check_objects()?;
            ledger.sync_all().checked()?;
            check_objects()?;
            child.sync_all().checked()?;
            check_objects()?;
            let ledger_binding = StoreFile::bind(&root, LEAF, true).checked()?;
            let provision_binding = StoreFile::bind(&root, PROVISION, true).checked()?;
            require(
                ledger_binding.matches_handle(ledger).checked()?
                    && provision_binding.matches_handle(manifest).checked()?,
            )?;
            career_document_db::check_read_snapshot(&ledger_binding, &root, LEAF).checked()?;
            let record = ProvisionRecord {
                version,
                generation,
                ledger: ledger_binding.witness().checked()?,
                provision: provision_binding.witness().checked()?,
            };
            require(record.ledger.0 == record.provision.0)?;
            let bytes = serde_json::to_vec(&record).checked()?;
            check_objects()?;
            let mut writer = manifest;
            writer.write_all(&bytes).checked()?;
            check_objects()?;
            manifest.sync_all().checked()?;
            check_objects()?;
            child.sync_all().checked()?;
            check_objects()?;
            workspace.sync_all().checked()?;
            check_objects()?;
            Ok(ChildWitnesses {
                child: child_witness.clone(),
                provision,
                ledger: ledger_witness,
            })
        })
    })
}

fn verify_child(
    workspace: &File,
    path: &Path,
    generation: Uuid,
    expected: &ChildWitnesses,
    before_close: &dyn Fn(&File, &File, &File) -> bool,
) -> Result<()> {
    require(v4(generation))?;
    let root = path.join(CHILD);
    let child = open_at(workspace, CHILD_NAME, DIRECTORY).checked()?;
    with_file(child, |child| {
        require(original(child, true)? == expected.child)?;
        named(workspace, CHILD_NAME, &expected.child, true)?;
        exact_names(child, &[LEAF, PROVISION])?;
        let manifest = open_at(child, PROVISION_NAME, libc::O_RDONLY).checked()?;
        with_file(manifest, |manifest| {
            require(original(manifest, false)? == expected.provision)?;
            let ledger = open_at(child, LEDGER_NAME, libc::O_PATH).checked()?;
            with_file(ledger, |ledger| {
                require(
                    original(ledger, false)? == expected.ledger
                        && ledger.metadata().checked()?.len() <= LEDGER_LIMIT,
                )?;
                let mut bytes = Vec::new();
                manifest.take(1025).read_to_end(&mut bytes).checked()?;
                require(bytes.len() <= 1024)?;
                let record: ProvisionRecord = serde_json::from_slice(&bytes).checked()?;
                require(
                    matches!(record.version, VERSION | passages::VERSION)
                        && record.generation == generation
                        && serde_json::to_vec(&record).checked()? == bytes,
                )?;
                let provision_binding = StoreFile::bind(&root, PROVISION, true).checked()?;
                require(
                    provision_binding.matches_handle(manifest).checked()?
                        && provision_binding.witness().checked()? == record.provision,
                )?;
                let mut bound = career_document_db::open_inspection_custody_read(&root, LEAF)
                    .checked()?
                    .ok_or(CustodyUnavailable)?;
                let observed = (|| {
                    require(
                        bound.witness.matches_handle(ledger).checked()?
                            && bound.witness.witness().checked()? == record.ledger
                            && record.provision.0 == record.ledger.0
                            && career_document_db::original_handle(&bound.db),
                    )?;
                    let tx = bound.db.transaction().checked()?;
                    verify_empty_ledger_version(&tx, generation, record.version)?;
                    career_document_db::check_read_snapshot(&bound.witness, &root, LEAF)
                        .checked()?;
                    require(career_document_db::original_handle(&tx))?;
                    tx.commit().checked()?;
                    bound.recheck().checked()
                })();
                let closed = bound.db.close().checked();
                observed.and(closed)?;
                require(
                    original(manifest, false)? == expected.provision
                        && original(ledger, false)? == expected.ledger,
                )?;
                named(child, PROVISION_NAME, &expected.provision, false)?;
                named(child, LEDGER_NAME, &expected.ledger, false)?;
                named(workspace, CHILD_NAME, &expected.child, true)?;
                exact_names(child, &[LEAF, PROVISION])?;
                require(before_close(child, manifest, ledger))
            })
        })
    })
}

fn create_child_observed(
    workspace: &File,
    path: &Path,
    generation: Uuid,
    version: i64,
    current: &dyn Fn() -> bool,
    observe_settled: &dyn Fn(&File, &File, &File) -> bool,
) -> Result<ChildWitnesses> {
    require(v4(generation) && current())?;
    let parent = original(workspace, true)?;
    workspace_current(workspace, path, &parent)?;
    let mut creation = MaterialsDirectoryCreation::observe(workspace, CHILD_NAME).checked()?;
    require_absent(workspace, CHILD_NAME)?;
    require(current())?;
    require(unsafe { libc::mkdirat(workspace.as_raw_fd(), CHILD_NAME.as_ptr(), 0o700) } == 0)?;
    let child = open_at(workspace, CHILD_NAME, DIRECTORY).checked()?;
    let result = with_file(child, |child| {
        let witness = original(child, true)?;
        creation.confirm().checked()?;
        named(workspace, CHILD_NAME, &witness, true)?;
        let watch = Watch::new(child)?;
        let result = (|| {
            exact_names(child, &[])?;
            require(current())?;
            workspace.sync_all().checked()?;
            require(current())?;
            let witnesses = initialize_files(
                workspace, path, child, &witness, generation, version, current,
            )?;
            let mut leaves = CreatedLeaves::default();
            watch.drain(|mask, cookie, name| cookie == 0 && leaves.observe(mask, name))?;
            require(leaves.complete() && current())?;
            verify_child(workspace, path, generation, &witnesses, observe_settled)?;
            watch.drain(|_, _, _| false)?;
            creation.confirm().checked()?;
            workspace_current(workspace, path, &parent)?;
            require(current())?;
            Ok(witnesses)
        })();
        let closed = watch.close();
        let value = result?;
        closed?;
        Ok(value)
    })?;
    creation.confirm().checked()?;
    workspace_current(workspace, path, &parent)?;
    require(current())?;
    Ok(result)
}

/// The ordinary owner alone supplies this consumed reservation after both setup frames settle.
pub(crate) fn create_reserved_child(token: ReservedInspectionChild<'_>) -> Result<ChildWitnesses> {
    create_child_observed(
        token.workspace(),
        token.original_path(),
        token.generation(),
        passages::VERSION,
        &|| token.current(),
        &|child, provision, ledger| token.observe_settled(child, provision, ledger),
    )
}

#[cfg(test)]
pub(super) fn create_child(
    workspace: &File,
    path: &Path,
    generation: Uuid,
    current: &dyn Fn() -> bool,
) -> Result<ChildWitnesses> {
    create_child_observed(workspace, path, generation, VERSION, current, &|_, _, _| {
        true
    })
}

#[cfg(test)]
pub(super) fn create_passage_child(
    workspace: &File,
    path: &Path,
    generation: Uuid,
    current: &dyn Fn() -> bool,
) -> Result<ChildWitnesses> {
    create_child_observed(
        workspace,
        path,
        generation,
        passages::VERSION,
        current,
        &|_, _, _| true,
    )
}

struct EmptyCustody {
    path: PathBuf,
    workspace: ObjectWitness,
    generation: Uuid,
    expected: ChildWitnesses,
    binding: SavedBinding,
}

impl EmptyCustody {
    fn confirms(&self, binding: &SavedBinding) -> bool {
        binding == &self.binding
            && directory(&self.path)
                .and_then(|workspace| {
                    with_file(workspace, |workspace| {
                        require(original(workspace, true)? == self.workspace)?;
                        verify_child(
                            workspace,
                            &self.path,
                            self.generation,
                            &self.expected,
                            &|_, _, _| true,
                        )
                    })
                })
                .is_ok()
    }
}

impl AdmissionProvenance for EmptyCustody {
    fn history(&self, binding: &SavedBinding) -> AdmissionHistory {
        if self.confirms(binding) {
            AdmissionHistory::VerifiedUnusedStore
        } else {
            AdmissionHistory::Unavailable
        }
    }

    fn custody(&self, binding: &SavedBinding, operation: Option<&str>) -> Option<AdmissionCustody> {
        (operation.is_none() && self.confirms(binding)).then_some(AdmissionCustody {
            store: None,
            operation: None,
            latest_for_binding: None,
        })
    }

    #[cfg(test)]
    fn reserve(&self, _: &AdmissionReservation) -> ReservationResult {
        ReservationResult::Refused
    }
    #[cfg(test)]
    fn fence_publication(&self, _: &AdmissionReservation) -> bool {
        false
    }
    #[cfg(test)]
    fn claim_snapshot_publication(&self, _: &AdmissionReservation) -> bool {
        false
    }
}

/// There is no ordinary artifact verifier in this increment. A request for any
/// recorded attempt evidence is a held state, never a successful proof of absence.
struct EvidenceUnavailable(Cell<bool>);
impl ArtifactAccess for EvidenceUnavailable {
    fn confirms(&self, _: &SavedBinding, _: &PageSet) -> bool {
        self.0.set(true);
        false
    }
    fn confirms_text(&self, _: &SavedBinding, _: &TextEvidence) -> bool {
        self.0.set(true);
        false
    }
    fn configuration_available(&self, _: &str) -> bool {
        self.0.set(true);
        false
    }
}

/// Existing-only check for the exact modern version. No inspection writer escapes this function.
pub(crate) fn check_settled_child(
    workspace: &File,
    original_path: &Path,
    generation: Uuid,
    expected: &ChildWitnesses,
    saved: &VerifiedSavedVersion,
    current: &dyn Fn() -> bool,
) -> Result<()> {
    let binding = saved.binding();
    require(
        v4(generation)
            && binding.valid()
            && matches!(&binding.lineage, SavedLineage::Draft { .. })
            && current(),
    )?;
    let workspace_witness = original(workspace, true)?;
    workspace_current(workspace, original_path, &workspace_witness)?;
    let parent_watch = Watch::new(workspace)?;
    let result = (|| {
        let child = open_at(workspace, CHILD_NAME, DIRECTORY).checked()?;
        with_file(child, |child| {
            require(original(child, true)? == expected.child)?;
            let child_watch = Watch::new(child)?;
            let result = (|| {
                let source = EmptyCustody {
                    path: original_path.to_owned(),
                    workspace: workspace_witness.clone(),
                    generation,
                    expected: expected.clone(),
                    binding: binding.clone(),
                };
                let artifacts = EvidenceUnavailable(Cell::new(false));
                require(current())?;
                let store = InspectionStore::new(original_path.join(CHILD), Some(Arc::new(source)));
                let read = store.check(
                    saved,
                    &AdmissionCheck::SavedBinding {
                        binding: binding.clone(),
                    },
                    &artifacts,
                );
                require(matches!(read, AdmissionReadback::Uninspected) && !artifacts.0.get())?;
                drop(store);
                require(current())?;
                verify_child(
                    workspace,
                    original_path,
                    generation,
                    expected,
                    &|_, _, _| true,
                )?;
                child_watch.drain(|_, _, _| false)?;
                parent_watch.drain(|_, _, name| name != CHILD_NAME.to_bytes())?;
                require(current())
            })();
            let closed = child_watch.close();
            result.and(closed)
        })?;
        parent_watch.drain(|_, _, name| name != CHILD_NAME.to_bytes())?;
        workspace_current(workspace, original_path, &workspace_witness)?;
        require(current())
    })();
    let closed = parent_watch.close();
    result.and(closed)
}

#[path = "ordinary_reservation.rs"]
pub(super) mod reservation;
pub(crate) use reservation::{
    LaunchConfiguration, append_required_passages, claim_recorded_child, publish_bound_first_child,
    read_required_passages, reserve_bound_first_child,
};

#[cfg(all(
    any(test, feature = "cv-inspection-workspace"),
    target_arch = "aarch64"
))]
pub(crate) use reservation::{PagePublication, WorkerPublication, publish_recorded_pages_child};
#[cfg(all(
    target_arch = "aarch64",
    any(test, feature = "cv-inspection-workspace")
))]
pub(crate) use reservation::{RecordedReservation, read_recorded_page_child};

#[derive(Eq, PartialEq)]
#[cfg_attr(test, derive(Clone, Debug))]
pub(crate) enum SettledInspection {
    Uninspected,
    Reserved(Box<reservation::UnpublishedReservation>),
    Recorded(Box<reservation::RecordedReservation>),
}

/// An inspection child may be pristine or have one proved unpublished Start.
/// A lock that appeared on a pristine child never serves as evidence of absence.
pub(crate) fn read_settled_child(
    workspace: &File,
    path: &Path,
    generation: Uuid,
    expected: &ChildWitnesses,
    original: (&VerifiedSavedVersion, Option<&MatchedPassages>),
    current: &dyn Fn() -> bool,
    observe_lock: &dyn Fn(&File) -> bool,
) -> Result<SettledInspection> {
    if super::leaf_absent(
        &path.join(CHILD),
        crate::saved_cv_inspection::contract::INSPECTION_LOCK_FILE,
    ) {
        check_settled_child(workspace, path, generation, expected, original.0, current)?;
        Ok(SettledInspection::Uninspected)
    } else {
        reservation::read_unpublished_child(
            workspace,
            path,
            generation,
            expected,
            original,
            current,
            observe_lock,
        )
    }
}
#[cfg(test)]
pub(crate) use reservation::{read_first_child, reserve_first_child};
