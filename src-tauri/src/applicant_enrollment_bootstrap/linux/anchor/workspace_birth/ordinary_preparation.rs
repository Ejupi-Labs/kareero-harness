//! Passive account path review and one-use native consent for ordinary publication.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(in super::super) fn planned_directories(
    home: &Path,
    config: &Path,
    data: &Path,
) -> Result<Vec<PathBuf>, Unconfirmed> {
    require(
        config != home && data != home && !config.starts_with(data) && !data.starts_with(config),
    )?;
    let mut directories = BTreeSet::new();
    for target in [config, data] {
        let mut current = PathBuf::new();
        for component in target
            .strip_prefix(home)
            .map_err(|_| Unconfirmed)?
            .components()
        {
            let Component::Normal(name) = component else {
                return Err(Unconfirmed);
            };
            current.push(name);
            directories.insert(current.clone());
        }
    }
    Ok(directories.into_iter().collect())
}

/// The ordinary destination and both dedicated configuration names are
/// independent of the later account publication. A transient competitor
/// invalidates this proposal, even when the name is absent again.
pub(in super::super) struct MissingNames {
    queue: RefCell<continuity::EventQueue>,
    watch: i32,
    data: bool,
    lost: Cell<bool>,
}

impl MissingNames {
    fn new(parent: &File, data: bool) -> Result<Self, Unconfirmed> {
        let queue = continuity::EventQueue::open()?;
        let watch = queue.watch(parent, NAME_EVENTS)?;
        Ok(Self {
            queue: RefCell::new(queue),
            watch,
            data,
            lost: Cell::new(false),
        })
    }

    pub(in super::super) fn data(parent: &File) -> Result<Self, Unconfirmed> {
        Self::new(parent, true)
    }
    pub(in super::super) fn configuration(parent: &File) -> Result<Self, Unconfirmed> {
        Self::new(parent, false)
    }

    pub(in super::super) fn current(&self) -> Result<(), Unconfirmed> {
        require(!self.lost.get())?;
        let outcome = self.queue.borrow_mut().drain_native(|wd, _, _, name| {
            require(wd == self.watch)?;
            let relevant = if self.data {
                name == WORKSPACE.to_bytes()
                    || (name.starts_with(b".kareero-cv-") && name.ends_with(b".pending"))
            } else {
                name == CONTROL.to_bytes() || name == MATERIALS_CONTROL.to_bytes()
            };
            require(!relevant)
        });
        if outcome.is_err() {
            self.lost.set(true);
        }
        outcome
    }
}

struct Directory {
    name: CString,
    original: Option<(File, ObjectWitness)>,
    edge: Option<Names>,
}

struct Routes {
    home_path: PathBuf,
    configuration: PathBuf,
    data: PathBuf,
    home: HeldPath,
    home_witness: ObjectWitness,
    directories: BTreeMap<PathBuf, Directory>,
    configuration_names: Option<MissingNames>,
    data_names: Option<MissingNames>,
}

impl Routes {
    fn open(
        home_path: PathBuf,
        configuration: PathBuf,
        data: PathBuf,
        continuity: &OriginalContinuity,
    ) -> Result<Self, Unconfirmed> {
        let home = HeldPath::account_home(&home_path)?;
        for file in &home.directories {
            continuity.observe(file, false)?;
        }
        let home_witness = ObjectWitness::original(home.last(), true)?;
        let planned = planned_directories(&home_path, &configuration, &data)?;
        let mut routes = Self {
            home_path,
            configuration,
            data,
            home,
            home_witness,
            directories: BTreeMap::new(),
            configuration_names: None,
            data_names: None,
        };
        for relative in planned {
            let name = CString::new(relative.file_name().ok_or(Unconfirmed)?.as_bytes())
                .map_err(|_| Unconfirmed)?;
            let mut directory = Directory {
                name,
                original: None,
                edge: None,
            };
            if let Some(parent) = routes.parent_file(&relative)? {
                directory.edge = Some(Names::new(
                    parent,
                    Some(vec![directory.name.to_bytes().into()]),
                )?);
                match open_child(parent, &directory.name, DIRECTORY) {
                    Ok(file) => {
                        let original = ObjectWitness::original(&file, true)?;
                        continuity.observe(&file, false)?;
                        current_leaf(parent, &directory.name, &file, &original, true)?;
                        require(!routes.witness_used(&original))?;
                        directory.original = Some((file, original));
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        absent(parent, &directory.name)?
                    }
                    Err(_) => return Err(Unconfirmed),
                }
                directory.edge.as_ref().ok_or(Unconfirmed)?.settled()?;
            }
            routes.directories.insert(relative, directory);
        }
        routes.watch_destination_names()?;
        routes.current()?;
        Ok(routes)
    }

