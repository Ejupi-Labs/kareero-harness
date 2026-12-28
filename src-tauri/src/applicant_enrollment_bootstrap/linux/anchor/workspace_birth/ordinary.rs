//! Native first publication at the ordinary Linux name. The optional
//! first-use route shares the publisher, never the disposable actor.
use super::{
    ordinary_records::{self, MaterialsEvidence, VerifiedPublication},
    *,
};
use crate::campaign_materials::draft_order::original_export::{self, ExportUse};
use std::collections::VecDeque;
#[cfg(test)]
use std::{fs::OpenOptions, os::unix::fs::OpenOptionsExt};

#[path = "ordinary_preparation.rs"]
pub(super) mod preparation;
pub(crate) use preparation::PreparedWorkspace;
#[cfg(any(test, feature = "cv-inspection-workspace"))]
#[path = "ordinary_inspection.rs"]
pub(crate) mod inspection;

const RESERVED: &CStr = c"origin-reserved.json";
const SETTLED: &CStr = c"origin-settled.json";
const MATERIALS_LIMIT: usize = 16 * 1024;
const NAME_EVENTS: u32 =
    libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO;

#[cfg(test)]
pub(super) const MILESTONES: &[&str] = &[
    "before-reserved-chain",
    "before-reserved-chain-sync",
    "after-reserved-chain-sync",
    "after-reserved-chain",
    "before-reserved-terminal",
    "before-reserved-terminal-sync",
    "after-reserved-terminal-sync",
    "after-reserved-terminal",
    "before-origin",
    "before-origin-sync",
    "after-origin-sync",
    "after-origin-close",
    "after-origin",
    "before-preparation",
    "after-preparation",
    "before-prepared-chain",
    "before-prepared-chain-sync",
    "after-prepared-chain-sync",
    "after-prepared-chain",
    "before-prepared-terminal",
    "before-prepared-terminal-sync",
    "after-prepared-terminal-sync",
    "after-prepared-terminal",
    "before-materials-reservation",
    "materials-reserved",
    "materials-created",
    "materials-initialized",
    "materials-settled",
    "before-move",
    "after-move",
    "before-parent-sync",
    "after-parent-sync",
    "before-published-chain",
    "before-published-chain-sync",
    "after-published-chain-sync",
    "after-published-chain",
    "before-published-terminal",
    "before-published-terminal-sync",
    "after-published-terminal-sync",
    "after-published-terminal",
    "before-release",
    "after-release",
];

fn require(value: bool) -> Result<(), Unconfirmed> {
    value.then_some(()).ok_or(Unconfirmed)
}

// Test admission is independent of every workspace witness. An arbitrary
// developer invoking an ignored test cannot acquire this gate or choose paths.
#[cfg(test)]
fn disposable_account() -> Result<u32, Unconfirmed> {
    let uid = unsafe { libc::geteuid() };
    require(uid != 0 && uid == unsafe { libc::getuid() })?;
    let directory = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open("/kareero-cv-scope")?;
    root_owned_directory(&directory)?;
    let file = open_child(&directory, c"ordinary-publication-account", libc::O_RDONLY)?;
    let meta = file.metadata()?;
    require(
        meta.is_file() && meta.uid() == 0 && meta.nlink() == 1 && meta.mode() & 0o7777 == 0o444,
    )?;
    let mut bytes = Vec::new();
    (&file).take(32).read_to_end(&mut bytes)?;
    require(bytes == format!("{uid}\n").as_bytes())?;
    checked_close(file)?;
    checked_close(directory)?;
    Ok(uid)
}

fn account_uid() -> Result<u32, Unconfirmed> {
    let uid = unsafe { libc::geteuid() };
    require(uid != 0 && uid == unsafe { libc::getuid() })?;
    Ok(uid)
}

pub(super) fn declared_base(path: &Path, declared: Option<&OsStr>) -> Result<(), Unconfirmed> {
    // The directory resolver can ignore a relative XDG value. A different
    // resolved location must never silently become the proposed workspace.
    require(declared.is_none_or(|value| value.is_empty() || value == path.as_os_str()))
}

fn resolve_locations() -> Result<(PathBuf, PathBuf, PathBuf), Unconfirmed> {
    let home = system_home()?;
    require(std::env::var_os("HOME").as_deref() == Some(home.as_os_str()))?;
    let config_base = dirs::config_dir().ok_or(Unconfirmed)?;
    let data = dirs::data_local_dir().ok_or(Unconfirmed)?;
    declared_base(&config_base, std::env::var_os("XDG_CONFIG_HOME").as_deref())?;
    declared_base(&data, std::env::var_os("XDG_DATA_HOME").as_deref())?;
    let config = config_base.join("com.ejupilabs.kareero");
    for path in [&home, &config, &data] {
        let components = absolute_components(path)?;
        let mut canonical_name = PathBuf::from("/");
        for component in components {
            canonical_name.push(OsStr::from_bytes(component.to_bytes()));
        }
        require(
            path.to_str().is_some()
                && canonical_name.as_os_str() == path.as_os_str()
                && path.as_os_str().as_bytes().len() <= 4096,
        )?;
    }
    require(
        config != home
            && data != home
            && config.starts_with(&home)
            && data.starts_with(&home)
            && !config.starts_with(&data)
            && !data.starts_with(&config),
    )?;
    require(
        data.join("com.ejupilabs.kareero")
            .as_os_str()
            .as_bytes()
            .len()
            <= 4096,
    )?;
    Ok((home, config, data))
}

fn locations() -> Result<(PathBuf, PathBuf, PathBuf), Unconfirmed> {
    let locations = resolve_locations()?;
    for path in [&locations.0, &locations.1, &locations.2] {
        require(std::fs::canonicalize(path)?.as_os_str() == path.as_os_str())?;
    }
    Ok(locations)
}

struct Account {
    parents: Parents,
    home: HeldPath,
    home_witness: ObjectWitness,
    config_path: PathBuf,
    data_path: PathBuf,
    uid: u32,
    image: ImageIdentity,
    #[cfg(test)]
    disposable: bool,
}

impl Account {
    #[cfg(test)]
    fn open(scope: Uuid) -> Result<Self, Unconfirmed> {
        disposable_account()?;
        let mut account = Self::open_paths(scope)?;
        account.disposable = true;
        account.current()?;
        Ok(account)
    }

