use super::*;
use std::{
    env, fs,
    os::unix::{
        fs::{DirBuilderExt, OpenOptionsExt},
        process::ExitStatusExt,
    },
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const CHILD_TEST: &str =
    "applicant_enrollment_bootstrap::linux::tests::original_operation_in_a_new_process";

fn new_private_file(path: impl AsRef<Path>) -> File {
    OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .mode(0o600)
        .open(path)
        .unwrap()
}

fn directory(path: impl AsRef<Path>) {
    fs::DirBuilder::new().mode(0o700).create(path).unwrap();
}

#[derive(Serialize, Deserialize)]
struct ExternalClaim {
    origin: ControlOrigin,
    reviewed: ReviewedPreparation,
    recovery_context: [u8; 16],
}

// Separate native fixture authority. The reservation implementation never
// writes this record or obtains it from either registry leaf or its own log.
fn workspace() -> tempfile::TempDir {
    let base = env::var_os("KAREERO_TEST_OWNER_DIRECTORY")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    let case = tempfile::Builder::new()
        .prefix("native-applicant-")
        .tempdir_in(base)
        .unwrap();
    let root = case.path();
    directory(root.join("control"));
    directory(root.join("workspace"));
    let anchor = new_private_file(root.join("control/applicant-preparation.log"));
    anchor.sync_all().unwrap();
    let parent = File::open(root.join("control")).unwrap();
    parent.sync_all().unwrap();
    let active = ApplicantContext::DistinctNew {
        proof_generation: *uuid::Uuid::new_v4().as_bytes(),
    };
    let claim = ExternalClaim {
        origin: ControlOrigin {
            owner: *uuid::Uuid::new_v4().as_bytes(),
            principal: unsafe { libc::geteuid() },
            control: ObjectWitness::original(&anchor, false).unwrap(),
            control_parent: ObjectWitness::original(&parent, true).unwrap(),
            workspace: ObjectWitness::original(&File::open(root.join("workspace")).unwrap(), true)
                .unwrap(),
        },
        reviewed: ReviewedPreparation {
            operation: *uuid::Uuid::new_v4().as_bytes(),
            review: *uuid::Uuid::new_v4().as_bytes(),
            applicant: *uuid::Uuid::new_v4().as_bytes(),
            intent_digest: Sha256::digest(b"distinct Confirm with no inherited writing").into(),
            expected: active.clone(),
        },
        recovery_context: *uuid::Uuid::new_v4().as_bytes(),
    };
    for (name, value) in [
        ("owner", serde_json::to_vec(&claim).unwrap()),
        ("active", serde_json::to_vec(&active).unwrap()),
    ] {
        let mut file = new_private_file(root.join(name));
        file.write_all(&value).unwrap();
        file.sync_all().unwrap();
    }
    File::open(root).unwrap().sync_all().unwrap();
    case
}

struct NativeGuard {
    claim: ExternalClaim,
    live: ApplicantContext,
    authorized: [u8; 16],
    control: File,
    parent: File,
    workspace: File,
    _active_lock: File,
}
struct HeldFixtureScope<'a> {
    _original_active_lock: &'a File,
}
impl ProvisionalEffectCustody for HeldFixtureScope<'_> {}
impl HeldPreparation for NativeGuard {
    fn admit_effect(
        &self,
        _effect: ProvisionalEffect,
        prior_registry: Option<&PreparedLeaf>,
    ) -> Result<Box<dyn ProvisionalEffectCustody + '_>, Unconfirmed> {
        if let Some(registry) = prior_registry {
            registry.verify_named(self.objects().workspace, REGISTRY)?;
        }

        Ok(Box::new(HeldFixtureScope {
            _original_active_lock: &self._active_lock,
        }))
    }
    fn authorized_context(&self) -> [u8; 16] {
        self.authorized
    }
    fn objects(&self) -> HeldObjects<'_> {
        HeldObjects {
            control: &self.control,
            control_parent: &self.parent,
            workspace: &self.workspace,
            origin: &self.claim.origin,
            reviewed: &self.claim.reviewed,
            current: &self.live,
        }
    }
}