    fn parent_file(&self, relative: &Path) -> Result<Option<&File>, Unconfirmed> {
        let parent = relative.parent().ok_or(Unconfirmed)?;
        if parent.as_os_str().is_empty() {
            return Ok(Some(self.home.last()));
        }
        Ok(self
            .directories
            .get(parent)
            .ok_or(Unconfirmed)?
            .original
            .as_ref()
            .map(|(file, _)| file))
    }

    fn target_file(&self, target: &Path) -> Result<Option<&File>, Unconfirmed> {
        let relative = target
            .strip_prefix(&self.home_path)
            .map_err(|_| Unconfirmed)?;
        Ok(self
            .directories
            .get(relative)
            .ok_or(Unconfirmed)?
            .original
            .as_ref()
            .map(|(file, _)| file))
    }

    fn existing_prefix(&self, target: &Path) -> Result<(PathBuf, &File), Unconfirmed> {
        let mut relative = target
            .strip_prefix(&self.home_path)
            .map_err(|_| Unconfirmed)?;
        while !relative.as_os_str().is_empty() {
            let entry = self.directories.get(relative).ok_or(Unconfirmed)?;
            if let Some((file, _)) = &entry.original {
                return Ok((relative.to_owned(), file));
            }
            relative = relative.parent().ok_or(Unconfirmed)?;
        }
        Ok((PathBuf::new(), self.home.last()))
    }

    fn witness_used(&self, original: &ObjectWitness) -> bool {
        original == &self.home_witness
            || self.directories.values().any(|entry| {
                entry
                    .original
                    .as_ref()
                    .is_some_and(|(_, witness)| witness == original)
            })
    }

    fn watch_destination_names(&mut self) -> Result<(), Unconfirmed> {
        if self.configuration_names.is_none() {
            if let Some(directory) = self.target_file(&self.configuration)? {
                self.configuration_names = Some(MissingNames::configuration(directory)?);
            }
        }
        if self.data_names.is_none() {
            if let Some(directory) = self.target_file(&self.data)? {
                self.data_names = Some(MissingNames::data(directory)?);
            }
        }
        Ok(())
    }

    fn current(&self) -> Result<(), Unconfirmed> {
        self.home.recheck()?;
        require(ObjectWitness::original(self.home.last(), true)? == self.home_witness)?;
        for (relative, entry) in &self.directories {
            if let Some(edge) = &entry.edge {
                edge.settled()?;
            }
            let parent = self.parent_file(relative)?;
            match (&entry.original, parent) {
                (Some((file, witness)), Some(parent)) => {
                    current_leaf(parent, &entry.name, file, witness, true)?
                }
                (None, Some(parent)) if entry.edge.is_some() => absent(parent, &entry.name)?,
                (None, None) => (),
                _ => return Err(Unconfirmed),
            }
        }
        let (config_prefix, config) = self.existing_prefix(&self.configuration)?;
        let (data_prefix, data) = self.existing_prefix(&self.data)?;
        if !config_prefix.starts_with(&data_prefix) && !data_prefix.starts_with(&config_prefix) {
            require(!contains(config, data)? && !contains(data, config)?)?;
        }
        if let Some(watch) = &self.configuration_names {
            watch.current()?;
            let config = self.target_file(&self.configuration)?.ok_or(Unconfirmed)?;
            absent(config, CONTROL)?;
            absent(config, MATERIALS_CONTROL)?;
            watch.current()?;
        }
        if let Some(watch) = &self.data_names {
            watch.current()?;
            let data = self.target_file(&self.data)?.ok_or(Unconfirmed)?;
            absent(data, WORKSPACE)?;
            no_pending(data)?;
            watch.current()?;
        }
        Ok(())
    }

    fn missing(&self) -> Vec<PathBuf> {
        self.directories
            .iter()
            .filter(|(_, entry)| entry.original.is_none())
            .map(|(relative, _)| self.home_path.join(relative))
            .collect()
    }