    fn open_paths(scope: Uuid) -> Result<Self, Unconfirmed> {
        let uid = account_uid()?;
        let (home, config_path, data_path) = locations()?;
        let continuity = OriginalContinuity::new()?;
        let hold = |target: &Path| -> Result<Parent, Unconfirmed> {
            let mut path = HeldPath::account_home(&home)?;
            for component in target
                .strip_prefix(&home)
                .map_err(|_| Unconfirmed)?
                .components()
            {
                let Component::Normal(name) = component else {
                    return Err(Unconfirmed);
                };
                let name = CString::new(name.as_bytes()).map_err(|_| Unconfirmed)?;
                let child = open_child(path.last(), &name, DIRECTORY)?;
                require_owner_only(&child, true)?;
                path.push(name, child);
            }
            for file in &path.directories {
                continuity.observe(file, false)?;
            }
            let original = ObjectWitness::original(path.last(), true)?;
            Ok(Parent { path, original })
        };
        let config = hold(&config_path)?;
        let data = hold(&data_path)?;
        require(
            config.original != data.original
                && !contains(config.path.last(), data.path.last())?
                && !contains(data.path.last(), config.path.last())?,
        )?;
        let workspace_path = data_path
            .join("com.ejupilabs.kareero")
            .to_str()
            .ok_or(Unconfirmed)?
            .to_owned();
        require(workspace_path.len() <= 4096)?;
        let held_home = HeldPath::account_home(&home)?;
        let home_witness = ObjectWitness::original(held_home.last(), true)?;
        let account = Self {
            parents: Parents {
                scope,
                home,
                config,
                data,
                continuity,
                workspace_path,
            },
            home: held_home,
            home_witness,
            config_path,
            data_path,
            uid,
            image: ImageIdentity::current()?,
            #[cfg(test)]
            disposable: false,
        };
        account.current()?;
        Ok(account)
    }

    fn current(&self) -> Result<(), Unconfirmed> {
        require(account_uid()? == self.uid && ImageIdentity::current()? == self.image)?;
        #[cfg(test)]
        if self.disposable {
            require(disposable_account()? == self.uid)?;
        }
        require(
            locations()?
                == (
                    self.parents.home.clone(),
                    self.config_path.clone(),
                    self.data_path.clone(),
                ),
        )?;
        self.home.recheck()?;
        require(ObjectWitness::original(self.home.last(), true)? == self.home_witness)?;
        self.parents.current()
    }

    fn preflight(&self) -> Result<(), Unconfirmed> {
        self.current()?;
        absent(self.parents.data.path.last(), WORKSPACE)?;
        absent(self.parents.config.path.last(), CONTROL)?;
        absent(self.parents.config.path.last(), MATERIALS_CONTROL)?;
        no_pending(self.parents.data.path.last())
    }
}

fn no_pending(directory: &File) -> Result<(), Unconfirmed> {
    for entry in std::fs::read_dir(descriptor_path(directory))? {
        let name = entry?.file_name();
        require(
            !(name.as_bytes().starts_with(b".kareero-cv-")
                && name.as_bytes().ends_with(b".pending")),
        )?;
    }
    Ok(())
}

struct Consent<'a> {
    account: &'a Account,
    issued: Instant,
    pid: u32,
    operation: Uuid,
    #[cfg(test)]
    withdrawn: Cell<bool>,
    used: Cell<bool>,
}

impl Consent<'_> {
    fn current(&self) -> Result<(), Unconfirmed> {
        #[cfg(test)]
        require(!self.withdrawn.get())?;
        require(
            self.pid == std::process::id()
                && self.operation == self.account.parents.scope
                && self.issued.elapsed() < Duration::from_secs(300),
        )?;
        self.account.current()
    }
    fn point(
        &self,
        #[cfg(test)] observe: &dyn Fn(&str) -> Result<(), Unconfirmed>,
        _phase: &str,
    ) -> Result<(), Unconfirmed> {
        self.current()?;
        #[cfg(test)]
        if observe(_phase).is_err() {
            self.withdrawn.set(true);
        }
        self.current()
    }
}

