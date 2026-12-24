//! Native prospective saved-CV workspace ownership and controlled test exercise.
//! No application command, inspection generation or applicant grant is issued.
use super::*;
use std::{
    cell::{Cell, RefCell},
    os::fd::IntoRawFd,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[cfg(test)]
use std::{
    io::BufRead,
    process::{ChildStdout, Command, Output, Stdio},
};

#[cfg(test)]
pub(crate) mod observation;
pub(crate) mod ordinary;
#[cfg(test)]
mod ordinary_inspection_actor;
#[cfg(test)]
mod ordinary_preparation_tests;
mod ordinary_records;
#[cfg(test)]
mod ordinary_records_tests;
#[cfg(test)]
mod ordinary_tests;
mod records;
#[cfg(test)]
mod tests;
#[cfg(test)]
use records::{MAX_LOG, Publication};
use records::{MAX_ORIGIN, Originals};

const CONTROL: &CStr = c"saved-cv-inspection-workspace-ownership";
const WORKSPACE: &CStr = c"com.ejupilabs.kareero";
const ORIGIN: &CStr = c"workspace-origin.json";
const PENDING: &CStr = c"workspace-origin.pending";
const CHAIN: &CStr = c"workspace-chain.log";
const TERMINAL: &CStr = c"workspace-terminal.log";
const MATERIALS_CONTROL: &CStr = c"saved-cv-materials";
const MATERIALS_DATABASE: &CStr = c"campaign-reviewed-materials.sqlite3";

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Step {
    ParentsLocked,
    ControlCreated,
    ChainCreated,
    TerminalCreated,
    BeforeReservedChainWrite,
    BeforeReservedChainSync,
    ReservedChainSynced,
    ReservedChain,
    BeforeReservedTerminalWrite,
    BeforeReservedTerminalSync,
    ReservedTerminalSynced,
    ReservedTerminal,
    BeforeOriginWrite,
    BeforeOriginSync,
    OriginSynced,
    OriginWritten,
    Reserved,
    BeforeWorkspaceMkdir,
    WorkspaceCreated,
    BeforeSettledChainWrite,
    BeforeSettledChainSync,
    ChainSettledSynced,
    ChainSettled,
    BeforeSettledTerminalWrite,
    BeforeSettledTerminalSync,
    TerminalSettledSynced,
    TerminalSettled,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ImageIdentity {
    device: u64,
    inode: u64,
}
impl ImageIdentity {
    fn current() -> Result<Self, Unconfirmed> {
        Self::process(std::process::id())
    }
    fn process(pid: u32) -> Result<Self, Unconfirmed> {
        let process = PathBuf::from(format!("/proc/{pid}"));
        if std::fs::metadata(&process)?.uid() != unsafe { libc::geteuid() } {
            return Err(Unconfirmed);
        }
        let meta = std::fs::metadata(process.join("exe"))?;
        if !meta.is_file() {
            return Err(Unconfirmed);
        }
        Ok(Self {
            device: meta.dev(),
            inode: meta.ino(),
        })
    }
}

/// A controlled reader or creator remains a child of the same compiled native
/// test image under the same effective account throughout an operation.
#[cfg(test)]
struct ProcessBoundary {
    account_uid: u32,
    actor_pid: u32,
    issuer_pid: u32,
    image: ImageIdentity,
}
#[cfg(test)]
impl ProcessBoundary {
    fn open() -> Result<Self, Unconfirmed> {
        let boundary = Self {
            account_uid: unsafe { libc::geteuid() },
            actor_pid: std::process::id(),
            issuer_pid: unsafe { libc::getppid() } as u32,
            image: ImageIdentity::current()?,
        };
        boundary.current()?;
        Ok(boundary)
    }

    fn current(&self) -> Result<(), Unconfirmed> {
        if self.account_uid == 0
            || self.account_uid != unsafe { libc::geteuid() }
            || self.actor_pid != std::process::id()
            || self.issuer_pid != unsafe { libc::getppid() } as u32
            || self.issuer_pid == self.actor_pid
            || self.image != ImageIdentity::current()?
            || self.image != ImageIdentity::process(self.issuer_pid)?
        {
            return Err(Unconfirmed);
        }
        Ok(())
    }
}
#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WriterBoundary {
    ControlledCooperators,
    Unexcluded,
}
#[cfg(test)]
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Admission {
    scope: Uuid,
    issuer_pid: u32,
    actor_pid: u32,
    account_uid: u32,
    operation_id: Uuid,
    config_parent: ObjectWitness,
    data_parent: ObjectWitness,
    image: ImageIdentity,
    confirmation: bool,
    writer_boundary: WriterBoundary,
}
#[cfg(test)]
struct CreationLease {
    admission: Admission,
    admitted_parents: Parents,
    issued: Instant,
    consumed: bool,
    withdrawn: bool,
}
#[cfg(test)]
impl CreationLease {
    /// A synthetic fixture owner sends this over the controlled actor pipe.
    /// The live issuing process and this exact compiled image are independently
    /// joined to the current native account and the two genuine parent objects.
    /// External test admission must separately exclude all ordinary writers.
    fn admit(admission: Admission) -> Result<Self, Unconfirmed> {
        let parents = Parents::open(admission.scope)?;
        let lease = Self {
            admission,
            admitted_parents: parents,
            issued: Instant::now(),
            consumed: false,
            withdrawn: false,
        };
        lease.current_identity(&lease.admitted_parents)?;
        Ok(lease)
    }
    fn current_identity(&self, parents: &Parents) -> Result<(), Unconfirmed> {
        let a = &self.admission;
        if a.account_uid != unsafe { libc::geteuid() }
            || a.actor_pid != std::process::id()
            || a.issuer_pid != unsafe { libc::getppid() } as u32
            || a.issuer_pid == a.actor_pid
            || a.image != ImageIdentity::current()?
            || a.image != ImageIdentity::process(a.issuer_pid)?
            || a.operation_id.get_version_num() != 4
            || a.scope != parents.scope
            || a.config_parent != parents.config.original
            || a.data_parent != parents.data.original
        {
            return Err(Unconfirmed);
        }
        self.admitted_parents.current()?;
        parents.current()
    }
    fn begin(&mut self, parents: &Parents) -> Result<(), Unconfirmed> {
        if self.consumed {
            return Err(Unconfirmed);
        }
        self.consumed = true;
        self.current(parents)
    }
    fn current(&self, parents: &Parents) -> Result<(), Unconfirmed> {
        if !self.consumed
            || self.withdrawn
            || self.issued.elapsed() >= Duration::from_secs(300)
            || !self.admission.confirmation
            || self.admission.writer_boundary != WriterBoundary::ControlledCooperators
        {
            return Err(Unconfirmed);
        }
        self.current_identity(parents)
    }
    fn withdraw(&mut self) {
        self.withdrawn = true;
    }
}

#[cfg(test)]
fn scope_root(home: &Path, scope: Uuid) -> PathBuf {
    home.join(format!(".kareero-workspace-birth-test-{scope}"))
}
struct Parent {
    path: HeldPath,
    original: ObjectWitness,
}
struct Parents {
    scope: Uuid,
    home: PathBuf,
    config: Parent,
    data: Parent,
    continuity: OriginalContinuity,
    workspace_path: String,
}
impl Parents {
    #[cfg(test)]
    fn open(scope: Uuid) -> Result<Self, Unconfirmed> {
        if scope.get_version_num() != 4 {
            return Err(Unconfirmed);
        }
        let home = system_home()?;
        if home.to_str().is_none() || std::fs::canonicalize(&home)?.as_os_str() != home.as_os_str()
        {
            return Err(Unconfirmed);
        }
        let root = scope_root(&home, scope);
        let name = CString::new(root.file_name().ok_or(Unconfirmed)?.as_bytes())
            .map_err(|_| Unconfirmed)?;
        let continuity = OriginalContinuity::new()?;
        let open = |leaf: &CStr| -> Result<Parent, Unconfirmed> {
            let mut path = HeldPath::account_home(&home)?;
            for part in [name.as_c_str(), leaf] {
                let file = open_child(path.last(), part, DIRECTORY)?;
                require_owner_only(&file, true)?;
                path.push(part.to_owned(), file);
            }
            // Root-owned ancestors are checked natively. Watch every actual path object.
            for file in &path.directories {
                continuity.observe(file, false)?;
            }
            let original = ObjectWitness::original(path.last(), true)?;
            Ok(Parent { path, original })
        };
        let config = open(c"configuration")?;
        let data = open(c"data")?;
        if config.original == data.original
            || contains(config.path.last(), data.path.last())?
            || contains(data.path.last(), config.path.last())?
        {
            return Err(Unconfirmed);
        }
        let workspace_path = root
            .join("data")
            .join(WORKSPACE.to_str().map_err(|_| Unconfirmed)?)
            .to_str()
            .ok_or(Unconfirmed)?
            .to_owned();
        if workspace_path.len() > 4096 {
            return Err(Unconfirmed);
        }
        let parents = Self {
            scope,
            home,
            config,
            data,
            continuity,
            workspace_path,
        };
        parents.current()?;
        Ok(parents)
    }
    fn current(&self) -> Result<(), Unconfirmed> {
        if system_home()? != self.home || !self.continuity.current() {
            return Err(Unconfirmed);
        }
        for parent in [&self.config, &self.data] {
            parent.path.recheck()?;
            if ObjectWitness::original(parent.path.last(), true)? != parent.original {
                return Err(Unconfirmed);
            }
        }
        Ok(())
    }
}

fn checked_close(file: File) -> Result<(), Unconfirmed> {
    let fd = file.into_raw_fd();
    // Never retry an uncertain close; Linux may already have reused the number.
    if unsafe { libc::close(fd) } != 0 {
        return Err(Unconfirmed);
    }
    Ok(())
}
fn lock(file: File, directory: bool, exclusive: bool) -> Result<File, Unconfirmed> {
    require_owner_only(&file, directory)?;
    if unsafe {
        libc::flock(
            file.as_raw_fd(),
            (if exclusive {
                libc::LOCK_EX
            } else {
                libc::LOCK_SH
            }) | libc::LOCK_NB,
        )
    } != 0
    {
        return Err(Unconfirmed);
    }
    require_owner_only(&file, directory)?;
    Ok(file)
}
fn lock_parent(parent: &Parent, exclusive: bool) -> Result<File, Unconfirmed> {
    let file = lock(
        open_child(parent.path.last(), c".", DIRECTORY)?,
        true,
        exclusive,
    )?;
    if ObjectWitness::original(&file, true)? != parent.original {
        return Err(Unconfirmed);
    }
    Ok(file)
}
fn absent(parent: &File, leaf: &CStr) -> Result<(), Unconfirmed> {
    match open_child(parent, leaf, libc::O_PATH) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(Unconfirmed),
    }
}
fn mkdir(parent: &File, leaf: &CStr) -> Result<File, Unconfirmed> {
    if unsafe { libc::mkdirat(parent.as_raw_fd(), leaf.as_ptr(), 0o700) } != 0 {
        return Err(Unconfirmed);
    }
    let child = open_child(parent, leaf, DIRECTORY)?;
    require_owner_only(&child, true)?;
    Ok(child)
}
fn current_leaf(
    parent: &File,
    leaf: &CStr,
    file: &File,
    witness: &ObjectWitness,
    directory: bool,
) -> Result<(), Unconfirmed> {
    if ObjectWitness::original(file, directory)? != *witness {
        return Err(Unconfirmed);
    }
    let current = open_child(
        parent,
        leaf,
        if directory { DIRECTORY } else { libc::O_RDONLY },
    )?;
    if ObjectWitness::original(&current, directory)? != *witness {
        return Err(Unconfirmed);
    }
    checked_close(current)?;
    Ok(())
}
#[cfg(test)]
thread_local! {
    static PUBLICATION_READ_COUNTS: Cell<Option<[usize; 5]>> = const { Cell::new(None) };
}