    fn create(
        &mut self,
        relative: &Path,
        continuity: &OriginalContinuity,
        current: &dyn Fn() -> Result<(), Unconfirmed>,
    ) -> Result<(), Unconfirmed> {
        current()?;
        self.current()?;
        let name = self
            .directories
            .get(relative)
            .ok_or(Unconfirmed)?
            .name
            .clone();
        let parent = self
            .parent_file(relative)?
            .ok_or(Unconfirmed)?
            .try_clone()?;
        let entry = self.directories.get_mut(relative).ok_or(Unconfirmed)?;
        require(entry.original.is_none())?;
        if entry.edge.is_none() {
            entry.edge = Some(Names::new(&parent, Some(vec![name.to_bytes().into()]))?);
        }
        let edge = entry.edge.as_ref().ok_or(Unconfirmed)?;
        absent(&parent, &name)?;
        edge.allow(libc::IN_CREATE | libc::IN_ISDIR, &name)?;
        current()?;
        let created = mkdir(&parent, &name)?;
        let original = ObjectWitness::original(&created, true)?;
        let held = created.try_clone()?;
        continuity.observe(&held, false)?;
        current_leaf(&parent, &name, &held, &original, true)?;
        edge.settled()?;
        require(!self.witness_used(&original))?;
        self.directories
            .get_mut(relative)
            .ok_or(Unconfirmed)?
            .original = Some((held, original));
        // Account for newly reachable missing names before relying on their absence.
        let children: Vec<_> = self
            .directories
            .keys()
            .filter(|path| path.parent() == Some(relative))
            .cloned()
            .collect();
        for child in children {
            let directory = self.directories.get(&child).ok_or(Unconfirmed)?;
            require(directory.original.is_none() && directory.edge.is_none())?;
            let parent = self.parent_file(&child)?.ok_or(Unconfirmed)?;
            let edge = Names::new(parent, Some(vec![directory.name.to_bytes().into()]))?;
            absent(parent, &directory.name)?;
            edge.settled()?;
            self.directories.get_mut(&child).ok_or(Unconfirmed)?.edge = Some(edge);
        }
        self.watch_destination_names()?;
        current()?;
        self.current()?;
        created.sync_all()?;
        current()?;
        self.current()?;
        parent.sync_all()?;
        current()?;
        self.current()?;
        checked_close(created)?;
        checked_close(parent)?;
        current()?;
        self.current()
    }

    fn held_path(&self, target: &Path) -> Result<HeldPath, Unconfirmed> {
        let mut held = clone_path(&self.home)?;
        let mut prefix = PathBuf::new();
        for component in target
            .strip_prefix(&self.home_path)
            .map_err(|_| Unconfirmed)?
            .components()
        {
            let Component::Normal(name) = component else {
                return Err(Unconfirmed);
            };
            prefix.push(name);
            let entry = self.directories.get(&prefix).ok_or(Unconfirmed)?;
            let (file, _) = entry.original.as_ref().ok_or(Unconfirmed)?;
            held.push(entry.name.clone(), file.try_clone()?);
        }
        held.recheck()?;
        Ok(held)
    }
}

fn clone_path(original: &HeldPath) -> Result<HeldPath, Unconfirmed> {
    Ok(HeldPath {
        directories: original
            .directories
            .iter()
            .map(File::try_clone)
            .collect::<io::Result<Vec<_>>>()?,
        edges: original.edges.clone(),
        private_from: original.private_from,
    })
}

static LIVE_CHOICE: AtomicBool = AtomicBool::new(false);
struct LiveChoice;
impl LiveChoice {
    fn acquire() -> Result<Self, Unconfirmed> {
        LIVE_CHOICE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self)
            .map_err(|_| Unconfirmed)
    }
}
impl Drop for LiveChoice {
    fn drop(&mut self) {
        LIVE_CHOICE.store(false, Ordering::Release);
    }
}

/// The sole live native choice. It cannot be serialized, cloned, or used
/// twice. Dropping it declines the choice without modifying any route.
pub(crate) struct PreparedWorkspace {
    _choice: LiveChoice,
    routes: Routes,
    continuity: OriginalContinuity,
    missing: Vec<PathBuf>,
    workspace: PathBuf,
    issued: Instant,
    uid: u32,
    pid: u32,
    image: ImageIdentity,
    operation: Uuid,
}