fn locked_active(path: &Path, lock: i32) -> File {
    let file = File::open(path.join("active")).unwrap();
    assert_eq!(unsafe { libc::flock(file.as_raw_fd(), lock) }, 0);
    file
}
struct FixtureOwner<'a>(&'a Path, &'a str);
impl FixtureOwner<'_> {
    fn original(&self) -> ExternalClaim {
        let mut claim: ExternalClaim =
            serde_json::from_slice(&fs::read(self.0.join("owner")).unwrap()).unwrap();
        match self.1 {
            "competitor" => {
                claim.reviewed.operation = [17; 16];
                claim.reviewed.applicant = [26; 16];
            }
            "changed-intent" => claim.reviewed.intent_digest = [19; 32],
            "different-control" => claim.origin.owner = [40; 16],
            "existing" => {
                claim.reviewed.expected = ApplicantContext::Existing {
                    applicant: [1; 16],
                    enrollment: [2; 16],
                    selection: [3; 16],
                }
            }
            _ => {}
        }
        claim
    }
    fn held(&self, action: Action) -> NativeGuard {
        let active = locked_active(self.0, libc::LOCK_SH);
        let claim = self.original();
        let authorized = if action == Action::Confirm {
            claim.reviewed.review
        } else {
            claim.recovery_context
        };
        let live = serde_json::from_reader(&active).unwrap();
        NativeGuard {
            claim,
            authorized,
            live,
            _active_lock: active,
            control: File::open(self.0.join("control/applicant-preparation.log")).unwrap(),
            parent: File::open(self.0.join("control")).unwrap(),
            workspace: File::open(self.0.join("workspace")).unwrap(),
        }
    }
}
impl PreparationOwner for FixtureOwner<'_> {
    fn hold<'a>(
        &'a self,
        workspace: &Path,
        operation: [u8; 16],
        context: [u8; 16],
        action: Action,
    ) -> Option<Box<dyn HeldPreparation + 'a>> {
        if self.1 == "no-owner" || workspace != self.0.join("workspace") {
            return None;
        }
        let guard = self.held(action);
        (guard.claim.reviewed.operation == operation && guard.authorized == context)
            .then(|| Box::new(guard) as Box<dyn HeldPreparation>)
    }
}

