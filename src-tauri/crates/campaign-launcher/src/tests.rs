use super::*;
use std::{
    cell::{Cell, RefCell},
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

#[derive(Default)]
struct FixtureScheduler {
    registration: RefCell<Option<Registration>>,
    creates: Cell<u8>,
    starts: Cell<u8>,
    removes: Cell<u8>,
    lose_create_reply: Cell<bool>,
    enter_on_start: RefCell<Option<PathBuf>>,
    started_worker: RefCell<Option<ManagedWorker>>,
    observations: Cell<usize>,
    pause_one_observation: RefCell<Option<(Sender<()>, Receiver<()>)>>,
}

impl Scheduler for FixtureScheduler {
    fn observe(&self, expected: Option<&Registration>) -> Result<RegistrationState> {
        self.observations.set(self.observations.get() + 1);
        if let Some((started, resume)) = self.pause_one_observation.take() {
            started.send(()).unwrap();
            resume.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        Ok(match self.registration.borrow().as_ref() {
            None => RegistrationState::Missing,
            Some(present) if Some(present) == expected => RegistrationState::Owned,
            Some(_) => RegistrationState::Foreign,
        })
    }

    fn create(&self, desired: &Registration) -> Result<()> {
        assert!(self.registration.borrow().is_none());
        self.registration.replace(Some(desired.clone()));
        self.creates.set(self.creates.get() + 1);
        if self.lose_create_reply.replace(false) {
            return Err(Error::SchedulerUnavailable);
        }
        Ok(())
    }

    fn remove(&self, expected: &Registration) -> Result<()> {
        assert_eq!(self.registration.borrow().as_ref(), Some(expected));
        self.registration.replace(None);
        self.removes.set(self.removes.get() + 1);
        Ok(())
    }

    fn start(&self, expected: &Registration) -> Result<()> {
        assert_eq!(self.registration.borrow().as_ref(), Some(expected));
        self.starts.set(self.starts.get() + 1);
        if let Some(root) = self.enter_on_start.borrow().as_ref() {
            let worker = enter(root, self, &expected.worker, 13)?;
            self.started_worker.replace(Some(worker));
        }
        Ok(())
    }
}

fn worker(root: &Path, revision: &str) -> InstalledWorker {
    InstalledWorker {
        executable: root.join(revision).join("kareero.exe"),
        revision: revision.repeat(40),
        sha256: revision.repeat(64),
    }
}

fn opt_in(root: &Path, os: &FixtureScheduler, installed: &InstalledWorker) -> Result<()> {
    let approved = review(root, installed, 15)?;
    enable(
        root,
        os,
        installed.clone(),
        approved.expected_revision,
        &approved.review_digest,
        15,
    )
}

#[test]
fn bootstrap_distinguishes_an_unavailable_lock_unreadable_activity_and_unrelated_exit_codes() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let scheduler = FixtureScheduler::default();
    let active = worker(root, "a");
    assert_eq!(
        enter_with_outcome(root, &scheduler, &active, 4).err(),
        Some((BootstrapStage::ControlLock, Error::StoreUnavailable))
    );
    opt_in(root, &scheduler, &active).unwrap();
    fs::write(root.join(ACTIVITY), b"malformed").unwrap();
    assert_eq!(
        enter_with_outcome(root, &scheduler, &active, 5).err(),
        Some((BootstrapStage::ActivityRead, Error::StoreUnavailable))
    );
    assert!(!running(root).unwrap());
    fs::remove_file(root.join(ACTIVITY)).unwrap();
    let live = enter_with_outcome(root, &scheduler, &active, 6).unwrap();
    assert!(status(root, &scheduler, |_| true).unwrap().running);
    live.drained(7).unwrap();
    let ended = status(root, &scheduler, |_| true).unwrap();
    assert!(!ended.running);
    assert_eq!(ended.activity.last_stop, Some(7));
    assert!(
        serde_json::to_value(ended)
            .unwrap()
            .get("lastWorkerFailure")
            .is_none()
    );
    let result = BootstrapStage::ActivityRead.exit_code(Duration::from_secs(120)) as u32;
    assert_eq!(
        from_task_result(result),
        Some(BootstrapFailure {
            stage: BootstrapStage::ActivityRead,
            elapsed_ms: u16::MAX
        })
    );
    for ordinary in [0_u32, 1, 0x41301, 0x80070005, 0x4bff0001] {
        assert_eq!(from_task_result(ordinary), None);
    }
}

#[test]
fn pause_during_cold_registration_check_prevents_lease_and_activity() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let os = FixtureScheduler::default();
    let active = worker(root, "a");
    opt_in(root, &os, &active).unwrap();
    let revision = state(root).unwrap().revision;
    let previous_reads = os.observations.get();
    let (started, ready) = mpsc::channel();
    let (resume, suspended) = mpsc::channel();
    os.pause_one_observation.replace(Some((started, suspended)));

    std::thread::scope(|scope| {
        let entry = scope.spawn(move || {
            let result = enter_with_outcome(root, &os, &active, 10);
            (result.err(), os.observations.get() - previous_reads)
        });
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        let stopped = stop(root, revision);
        resume.send(()).unwrap();
        assert_eq!(stopped, Ok(()));
        assert_eq!(
            entry.join().unwrap(),
            (Some((BootstrapStage::DeviceState, Error::StaleReview)), 1)
        );
    });
    assert_eq!(state(root).unwrap().intent, Intent::Paused);
    assert!(!root.join(LEASE).exists());
    assert!(!root.join(ACTIVITY).exists());
}