impl PreparedWorkspace {
    pub(crate) fn prepare() -> Result<Self, Unconfirmed> {
        let choice = LiveChoice::acquire()?;
        let uid = account_uid()?;
        let pid = std::process::id();
        let image = ImageIdentity::current()?;
        let issued = Instant::now();
        let (home, configuration, data) = resolve_locations()?;
        let continuity = OriginalContinuity::new()?;
        let routes = Routes::open(home, configuration, data.clone(), &continuity)?;
        let missing = routes.missing();
        let prepared = Self {
            _choice: choice,
            routes,
            continuity,
            missing,
            workspace: data.join("com.ejupilabs.kareero"),
            issued,
            uid,
            pid,
            image,
            operation: Uuid::new_v4(),
        };
        prepared.current()?;
        Ok(prepared)
    }

    pub(crate) fn configuration_path(&self) -> &Path {
        &self.routes.configuration
    }
    pub(crate) fn workspace_path(&self) -> &Path {
        &self.workspace
    }
    pub(crate) fn missing_directories(&self) -> &[PathBuf] {
        &self.missing
    }

    pub(crate) fn remaining_review_time(&self) -> Option<Duration> {
        self.current().ok()?;
        Duration::from_secs(300)
            .checked_sub(self.issued.elapsed())
            .filter(|remaining| !remaining.is_zero())
    }

    fn current(&self) -> Result<(), Unconfirmed> {
        require(
            self.pid == std::process::id()
                && self.uid == account_uid()?
                && self.image == ImageIdentity::current()?
                && self.issued.elapsed() < Duration::from_secs(300)
                && self.continuity.current(),
        )?;
        require(
            resolve_locations()?
                == (
                    self.routes.home_path.clone(),
                    self.routes.configuration.clone(),
                    self.routes.data.clone(),
                ),
        )?;
        self.routes.current()
    }

    pub(crate) fn confirm(mut self) -> Result<(), Unconfirmed> {
        self.current()?;
        let home_lock = lock(
            open_child(self.routes.home.last(), c".", DIRECTORY)?,
            true,
            true,
        )?;
        require(ObjectWitness::original(&home_lock, true)? == self.routes.home_witness)?;
        self.current()?;
        // Keep this one home lock across both parent routes and publication.
        let locations = (
            self.routes.home_path.clone(),
            self.routes.configuration.clone(),
            self.routes.data.clone(),
        );
        let home_witness = self.routes.home_witness.clone();
        let (pid, uid, image, issued, continuity) = (
            self.pid,
            self.uid,
            &self.image,
            self.issued,
            &self.continuity,
        );
        for absolute in &self.missing {
            let relative = absolute
                .strip_prefix(&locations.0)
                .map_err(|_| Unconfirmed)?
                .to_owned();
            let current = || {
                require(
                    pid == std::process::id()
                        && uid == account_uid()?
                        && *image == ImageIdentity::current()?
                        && issued.elapsed() < Duration::from_secs(300)
                        && continuity.current()
                        && ObjectWitness::original(&home_lock, true)? == home_witness,
                )?;
                require(resolve_locations()? == locations)
            };
            self.routes.create(&relative, continuity, &current)?;
        }
        self.current()?;
        require(self.routes.missing().is_empty())?;
        let config_path = self.routes.held_path(&self.routes.configuration)?;
        let data_path = self.routes.held_path(&self.routes.data)?;
        let config = Parent {
            original: ObjectWitness::original(config_path.last(), true)?,
            path: config_path,
        };
        let data = Parent {
            original: ObjectWitness::original(data_path.last(), true)?,
            path: data_path,
        };
        require(
            config.original != data.original
                && !contains(config.path.last(), data.path.last())?
                && !contains(data.path.last(), config.path.last())?,
        )?;
        let account = Account {
            parents: Parents {
                scope: self.operation,
                home: self.routes.home_path.clone(),
                config,
                data,
                continuity: self.continuity,
                workspace_path: self.workspace.to_str().ok_or(Unconfirmed)?.to_owned(),
            },
            home: clone_path(&self.routes.home)?,
            home_witness: self.routes.home_witness.clone(),
            config_path: self.routes.configuration.clone(),
            data_path: self.routes.data.clone(),
            uid: self.uid,
            image: self.image,
            #[cfg(test)]
            disposable: false,
        };
        let consent = Consent {
            account: &account,
            issued: self.issued,
            pid: self.pid,
            operation: self.operation,
            #[cfg(test)]
            withdrawn: Cell::new(false),
            used: Cell::new(false),
        };
        publish_with_home_lock(
            &account,
            &consent,
            home_lock,
            &|| self.routes.current(),
            #[cfg(test)]
            &|_| Ok(()),
        )
    }
}

