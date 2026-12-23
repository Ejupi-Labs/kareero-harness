//! Linux native test-only prospective saved-CV inspection workspace ownership.
//! No application command, inspection generation or applicant grant is issued.
use super::*;
use std::{
    os::fd::IntoRawFd,
    time::{Duration, Instant},
};

mod records;
mod tests;
use records::{MAX_LOG, MAX_ORIGIN, Originals, Publication};

const CONTROL: &CStr = c"saved-cv-inspection-workspace-ownership";
const WORKSPACE: &CStr = c"com.ejupilabs.kareero";
const ORIGIN: &CStr = c"workspace-origin.json";
const PENDING: &CStr = c"workspace-origin.pending";
const CHAIN: &CStr = c"workspace-chain.log";
const TERMINAL: &CStr = c"workspace-terminal.log";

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
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WriterBoundary {
    ControlledCooperators,
    Unexcluded,
}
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
struct CreationLease {
    admission: Admission,
    admitted_parents: Parents,
    issued: Instant,
    consumed: bool,
    withdrawn: bool,
}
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
    Ok(bytes)
}

struct WriteSteps {
    before: Step,
    before_sync: Step,
    synced: Step,
    closed: Step,
}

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

struct SettledWitnesses {
    control: ObjectWitness,
    chain: ObjectWitness,
    terminal: ObjectWitness,
    origin: ObjectWitness,
    workspace: ObjectWitness,
}
impl SettledWitnesses {
    fn capture(objects: &Objects, origin: &ObjectWitness, workspace: &ObjectWitness) -> Self {
        Self {
            control: objects.control_witness.clone(),
            chain: objects.chain_witness.clone(),
            terminal: objects.terminal_witness.clone(),
            origin: origin.clone(),
            workspace: workspace.clone(),
        }
    }
    fn after_release(
        &self,
        parents: &Parents,
        origin: &[u8],
        chain: &[u8],
        terminal: &[u8],
    ) -> Result<(), Unconfirmed> {
        parents.current()?;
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

fn create(
    lease: &mut CreationLease,
    mut observe: impl FnMut(Step, &mut CreationLease) -> Result<(), Unconfirmed>,
) -> Result<ObjectWitness, Unconfirmed> {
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
    Publication::verify(
        &objects.identities(&parents),
        &origin_bytes,
        &chain,
        &terminal,
        &original,
        &origin_witness,
    )?;
    lease.current(&parents)?;
    objects.current(&parents)?;
    current_leaf(&objects.control, ORIGIN, &origin, &origin_witness, false)?;
    if read_bytes(&objects.control, ORIGIN, &origin_witness, MAX_ORIGIN)? != origin_bytes {
        return Err(Unconfirmed);
    }
    parents.continuity.observe(&objects.chain, true)?;
    parents.continuity.observe(&objects.terminal, true)?;
    let settled = SettledWitnesses::capture(&objects, &origin_witness, &original);
    checked_close(origin)?;
    objects.close()?;
    checked_close(data_lock)?;
    checked_close(config_lock)?;
    settled.after_release(&parents, &origin_bytes, &chain, &terminal)?;
    lease.current(&parents)?;
    verify_workspace(&mut workspace_events)?;
    creation.confirm()?;
    checked_close(workspace)?;
    workspace_events.drain(|_, _| Err(Unconfirmed))?;
    creation.confirm()?;
    lease.current(&parents)?;
    Ok(original)
}

fn verify_existing(scope: Uuid, observe: impl FnOnce()) -> Result<ObjectWitness, Unconfirmed> {
    let parents = Parents::open(scope)?;
    // A cold reader must be a distinct controlled test image invocation, but
    // carries no creator-issued expected object, generation or lease.
    if ImageIdentity::process(unsafe { libc::getppid() } as u32)? != ImageIdentity::current()? {
        return Err(Unconfirmed);
    }
    let config_lock = lock_parent(&parents.config, false)?;
    parents.current()?;
    let data_lock = lock_parent(&parents.data, false)?;
    parents.current()?;
    let objects = Objects::open(&parents, false, None, |_, _| Ok(()))?;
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
    Publication::verify(
        &objects.identities(&parents),
        &origin_bytes,
        &chain,
        &terminal,
        &original,
        &origin_witness,
    )?;
    objects.current(&parents)?;
    current_leaf(&objects.control, ORIGIN, &origin, &origin_witness, false)?;
    current_leaf(
        parents.data.path.last(),
        WORKSPACE,
        &workspace,
        &original,
        true,
    )?;
    objects.endpoints(&chain, &terminal)?;
    if read_bytes(&objects.control, ORIGIN, &origin_witness, MAX_ORIGIN)? != origin_bytes {
        return Err(Unconfirmed);
    }
    let settled = SettledWitnesses::capture(&objects, &origin_witness, &original);
    checked_close(workspace)?;
    checked_close(origin)?;
    objects.close()?;
    checked_close(data_lock)?;
    checked_close(config_lock)?;
    // The test can pause final disclosure with only passive original watches.
    // No cooperative lock or writable descriptor is retained across that pause.
    observe();
    settled.after_release(&parents, &origin_bytes, &chain, &terminal)?;
    Ok(original)
}