/// Only the live prepared owner can construct this consumed-by-value grant.
pub(crate) struct OrdinaryFreshWorkspace<'a> {
    binding: &'a MaterialsWorkspace,
    consent: &'a Consent<'a>,
}
impl OrdinaryFreshWorkspace<'_> {
    pub(crate) fn verify(self, owner: &MaterialsOwner<'_>) -> Result<(), Unconfirmed> {
        self.consent.current()?;
        require(
            owner.writable() && owner.binding() == self.binding && !self.consent.used.replace(true),
        )?;
        owner.recheck()?;
        exact_names(owner.directory(), &[])?;
        absent(owner.configuration(), MATERIALS_CONTROL)?;
        owner.recheck()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MovePhase {
    Absent,
    Creating,
    Prepared,
    Moving,
    Published,
    Lost,
}

pub(super) struct MoveSequence {
    parent: i32,
    sibling: Vec<u8>,
    directory: Option<i32>,
    phase: MovePhase,
    created: bool,
    from: Option<u32>,
    to: Option<u32>,
    self_move: bool,
    materials_started: bool,
    database_created: bool,
    journal_present: bool,
    materials_closed: bool,
}
impl MoveSequence {
    pub(super) fn new(parent: i32, sibling: &[u8]) -> Self {
        Self {
            parent,
            sibling: sibling.into(),
            directory: None,
            phase: MovePhase::Absent,
            created: false,
            from: None,
            to: None,
            self_move: false,
            materials_started: false,
            database_created: false,
            journal_present: false,
            materials_closed: false,
        }
    }
    pub(super) fn begin_create(&mut self) -> Result<(), Unconfirmed> {
        require(self.phase == MovePhase::Absent)?;
        self.phase = MovePhase::Creating;
        Ok(())
    }
    pub(super) fn bind_directory(&mut self, watch: i32) -> Result<(), Unconfirmed> {
        require(self.phase == MovePhase::Creating && self.created && watch != self.parent)?;
        self.directory = Some(watch);
        self.phase = MovePhase::Prepared;
        Ok(())
    }
    pub(super) fn begin_move(&mut self) -> Result<(), Unconfirmed> {
        require(self.phase == MovePhase::Prepared && self.materials_closed)?;
        self.phase = MovePhase::Moving;
        Ok(())
    }
    pub(super) fn begin_materials(&mut self) -> Result<(), Unconfirmed> {
        require(self.phase == MovePhase::Prepared && !self.materials_started)?;
        self.materials_started = true;
        Ok(())
    }
    pub(super) fn finish_materials(&mut self) -> Result<(), Unconfirmed> {
        require(
            self.phase == MovePhase::Prepared
                && self.materials_started
                && self.database_created
                && !self.journal_present,
        )?;
        self.materials_closed = true;
        Ok(())
    }
    fn contents(&mut self, mask: u32, cookie: u32, name: &[u8]) -> bool {
        if self.phase == MovePhase::Published
            || (self.phase == MovePhase::Moving && self.to.is_some())
        {
            // After the ordinary name has won, previous writers may add stores.
            return true;
        }
        if self.phase != MovePhase::Prepared
            || !self.materials_started
            || self.materials_closed
            || cookie != 0
        {
            return false;
        }
        if name == MATERIALS_DATABASE.to_bytes()
            && mask == libc::IN_CREATE
            && !self.database_created
        {
            self.database_created = true;
            true
        } else if name == b"campaign-reviewed-materials.sqlite3-journal" && self.database_created {
            if mask == libc::IN_CREATE && !self.journal_present {
                self.journal_present = true;
                true
            } else if mask == libc::IN_DELETE && self.journal_present {
                self.journal_present = false;
                true
            } else {
                mask == libc::IN_ATTRIB && self.journal_present
            }
        } else {
            name == MATERIALS_DATABASE.to_bytes()
                && self.database_created
                && mask == libc::IN_ATTRIB
        }
    }
    pub(super) fn event(
        &mut self,
        wd: i32,
        mask: u32,
        cookie: u32,
        name: &[u8],
    ) -> Result<(), Unconfirmed> {
        if self.phase == MovePhase::Lost {
            return Err(Unconfirmed);
        }
        let accepted = if wd == self.parent && !name.is_empty() {
            if name != self.sibling.as_slice() && name != WORKSPACE.to_bytes() {
                true
            } else if self.phase == MovePhase::Creating
                && name == self.sibling.as_slice()
                && !self.created
                && mask == (libc::IN_CREATE | libc::IN_ISDIR)
                && cookie == 0
            {
                self.created = true;
                true
            } else if self.phase == MovePhase::Moving
                && cookie != 0
                && name == self.sibling.as_slice()
                && mask == (libc::IN_MOVED_FROM | libc::IN_ISDIR)
                && self.from.is_none()
            {
                self.from = Some(cookie);
                self.to.is_none_or(|to| to == cookie)
            } else if self.phase == MovePhase::Moving
                && cookie != 0
                && name == WORKSPACE.to_bytes()
                && mask == (libc::IN_MOVED_TO | libc::IN_ISDIR)
                && self.to.is_none()
            {
                self.to = Some(cookie);
                self.from.is_none_or(|from| from == cookie)
            } else {
                false
            }
        } else if self.directory == Some(wd) && !name.is_empty() {
            self.contents(mask, cookie, name)
        } else if self.directory == Some(wd)
            && self.phase == MovePhase::Moving
            && name.is_empty()
            && !self.self_move
            && cookie == 0
            && (mask & !libc::IN_ISDIR) == libc::IN_MOVE_SELF
        {
            self.self_move = true;
            true
        } else {
            false
        };
        if !accepted {
            self.phase = MovePhase::Lost;
        }
        require(accepted)
    }
    pub(super) fn finish_move(&mut self) -> Result<(), Unconfirmed> {
        if self.phase != MovePhase::Moving
            || !self.self_move
            || self.from.is_none()
            || self.from != self.to
        {
            self.phase = MovePhase::Lost;
            return Err(Unconfirmed);
        }
        self.phase = MovePhase::Published;
        Ok(())
    }
}

struct MoveObserver {
    queue: RefCell<continuity::EventQueue>,
    sequence: RefCell<MoveSequence>,
}
impl MoveObserver {
    fn new(parent: &File, sibling: &CStr) -> Result<Self, Unconfirmed> {
        let queue = continuity::EventQueue::open()?;
        let watch = queue.watch(
            parent,
            NAME_EVENTS | libc::IN_ATTRIB | libc::IN_MOVE_SELF | libc::IN_DELETE_SELF,
        )?;
        Ok(Self {
            queue: RefCell::new(queue),
            sequence: RefCell::new(MoveSequence::new(watch, sibling.to_bytes())),
        })
    }
    fn current(&self) -> Result<(), Unconfirmed> {
        let mut sequence = self.sequence.borrow_mut();
        if sequence.phase == MovePhase::Lost {
            return Err(Unconfirmed);
        }
        if self
            .queue
            .borrow_mut()
            .drain_native(|wd, mask, cookie, name| sequence.event(wd, mask, cookie, name))
            .is_err()
        {
            sequence.phase = MovePhase::Lost;
            return Err(Unconfirmed);
        }
        Ok(())
    }
    fn bind(&self, workspace: &File) -> Result<(), Unconfirmed> {
        let watch = self.queue.borrow().watch(
            workspace,
            NAME_EVENTS | libc::IN_MOVE_SELF | libc::IN_DELETE_SELF | libc::IN_ATTRIB,
        )?;
        self.current()?;
        self.sequence.borrow_mut().bind_directory(watch)?;
        self.current()
    }
}

/// Scoped child-name continuity, including known exclusive publications.
struct Names {
    queue: RefCell<continuity::EventQueue>,
    watch: i32,
    relevant: RefCell<Option<Vec<Vec<u8>>>>,
    expected: RefCell<VecDeque<(u32, Vec<u8>)>>,
    lost: Cell<bool>,
}
impl Names {
    fn new(parent: &File, relevant: Option<Vec<Vec<u8>>>) -> Result<Self, Unconfirmed> {
        let queue = continuity::EventQueue::open()?;
        let watch = queue.watch(parent, NAME_EVENTS)?;
        Ok(Self {
            queue: RefCell::new(queue),
            watch,
            relevant: RefCell::new(relevant),
            expected: RefCell::new(VecDeque::new()),
            lost: Cell::new(false),
        })
    }
    fn allow(&self, mask: u32, name: &CStr) -> Result<(), Unconfirmed> {
        self.current()?;
        self.expected
            .borrow_mut()
            .push_back((mask, name.to_bytes().into()));
        Ok(())
    }
    fn current(&self) -> Result<(), Unconfirmed> {
        require(!self.lost.get())?;
        let relevant = self.relevant.borrow();
        let mut expected = self.expected.borrow_mut();
        let result = self.queue.borrow_mut().drain_native(|wd, mask, _, name| {
            require(wd == self.watch)?;
            if relevant
                .as_ref()
                .is_some_and(|names| !names.iter().any(|entry| entry.as_slice() == name))
            {
                return Ok(());
            }
            require(
                expected
                    .pop_front()
                    .is_some_and(|(m, n)| m == mask && n.as_slice() == name),
            )
        });
        if result.is_err() {
            self.lost.set(true);
        }
        result
    }
    fn settled(&self) -> Result<(), Unconfirmed> {
        self.current()?;
        require(self.expected.borrow().is_empty())
    }
}

fn control_names() -> Vec<Vec<u8>> {
    vec![
        CONTROL.to_bytes().into(),
        MATERIALS_CONTROL.to_bytes().into(),
    ]
}

fn open_objects(
    account: &Account,
    creating: bool,
    names: &Names,
    guard: &dyn Fn() -> Result<(), Unconfirmed>,
) -> Result<(Objects, Names), Unconfirmed> {
    open_objects_mode(account, creating, creating, names, guard)
}

fn open_objects_mode(
    account: &Account,
    creating: bool,
    exclusive: bool,
    names: &Names,
    guard: &dyn Fn() -> Result<(), Unconfirmed>,
) -> Result<(Objects, Names), Unconfirmed> {
    let parents = &account.parents;
    let config = parents.config.path.last();
    guard()?;
    let control = if creating {
        absent(config, CONTROL)?;
        names.allow(libc::IN_CREATE | libc::IN_ISDIR, CONTROL)?;
        mkdir(config, CONTROL)?
    } else {
        open_child(config, CONTROL, DIRECTORY)?
    };
    let control = lock(control, true, exclusive)?;
    let control_witness = ObjectWitness::original(&control, true)?;
    parents.continuity.observe(&control, false)?;
    let entries = Names::new(&control, None)?;
    current_leaf(config, CONTROL, &control, &control_witness, true)?;
    if creating {
        names.settled()?;
        exact_names(&control, &[])?;
        guard()?;
        control.sync_all()?;
        config.sync_all()?;
    }
    let open = |leaf: &CStr| -> Result<(File, ObjectWitness), Unconfirmed> {
        guard()?;
        current_leaf(config, CONTROL, &control, &control_witness, true)?;
        if creating {
            entries.allow(libc::IN_CREATE, leaf)?;
        }
        let flags = if creating {
            libc::O_CREAT | libc::O_EXCL | libc::O_RDONLY
        } else {
            libc::O_RDONLY
        };
        let file = lock(open_child(&control, leaf, flags)?, false, exclusive)?;
        let witness = ObjectWitness::original(&file, false)?;
        parents.continuity.observe(&file, !exclusive)?;
        current_leaf(&control, leaf, &file, &witness, false)?;
        entries.settled()?;
        if creating {
            guard()?;
            file.sync_all()?;
            control.sync_all()?;
        }
        Ok((file, witness))
    };
    let (chain, chain_witness) = open(CHAIN)?;
    let (terminal, terminal_witness) = open(TERMINAL)?;
    let result = Objects {
        terminal,
        terminal_witness,
        chain,
        chain_witness,
        control,
        control_witness,
    };
    result.current(parents)?;
    Ok((result, entries))
}

fn logs(objects: &Objects) -> Result<(Vec<u8>, Vec<u8>), Unconfirmed> {
    Ok((
        read_bytes(
            &objects.control,
            CHAIN,
            &objects.chain_witness,
            ordinary_records::MAX_LOG,
        )?,
        read_bytes(
            &objects.control,
            TERMINAL,
            &objects.terminal_witness,
            ordinary_records::MAX_LOG,
        )?,
    ))
}

fn append(
    objects: &Objects,
    leaf: &CStr,
    witness: &ObjectWitness,
    prior: &[u8],
    complete: &[u8],
    name: &str,
    phase: &dyn Fn(&str) -> Result<(), Unconfirmed>,
) -> Result<(), Unconfirmed> {
    let suffix = complete.strip_prefix(prior).ok_or(Unconfirmed)?;
    require(!suffix.is_empty() && complete.len() <= ordinary_records::MAX_LOG)?;
    phase(&format!("before-{name}"))?;
    require(read_bytes(&objects.control, leaf, witness, ordinary_records::MAX_LOG)? == prior)?;
    let mut file = open_child(&objects.control, leaf, libc::O_WRONLY | libc::O_APPEND)?;
    let written = (|| {
        require(ObjectWitness::original(&file, false)? == *witness)?;
        file.write_all(suffix)?;
        phase(&format!("before-{name}-sync"))?;
        file.sync_all()?;
        phase(&format!("after-{name}-sync"))?;
        current_leaf(&objects.control, leaf, &file, witness, false)
    })();
    let closed = checked_close(file);
    written.and(closed)?;
    require(read_bytes(&objects.control, leaf, witness, ordinary_records::MAX_LOG)? == complete)?;
    phase(&format!("after-{name}"))
}

fn append_pair(
    objects: &Objects,
    prior: (&[u8], &[u8]),
    publication: &ordinary_records::Publication,
    name: &str,
    phase: &dyn Fn(&str) -> Result<(), Unconfirmed>,
) -> Result<(), Unconfirmed> {
    append(
        objects,
        CHAIN,
        &objects.chain_witness,
        prior.0,
        &publication.chain,
        &format!("{name}-chain"),
        phase,
    )?;
    require(logs(objects)? == (publication.chain.clone(), prior.1.to_vec()))?;
    append(
        objects,
        TERMINAL,
        &objects.terminal_witness,
        prior.1,
        &publication.terminal,
        &format!("{name}-terminal"),
        phase,
    )?;
    require(logs(objects)? == (publication.chain.clone(), publication.terminal.clone()))
}

fn publish_origin(
    account: &Account,
    objects: &Objects,
    entries: &Names,
    bytes: &[u8],
    phase: &dyn Fn(&str) -> Result<(), Unconfirmed>,
) -> Result<(File, ObjectWitness), Unconfirmed> {
    phase("before-origin")?;
    exact_names(&objects.control, &[CHAIN, TERMINAL])?;
    entries.allow(libc::IN_CREATE, PENDING)?;
    let mut pending = open_child(&objects.control, PENDING, NEW_FILE)?;
    let witness = ObjectWitness::original(&pending, false)?;
    entries.settled()?;
    let result = (|| {
        pending.write_all(bytes)?;
        phase("before-origin-sync")?;
        pending.sync_all()?;
        phase("after-origin-sync")?;
        current_leaf(&objects.control, PENDING, &pending, &witness, false)
    })();
    let closed = checked_close(pending);
    result.and(closed)?;
    phase("after-origin-close")?;
    require(read_bytes(&objects.control, PENDING, &witness, MAX_ORIGIN)? == bytes)?;
    entries.allow(libc::IN_MOVED_FROM, PENDING)?;
    entries.allow(libc::IN_MOVED_TO, ORIGIN)?;
    rename(&objects.control, PENDING, ORIGIN)?;
    entries.settled()?;
    objects.control.sync_all()?;
    let origin = open_child(&objects.control, ORIGIN, libc::O_RDONLY)?;
    current_leaf(&objects.control, ORIGIN, &origin, &witness, false)?;
    account.parents.continuity.observe(&origin, true)?;
    require(read_bytes(&objects.control, ORIGIN, &witness, MAX_ORIGIN)? == bytes)?;
    exact_names(&objects.control, &[CHAIN, TERMINAL, ORIGIN])?;
    phase("after-origin")?;
    Ok((origin, witness))
}

fn rename(directory: &File, from: &CStr, to: &CStr) -> Result<(), Unconfirmed> {
    require(
        unsafe {
            libc::renameat2(
                directory.as_raw_fd(),
                from.as_ptr(),
                directory.as_raw_fd(),
                to.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        } == 0,
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct MaterialOriginals {
    control: ObjectWitness,
    reserved_file: ObjectWitness,
    settled_file: ObjectWitness,
    store: ObjectWitness,
    reserved: Vec<u8>,
    settled: Vec<u8>,
}
impl MaterialOriginals {
    fn evidence(&self) -> MaterialsEvidence<'_> {
        MaterialsEvidence {
            control: &self.control,
            reserved_file: &self.reserved_file,
            settled_file: &self.settled_file,
            store: &self.store,
            reserved: &self.reserved,
            settled: &self.settled,
        }
    }
    fn read(account: &Account, workspace: &File, pristine: bool) -> Result<Self, Unconfirmed> {
        account.current()?;
        let parent = account.parents.config.path.last();
        let control = open_child(parent, MATERIALS_CONTROL, DIRECTORY)?;
        let witness = ObjectWitness::original(&control, true)?;
        account.parents.continuity.observe(&control, false)?;
        if pristine {
            exact_names(&control, &[RESERVED, SETTLED])?;
        }
        let original = |name: &CStr| -> Result<(ObjectWitness, Vec<u8>), Unconfirmed> {
            let file = open_child(&control, name, libc::O_RDONLY)?;
            let witness = ObjectWitness::original(&file, false)?;
            account.parents.continuity.observe(&file, true)?;
            let bytes = read_bytes(&control, name, &witness, MATERIALS_LIMIT)?;
            current_leaf(&control, name, &file, &witness, false)?;
            checked_close(file)?;
            Ok((witness, bytes))
        };
        let (reserved_file, reserved) = original(RESERVED)?;
        let (settled_file, settled) = original(SETTLED)?;
        // Never open a data descriptor for a SQLite inode during its transaction.
        let file = open_child(workspace, MATERIALS_DATABASE, libc::O_PATH)?;
        let store = ObjectWitness::original(&file, false)?;
        account.parents.continuity.observe(&file, false)?;
        checked_close(file)?;
        let named = open_child(workspace, MATERIALS_DATABASE, libc::O_PATH)?;
        require(ObjectWitness::original(&named, false)? == store)?;
        checked_close(named)?;
        current_leaf(parent, MATERIALS_CONTROL, &control, &witness, true)?;
        checked_close(control)?;
        if pristine {
            exact_names(workspace, &[MATERIALS_DATABASE])?;
        }
        account.current()?;
        Ok(Self {
            control: witness,
            reserved_file,
            settled_file,
            store,
            reserved,
            settled,
        })
    }
}

struct HeldRecords {
    objects: Objects,
    origin: File,
    workspace: File,
    binding: MaterialsWorkspace,
    origin_bytes: Vec<u8>,
    chain: Vec<u8>,
    terminal: Vec<u8>,
}
struct PublicationBytes {
    origin: Vec<u8>,
    chain: Vec<u8>,
    terminal: Vec<u8>,
}

impl HeldRecords {
    fn current_names(
        &self,
        account: &Account,
        name: &CStr,
        entries: &Names,
    ) -> Result<(), Unconfirmed> {
        account.current()?;
        entries.settled()?;
        self.objects.current(&account.parents)?;
        exact_names(&self.objects.control, &[CHAIN, TERMINAL, ORIGIN])?;
        current_leaf(
            &self.objects.control,
            ORIGIN,
            &self.origin,
            &self.binding.origin,
            false,
        )?;
        current_leaf(
            account.parents.data.path.last(),
            name,
            &self.workspace,
            &self.binding.workspace,
            true,
        )
    }

    fn checked_bytes(
        &self,
        account: &Account,
        name: &CStr,
        entries: &Names,
    ) -> Result<PublicationBytes, Unconfirmed> {
        self.current_names(account, name, entries)?;
        let (chain, terminal) = logs(&self.objects)?;
        require(chain == self.chain && terminal == self.terminal)?;
        let origin = read_bytes(
            &self.objects.control,
            ORIGIN,
            &self.binding.origin,
            MAX_ORIGIN,
        )?;
        require(origin == self.origin_bytes)?;
        entries.settled()?;
        account.current()?;
        Ok(PublicationBytes {
            origin,
            chain,
            terminal,
        })
    }

    fn current(&self, account: &Account, name: &CStr, entries: &Names) -> Result<(), Unconfirmed> {
        self.checked_bytes(account, name, entries).map(|_| ())
    }

    fn read_full(
        &self,
        account: &Account,
        materials: &MaterialOriginals,
    ) -> Result<VerifiedPublication, Unconfirmed> {
        let (chain, terminal) = logs(&self.objects)?;
        let origin = read_bytes(
            &self.objects.control,
            ORIGIN,
            &self.binding.origin,
            MAX_ORIGIN,
        )?;
        self.verify_publication(
            account,
            materials,
            &PublicationBytes {
                origin,
                chain,
                terminal,
            },
        )
    }

    fn verify_publication(
        &self,
        account: &Account,
        materials: &MaterialOriginals,
        bytes: &PublicationBytes,
    ) -> Result<VerifiedPublication, Unconfirmed> {
        let verified = ordinary_records::Publication::verify(
            &self.objects.identities(&account.parents),
            &bytes.origin,
            &bytes.chain,
            &bytes.terminal,
            &self.binding.workspace,
            &self.binding.origin,
            &materials.evidence(),
        )?;
        require(verified.binding == self.binding)?;
        Ok(verified)
    }
    fn owner<'a>(
        &'a self,
        account: &'a Account,
        path: &'a Path,
        writable: bool,
        verify: &'a dyn Fn() -> Result<(), Unconfirmed>,
    ) -> MaterialsOwner<'a> {
        MaterialsOwner {
            workspace: path,
            configuration: account.parents.config.path.last(),
            directory: &self.workspace,
            binding: &self.binding,
            continuity: &account.parents.continuity,
            verify,
            writable,
            refused: Cell::new(false),
        }
    }
}

fn after_release(
    account: &Account,
    binding: &MaterialsWorkspace,
    records: (&[u8], &[u8], &[u8]),
    former: &CStr,
    materials: &MaterialOriginals,
    expected: &VerifiedPublication,
) -> Result<(), Unconfirmed> {
    account.current()?;
    let control = open_child(account.parents.config.path.last(), CONTROL, DIRECTORY)?;
    require(ObjectWitness::original(&control, true)? == binding.control)?;
    exact_names(&control, &[CHAIN, TERMINAL, ORIGIN])?;
    let bytes = read_bytes(&control, ORIGIN, &binding.origin, MAX_ORIGIN)?;
    let chain_bytes = read_bytes(&control, CHAIN, &binding.chain, ordinary_records::MAX_LOG)?;
    let terminal_bytes = read_bytes(
        &control,
        TERMINAL,
        &binding.terminal,
        ordinary_records::MAX_LOG,
    )?;
    let (original, chain, terminal) = records;
    require(bytes == original && chain_bytes == chain && terminal_bytes == terminal)?;
    current_leaf(
        account.parents.config.path.last(),
        CONTROL,
        &control,
        &binding.control,
        true,
    )?;
    checked_close(control)?;
    let data = account.parents.data.path.last();
    absent(data, former)?;
    let workspace = open_child(data, WORKSPACE, DIRECTORY)?;
    current_leaf(data, WORKSPACE, &workspace, &binding.workspace, true)?;
    let reread = MaterialOriginals::read(account, &workspace, false)?;
    require(&reread == materials)?;
    checked_close(workspace)?;
    let originals = Originals {
        account_uid: account.uid,
        config: &account.parents.config.original,
        data: &account.parents.data.original,
        control: &binding.control,
        chain: &binding.chain,
        terminal: &binding.terminal,
        path: &account.parents.workspace_path,
    };
    let verified = ordinary_records::Publication::verify(
        &originals,
        &bytes,
        &chain_bytes,
        &terminal_bytes,
        &binding.workspace,
        &binding.origin,
        &reread.evidence(),
    )?;
    require(
        verified.binding == expected.binding
            && verified.endpoint == expected.endpoint
            && verified.lifecycle == expected.lifecycle,
    )?;
    account.current()
}

fn parents_held(account: &Account, config: &File, data: &File) -> Result<(), Unconfirmed> {
    account.current()?;
    require(
        ObjectWitness::original(config, true)? == account.parents.config.original
            && ObjectWitness::original(data, true)? == account.parents.data.original,
    )
}

fn release(
    held: HeldRecords,
    data: File,
    config: File,
    home: Option<File>,
) -> Result<MaterialsWorkspace, Unconfirmed> {
    let HeldRecords {
        objects,
        origin,
        workspace,
        binding,
        ..
    } = held;
    let mut result = checked_close(workspace)
        .and(checked_close(origin))
        .and(objects.close())
        .and(checked_close(data))
        .and(checked_close(config));
    if let Some(home) = home {
        result = result.and(checked_close(home));
    }
    result?;
    Ok(binding)
}

#[cfg(test)]
fn publish(
    account: &Account,
    consent: &Consent<'_>,
    observe: &dyn Fn(&str) -> Result<(), Unconfirmed>,
) -> Result<(), Unconfirmed> {
    let home_lock = lock(
        open_child(account.home.last(), c".", DIRECTORY)?,
        true,
        true,
    )?;
    publish_with_home_lock(account, consent, home_lock, &|| Ok(()), observe)
}

fn publish_with_home_lock(
    account: &Account,
    consent: &Consent<'_>,
    home_lock: File,
    prepared_originals: &dyn Fn() -> Result<(), Unconfirmed>,
    #[cfg(test)] observe: &dyn Fn(&str) -> Result<(), Unconfirmed>,
) -> Result<(), Unconfirmed> {
    let parents = &account.parents;
    let config = parents.config.path.last();
    let data = parents.data.path.last();
    require(ObjectWitness::original(&home_lock, true)? == account.home_witness)?;
    prepared_originals()?;
    consent.current()?;
    let config_lock = lock_parent(&parents.config, true)?;
    consent.current()?;
    let data_lock = lock_parent(&parents.data, true)?;
    let sibling = CString::new(format!(".kareero-cv-{}.pending", consent.operation))
        .map_err(|_| Unconfirmed)?;
    // Both watches precede the authoritative absence observations.
    let movement = MoveObserver::new(data, &sibling)?;
    let configuration = Names::new(config, Some(control_names()))?;
    account.preflight()?;
    absent(data, &sibling)?;
    // The pre-consent watches remain intact until the publisher's own
    // configuration and move watches are active and the absences rechecked.
    prepared_originals()?;
    let before = || {
        consent.current()?;
        parents_held(account, &config_lock, &data_lock)?;
        require(ObjectWitness::original(&home_lock, true)? == account.home_witness)?;
        configuration.current()?;
        movement.current()
    };
    before()?;
    let (objects, entries) = open_objects(account, true, &configuration, &before)?;
    let basic = || {
        before()?;
        objects.current(parents)?;
        entries.current()
    };
    let phase = |name: &str| {
        consent.point(
            #[cfg(test)]
            observe,
            name,
        )?;
        basic()
    };
    let mut publication =
        ordinary_records::Publication::reserve(&objects.identities(parents), consent.operation)?;
    require(publication.preparation_name().as_bytes() == sibling.to_bytes())?;
    append_pair(&objects, (&[], &[]), &publication, "reserved", &phase)?;
    let (origin, origin_witness) =
        publish_origin(account, &objects, &entries, &publication.origin, &phase)?;
    basic()?;
    phase("before-preparation")?;
    absent(data, WORKSPACE)?;
    absent(data, &sibling)?;
    movement.sequence.borrow_mut().begin_create()?;
    let workspace = mkdir(data, &sibling)?;
    let workspace_witness = ObjectWitness::original(&workspace, true)?;
    movement.bind(&workspace)?;
    current_leaf(data, &sibling, &workspace, &workspace_witness, true)?;
    exact_names(&workspace, &[])?;
    workspace.sync_all()?;
    basic()?;
    data.sync_all()?;
    phase("after-preparation")?;
    let old = (publication.chain.clone(), publication.terminal.clone());
    publication.prepare(
        &objects.identities(parents),
        &workspace_witness,
        &origin_witness,
    )?;
    let prepare_phase = |name: &str| {
        phase(name)?;
        current_leaf(data, &sibling, &workspace, &workspace_witness, true)?;
        exact_names(&workspace, &[])
    };
    append_pair(
        &objects,
        (&old.0, &old.1),
        &publication,
        "prepared",
        &prepare_phase,
    )?;
    let (chain, terminal) = logs(&objects)?;
    let origin_bytes = read_bytes(&objects.control, ORIGIN, &origin_witness, MAX_ORIGIN)?;
    let binding = ordinary_records::Publication::verify_prepared(
        &objects.identities(parents),
        &origin_bytes,
        &chain,
        &terminal,
        &workspace_witness,
        &origin_witness,
    )?;
    let mut held = HeldRecords {
        objects,
        origin,
        workspace,
        binding,
        origin_bytes,
        chain,
        terminal,
    };
    // All subsequent operations borrow the original held parents, not a second
    // acquisition of any controlled creator scope.
    let prepared = || {
        before()?;
        held.current(account, &sibling, &entries)
    };
    prepared()?;
    configuration.allow(libc::IN_CREATE | libc::IN_ISDIR, MATERIALS_CONTROL)?;
    movement.sequence.borrow_mut().begin_materials()?;
    let working = account
        .data_path
        .join(OsStr::from_bytes(sibling.to_bytes()));
    {
        let owner = held.owner(account, &working, true, &prepared);
        let fresh = OrdinaryFreshWorkspace {
            binding: &held.binding,
            consent,
        };
        original_export::create_ordinary(&owner, fresh, &|name| {
            consent.point(
                #[cfg(test)]
                observe,
                name,
            )?;
            owner.recheck()
        })?;
        original_export::check_ordinary_origin(&owner, ExportUse::Pristine)?;
    }
    configuration.settled()?;
    prepared()?;
    movement.sequence.borrow_mut().finish_materials()?;
    let originals = MaterialOriginals::read(account, &held.workspace, true)?;
    prepared()?;
    // The closed initial catalogue is independently read before exposing it.
    exact_names(&held.workspace, &[MATERIALS_DATABASE])?;
    absent(data, WORKSPACE)?;
    movement.current()?;
    consent.point(
        #[cfg(test)]
        observe,
        "before-move",
    )?;
    // A competing creator or a substituted directory may have appeared while
    // the user still had a chance to withdraw. Never expose a stale sibling.
    prepared()?;
    {
        let owner = held.owner(account, &working, false, &prepared);
        original_export::check_ordinary_origin(&owner, ExportUse::Pristine)?;
    }
    require(MaterialOriginals::read(account, &held.workspace, true)? == originals)?;
    prepared()?;
    movement.sequence.borrow_mut().begin_move()?;
    // The kernel still decides the name if an older writer enters the last gap.
    rename(data, &sibling, WORKSPACE)?;
    movement.current()?;
    movement.sequence.borrow_mut().finish_move()?;
    current_leaf(
        data,
        WORKSPACE,
        &held.workspace,
        &held.binding.workspace,
        true,
    )?;
    absent(data, &sibling)?;
    consent.point(
        #[cfg(test)]
        observe,
        "after-move",
    )?;
    let final_path = Path::new(&parents.workspace_path);
    let final_prepared = || {
        before()?;
        absent(data, &sibling)?;
        held.current(account, WORKSPACE, &entries)?;
        require(MaterialOriginals::read(account, &held.workspace, false)? == originals)
    };
    final_prepared()?;
    consent.point(
        #[cfg(test)]
        observe,
        "before-parent-sync",
    )?;
    final_prepared()?;
    data.sync_all()?;
    consent.point(
        #[cfg(test)]
        observe,
        "after-parent-sync",
    )?;
    final_prepared()?;
    {
        let owner = held.owner(account, final_path, false, &final_prepared);
        original_export::check_ordinary_origin(&owner, ExportUse::Existing)?;
    }
    final_prepared()?;
    publication.publish(&originals.evidence())?;
    // During this final append the prior bytes change, but physical originals,
    // the move and independent Materials records continue to be revalidated.
    let final_phase = |name: &str| {
        consent.point(
            #[cfg(test)]
            observe,
            name,
        )?;
        before()?;
        held.objects.current(parents)?;
        entries.settled()?;
        current_leaf(
            data,
            WORKSPACE,
            &held.workspace,
            &held.binding.workspace,
            true,
        )?;
        absent(data, &sibling)?;
        require(
            read_bytes(
                &held.objects.control,
                ORIGIN,
                &held.binding.origin,
                MAX_ORIGIN,
            )? == held.origin_bytes,
        )?;
        require(MaterialOriginals::read(account, &held.workspace, false)? == originals)
    };
    append_pair(
        &held.objects,
        (&held.chain, &held.terminal),
        &publication,
        "published",
        &final_phase,
    )?;
    held.chain = publication.chain;
    held.terminal = publication.terminal;
    let verified = held.read_full(account, &originals)?;
    require(verified.lifecycle == ordinary_records::Lifecycle::Published)?;
    parents.continuity.observe(&held.objects.chain, true)?;
    parents.continuity.observe(&held.objects.terminal, true)?;
    consent.point(
        #[cfg(test)]
        observe,
        "before-release",
    )?;
    before()?;
    held.current(account, WORKSPACE, &entries)?;
    require(MaterialOriginals::read(account, &held.workspace, false)? == originals)?;
    let (origin_bytes, chain, terminal) = (
        held.origin_bytes.clone(),
        held.chain.clone(),
        held.terminal.clone(),
    );
    let binding = release(held, data_lock, config_lock, Some(home_lock))?;
    consent.point(
        #[cfg(test)]
        observe,
        "after-release",
    )?;
    after_release(
        account,
        &binding,
        (&origin_bytes, &chain, &terminal),
        &sibling,
        &originals,
        &verified,
    )?;
    configuration.settled()?;
    entries.settled()?;
    movement.current()?;
    consent.current()
}

#[cfg(test)]
fn verify_existing(
    account: &Account,
    observe: &dyn Fn(&str) -> Result<(), Unconfirmed>,
) -> Result<(), Unconfirmed> {
    operate_existing(account, false, |_| (), observe)
}

/// The exact final account publication is independently reopened before an
/// ordinary operation. No proposed path, retained creator, or setup authority
/// can substitute for the original account records.
pub(crate) fn with_published_materials<T>(
    root: &Path,
    writable: bool,
    action: impl FnOnce(&MaterialsOwner<'_>) -> T,
) -> Result<T, Unconfirmed> {
    let account = Account::open_paths(Uuid::nil())?;
    require(root.as_os_str() == Path::new(&account.parents.workspace_path).as_os_str())?;
    operate_existing(
        &account,
        writable,
        action,
        #[cfg(test)]
        &|_| Ok(()),
    )
}

fn operate_existing<T>(
    account: &Account,
    writable: bool,
    action: impl FnOnce(&MaterialsOwner<'_>) -> T,
    #[cfg(test)] observe: &dyn Fn(&str) -> Result<(), Unconfirmed>,
) -> Result<T, Unconfirmed> {
    let parents = &account.parents;
    let config = parents.config.path.last();
    let data = parents.data.path.last();
    let data_names = Names::new(data, Some(vec![WORKSPACE.to_bytes().into()]))?;
    let configuration = Names::new(config, Some(control_names()))?;
    let config_lock = lock_parent(&parents.config, writable)?;
    let data_lock = lock_parent(&parents.data, writable)?;
    let before = || {
        parents_held(account, &config_lock, &data_lock)?;
        configuration.settled()
    };
    let (objects, entries) = open_objects(account, false, &configuration, &before)?;
    exact_names(&objects.control, &[CHAIN, TERMINAL, ORIGIN])?;
    let origin = open_child(&objects.control, ORIGIN, libc::O_RDONLY)?;
    let origin_witness = ObjectWitness::original(&origin, false)?;
    parents.continuity.observe(&origin, true)?;
    let origin_bytes = read_bytes(&objects.control, ORIGIN, &origin_witness, MAX_ORIGIN)?;
    let former = CString::new(ordinary_records::Publication::recorded_preparation_name(
        &origin_bytes,
    )?)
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
    let (chain, terminal) = logs(&objects)?;
    // Materials witnesses and canonical record bytes come from the actual
    // independent held files before a published workspace owner is formed.
    let materials = MaterialOriginals::read(account, &workspace, false)?;
    let verified = ordinary_records::Publication::verify(
        &objects.identities(parents),
        &origin_bytes,
        &chain,
        &terminal,
        &workspace_witness,
        &origin_witness,
        &materials.evidence(),
    )?;
    require(matches!(
        verified.lifecycle,
        ordinary_records::Lifecycle::Published | ordinary_records::Lifecycle::SetupSettled(..)
    ))?;
    let held = HeldRecords {
        objects,
        origin,
        workspace,
        binding: verified.binding.clone(),
        origin_bytes,
        chain,
        terminal,
    };
    let current = || {
        before()?;
        data_names.settled()?;
        absent(data, &former)?;
        held.current(account, WORKSPACE, &entries)?;
        require(MaterialOriginals::read(account, &held.workspace, false)? == materials)?;
        let read = held.read_full(account, &materials)?;
        require(read.endpoint == verified.endpoint && read.lifecycle == verified.lifecycle)
    };
    current()?;
    let owner = held.owner(
        account,
        Path::new(&parents.workspace_path),
        writable,
        &current,
    );
    let purpose = if writable {
        ExportUse::NewSave
    } else {
        ExportUse::Existing
    };
    original_export::check_ordinary_origin(&owner, purpose)?;
    let outcome = action(&owner);
    owner.recheck()?;
    #[cfg(test)]
    observe("before-release")?;
    current()?;
    let (origin_bytes, chain, terminal) = (
        held.origin_bytes.clone(),
        held.chain.clone(),
        held.terminal.clone(),
    );
    let binding = release(held, data_lock, config_lock, None)?;
    #[cfg(test)]
    observe("after-release")?;
    after_release(
        account,
        &binding,
        (&origin_bytes, &chain, &terminal),
        &former,
        &materials,
        &verified,
    )?;
    configuration.settled()?;
    data_names.settled()?;
    entries.settled()?;
    account.current()?;
    Ok(outcome)
}

#[cfg(test)]
pub(crate) fn require_disposable_publication_account() -> Result<(), Unconfirmed> {
    disposable_account().map(|_| ())
}

#[cfg(test)]
pub(super) const NATIVE_PREPARED: &str = "native-preparation-reviewed";

#[cfg(test)]
fn exercise_native_choice(
    mode: &str,
    observe: &dyn Fn(&str) -> Result<(), Unconfirmed>,
) -> Result<(), Unconfirmed> {
    let (_, config, data) = resolve_locations()?;
    let base = config.parent().ok_or(Unconfirmed)?;
    // The test actor receives only its real XDG routes. Both names and the
    // exact three missing components are independently expected before it
    // calls the unexposed real preparation API.
    require(base.parent() == data.parent() && !base.exists() && !data.exists())?;
    let mut expected = vec![base.to_owned(), config.clone(), data.clone()];
    expected.sort();
    let prepared = PreparedWorkspace::prepare()?;
    require(
        prepared.configuration_path() == config
            && prepared.workspace_path() == data.join("com.ejupilabs.kareero")
            && prepared.missing_directories() == expected.as_slice()
            && prepared.remaining_review_time().is_some()
            && !base.exists()
            && !data.exists(),
    )?;
    observe(NATIVE_PREPARED)?;
    if mode == "native-decline" {
        drop(prepared);
        return Err(Unconfirmed);
    }
    prepared.confirm()
}

#[cfg(test)]
pub(super) fn ready_gate(mode: &str) -> Result<(), Unconfirmed> {
    require(matches!(
        mode,
        "publish" | "verify" | "decline" | "expired" | "native-decline" | "native-confirm"
    ))?;
    disposable_account().map(|_| ())
}

#[cfg(test)]
pub(super) fn exercise(
    mode: &str,
    observe: &dyn Fn(&str) -> Result<(), Unconfirmed>,
) -> Result<(), Unconfirmed> {
    ready_gate(mode)?;
    if matches!(mode, "native-decline" | "native-confirm") {
        return exercise_native_choice(mode, observe);
    }
    let operation = Uuid::new_v4();
    let account = Account::open(operation)?;
    if mode == "verify" {
        return verify_existing(&account, observe);
    }
    account.preflight()?;
    if mode == "decline" {
        return Err(Unconfirmed);
    }
    let issued = if mode == "expired" {
        Instant::now()
            .checked_sub(Duration::from_secs(301))
            .ok_or(Unconfirmed)?
    } else {
        Instant::now()
    };
    let consent = Consent {
        account: &account,
        issued,
        pid: std::process::id(),
        operation,
        withdrawn: Cell::new(false),
        used: Cell::new(false),
    };
    consent.current()?;
    publish(&account, &consent, observe)
}

#[test]
fn kernel_keeps_the_existing_directory_even_if_it_is_empty() {
    use std::{env, fs, os::unix::fs::MetadataExt};
    let base = env::var_os("KAREERO_TEST_OWNER_DIRECTORY")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    let account = tempfile::Builder::new()
        .prefix("catalogue-winner-")
        .tempdir_in(base)
        .unwrap();
    let data = File::open(account.path()).unwrap();
    let sibling = account.path().join("prepared");
    let destination = account.path().join("com.ejupilabs.kareero");
    fs::create_dir(&sibling).unwrap();
    let earlier = fs::metadata(&sibling).unwrap().ino();
    assert!(!destination.try_exists().unwrap());
    // The competing directory appears after the last absence observation.
    fs::create_dir(&destination).unwrap();
    let winner = fs::metadata(&destination).unwrap().ino();
    assert_ne!(earlier, winner);
    assert!(rename(&data, c"prepared", WORKSPACE).is_err());
    assert_eq!(fs::metadata(&destination).unwrap().ino(), winner);
    assert_eq!(fs::metadata(&sibling).unwrap().ino(), earlier);
    assert!(fs::read_dir(&destination).unwrap().next().is_none());
    fs::write(destination.join("earlier"), b"keep").unwrap();
    assert!(rename(&data, c"prepared", WORKSPACE).is_err());
    assert_eq!(fs::read(destination.join("earlier")).unwrap(), b"keep");
    assert_eq!(fs::metadata(&destination).unwrap().ino(), winner);
    assert_eq!(fs::metadata(sibling).unwrap().ino(), earlier);
}