fn read_bytes(
    parent: &File,
    leaf: &CStr,
    witness: &ObjectWitness,
    limit: usize,
) -> Result<Vec<u8>, Unconfirmed> {
    let file = open_child(parent, leaf, libc::O_RDONLY)?;
    if ObjectWitness::original(&file, false)? != *witness || file.metadata()?.len() > limit as u64 {
        return Err(Unconfirmed);
    }
    let mut bytes = Vec::new();
    (&file).take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(Unconfirmed);
    }
    current_leaf(parent, leaf, &file, witness, false)?;
    checked_close(file)?;
    #[cfg(test)]
    PUBLICATION_READ_COUNTS.with(|counts| {
        let Some(mut observed) = counts.get() else {
            return;
        };
        let index = if leaf == ORIGIN {
            0
        } else if leaf == CHAIN {
            1
        } else if leaf == TERMINAL {
            2
        } else if leaf == c"origin-reserved.json" {
            3
        } else if leaf == c"origin-settled.json" {
            4
        } else {
            return;
        };
        observed[index] += 1;
        counts.set(Some(observed));
    });
    Ok(bytes)
}

#[cfg(test)]
struct WriteSteps {
    before: Step,
    before_sync: Step,
    synced: Step,
    closed: Step,
}

#[cfg(test)]
fn write_bytes(
    parent: &File,
    leaf: &CStr,
    witness: &ObjectWitness,
    prior: &[u8],
    bytes: &[u8],
    steps: WriteSteps,
    mut observe: impl FnMut(Step) -> Result<(), Unconfirmed>,
) -> Result<(), Unconfirmed> {
    let mut writer = open_child(parent, leaf, libc::O_WRONLY | libc::O_APPEND)?;
    if ObjectWitness::original(&writer, false)? != *witness {
        return Err(Unconfirmed);
    }
    let persisted = (|| {
        observe(steps.before)?;
        if read_bytes(parent, leaf, witness, MAX_LOG)? != prior {
            return Err(Unconfirmed);
        }
        writer.write_all(bytes)?;
        observe(steps.before_sync)?;
        writer.sync_all()?;
        Ok::<(), Unconfirmed>(())
    })();
    let after_sync = if persisted.is_ok() {
        observe(steps.synced)
    } else {
        Err(Unconfirmed)
    };
    let same = current_leaf(parent, leaf, &writer, witness, false);
    let closure = checked_close(writer);
    persisted?;
    after_sync?;
    same?;
    closure?;
    if read_bytes(parent, leaf, witness, MAX_LOG)? != [prior, bytes].concat() {
        return Err(Unconfirmed);
    }
    observe(steps.closed)
}