fn wait_for(path: &Path) {
    let until = Instant::now() + Duration::from_secs(10);
    while !path.exists() {
        assert!(Instant::now() < until, "bounded fixture barrier");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "invoked by the original enrollment transaction cases as a fresh process"]
fn original_operation_in_a_new_process() {
    let path = PathBuf::from(env::var_os("KAREERO_ENROLLMENT_CASE").unwrap());
    let step = env::var("KAREERO_ENROLLMENT_STEP").unwrap();
    let actor = env::var("KAREERO_ENROLLMENT_ACTOR").unwrap();
    let owner = FixtureOwner(&path, &actor);
    let action = match step.as_str() {
        "check" => Action::Check,
        "continue" => Action::Continue,
        _ => Action::Confirm,
    };
    let claim = owner.original();
    let context = if action == Action::Confirm {
        claim.reviewed.review
    } else {
        claim.recovery_context
    };
    let status = if step.starts_with("cut-") || step == "park" {
        let guard = owner.held(action);
        prepare(&guard, action, |cut| {
            let code = match (step.as_str(), cut) {
                ("cut-after-reservation", Cut::Reserved) => 41,
                ("cut-before-registry-create", Cut::RegistryStarted) => 42,
                ("cut-before-registry-witness", Cut::RegistryCreated) => 43,
                ("cut-after-registry-witness", Cut::RegistryDurable) => 44,
                ("cut-before-journal-witness", Cut::JournalCreated) => 45,
                ("park", Cut::Reserved) => {
                    new_private_file(path.join("parked"));
                    wait_for(&path.join("release"));
                    return;
                }
                _ => return,
            };
            println!("controlled process interruption {code}");
            std::io::stdout().flush().unwrap();
            std::process::exit(code);
        })
        .unwrap_or(PreparationStatus::Unconfirmed)
    } else {
        apply(
            &owner,
            &path.join("workspace"),
            claim.reviewed.operation,
            context,
            action,
        )
    };
    println!("original operation status {status:?}");
}

fn launch(path: &Path, step: &str, actor: &str) -> Child {
    Command::new(env::current_exe().unwrap())
        .args(["--ignored", "--exact", CHILD_TEST, "--nocapture"])
        .env("KAREERO_ENROLLMENT_CASE", path)
        .env("KAREERO_ENROLLMENT_STEP", step)
        .env("KAREERO_ENROLLMENT_ACTOR", actor)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn finish(child: Child, code: i32, status: &str) {
    let output = child.wait_with_output().unwrap();
    let message = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.status.signal(), None, "{message}");
    assert_eq!(output.status.code(), Some(code), "{message}");
    assert!(message.contains(status), "{message}");
    print!("{message}");
}

fn run(root: &Path, step: &str, actor: &str, expected: &str) {
    finish(
        launch(root, step, actor),
        0,
        &format!("original operation status {expected}"),
    );
}

fn stop(root: &Path, step: &str, expected: i32) {
    finish(
        launch(root, step, "original"),
        expected,
        &format!("controlled process interruption {expected}"),
    );
}

#[derive(Debug, PartialEq)]
struct Files {
    log: Vec<u8>,
    registry: Option<ObjectWitness>,
    journal: Option<ObjectWitness>,
}
fn files(root: &Path) -> Files {
    let directory = File::open(root.join("workspace")).unwrap();
    Files {
        log: fs::read(root.join("control/applicant-preparation.log")).unwrap(),
        registry: observed_leaf(&directory, REGISTRY).unwrap(),
        journal: observed_leaf(&directory, JOURNAL).unwrap(),
    }
}

#[test]
fn cold_original_continuation_creates_only_the_never_attempted_peer() {
    let case = workspace();
    let root = case.path();
    run(root, "check", "original", "Unconfirmed");
    assert!(files(root).log.is_empty());
    stop(root, "cut-after-registry-witness", 44);
    let partial = files(root);
    assert!(partial.registry.is_some() && partial.journal.is_none());
    run(root, "check", "original", "OriginalRegistryCreated");
    run(root, "confirm", "original", "OriginalRegistryCreated");
    run(root, "continue", "competitor", "Unconfirmed");
    run(root, "continue", "changed-intent", "Unconfirmed");
    assert_eq!(files(root), partial);
    run(root, "continue", "original", "OriginalPairCreated");
    let pair = files(root);
    assert_eq!(pair.registry, partial.registry);
    assert!(pair.journal.is_some() && pair.journal != pair.registry);
    run(root, "check", "original", "OriginalPairCreated");
    run(root, "confirm", "original", "OriginalPairCreated");
    run(root, "check", "no-owner", "Unconfirmed");
    run(root, "check", "different-control", "Unconfirmed");
    assert_eq!(files(root), pair);
}

#[test]
fn durable_reservation_without_a_creation_attempt_preserves_the_original_request() {
    let case = workspace();
    let root = case.path();
    stop(root, "cut-after-reservation", 41);
    let reserved = files(root);
    assert!(reserved.registry.is_none() && reserved.journal.is_none() && !reserved.log.is_empty());
    run(root, "confirm", "original", "OriginalReserved");
    run(root, "check", "original", "OriginalReserved");
    assert_eq!(files(root), reserved);
    run(root, "continue", "original", "OriginalPairCreated");
}

#[test]
fn interrupted_creation_stays_unconfirmed_until_the_original_identity_is_durable() {
    for (step, code, registry, journal) in [
        ("cut-before-registry-create", 42, false, false),
        ("cut-before-registry-witness", 43, true, false),
        ("cut-before-journal-witness", 45, true, true),
    ] {
        let case = workspace();
        let root = case.path();
        stop(root, step, code);
        let interrupted = files(root);
        assert_eq!(
            (
                interrupted.registry.is_some(),
                interrupted.journal.is_some()
            ),
            (registry, journal)
        );
        run(root, "check", "original", "Unconfirmed");
        run(root, "confirm", "original", "Unconfirmed");
        run(root, "continue", "original", "Unconfirmed");
        assert_eq!(files(root), interrupted);
    }
}

#[test]
fn competing_confirmations_and_selection_changes_cannot_advance_a_parked_original() {
    let case = workspace();
    let root = case.path();
    let writer = launch(root, "park", "original");
    wait_for(&root.join("parked"));
    let held = files(root);
    assert!(!held.log.is_empty() && held.registry.is_none() && held.journal.is_none());
    run(root, "confirm", "original", "Unconfirmed");
    run(root, "confirm", "competitor", "Unconfirmed");
    let active = File::open(root.join("active")).unwrap();
    assert_eq!(
        unsafe { libc::flock(active.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        -1
    );
    assert_eq!(io::Error::last_os_error().kind(), io::ErrorKind::WouldBlock);
    assert_eq!(files(root), held);
    new_private_file(root.join("release"));
    finish(writer, 0, "original operation status OriginalPairCreated");
    let pair = files(root);
    run(root, "confirm", "competitor", "Unconfirmed");
    // A genuinely later selection cannot use the original review to continue.
    let exclusive = locked_active(root, libc::LOCK_EX);
    fs::write(
        root.join("active"),
        serde_json::to_vec(&ApplicantContext::Existing {
            applicant: [1; 16],
            enrollment: [2; 16],
            selection: [3; 16],
        })
        .unwrap(),
    )
    .unwrap();
    drop(exclusive);
    run(root, "continue", "original", "Unconfirmed");
    assert_eq!(files(root), pair);
}

#[test]
fn an_existing_applicant_never_bootstraps_a_second_registry_pair() {
    let case = workspace();
    let root = case.path();
    let before = files(root);
    fs::write(
        root.join("active"),
        serde_json::to_vec(&ApplicantContext::Existing {
            applicant: [1; 16],
            enrollment: [2; 16],
            selection: [3; 16],
        })
        .unwrap(),
    )
    .unwrap();
    run(root, "confirm", "existing", "Unconfirmed");
    run(root, "continue", "existing", "Unconfirmed");
    assert_eq!(files(root), before);
}

#[test]
fn a_recorded_witness_is_the_same_object_only_apart_from_its_device_number() {
    let case = workspace();
    let file = File::open(case.path().join("control/applicant-preparation.log")).unwrap();
    let recorded = ObjectWitness::original(&file, false).unwrap();
    let _restarted = crate::recorded_object::renumbered_disk::restart();
    let found = ObjectWitness::original(&file, false).unwrap();
    assert_ne!(recorded, found, "ordinary equality stays strict");
    assert_eq!(recorded.rejoin(&file, false).unwrap(), &recorded);
    for change in [
        |witness: &mut ObjectWitness| witness.inode += 1,
        |witness: &mut ObjectWitness| witness.handle_type += 1,
        |witness: &mut ObjectWitness| witness.handle[0] ^= 1,
    ] {
        let mut other = recorded.clone();
        change(&mut other);
        assert!(other.rejoin(&file, false).is_err());
    }
}

#[test]
fn a_renumbered_workspace_cannot_pass_as_distinct_from_its_control_folder() {
    let case = workspace();
    let root = case.path();
    let claim: ExternalClaim =
        serde_json::from_slice(&fs::read(root.join("owner")).unwrap()).unwrap();
    let control = File::open(root.join("control/applicant-preparation.log")).unwrap();
    let parent = File::open(root.join("control")).unwrap();
    let mut origin = claim.origin.clone();
    // The same folder, recorded once before and once after a renumbering.
    origin.workspace = origin.control_parent.clone();
    origin.workspace.device += 1;
    let held = HeldObjects {
        control: &control,
        control_parent: &parent,
        workspace: &parent,
        origin: &origin,
        reviewed: &claim.reviewed,
        current: &claim.reviewed.expected,
    };
    assert!(verify_original_handles(&held).is_err());
}

#[test]
#[ignore = "needs an isolated account"]
fn journal_admission_rejects_an_unrelated_held_empty_registry_in_a_passive_comparison() {
    use std::os::unix::fs::OpenOptionsExt;
    let root = std::path::PathBuf::from(
        std::env::var_os("KAREERO_ACCOUNT_REVIEW_CASE")
            .expect("this test needs an isolated account"),
    );
    assert!(
        root.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("kareero-account-review-")
    );
    assert!(root.join("owned-test-case").is_file());
    let original_directory = root.join("original-empty-registry");
    let other_directory = root.join("unrelated-empty-registry");
    let create = |directory: &Path| {
        std::fs::create_dir(directory).unwrap();
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(directory.join("applicant-registry.sqlite3"))
            .unwrap();
        let original = ObjectWitness::original(&file, false).unwrap();
        PreparedLeaf { file, original }
    };
    let original = create(&original_directory);
    let unrelated = create(&other_directory);
    let parent = File::open(original_directory).unwrap();
    assert_eq!(
        original.file.metadata().unwrap().len(),
        unrelated.file.metadata().unwrap().len()
    );
    assert_ne!(original.original, unrelated.original);
    original.verify_named(&parent, REGISTRY).unwrap();
    assert!(unrelated.verify_named(&parent, REGISTRY).is_err());
    assert!(observed_leaf(&parent, JOURNAL).unwrap().is_none());
}