#[test]
fn opt_in_has_distinct_registration_lease_pause_and_last_execution() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let os = FixtureScheduler::default();
    let active = worker(root, "a");
    let initial = status(root, &os, |_| true).unwrap();
    assert_eq!(initial.intent, Intent::Disabled);
    assert_eq!(initial.registration, RegistrationState::Missing);
    assert!(!initial.running);
    assert!(root.read_dir().unwrap().next().is_none());
    opt_in(root, &os, &active).unwrap();
    opt_in(root, &os, &active).unwrap();
    assert_eq!(os.creates.get(), 1);

    let managed = enter(root, &os, &active, 10).unwrap();
    assert_eq!(managed.poll_seconds(), 15);
    assert_eq!(enter(root, &os, &active, 10).err(), Some(Error::Busy));
    let result = managed.with_admission(|_| true, || Ok::<_, ()>(1)).unwrap();
    assert_eq!(result, Some(Ok(1)));
    managed
        .record_execution(Execution {
            at: 11,
            outcome: Outcome::Completed,
        })
        .unwrap();
    let live = status(root, &os, |_| true).unwrap();
    assert!(live.running && live.configured);
    stop(root, live.revision).unwrap();
    let paused = status(root, &os, |_| true).unwrap();
    assert_eq!(paused.intent, Intent::Paused);
    assert!(paused.running && paused.configured);
    assert_eq!(
        start(root, &os, paused.revision, |_| true),
        Err(Error::Busy)
    );
    assert_eq!(
        managed.with_admission(|_| true, || Ok::<_, ()>(2)).unwrap(),
        None
    );
    managed.drained(12).unwrap();
    assert!(!status(root, &os, |_| true).unwrap().running);
    os.enter_on_start.replace(Some(root.into()));
    start(root, &os, paused.revision, |_| true).unwrap();
    assert_eq!(os.starts.get(), 1);

    let resumed = os.started_worker.take().unwrap();
    let live = status(root, &os, |_| true).unwrap();
    disable(root, &os, live.revision).unwrap();
    assert_eq!(os.removes.get(), 1);
    assert_eq!(
        resumed.with_admission(|_| true, || Ok::<_, ()>(3)).unwrap(),
        None
    );
    drop(resumed);
    let stopped = status(root, &os, |_| true).unwrap();
    assert_eq!(stopped.intent, Intent::Disabled);
    assert_eq!(stopped.registration, RegistrationState::Missing);
    assert!(!stopped.running && !stopped.configured);
    assert_eq!(stopped.activity.last_execution.unwrap().at, 11);
}

#[test]
fn interrupted_enable_keeps_the_gate_closed_and_recovers_the_owned_task() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let os = FixtureScheduler::default();
    let active = worker(root, "a");
    os.lose_create_reply.set(true);
    assert_eq!(opt_in(root, &os, &active), Err(Error::SchedulerUnavailable));
    let partial = status(root, &os, |_| true).unwrap();
    assert_eq!(partial.intent, Intent::Preparing);
    assert_eq!(partial.registration, RegistrationState::Owned);
    assert!(!partial.configured);
    assert_eq!(
        enter(root, &os, &active, 12).err(),
        Some(Error::StaleReview)
    );
    opt_in(root, &os, &active).unwrap();
    assert_eq!(os.creates.get(), 1);
    assert!(status(root, &os, |_| true).unwrap().configured);
}

#[test]
fn a_foreign_registration_is_preserved_and_changed_release_requires_review() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let os = FixtureScheduler::default();
    let first = worker(root, "a");
    let next = worker(root, "b");
    os.registration.replace(Some(Registration {
        worker: next.clone(),
        poll_seconds: 20,
        marker: "foreign".into(),
    }));
    assert_eq!(opt_in(root, &os, &first), Err(Error::ForeignRegistration));
    assert_eq!(os.removes.get(), 0);
    os.registration.replace(None);
    opt_in(root, &os, &first).unwrap();
    let approved = review(root, &first, 15).unwrap();
    assert_eq!(
        enable(
            root,
            &os,
            next.clone(),
            approved.expected_revision,
            &approved.review_digest,
            15
        ),
        Err(Error::StaleReview)
    );
    let old = enter(root, &os, &first, 9).unwrap();
    assert_eq!(
        old.with_admission(|_| false, || Ok::<_, ()>(1)).unwrap(),
        None
    );
    assert!(!status(root, &os, |_| false).unwrap().configured);
    drop(old);
    opt_in(root, &os, &next).unwrap();
    assert_eq!(os.removes.get(), 1);
    assert!(enter(root, &os, &next, 10).is_ok());
}

#[test]
fn launcher_commands_keep_installation_evidence_native_and_status_read_only() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let os = FixtureScheduler::default();
    let read = serde_json::from_str(r#"{"version":1,"action":"status"}"#).unwrap();
    let status = execute(
        root,
        &os,
        read,
        || panic!("status verified executable bytes"),
        |_| false,
    )
    .unwrap();
    let status = serde_json::to_value(status).unwrap();
    assert_eq!(status["launcher"]["intent"], "disabled");
    assert_eq!(status["launcher"]["registration"], "missing");
    assert!(!status["launcher"]["running"].as_bool().unwrap());
    assert!(root.read_dir().unwrap().next().is_none());
    assert!(serde_json::from_str::<Command>(
        r#"{"version":1,"action":"enable","pollSeconds":15,"expectedRevision":0,"reviewDigest":"fixture","executable":"fake.exe"}"#,
    ).is_err());
}