fn exact_names(directory: &File, expected: &[&CStr]) -> Result<(), Unconfirmed> {
    let mut names = std::fs::read_dir(descriptor_path(directory))?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort();
    let mut want = expected
        .iter()
        .map(|name| OsStr::from_bytes(name.to_bytes()).to_owned())
        .collect::<Vec<_>>();
    want.sort();
    if names != want {
        return Err(Unconfirmed);
    }
    Ok(())
}

struct Objects {
    // Field drop order also releases acquired locks in reverse on refusal.
    terminal: File,
    terminal_witness: ObjectWitness,
    chain: File,
    chain_witness: ObjectWitness,
    control: File,
    control_witness: ObjectWitness,
}
impl Objects {
    #[cfg(test)]
    fn open(
        parents: &Parents,
        exclusive: bool,
        mut lease: Option<&mut CreationLease>,
        mut observe: impl FnMut(Step, &mut CreationLease) -> Result<(), Unconfirmed>,
    ) -> Result<Self, Unconfirmed> {
        let config = parents.config.path.last();
        let creating = lease.is_some();
        let control = if let Some(active) = lease.as_deref_mut() {
            active.current(parents)?;
            absent(config, CONTROL)?;
            absent(parents.data.path.last(), WORKSPACE)?;
            mkdir(config, CONTROL)?
        } else {
            open_child(config, CONTROL, DIRECTORY)?
        };
        let control = lock(control, true, exclusive)?;
        parents.current()?;
        let control_witness = ObjectWitness::original(&control, true)?;
        current_leaf(config, CONTROL, &control, &control_witness, true)?;
        parents.continuity.observe(&control, false)?;
        if let Some(active) = lease.as_deref_mut() {
            control.sync_all()?;
            config.sync_all()?;
            observe(Step::ControlCreated, active)?;
            active.current(parents)?;
        }
        let mut open = |leaf: &CStr, step: Step| -> Result<(File, ObjectWitness), Unconfirmed> {
            parents.current()?;
            current_leaf(config, CONTROL, &control, &control_witness, true)?;
            if let Some(active) = lease.as_deref_mut() {
                active.current(parents)?;
                current_leaf(config, CONTROL, &control, &control_witness, true)?;
            }
            let file = lock(
                open_child(
                    &control,
                    leaf,
                    if creating {
                        libc::O_CREAT | libc::O_EXCL | libc::O_RDONLY
                    } else {
                        libc::O_RDONLY
                    },
                )?,
                false,
                exclusive,
            )?;
            parents.current()?;
            current_leaf(config, CONTROL, &control, &control_witness, true)?;
            let witness = ObjectWitness::original(&file, false)?;
            current_leaf(&control, leaf, &file, &witness, false)?;
            parents.continuity.observe(&file, !creating)?;
            if let Some(active) = lease.as_deref_mut() {
                file.sync_all()?;
                control.sync_all()?;
                observe(step, active)?;
                active.current(parents)?;
            }
            Ok((file, witness))
        };
        let (chain, chain_witness) = open(CHAIN, Step::ChainCreated)?;
        let (terminal, terminal_witness) = open(TERMINAL, Step::TerminalCreated)?;
        Ok(Self {
            control,
            control_witness,
            chain,
            chain_witness,
            terminal,
            terminal_witness,
        })
    }
    fn current(&self, parents: &Parents) -> Result<(), Unconfirmed> {
        parents.current()?;
        current_leaf(
            parents.config.path.last(),
            CONTROL,
            &self.control,
            &self.control_witness,
            true,
        )?;
        current_leaf(
            &self.control,
            CHAIN,
            &self.chain,
            &self.chain_witness,
            false,
        )?;
        current_leaf(
            &self.control,
            TERMINAL,
            &self.terminal,
            &self.terminal_witness,
            false,
        )
    }
    fn identities<'a>(&'a self, parents: &'a Parents) -> Originals<'a> {
        Originals {
            account_uid: unsafe { libc::geteuid() },
            config: &parents.config.original,
            control: &self.control_witness,
            data: &parents.data.original,
            path: &parents.workspace_path,
            chain: &self.chain_witness,
            terminal: &self.terminal_witness,
        }
    }
    #[cfg(test)]
    fn endpoints(&self, chain: &[u8], terminal: &[u8]) -> Result<(), Unconfirmed> {
        if read_bytes(&self.control, CHAIN, &self.chain_witness, MAX_LOG)? != chain
            || read_bytes(&self.control, TERMINAL, &self.terminal_witness, MAX_LOG)? != terminal
        {
            return Err(Unconfirmed);
        }
        Ok(())
    }
    fn close(self) -> Result<(), Unconfirmed> {
        checked_close(self.terminal)?;
        checked_close(self.chain)?;
        checked_close(self.control)
    }
}