#[cfg(test)]
mod native_controls {
    use super::*;

    #[test]
    fn live_choice_is_unique_and_drop_retires_only_that_choice() {
        let first = LiveChoice::acquire().unwrap();
        assert!(LiveChoice::acquire().is_err());
        drop(first);
        assert!(LiveChoice::acquire().is_ok());
    }

    #[test]
    #[ignore = "Requires the separately admitted disposable ordinary publication account"]
    fn disposable_parent_review_decline_creation_and_competing_names() {
        // Never allow this synthetic native control to operate on an ordinary
        // developer account. The same independently owned marker gates the
        // existing disposable publisher.
        disposable_account().unwrap();
        let home = system_home().unwrap();
        let specimen = format!(".kareero-parent-review-{}", Uuid::new_v4());
        let prefix = home.join(&specimen);
        let configuration = prefix.join("shared/config/com.ejupilabs.kareero");
        let data = prefix.join("shared/data");
        let continuity = OriginalContinuity::new().unwrap();
        let routes = Routes::open(
            home.clone(),
            configuration.clone(),
            data.clone(),
            &continuity,
        )
        .unwrap();
        assert_eq!(routes.missing().len(), 5);
        assert!(!prefix.exists());
        drop(routes);
        assert!(!prefix.exists());
        let continuity = OriginalContinuity::new().unwrap();
        let mut routes = Routes::open(
            home.clone(),
            configuration.clone(),
            data.clone(),
            &continuity,
        )
        .unwrap();
        let home_lock = lock(
            open_child(routes.home.last(), c".", DIRECTORY).unwrap(),
            true,
            true,
        )
        .unwrap();
        let missing = routes.missing();
        for path in missing {
            let relative = path.strip_prefix(&home).unwrap();
            routes
                .create(relative, &continuity, &|| require(continuity.current()))
                .unwrap();
        }
        assert!(routes.missing().is_empty());
        assert!(configuration.is_dir() && data.is_dir());
        routes.current().unwrap();
        assert!(std::fs::read_dir(&configuration).unwrap().next().is_none());
        assert!(std::fs::read_dir(&data).unwrap().next().is_none());
        checked_close(home_lock).unwrap();
        // Turning a reviewed absence into a competing creation and restoring
        // the name cannot revive the proposal.
        let directory = routes.target_file(&data).unwrap().unwrap();
        let other = mkdir(directory, WORKSPACE).unwrap();
        checked_close(other).unwrap();
        assert_eq!(
            unsafe {
                libc::unlinkat(
                    directory.as_raw_fd(),
                    WORKSPACE.as_ptr(),
                    libc::AT_REMOVEDIR,
                )
            },
            0
        );
        assert!(routes.current().is_err());
    }

    #[test]
    #[ignore = "Requires the separately admitted disposable ordinary publication account"]
    fn disposable_parent_review_preserves_residue_after_withdrawal() {
        disposable_account().unwrap();
        let home = system_home().unwrap();
        let specimen = format!(".kareero-parent-review-{}", Uuid::new_v4());
        let prefix = home.join(&specimen);
        let configuration = prefix.join("configuration");
        let data = prefix.join("data");
        let continuity = OriginalContinuity::new().unwrap();
        let mut routes = Routes::open(home.clone(), configuration, data, &continuity).unwrap();
        let home_lock = lock(
            open_child(routes.home.last(), c".", DIRECTORY).unwrap(),
            true,
            true,
        )
        .unwrap();
        let calls = Cell::new(0);
        let current = || {
            calls.set(calls.get() + 1);
            require(calls.get() < 3 && continuity.current())
        };
        assert!(
            routes
                .create(Path::new(&specimen), &continuity, &current)
                .is_err()
        );
        assert!(prefix.is_dir());
        assert!(std::fs::read_dir(prefix).unwrap().next().is_none());
        checked_close(home_lock).unwrap();
    }
}
