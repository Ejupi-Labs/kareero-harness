//! Device opt-in, OS registration, and the admission gate for a managed worker.

use kareero_setup::{InstalledWorker, bounded, digest, simple};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::ErrorKind,
    path::{Path, PathBuf},
};

mod bootstrap;
#[cfg(test)]
mod launcher_timing_evidence;
#[cfg(any(test, windows))]
mod powershell_wait;
#[cfg(any(test, windows))]
mod scheduler_progress;
#[cfg(windows)]
pub mod windows;
pub use bootstrap::{BootstrapFailure, BootstrapStage, from_task_result};

const CONTROL: &str = "campaign-launcher-control.lock";
const STATE: &str = "campaign-launcher.json";
const LEASE: &str = "campaign-launcher-worker.lock";
const ACTIVITY: &str = "campaign-launcher-activity.json";

pub const WORKER_ARGUMENT: &str = "--campaign-sign-in-worker";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    InvalidRequest,
    InstallationUnavailable,
    StaleReview,
    StaleRevision,
    ForeignRegistration,
    SchedulerUnavailable,
    StoreUnavailable,
    Busy,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Registration {
    pub worker: InstalledWorker,
    pub poll_seconds: u8,
    pub marker: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistrationState {
    Missing,
    Owned,
    OwnedDisabled,
    Foreign,
    Unavailable,
}

pub trait Scheduler {
    fn observe(&self, expected: Option<&Registration>) -> Result<RegistrationState>;
    fn observation(
        &self,
        expected: Option<&Registration>,
    ) -> std::result::Result<(RegistrationState, Option<BootstrapFailure>), BootstrapStage> {
        self.observe(expected)
            .map(|state| (state, None))
            .map_err(|_| BootstrapStage::SchedulerUnavailable)
    }
    fn observe_for_entry(
        &self,
        expected: &Registration,
    ) -> std::result::Result<RegistrationState, BootstrapStage> {
        self.observation(Some(expected)).map(|(state, _)| state)
    }
    fn create(&self, desired: &Registration) -> Result<()>;
    fn remove(&self, expected: &Registration) -> Result<()>;
    fn start(&self, expected: &Registration) -> Result<()>;
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    #[default]
    Disabled,
    Preparing,
    Enabled,
    Paused,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct State {
    revision: u64,
    intent: Intent,
    registration: Option<Registration>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Completed,
    Partial,
    Unavailable,
    Rejected,
    InvalidResponse,
    Uncertain,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Activity {
    pub last_start: Option<i64>,
    pub last_stop: Option<i64>,
    pub last_execution: Option<Execution>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Execution {
    pub at: i64,
    pub outcome: Outcome,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub revision: u64,
    pub intent: Intent,
    pub registration: RegistrationState,
    pub configured: bool,
    pub installed_release_current: bool,
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_worker_failure: Option<BootstrapFailure>,
    pub activity: Activity,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub expected_revision: u64,
    pub review_digest: String,
    pub installed_revision: String,
    pub poll_seconds: u8,
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Command {
    Status {
        version: u8,
    },
    Review {
        version: u8,
        poll_seconds: u8,
    },
    Enable {
        version: u8,
        poll_seconds: u8,
        expected_revision: u64,
        review_digest: String,
    },
    Stop {
        version: u8,
        expected_revision: u64,
    },
    Start {
        version: u8,
        expected_revision: u64,
    },
    Disable {
        version: u8,
        expected_revision: u64,
    },
}

impl Command {
    fn version(&self) -> u8 {
        match self {
            Self::Status { version }
            | Self::Review { version, .. }
            | Self::Enable { version, .. }
            | Self::Stop { version, .. }
            | Self::Start { version, .. }
            | Self::Disable { version, .. } => *version,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Reply {
    State { version: u8, launcher: Status },
    Reviewed { version: u8, review: Review },
}

/// Shared input for the installed CLI and desktop control. Installation evidence
/// comes from the caller's native resolver, never from the serialized request.
pub fn execute(
    root: &Path,
    os: &impl Scheduler,
    command: Command,
    installed: impl FnOnce() -> Result<InstalledWorker>,
    is_current: impl Fn(&InstalledWorker) -> bool,
) -> Result<Reply> {
    if command.version() != 1 {
        return Err(Error::InvalidRequest);
    }
    match command {
        Command::Status { .. } => (),
        Command::Review { poll_seconds, .. } => {
            return Ok(Reply::Reviewed {
                version: 1,
                review: review(root, &installed()?, poll_seconds)?,
            });
        }
        Command::Enable {
            expected_revision,
            review_digest,
            poll_seconds,
            ..
        } => {
            enable(
                root,
                os,
                installed()?,
                expected_revision,
                &review_digest,
                poll_seconds,
            )?;
        }
        Command::Stop {
            expected_revision, ..
        } => stop(root, expected_revision)?,
        Command::Start {
            expected_revision, ..
        } => start(root, os, expected_revision, &is_current)?,
        Command::Disable {
            expected_revision, ..
        } => disable(root, os, expected_revision)?,
    }
    Ok(Reply::State {
        version: 1,
        launcher: status(root, os, is_current)?,
    })
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Error::StoreUnavailable),
    }
}

fn state_file<T: DeserializeOwned + Default>(root: &Path, leaf: &str) -> Result<T> {
    let path = root.join(leaf);
    if !exists(&path)? {
        return Ok(T::default());
    }
    let bytes = bounded(&path, 12 * 1024).map_err(|_| Error::StoreUnavailable)?;
    serde_json::from_slice(&bytes).map_err(|_| Error::StoreUnavailable)
}

fn save(root: &Path, leaf: &str, value: &impl Serialize) -> Result<()> {
    let mut temporary = tempfile::Builder::new()
        .prefix(".launcher-")
        .tempfile_in(root)
        .map_err(|_| Error::StoreUnavailable)?;
    serde_json::to_writer(&mut temporary, value).map_err(|_| Error::StoreUnavailable)?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|_| Error::StoreUnavailable)?;
    temporary
        .persist(root.join(leaf))
        .map_err(|_| Error::StoreUnavailable)?;
    Ok(())
}

fn lock(root: &Path, leaf: &str, create: bool) -> Result<File> {
    simple(root, true).map_err(|_| Error::StoreUnavailable)?;
    let path = root.join(leaf);
    if exists(&path)? {
        simple(&path, false).map_err(|_| Error::StoreUnavailable)?;
    }
    let handle = OpenOptions::new()
        .read(true)
        .write(true)
        .create(create)
        .truncate(false)
        .open(&path)
        .map_err(|_| Error::StoreUnavailable)?;
    handle.try_lock().map_err(|error| match error {
        TryLockError::WouldBlock => Error::Busy,
        TryLockError::Error(_) => Error::StoreUnavailable,
    })?;
    Ok(handle)
}

fn state(root: &Path) -> Result<State> {
    if exists(root)? {
        simple(root, true).map_err(|_| Error::StoreUnavailable)?;
    }
    state_file(root, STATE)
}

pub fn status(
    root: &Path,
    os: &impl Scheduler,
    is_current: impl Fn(&InstalledWorker) -> bool,
) -> Result<Status> {
    let state = state(root)?;
    let (registration, last_worker_failure) = os
        .observation(state.registration.as_ref())
        .unwrap_or((RegistrationState::Unavailable, None));
    let running = running(root)?;
    let installed_release_current = state
        .registration
        .as_ref()
        .is_some_and(|registered| is_current(&registered.worker));
    Ok(Status {
        revision: state.revision,
        intent: state.intent,
        registration,
        configured: matches!(state.intent, Intent::Enabled | Intent::Paused)
            && registration == RegistrationState::Owned
            && installed_release_current,
        installed_release_current,
        running,
        last_worker_failure,
        activity: state_file(root, ACTIVITY)?,
    })
}

fn running(root: &Path) -> Result<bool> {
    if !exists(&root.join(LEASE))? {
        return Ok(false);
    }
    match lock(root, LEASE, false) {
        Ok(_) => Ok(false),
        Err(Error::Busy) => Ok(true),
        Err(error) => Err(error),
    }
}

fn review_for(state: &State, worker: &InstalledWorker, poll_seconds: u8) -> Result<Review> {
    if !(2..=60).contains(&poll_seconds) {
        return Err(Error::InvalidRequest);
    }
    let data = serde_json::to_vec(&("installed_worker", state.revision, worker, poll_seconds))
        .map_err(|_| Error::StoreUnavailable)?;
    Ok(Review {
        expected_revision: state.revision,
        review_digest: digest(&data),
        installed_revision: worker.revision.clone(),
        poll_seconds,
    })
}

pub fn review(root: &Path, worker: &InstalledWorker, poll_seconds: u8) -> Result<Review> {
    review_for(&state(root)?, worker, poll_seconds)
}

fn revise(root: &Path, state: &mut State, intent: Intent) -> Result<()> {
    state.revision = state
        .revision
        .checked_add(1)
        .ok_or(Error::StoreUnavailable)?;
    state.intent = intent;
    save(root, STATE, state)
}

fn expect_revision(state: &State, revision: u64) -> Result<()> {
    if state.revision != revision {
        return Err(Error::StaleRevision);
    }
    Ok(())
}

pub fn enable(
    root: &Path,
    os: &impl Scheduler,
    worker: InstalledWorker,
    expected: u64,
    digest: &str,
    poll_seconds: u8,
) -> Result<()> {
    if !exists(root)? {
        match fs::create_dir(root) {
            Ok(()) => (),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
            Err(_) => return Err(Error::StoreUnavailable),
        }
    }
    let _control = lock(root, CONTROL, true)?;
    let mut current = state(root)?;
    expect_revision(&current, expected)?;
    if review_for(&current, &worker, poll_seconds)?.review_digest != digest {
        return Err(Error::StaleReview);
    }
    let observed = os.observe(current.registration.as_ref())?;
    let same = current.registration.as_ref().is_some_and(|registered| {
        registered.worker == worker && registered.poll_seconds == poll_seconds
    });
    match observed {
        RegistrationState::Foreign => return Err(Error::ForeignRegistration),
        RegistrationState::Unavailable => return Err(Error::SchedulerUnavailable),
        RegistrationState::Owned if same && current.intent == Intent::Enabled => return Ok(()),
        _ => (),
    }
    let replace = observed == RegistrationState::OwnedDisabled
        || observed == RegistrationState::Owned && !same;
    if replace {
        let prior = current
            .registration
            .clone()
            .ok_or(Error::StoreUnavailable)?;
        revise(root, &mut current, Intent::Preparing)?;
        os.remove(&prior)?;
    }
    if !same {
        current.registration = Some(Registration {
            worker,
            poll_seconds,
            marker: uuid::Uuid::new_v4().to_string(),
        });
    }
    revise(root, &mut current, Intent::Preparing)?;
    let registration = current
        .registration
        .as_ref()
        .ok_or(Error::StoreUnavailable)?;
    if observed != RegistrationState::Owned || replace {
        os.create(registration)?;
    }
    if os.observe(Some(registration))? != RegistrationState::Owned {
        return Err(Error::SchedulerUnavailable);
    }
    revise(root, &mut current, Intent::Enabled)
}

pub fn stop(root: &Path, expected: u64) -> Result<()> {
    let _control = lock(root, CONTROL, true)?;
    let mut current = state(root)?;
    expect_revision(&current, expected)?;
    if current.intent == Intent::Enabled {
        revise(root, &mut current, Intent::Paused)?;
    }
    Ok(())
}

pub fn disable(root: &Path, os: &impl Scheduler, expected: u64) -> Result<()> {
    let _control = lock(root, CONTROL, true)?;
    let mut current = state(root)?;
    expect_revision(&current, expected)?;
    if current.intent != Intent::Disabled {
        revise(root, &mut current, Intent::Disabled)?;
    }
    if let Some(registration) = current.registration.as_ref() {
        match os.observe(Some(registration))? {
            RegistrationState::Owned | RegistrationState::OwnedDisabled => {
                os.remove(registration)?
            }
            RegistrationState::Foreign => return Err(Error::ForeignRegistration),
            RegistrationState::Unavailable => return Err(Error::SchedulerUnavailable),
            RegistrationState::Missing => (),
        }
    }
    Ok(())
}

pub fn start(
    root: &Path,
    os: &impl Scheduler,
    expected: u64,
    is_current: impl FnOnce(&InstalledWorker) -> bool,
) -> Result<()> {
    let control = lock(root, CONTROL, true)?;
    let mut current = state(root)?;
    expect_revision(&current, expected)?;
    if !matches!(current.intent, Intent::Enabled | Intent::Paused) {
        return Err(Error::StaleReview);
    }
    let registration = current
        .registration
        .clone()
        .ok_or(Error::StoreUnavailable)?;
    if !is_current(&registration.worker) {
        return Err(Error::InstallationUnavailable);
    }
    match os.observe(Some(&registration))? {
        RegistrationState::Owned => (),
        RegistrationState::Foreign => return Err(Error::ForeignRegistration),
        _ => return Err(Error::SchedulerUnavailable),
    }
    if current.intent == Intent::Paused {
        if running(root)? {
            return Err(Error::Busy);
        }
        revise(root, &mut current, Intent::Enabled)?;
    }
    // The scheduler can enter the worker before acknowledging the start.
    // A concurrent stop is fenced by the worker's own entry and admission checks.
    drop(control);
    os.start(&registration)
}

pub struct ManagedWorker {
    root: PathBuf,
    _lease: File,
    registration: Registration,
    revision: u64,
}

pub fn enter(
    root: &Path,
    os: &impl Scheduler,
    worker: &InstalledWorker,
    at: i64,
) -> Result<ManagedWorker> {
    enter_with_outcome(root, os, worker, at).map_err(|(_, error)| error)
}

pub fn enter_with_outcome(
    root: &Path,
    os: &impl Scheduler,
    worker: &InstalledWorker,
    at: i64,
) -> std::result::Result<ManagedWorker, (BootstrapStage, Error)> {
    use BootstrapStage as Stage;
    let control = lock(root, CONTROL, false).map_err(|e| (Stage::ControlLock, e))?;
    let current = state(root).map_err(|e| (Stage::DeviceState, e))?;
    let registration = current
        .registration
        .ok_or((Stage::DeviceState, Error::StaleReview))?;
    if current.intent != Intent::Enabled || &registration.worker != worker {
        return Err((Stage::DeviceState, Error::StaleReview));
    }
    let revision = current.revision;
    drop(control);
    let observed = os.observe_for_entry(&registration);

    let _control = lock(root, CONTROL, false).map_err(|e| (Stage::ControlLock, e))?;
    let current = state(root).map_err(|e| (Stage::DeviceState, e))?;
    if current.revision != revision
        || current.intent != Intent::Enabled
        || current.registration.as_ref() != Some(&registration)
    {
        return Err((Stage::DeviceState, Error::StaleReview));
    }
    match observed.map_err(|stage| (stage, Error::SchedulerUnavailable))? {
        RegistrationState::Owned => (),
        RegistrationState::Foreign => {
            return Err((Stage::RegistrationForeign, Error::SchedulerUnavailable));
        }
        RegistrationState::Missing => {
            return Err((Stage::RegistrationMissing, Error::SchedulerUnavailable));
        }
        RegistrationState::OwnedDisabled => {
            return Err((Stage::RegistrationDisabled, Error::SchedulerUnavailable));
        }
        RegistrationState::Unavailable => {
            return Err((Stage::SchedulerUnavailable, Error::SchedulerUnavailable));
        }
    }
    let lease = lock(root, LEASE, true).map_err(|e| (Stage::Lease, e))?;
    let mut activity: Activity =
        state_file(root, ACTIVITY).map_err(|e| (Stage::ActivityRead, e))?;
    activity.last_start = Some(at);
    activity.last_stop = None;
    save(root, ACTIVITY, &activity).map_err(|e| (Stage::ActivityWrite, e))?;
    Ok(ManagedWorker {
        root: root.into(),
        _lease: lease,
        registration,
        revision: current.revision,
    })
}

impl ManagedWorker {
    pub fn poll_seconds(&self) -> u8 {
        self.registration.poll_seconds
    }

    /// Reserve an occurrence under the device gate. Settle it after the gate is released.
    pub fn with_admission<T, E>(
        &self,
        is_current: impl FnOnce(&InstalledWorker) -> bool,
        admit: impl FnOnce() -> std::result::Result<T, E>,
    ) -> Result<Option<std::result::Result<T, E>>> {
        let _control = match lock(&self.root, CONTROL, false) {
            Ok(control) => control,
            Err(Error::Busy) => return Err(Error::Busy),
            Err(error) => return Err(error),
        };
        let current = state(&self.root)?;
        if current.revision != self.revision
            || current.intent != Intent::Enabled
            || current.registration.as_ref() != Some(&self.registration)
            || !is_current(&self.registration.worker)
        {
            return Ok(None);
        }
        Ok(Some(admit()))
    }

    pub fn record_execution(&self, execution: Execution) -> Result<()> {
        let mut activity: Activity = state_file(&self.root, ACTIVITY)?;
        activity.last_execution = Some(execution);
        save(&self.root, ACTIVITY, &activity)
    }

    pub fn drained(self, at: i64) -> Result<()> {
        let mut activity: Activity = state_file(&self.root, ACTIVITY)?;
        activity.last_stop = Some(at);
        save(&self.root, ACTIVITY, &activity)
    }
}

#[cfg(test)]
mod tests;