/// Opaque exact binding obtained only after both independently published
/// workspace logs, their origin and the actual physical originals agree.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MaterialsWorkspace {
    account_uid: u32,
    operation_id: Uuid,
    scope: Uuid,
    config_parent: ObjectWitness,
    data_parent: ObjectWitness,
    control: ObjectWitness,
    chain: ObjectWitness,
    terminal: ObjectWitness,
    origin: ObjectWitness,
    workspace: ObjectWitness,
    birth_digest: String,
    chain_digest: String,
    terminal_digest: String,
}
#[cfg(test)]
impl MaterialsWorkspace {
    fn verify(
        parents: &Parents,
        objects: &Objects,
        origin: &ObjectWitness,
        workspace: &ObjectWitness,
        origin_bytes: &[u8],
        chain: &[u8],
        terminal: &[u8],
    ) -> Result<Self, Unconfirmed> {
        let originals = objects.identities(parents);
        let verified =
            Publication::verify(&originals, origin_bytes, chain, terminal, workspace, origin)?;
        Ok(Self {
            account_uid: originals.account_uid,
            operation_id: verified.operation_id,
            scope: parents.scope,
            config_parent: originals.config.clone(),
            data_parent: originals.data.clone(),
            control: objects.control_witness.clone(),
            chain: objects.chain_witness.clone(),
            terminal: objects.terminal_witness.clone(),
            origin: origin.clone(),
            workspace: workspace.clone(),
            birth_digest: verified.birth_digest,
            chain_digest: verified.chain_digest,
            terminal_digest: verified.terminal_digest,
        })
    }
    fn after_release(
        &self,
        parents: &Parents,
        origin: &[u8],
        chain: &[u8],
        terminal: &[u8],
    ) -> Result<(), Unconfirmed> {
        parents.current()?;
        if self.account_uid != unsafe { libc::geteuid() }
            || self.scope != parents.scope
            || self.config_parent != parents.config.original
            || self.data_parent != parents.data.original
        {
            return Err(Unconfirmed);
        }
        let control = open_child(parents.config.path.last(), CONTROL, DIRECTORY)?;
        if ObjectWitness::original(&control, true)? != self.control {
            return Err(Unconfirmed);
        }
        exact_names(&control, &[CHAIN, TERMINAL, ORIGIN])?;
        for (leaf, witness, bytes, limit) in [
            (ORIGIN, &self.origin, origin, MAX_ORIGIN),
            (CHAIN, &self.chain, chain, MAX_LOG),
            (TERMINAL, &self.terminal, terminal, MAX_LOG),
        ] {
            if read_bytes(&control, leaf, witness, limit)? != bytes {
                return Err(Unconfirmed);
            }
        }
        current_leaf(
            parents.config.path.last(),
            CONTROL,
            &control,
            &self.control,
            true,
        )?;
        checked_close(control)?;
        let workspace = open_child(parents.data.path.last(), WORKSPACE, DIRECTORY)?;
        current_leaf(
            parents.data.path.last(),
            WORKSPACE,
            &workspace,
            &self.workspace,
            true,
        )?;
        checked_close(workspace)?;
        parents.current()
    }
}

/// A process-local, single-use grant from the actual successful workspace
/// creator. Nothing reopened from disk can reconstruct this grant.
#[cfg(test)]
pub(crate) struct FreshWorkspace {
    binding: MaterialsWorkspace,
    parents: Parents,
    boundary: ProcessBoundary,
    workspace_events: continuity::EventQueue,
    configuration_events: continuity::EventQueue,
}
#[cfg(test)]
impl FreshWorkspace {
    pub(crate) fn verify(mut self, owner: &MaterialsOwner<'_>) -> Result<(), Unconfirmed> {
        self.boundary.current()?;
        self.parents.current()?;
        owner.recheck()?;
        if !owner.writable() || owner.binding() != &self.binding {
            return Err(Unconfirmed);
        }
        absent(owner.configuration(), MATERIALS_CONTROL)?;
        for leaf in [
            MATERIALS_DATABASE,
            c"campaign-reviewed-materials.sqlite3-journal",
            c"campaign-reviewed-materials.sqlite3-wal",
            c"campaign-reviewed-materials.sqlite3-shm",
        ] {
            absent(owner.directory(), leaf)?;
        }
        // Legitimate unrelated stores may be added after birth. Any observed
        // change to the original Materials name or its evidence before first
        // use withdraws this grant even if apparent absence was restored.
        self.workspace_events.drain(|_, name| {
            if name.starts_with(MATERIALS_DATABASE.to_bytes()) {
                Err(Unconfirmed)
            } else {
                Ok(())
            }
        })?;
        self.configuration_events.drain(|_, name| {
            if name == MATERIALS_CONTROL.to_bytes() {
                Err(Unconfirmed)
            } else {
                Ok(())
            }
        })?;
        self.parents.current()?;
        self.boundary.current()?;
        owner.recheck()
    }
}

#[cfg(test)]
fn create(
    lease: &mut CreationLease,
    mut observe: impl FnMut(Step, &mut CreationLease) -> Result<(), Unconfirmed>,
) -> Result<FreshWorkspace, Unconfirmed> {
    let boundary = ProcessBoundary::open()?;
    let parents = Parents::open(lease.admission.scope)?;
    lease.begin(&parents)?;
    let config_lock = lock_parent(&parents.config, true)?;
    lease.current(&parents)?;
    let data_lock = lock_parent(&parents.data, true)?;
    lease.current(&parents)?;
    observe(Step::ParentsLocked, lease)?;
    lease.current(&parents)?;
    let data = parents.data.path.last();
    // Observe the exact absent workspace name for the entire reservation, so a
    // competing create/remove cannot be erased by restoring mere absence.
    let mut creation = ExpectedDirectoryCreation::observe(data, WORKSPACE)?;
    let mut absence = continuity::EventQueue::open()?;
    absence.watch(
        data,
        libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO,
    )?;
    let mut configuration_events = continuity::EventQueue::open()?;
    configuration_events.watch(
        parents.config.path.last(),
        libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO,
    )?;
    exact_names(data, &[])?;
    exact_names(parents.config.path.last(), &[])?;
    // No existing control or workspace may be adopted, even with no child stores.
    let objects = Objects::open(&parents, true, Some(lease), &mut observe)?;
    // Each effect after acquisition rechecks the exact owner and both original log objects.
    let mut phase = |step: Step, lease: &mut CreationLease| -> Result<(), Unconfirmed> {
        observe(step, lease)?;
        lease.current(&parents)?;
        objects.current(&parents)
    };
    objects.current(&parents)?;
    lease.current(&parents)?;
    objects.endpoints(&[], &[])?;
    let publication =
        Publication::reserve(&objects.identities(&parents), lease.admission.operation_id)?;
    write_bytes(
        &objects.control,
        CHAIN,
        &objects.chain_witness,
        &[],
        &publication.chain,
        WriteSteps {
            before: Step::BeforeReservedChainWrite,
            before_sync: Step::BeforeReservedChainSync,
            synced: Step::ReservedChainSynced,
            closed: Step::ReservedChain,
        },
        |step| phase(step, lease),
    )?;
    write_bytes(
        &objects.control,
        TERMINAL,
        &objects.terminal_witness,
        &[],
        &publication.terminal,
        WriteSteps {
            before: Step::BeforeReservedTerminalWrite,
            before_sync: Step::BeforeReservedTerminalSync,
            synced: Step::ReservedTerminalSynced,
            closed: Step::ReservedTerminal,
        },
        |step| phase(step, lease),
    )?;
    objects.endpoints(&publication.chain, &publication.terminal)?;
    exact_names(&objects.control, &[CHAIN, TERMINAL])?;
    lease.current(&parents)?;
    objects.current(&parents)?;
    let mut pending = open_child(&objects.control, PENDING, NEW_FILE)?;
    let origin_witness = ObjectWitness::original(&pending, false)?;
    let origin_bytes = publication.origin.bytes()?;
    let persisted = (|| {
        phase(Step::BeforeOriginWrite, lease)?;
        pending.write_all(&origin_bytes)?;
        phase(Step::BeforeOriginSync, lease)?;
        pending.sync_all()?;
        Ok::<(), Unconfirmed>(())
    })();
    let sync_observed = if persisted.is_ok() {
        phase(Step::OriginSynced, lease)
    } else {
        Err(Unconfirmed)
    };
    let closed = checked_close(pending);
    persisted?;
    sync_observed?;
    closed?;
    phase(Step::OriginWritten, lease)?;
    if read_bytes(&objects.control, PENDING, &origin_witness, MAX_ORIGIN)? != origin_bytes {
        return Err(Unconfirmed);
    }
    exact_names(&objects.control, &[CHAIN, TERMINAL, PENDING])?;
    lease.current(&parents)?;
    objects.current(&parents)?;
    if unsafe {
        libc::renameat2(
            objects.control.as_raw_fd(),
            PENDING.as_ptr(),
            objects.control.as_raw_fd(),
            ORIGIN.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(Unconfirmed);
    }
    objects.control.sync_all()?;
    let origin = open_child(&objects.control, ORIGIN, libc::O_RDONLY)?;
    current_leaf(&objects.control, ORIGIN, &origin, &origin_witness, false)?;
    parents.continuity.observe(&origin, true)?;
    phase(Step::Reserved, lease)?;
    exact_names(&objects.control, &[CHAIN, TERMINAL, ORIGIN])?;
    objects.endpoints(&publication.chain, &publication.terminal)?;
    if read_bytes(&objects.control, ORIGIN, &origin_witness, MAX_ORIGIN)? != origin_bytes {
        return Err(Unconfirmed);
    }
    lease.current(&parents)?;
    objects.current(&parents)?;
    absence.drain(|_, name| {
        if name == WORKSPACE.to_bytes() {
            Err(Unconfirmed)
        } else {
            Ok(())
        }
    })?;
    exact_names(data, &[])?;
    absent(data, WORKSPACE)?;
    // Controlled race point after the last absence observation. mkdir itself
    // remains exclusive and never adopts another actor's winning directory.
    phase(Step::BeforeWorkspaceMkdir, lease)?;
    let workspace = mkdir(data, WORKSPACE)?;
    let original = ObjectWitness::original(&workspace, true)?;
    parents.continuity.observe(&workspace, false)?;
    creation.confirm()?;
    let mut workspace_events = continuity::EventQueue::open()?;
    workspace_events.watch(
        &workspace,
        libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO,
    )?;
    exact_names(&workspace, &[])?;
    lease.current(&parents)?;
    workspace.sync_all()?;
    lease.current(&parents)?;
    data.sync_all()?;
    phase(Step::WorkspaceCreated, lease)?;
    let verify_workspace = |events: &mut continuity::EventQueue| -> Result<(), Unconfirmed> {
        current_leaf(data, WORKSPACE, &workspace, &original, true)?;
        exact_names(&workspace, &[])?;
        events.drain(|_, _| Err(Unconfirmed))
    };
    verify_workspace(&mut workspace_events)?;
    objects.endpoints(&publication.chain, &publication.terminal)?;
    let (next_chain, next_terminal) = publication.settlement(&original, &origin_witness)?;
    lease.current(&parents)?;
    objects.current(&parents)?;
    write_bytes(
        &objects.control,
        CHAIN,
        &objects.chain_witness,
        &publication.chain,
        &next_chain,
        WriteSteps {
            before: Step::BeforeSettledChainWrite,
            before_sync: Step::BeforeSettledChainSync,
            synced: Step::ChainSettledSynced,
            closed: Step::ChainSettled,
        },
        |step| phase(step, lease),
    )?;
    verify_workspace(&mut workspace_events)?;
    lease.current(&parents)?;
    objects.current(&parents)?;
    current_leaf(&objects.control, ORIGIN, &origin, &origin_witness, false)?;
    if read_bytes(&objects.control, ORIGIN, &origin_witness, MAX_ORIGIN)? != origin_bytes {
        return Err(Unconfirmed);
    }
    write_bytes(
        &objects.control,
        TERMINAL,
        &objects.terminal_witness,
        &publication.terminal,
        &next_terminal,
        WriteSteps {
            before: Step::BeforeSettledTerminalWrite,
            before_sync: Step::BeforeSettledTerminalSync,
            synced: Step::TerminalSettledSynced,
            closed: Step::TerminalSettled,
        },
        |step| phase(step, lease),
    )?;
    verify_workspace(&mut workspace_events)?;
    let mut chain = publication.chain;
    chain.extend(next_chain);
    let mut terminal = publication.terminal;
    terminal.extend(next_terminal);
    objects.endpoints(&chain, &terminal)?;
    exact_names(&objects.control, &[CHAIN, TERMINAL, ORIGIN])?;
    let binding = MaterialsWorkspace::verify(
        &parents,
        &objects,
        &origin_witness,
        &original,
        &origin_bytes,
        &chain,
        &terminal,
    )?;
    lease.current(&parents)?;
    objects.current(&parents)?;
    current_leaf(&objects.control, ORIGIN, &origin, &origin_witness, false)?;
    if read_bytes(&objects.control, ORIGIN, &origin_witness, MAX_ORIGIN)? != origin_bytes {
        return Err(Unconfirmed);
    }
    parents.continuity.observe(&objects.chain, true)?;
    parents.continuity.observe(&objects.terminal, true)?;
    checked_close(origin)?;
    objects.close()?;
    checked_close(data_lock)?;
    checked_close(config_lock)?;
    binding.after_release(&parents, &origin_bytes, &chain, &terminal)?;
    lease.current(&parents)?;
    verify_workspace(&mut workspace_events)?;
    creation.confirm()?;
    checked_close(workspace)?;
    workspace_events.drain(|_, _| Err(Unconfirmed))?;
    creation.confirm()?;
    lease.current(&parents)?;
    boundary.current()?;
    configuration_events.drain(|_, name| {
        if name == MATERIALS_CONTROL.to_bytes() {
            Err(Unconfirmed)
        } else {
            Ok(())
        }
    })?;
    Ok(FreshWorkspace {
        binding,
        parents,
        boundary,
        workspace_events,
        configuration_events,
    })
}

#[cfg(test)]
struct HeldSettlement {
    workspace: File,
    origin: File,
    objects: Objects,
    control_events: RefCell<continuity::EventQueue>,
    binding: MaterialsWorkspace,
    origin_bytes: Vec<u8>,
    chain: Vec<u8>,
    terminal: Vec<u8>,
}
#[cfg(test)]
impl HeldSettlement {
    fn open(parents: &Parents, exclusive: bool) -> Result<Self, Unconfirmed> {
        let objects = Objects::open(parents, exclusive, None, |_, _| Ok(()))?;
        // This is the birth control's complete inventory. A separate Materials
        // control may exist beside it in the original configuration parent.
        let control_events = continuity::EventQueue::open()?;
        control_events.watch(
            &objects.control,
            libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO,
        )?;
        exact_names(&objects.control, &[CHAIN, TERMINAL, ORIGIN])?;
        let origin = open_child(&objects.control, ORIGIN, libc::O_RDONLY)?;
        let origin_witness = ObjectWitness::original(&origin, false)?;
        parents.continuity.observe(&origin, true)?;
        let workspace = open_child(parents.data.path.last(), WORKSPACE, DIRECTORY)?;
        let original = ObjectWitness::original(&workspace, true)?;
        parents.continuity.observe(&workspace, false)?;
        let origin_bytes = read_bytes(&objects.control, ORIGIN, &origin_witness, MAX_ORIGIN)?;
        let chain = read_bytes(&objects.control, CHAIN, &objects.chain_witness, MAX_LOG)?;
        let terminal = read_bytes(
            &objects.control,
            TERMINAL,
            &objects.terminal_witness,
            MAX_LOG,
        )?;
        let binding = MaterialsWorkspace::verify(
            parents,
            &objects,
            &origin_witness,
            &original,
            &origin_bytes,
            &chain,
            &terminal,
        )?;
        let held = Self {
            workspace,
            origin,
            objects,
            control_events: RefCell::new(control_events),
            binding,
            origin_bytes,
            chain,
            terminal,
        };
        held.current(parents)?;
        Ok(held)
    }

    fn current(&self, parents: &Parents) -> Result<(), Unconfirmed> {
        self.control_events
            .borrow_mut()
            .drain(|_, _| Err(Unconfirmed))?;
        self.objects.current(parents)?;
        exact_names(&self.objects.control, &[CHAIN, TERMINAL, ORIGIN])?;
        current_leaf(
            &self.objects.control,
            ORIGIN,
            &self.origin,
            &self.binding.origin,
            false,
        )?;
        current_leaf(
            parents.data.path.last(),
            WORKSPACE,
            &self.workspace,
            &self.binding.workspace,
            true,
        )?;
        self.objects.endpoints(&self.chain, &self.terminal)?;
        if read_bytes(
            &self.objects.control,
            ORIGIN,
            &self.binding.origin,
            MAX_ORIGIN,
        )? != self.origin_bytes
        {
            return Err(Unconfirmed);
        }
        self.control_events
            .borrow_mut()
            .drain(|_, _| Err(Unconfirmed))?;
        parents.current()
    }
}

/// A borrowed native workspace owner for one synchronous controlled Materials
/// operation. The birth controls remain private to the original verifier.
pub(crate) struct MaterialsOwner<'a> {
    workspace: &'a Path,
    configuration: &'a File,
    directory: &'a File,
    binding: &'a MaterialsWorkspace,
    continuity: &'a OriginalContinuity,
    verify: &'a dyn Fn() -> Result<(), Unconfirmed>,
    writable: bool,
    refused: Cell<bool>,
}

/// Join an exclusively created control directory to the exact observed native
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

impl MaterialsOwner<'_> {
    pub(crate) fn workspace(&self) -> &Path {
        self.workspace
    }

    pub(crate) fn configuration(&self) -> &File {
        self.configuration
    }

    pub(crate) fn directory(&self) -> &File {
        self.directory
    }

    pub(crate) fn binding(&self) -> &MaterialsWorkspace {
        self.binding
    }

    pub(crate) fn writable(&self) -> bool {
        self.writable
    }

    pub(crate) fn observe_materials_original(
        &self,
        original: &File,
        immutable: bool,
    ) -> Result<(), Unconfirmed> {
        self.recheck()?;
        if self.continuity.observe(original, immutable).is_err() {
            self.refused.set(true);
            return Err(Unconfirmed);
        }
        self.recheck()
    }

    pub(crate) fn recheck(&self) -> Result<(), Unconfirmed> {
        if self.refused.get() {
            return Err(Unconfirmed);
        }
        let current = (self.verify)();
        if current.is_err() {
            self.refused.set(true);
        }
        current
    }
}

#[cfg(test)]
fn operate_existing<T>(
    scope: Uuid,
    writable: bool,
    action: impl FnOnce(&MaterialsOwner<'_>) -> Result<T, Unconfirmed>,
    observe: impl FnOnce(),
) -> Result<T, Unconfirmed> {
    let parents = Parents::open(scope)?;
    // Both cold readers and controlled writers are genuine native test actors.
    // They discover the publication independently, without a creator's binding.
    let boundary = ProcessBoundary::open()?;
    let config_lock = lock_parent(&parents.config, writable)?;
    parents.current()?;
    boundary.current()?;
    let data_lock = lock_parent(&parents.data, writable)?;
    parents.current()?;
    boundary.current()?;
    let held = HeldSettlement::open(&parents, writable)?;
    let outcome = {
        let verify = || {
            boundary.current()?;
            if ObjectWitness::original(&config_lock, true)? != parents.config.original
                || ObjectWitness::original(&data_lock, true)? != parents.data.original
            {
                return Err(Unconfirmed);
            }
            held.current(&parents)?;
            boundary.current()
        };
        let owner = MaterialsOwner {
            workspace: Path::new(&parents.workspace_path),
            configuration: parents.config.path.last(),
            directory: &held.workspace,
            binding: &held.binding,
            continuity: &parents.continuity,
            verify: &verify,
            writable,
            refused: Cell::new(false),
        };
        owner.recheck()?;
        let result = action(&owner);
        owner.recheck().and(result)
    };
    let HeldSettlement {
        workspace,
        origin,
        objects,
        control_events,
        binding,
        origin_bytes,
        chain,
        terminal,
    } = held;
    let workspace_closed = checked_close(workspace);
    let origin_closed = checked_close(origin);
    let objects_closed = objects.close();
    let data_closed = checked_close(data_lock);
    let config_closed = checked_close(config_lock);
    workspace_closed
        .and(origin_closed)
        .and(objects_closed)
        .and(data_closed)
        .and(config_closed)?;
    // The test can pause final disclosure with only passive original watches.
    // No cooperative lock or writable descriptor is retained across that pause.
    observe();
    binding.after_release(&parents, &origin_bytes, &chain, &terminal)?;
    control_events.into_inner().drain(|_, _| Err(Unconfirmed))?;
    boundary.current()?;
    outcome
}

#[cfg(test)]
pub(crate) fn with_materials<T>(
    scope: Uuid,
    writable: bool,
    action: impl FnOnce(&MaterialsOwner<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    operate_existing(scope, writable, action, || {})
}

#[cfg(test)]
fn verify_existing(scope: Uuid, observe: impl FnOnce()) -> Result<ObjectWitness, Unconfirmed> {
    operate_existing(
        scope,
        false,
        |owner| Ok(owner.binding().workspace.clone()),
        observe,
    )
}

#[cfg(test)]
const MATERIALS_ADMISSION_READY: &str = "MATERIALS_WORKSPACE_ADMISSION_READY";

/// Called once in the admitted, actual creator process. Use the same native
/// lease and independent owner handshake as the prospective birth actor.
#[cfg(test)]
pub(crate) fn create_for_materials(scope: Uuid) -> Result<FreshWorkspace, Unconfirmed> {
    static USED: AtomicBool = AtomicBool::new(false);
    if USED.swap(true, Ordering::AcqRel) {
        return Err(Unconfirmed);
    }
    ProcessBoundary::open()?;
    let mut input = io::stdin().lock();
    let mut line = String::new();
    (&mut input).take(16_385).read_line(&mut line)?;
    if line.len() > 16_384 || !line.ends_with('\n') {
        return Err(Unconfirmed);
    }
    let admission: Admission = serde_json::from_str(&line).map_err(|_| Unconfirmed)?;
    if admission.scope != scope {
        return Err(Unconfirmed);
    }
    let mut lease = CreationLease::admit(admission)?;
    let operation = lease.admission.operation_id;
    {
        let mut output = io::stdout().lock();
        writeln!(output, "{MATERIALS_ADMISSION_READY} {operation}")?;
        output.flush()?;
    }
    let mut permit = String::new();
    (&mut input).take(80).read_line(&mut permit)?;
    if permit != format!("admit {operation}\n") {
        lease.withdraw();
        return Err(Unconfirmed);
    }
    drop(input);
    create(&mut lease, |_, _| Ok(()))
}

#[cfg(test)]
fn prepare_scope(scope: Uuid) -> Result<Parents, Unconfirmed> {
    let home = system_home()?;
    if scope.get_version_num() != 4
        || home.to_str().is_none()
        || std::fs::canonicalize(&home)? != home
    {
        return Err(Unconfirmed);
    }
    let account = HeldPath::account_home(&home)?;
    let root = scope_root(&home, scope);
    let name =
        CString::new(root.file_name().ok_or(Unconfirmed)?.as_bytes()).map_err(|_| Unconfirmed)?;
    account.recheck()?;
    let directory = mkdir(account.last(), &name)?;
    let root_witness = ObjectWitness::original(&directory, true)?;
    let configuration = mkdir(&directory, c"configuration")?;
    let config_witness = ObjectWitness::original(&configuration, true)?;
    let data = mkdir(&directory, c"data")?;
    let data_witness = ObjectWitness::original(&data, true)?;
    configuration.sync_all()?;
    data.sync_all()?;
    directory.sync_all()?;
    account.last().sync_all()?;
    let parents = Parents::open(scope)?;
    if parents.config.original != config_witness || parents.data.original != data_witness {
        return Err(Unconfirmed);
    }
    account.recheck()?;
    current_leaf(account.last(), &name, &directory, &root_witness, true)?;
    exact_names(&configuration, &[])?;
    exact_names(&data, &[])?;
    checked_close(data)?;
    checked_close(configuration)?;
    checked_close(directory)?;
    parents.current()?;
    Ok(parents)
}

#[cfg(test)]
fn read_materials_admission_ready(
    output: &mut ChildStdout,
    operation: Uuid,
) -> Result<Vec<u8>, Unconfirmed> {
    let expected = format!("{MATERIALS_ADMISSION_READY} {operation}\n");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut transcript = Vec::new();
    let mut line_start = 0;
    while transcript.len() < 16_384 {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or(Unconfirmed)?;
        let mut descriptor = libc::pollfd {
            fd: output.as_raw_fd(),
            events: libc::POLLIN | libc::POLLHUP,
            revents: 0,
        };
        let ready = unsafe { libc::poll(&mut descriptor, 1, remaining.as_millis() as i32) };
        if ready < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
            continue;
        }
        if ready <= 0 || descriptor.revents & (libc::POLLIN | libc::POLLHUP) == 0 {
            return Err(Unconfirmed);
        }
        // Consume only the handshake, not any buffered bytes from the child's
        // later test results which are returned to the calling fixture owner.
        let mut byte = [0];
        if output.read(&mut byte)? != 1 {
            return Err(Unconfirmed);
        }
        transcript.push(byte[0]);
        if byte[0] == b'\n' {
            if transcript[line_start..].ends_with(expected.as_bytes()) {
                return Ok(transcript);
            }
            line_start = transcript.len();
        }
    }
    Err(Unconfirmed)
}

/// Fixture-owner counterpart of create_for_materials. The calling controlled
/// test supplies the independent disposable account and excluded writer set.
/// This prepares the fixed fresh parents, admits only a matching compiled test
/// child, and keeps the original parent watches until that child has exited.
#[cfg(test)]
pub(crate) fn run_materials_creator(
    scope: Uuid,
    command: &mut Command,
) -> Result<Output, Unconfirmed> {
    let image = ImageIdentity::current()?;
    let program = Path::new(command.get_program());
    let meta = std::fs::metadata(program)?;
    if !program.is_absolute()
        || !meta.is_file()
        || meta.dev() != image.device
        || meta.ino() != image.inode
    {
        return Err(Unconfirmed);
    }
    let parents = prepare_scope(scope)?;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let admitted = (|| {
        parents.current()?;
        if ImageIdentity::process(child.id())? != image || child.id() == std::process::id() {
            return Err(Unconfirmed);
        }
        let operation = Uuid::new_v4();
        let admission = Admission {
            scope,
            issuer_pid: std::process::id(),
            actor_pid: child.id(),
            account_uid: unsafe { libc::geteuid() },
            operation_id: operation,
            config_parent: parents.config.original.clone(),
            data_parent: parents.data.original.clone(),
            image,
            confirmation: true,
            writer_boundary: WriterBoundary::ControlledCooperators,
        };
        let mut input = child.stdin.take().ok_or(Unconfirmed)?;
        let mut output = child.stdout.take().ok_or(Unconfirmed)?;
        writeln!(
            input,
            "{}",
            serde_json::to_string(&admission).map_err(|_| Unconfirmed)?
        )?;
        input.flush()?;
        let transcript = read_materials_admission_ready(&mut output, operation)?;
        parents.current()?;
        if ImageIdentity::process(child.id())? != admission.image {
            return Err(Unconfirmed);
        }
        writeln!(input, "admit {operation}")?;
        input.flush()?;
        drop(input);
        child.stdout = Some(output);
        Ok(transcript)
    })();
    let mut transcript = match admitted {
        Ok(transcript) => transcript,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    let output = child.wait_with_output()?;
    parents.current()?;
    transcript.extend(output.stdout);
    Ok(Output {
        status: output.status,
        stdout: transcript,
        stderr: output.stderr,
    })
}
