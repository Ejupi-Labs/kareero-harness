use super::*;
use std::{
    env, fs,
    os::unix::fs::DirBuilderExt,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

const CHILD_TEST: &str = "applicant_enrollment_bootstrap::linux::anchor::tests::original_control_in_a_fresh_native_process";

#[derive(Default)]
struct Withdrawal {
    pending: std::cell::Cell<bool>,
    admitted: std::cell::Cell<bool>,
}
impl Withdrawal {
    fn withdraw(&self) {
        self.pending.set(true);
    }
    fn take(&self) -> Option<FixtureAdmission<'_>> {
        if self.pending.get() || self.admitted.replace(true) {
            return None;
        }
        Some(FixtureAdmission(self))
    }
}
struct FixtureAdmission<'a>(&'a Withdrawal);
impl ProvisionalEffectCustody for FixtureAdmission<'_> {}
impl PassiveRegistryConsent for FixtureAdmission<'_> {
    fn original_review_current(&self) -> bool {
        self.0.admitted.get()
    }
}
impl Drop for FixtureAdmission<'_> {
    fn drop(&mut self) {
        self.0.admitted.set(false);
    }
}
struct Review {
    allocate_child: bool,
    withdrawal: std::rc::Rc<Withdrawal>,
    original_grant: PathBuf,
    workspace: File,
    workspace_witness: ObjectWitness,
    reviewed: ReviewedPreparation,
    owner: [u8; 16],
}
impl HeldApplicantReview for Review {
    fn requires_new_registry_workspace(&self) -> bool {
        self.allocate_child
    }
    fn hold_published_effect(
        &self,
        original: &PublishedControl,
        bound_registry_child: Option<&ObjectWitness>,
        effect: ProvisionalEffect,
        rejoin: &mut dyn FnMut() -> bool,
    ) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        if original.reviewed != self.reviewed
            || !original
                .origin
                .workspace
                .is_same_object(&self.workspace_witness)
            || original.origin.owner != self.owner
        {
            return None;
        }
        if self.allocate_child
            && (effect == ProvisionalEffect::CreateRegistryWorkspace)
                == bound_registry_child.is_some()
        {
            return None;
        }
        let guard = self.withdrawal.take()?;
        if !rejoin() {
            return None;
        }
        Some(Box::new(guard))
    }
    fn hold_passive_registry(&self) -> Option<Box<dyn PassiveRegistryConsent + '_>> {
        Some(Box::new(self.withdrawal.take()?))
    }
    fn take_initialization_grant(&self) -> bool {
        // Independent, synthetic controller models the one live first-use
        // grant across separate child processes. No cold read consumes it.
        File::create_new(&self.original_grant).is_ok()
    }
    fn owner(&self) -> [u8; 16] {
        self.owner
    }
    fn reviewed(&self) -> &ReviewedPreparation {
        &self.reviewed
    }
    fn current(&self) -> &ApplicantContext {
        &self.reviewed.expected
    }
    fn recovery_context(&self) -> [u8; 16] {
        [8; 16]
    }
    fn workspace(&self) -> &File {
        &self.workspace
    }
    fn workspace_witness(&self) -> &ObjectWitness {
        &self.workspace_witness
    }
}

fn fixture() -> tempfile::TempDir {
    let base = env::var_os("KAREERO_TEST_OWNER_DIRECTORY")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    let temp = tempfile::Builder::new()
        .prefix("applicant-control-")
        .tempdir_in(base)
        .unwrap();
    for name in ["account", "workspace", "other-workspace"] {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(temp.path().join(name))
            .unwrap();
    }
    let workspace = File::open(temp.path().join("workspace")).unwrap();
    let original = ObjectWitness::original(&workspace, true).unwrap();
    fs::write(
        temp.path().join("native-workspace-witness"),
        serde_json::to_vec(&original).unwrap(),
    )
    .unwrap();
    temp
}

fn process(root: &Path, step: &str, variation: &str, expected: &str) -> Command {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--exact", CHILD_TEST, "--test-threads=1"])
        .env("KAREERO_CONTROL_TEST_ROOT", root)
        .env("KAREERO_CONTROL_ACTION", step)
        .env("KAREERO_CONTROL_VARIATION", variation)
        .env("KAREERO_CONTROL_EXPECTED", expected);
    command
}
fn launch(root: &Path, step: &str, variation: &str, expected: &str) -> Child {
    process(root, step, variation, expected).spawn().unwrap()
}
/// A new process after a restart which renumbered the disk.
fn run_renumbered(root: &Path, step: &str, variation: &str, expected: &str) {
    let status = process(root, step, variation, expected)
        .env("KAREERO_CONTROL_RENUMBERED", "1")
        .status()
        .unwrap();
    assert!(status.success(), "{step} {variation} expected {expected}");
}
fn run(root: &Path, step: &str, variation: &str, expected: &str, code: i32) {
    assert_eq!(
        launch(root, step, variation, expected)
            .wait()
            .unwrap()
            .code(),
        Some(code)
    );
}
fn wait_for(path: &Path) {
    let start = Instant::now();
    while !path.exists() {
        assert!(start.elapsed() < Duration::from_secs(8));
        thread::sleep(Duration::from_millis(10));
    }
}
fn account_control(root: &Path) -> PathBuf {
    root.join("account/config/com.ejupilabs.kareero/applicant-enrollment")
}
fn empty_workspace(root: &Path) {
    assert_eq!(fs::read_dir(root.join("workspace")).unwrap().count(), 0);
}

#[test]
fn original_control_in_a_fresh_native_process() {
    let Some(root) = env::var_os("KAREERO_CONTROL_TEST_ROOT").map(PathBuf::from) else {
        return;
    };
    let variation = env::var("KAREERO_CONTROL_VARIATION").unwrap();
    let action = match env::var("KAREERO_CONTROL_ACTION").unwrap().as_str() {
        "confirm" => Action::Confirm,
        "continue" => Action::Continue,
        "check" => Action::Check,
        _ => panic!("unknown action"),
    };
    let allocate_child = variation.starts_with("allocate-");
    let reviewed = ReviewedPreparation {
        operation: if variation.ends_with("other-request") {
            [7; 16]
        } else {
            [1; 16]
        },
        review: [2; 16],
        applicant: [3; 16],
        intent_digest: [4; 32],
        expected: ApplicantContext::DistinctNew {
            proof_generation: [5; 16],
        },
    };
    let operation = reviewed.operation;
    let context = if action == Action::Confirm {
        reviewed.review
    } else {
        [8; 16]
    };
    let workspace = if allocate_child {
        "account/data/com.ejupilabs.kareero"
    } else if variation == "other-workspace" {
        "other-workspace"
    } else {
        "workspace"
    };
    let renumbered = env::var_os("KAREERO_CONTROL_RENUMBERED")
        .map(|_| crate::recorded_object::renumbered_disk::restart());
    // A restarted owner witnesses its workspace again. It remembers none.
    let workspace_witness = match renumbered {
        Some(_) => {
            ObjectWitness::original(&File::open(root.join(workspace)).unwrap(), true).unwrap()
        }
        None => serde_json::from_slice(&fs::read(root.join("native-workspace-witness")).unwrap())
            .unwrap(),
    };
    let withdrawal = std::rc::Rc::new(Withdrawal::default());
    let scope = Review {
        allocate_child,
        withdrawal: std::rc::Rc::clone(&withdrawal),
        original_grant: root.join("original-first-use-consumed"),
        workspace: File::open(root.join(workspace)).unwrap(),
        workspace_witness,
        reviewed,
        owner: if variation.ends_with("other-owner") {
            [9; 16]
        } else {
            [6; 16]
        },
    };
    // Only the outer NSS account-home resolver is replaced by this private
    // synthetic account directory. All component, control and recovery checks
    // below it, including the native writer, use the production functions.
    let account_path = || HeldPath {
        directories: vec![File::open(root.join("account")).unwrap()],
        edges: Vec::new(),
        private_from: 0,
    };
    let parts = [c"config".to_owned(), c"com.ejupilabs.kareero".to_owned()];
    let candidate = allocate_child.then(|| {
        ReviewWorkspace::below_home(&root.join(workspace), &root.join("account"), account_path())
            .unwrap()
    });
    let held = hold_below_home(
        candidate,
        account_path(),
        &parts,
        Box::new(scope),
        ControlRequest {
            operation,
            context,
            action,
        },
        |state| {
            let point = match state {
                Progress::ConfigurationDirectoryDurable | Progress::BeforeControlDirectory => {
                    return;
                }
                Progress::ParentCreated => 51,
                Progress::ControlCreated => 52,
                Progress::ControlDurable => 53,
                Progress::ReceiptDurable => 54,
                Progress::Published => 55,
            };
            if variation == format!("cut-{point}") {
                std::process::exit(point);
            }
            if variation == "park" && state == Progress::ControlDurable {
                fs::write(root.join("parked"), []).unwrap();
                wait_for(&root.join("release"));
            }
        },
    );
    let state = match held {
        Ok(guard) if allocate_child => allocation::perform(&guard, action, |point| {
            let stop = match point {
                allocation::AllocationPoint::BeforeCreate => 61,
                allocation::AllocationPoint::Started => 62,
                allocation::AllocationPoint::Created => 63,
                allocation::AllocationPoint::Durable => 64,
            };
            if variation == format!("allocate-cut-{stop}") {
                std::process::exit(stop);
            }
        })
        .unwrap_or(PreparationStatus::Unconfirmed),
        Ok(guard) => {
            assert!(guard.still_current());
            prepare(&guard, action, |cut| match (variation.as_str(), cut) {
                ("withdraw-before-registry", Cut::BeforeRegistryEffect) => {
                    assert!(!withdrawal.admitted.get());
                    withdrawal.withdraw();
                }
                ("withdraw-after-registry-admission", Cut::RegistryStarted) => {
                    assert!(withdrawal.admitted.get());
                    withdrawal.withdraw();
                }
                ("withdraw-after-registry-admission", Cut::RegistryDurable) => {
                    assert!(withdrawal.admitted.get() && withdrawal.pending.get());
                }
                ("withdraw-after-registry-admission", Cut::BeforeJournalEffect) => {
                    assert!(!withdrawal.admitted.get() && withdrawal.pending.get());
                }
                _ => {}
            })
            .unwrap_or(PreparationStatus::Unconfirmed)
        }
        Err(_) => PreparationStatus::Unconfirmed,
    };
    assert_eq!(
        serde_json::to_value(state).unwrap(),
        env::var("KAREERO_CONTROL_EXPECTED").unwrap()
    );
}

#[test]
fn first_control_publishes_the_original_reservation_before_cold_continuation() {
    let temp = fixture();
    let root = temp.path();
    run(root, "check", "original", "unconfirmed", 0);
    run(root, "continue", "original", "unconfirmed", 0);
    assert_eq!(fs::read_dir(root.join("account")).unwrap().count(), 0);
    run(root, "confirm", "original", "original_reserved", 0);
    let parent = account_control(root);
    let saved = fs::read(parent.join("original.json")).unwrap();
    let control = fs::read(parent.join("applicant-preparation.log")).unwrap();
    run(root, "check", "original", "original_reserved", 0);
    run(root, "confirm", "original", "original_reserved", 0);
    assert_eq!(fs::read(parent.join("original.json")).unwrap(), saved);
    assert_eq!(
        fs::read(parent.join("applicant-preparation.log")).unwrap(),
        control
    );
    empty_workspace(root);
    run(root, "continue", "original", "original_pair_created", 0);
    run(root, "check", "original", "original_pair_created", 0);
    for name in [
        "applicant-registry.sqlite3",
        "applicant-registry.sqlite3-journal",
    ] {
        assert_eq!(
            fs::metadata(root.join("workspace").join(name))
                .unwrap()
                .len(),
            0
        );
    }
}

#[test]
fn interrupted_control_publication_withholds_reuse_until_the_original_is_published() {
    for point in 51..=55 {
        let temp = fixture();
        let root = temp.path();
        run(root, "confirm", &format!("cut-{point}"), "unused", point);
        let state = if point == 55 {
            "original_reserved"
        } else {
            "unconfirmed"
        };
        for action in ["check", "confirm"] {
            run(root, action, "original", state, 0);
        }
        empty_workspace(root);
    }
}

#[test]
fn competing_initializations_and_cold_mismatches_preserve_the_first_native_control() {
    let temp = fixture();
    let root = temp.path();
    let mut first = launch(root, "confirm", "park", "original_reserved");
    wait_for(&root.join("parked"));
    for variation in ["original", "other-request"] {
        run(root, "confirm", variation, "unconfirmed", 0);
    }
    fs::write(root.join("release"), []).unwrap();
    assert_eq!(first.wait().unwrap().code(), Some(0));
    for variation in ["other-request", "other-workspace", "other-owner"] {
        run(root, "check", variation, "unconfirmed", 0);
    }
    run(root, "confirm", "other-request", "unconfirmed", 0);
    run(root, "check", "original", "original_reserved", 0);
    empty_workspace(root);
}

#[test]
fn cold_control_recovery_requires_both_original_objects_and_private_ancestry() {
    use std::os::unix::fs::PermissionsExt;
    for leaf in ["original.json", "applicant-preparation.log"] {
        let temp = fixture();
        let root = temp.path();
        run(root, "confirm", "original", "original_reserved", 0);
        let path = account_control(root).join(leaf);
        let held = path.with_extension("saved-original");
        fs::rename(&path, &held).unwrap();
        fs::copy(&held, &path).unwrap();
        run(root, "check", "original", "unconfirmed", 0);
        run(root, "continue", "original", "unconfirmed", 0);
        empty_workspace(root);
    }
    let temp = fixture();
    let root = temp.path();
    fs::set_permissions(root.join("account"), fs::Permissions::from_mode(0o755)).unwrap();
    run(root, "confirm", "original", "unconfirmed", 0);
    assert_eq!(fs::read_dir(root.join("account")).unwrap().count(), 0);
    assert!(absolute_components(Path::new("/home/user/../shared")).is_err());
    assert!(absolute_components(Path::new("relative/config")).is_err());
}

#[test]
fn lost_original_control_parent_cannot_consume_the_live_first_use_grant_twice() {
    let temp = fixture();
    let root = temp.path();
    run(root, "confirm", "original", "original_reserved", 0);
    let parent = account_control(root);
    fs::rename(&parent, root.join("retained-original-control")).unwrap();
    for action in ["check", "confirm", "continue"] {
        run(root, action, "original", "unconfirmed", 0);
    }
    assert!(!parent.exists());
    empty_workspace(root);
}

#[test]
fn a_foreign_principal_in_the_original_record_holds_every_cold_action() {
    let temp = fixture();
    let root = temp.path();
    run(root, "confirm", "original", "original_reserved", 0);
    let receipt = account_control(root).join("original.json");
    let mut record: PublishedControl =
        serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
    record.origin.principal = record.origin.principal.wrapping_add(1);
    fs::write(receipt, serde_json::to_vec(&record).unwrap()).unwrap();
    for action in ["check", "confirm", "continue"] {
        run(root, action, "original", "unconfirmed", 0);
    }
    empty_workspace(root);
}

#[test]
fn passive_native_applicant_review_holds_the_existing_application_workspace_without_creation() {
    let temp = fixture();
    let home = temp.path().join("account");
    let location = home.join("data/com.ejupilabs.kareero");
    let held_home = || HeldPath {
        directories: vec![File::open(&home).unwrap()],
        edges: vec![],
        private_from: 0,
    };
    assert!(ReviewWorkspace::below_home(&location, &home, held_home()).is_err());
    assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
    for directory in [home.join("data"), location.clone()] {
        fs::DirBuilder::new().mode(0o700).create(directory).unwrap();
    }
    let workspace = ReviewWorkspace::below_home(&location, &home, held_home()).unwrap();
    assert!(workspace.is_current(&location));
    assert_eq!(fs::read_dir(&location).unwrap().count(), 0);
    let retained = home.join("retained");
    fs::rename(&location, &retained).unwrap();
    fs::DirBuilder::new().mode(0o700).create(&location).unwrap();
    assert!(!workspace.is_current(&location));
    assert!(!workspace.is_current(&retained));
    assert_eq!(fs::read_dir(&location).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&retained).unwrap().count(), 0);
}

#[test]
fn withdrawal_before_registry_admission_preserves_the_original_reservation_without_a_new_leaf() {
    let temp = fixture();
    let root = temp.path();
    run(root, "confirm", "original", "original_reserved", 0);
    let control = account_control(root).join("applicant-preparation.log");
    let before = fs::read(&control).unwrap();
    run(
        root,
        "continue",
        "withdraw-before-registry",
        "unconfirmed",
        0,
    );
    empty_workspace(root);
    assert_eq!(fs::read(&control).unwrap(), before);
    run(root, "check", "original", "original_reserved", 0);
    empty_workspace(root);
    assert_eq!(fs::read(&control).unwrap(), before);
}

#[test]
fn admitted_registry_is_attributable_in_a_cold_process_after_withdrawal_blocks_its_peer() {
    let temp = fixture();
    let root = temp.path();
    run(root, "confirm", "original", "original_reserved", 0);
    run(
        root,
        "continue",
        "withdraw-after-registry-admission",
        "unconfirmed",
        0,
    );
    let workspace = root.join("workspace");
    assert_eq!(fs::read_dir(&workspace).unwrap().count(), 1);
    let registry = workspace.join("applicant-registry.sqlite3");
    let identity = ObjectWitness::original(&File::open(&registry).unwrap(), false).unwrap();
    let control = account_control(root).join("applicant-preparation.log");
    let before = fs::read(&control).unwrap();
    run(root, "check", "original", "original_registry_created", 0);
    let mut origin = File::open(&control).unwrap();
    assert!(
        matches!(history(&mut origin).unwrap().as_slice(), [Record::Reserved{..},Record::CreatingRegistry,Record::RegistryDurable{original}] if original == &identity)
    );
    assert_eq!(fs::read(&control).unwrap(), before);
    assert_eq!(fs::metadata(registry).unwrap().len(), 0);
    assert!(
        !workspace
            .join("applicant-registry.sqlite3-journal")
            .exists()
    );
}

fn allocation_fixture() -> tempfile::TempDir {
    let temp = fixture();
    let root = temp.path();
    let home = root.join("account");
    let parent = home.join("data/com.ejupilabs.kareero");
    for dir in [home.join("data"), parent.clone()] {
        fs::DirBuilder::new().mode(0o700).create(dir).unwrap();
    }
    let original = ObjectWitness::original(&File::open(&parent).unwrap(), true).unwrap();
    fs::write(
        root.join("native-workspace-witness"),
        serde_json::to_vec(&original).unwrap(),
    )
    .unwrap();
    fs::write(parent.join("saved-goal"), b"legacy goal fixture").unwrap();
    fs::write(
        parent.join("applicant-registry.sqlite3"),
        b"uncertain earlier registry",
    )
    .unwrap();
    temp
}
fn allocated_path(root: &Path) -> PathBuf {
    let original: PublishedControl =
        serde_json::from_slice(&fs::read(account_control(root).join("original.json")).unwrap())
            .unwrap();
    let child = uuid::Uuid::from_bytes(original.child_reservation.unwrap());
    root.join("account/data/com.ejupilabs.kareero")
        .join(format!("applicant-registry-{}", child.simple()))
}
#[test]
fn a_distinct_registry_workspace_is_reserved_under_the_native_parent_and_reopened_without_inheritance()
 {
    let temp = allocation_fixture();
    let root = temp.path();
    run(root, "check", "allocate-original", "unconfirmed", 0);
    assert!(!account_control(root).exists());
    run(root, "confirm", "allocate-original", "original_reserved", 0);
    let child = allocated_path(root);
    assert_eq!(fs::read_dir(&child).unwrap().count(), 0);
    let identity = ObjectWitness::original(&File::open(&child).unwrap(), true).unwrap();
    run(root, "confirm", "allocate-other-request", "unconfirmed", 0);
    run(root, "check", "allocate-original", "original_reserved", 0);
    run(
        root,
        "continue",
        "allocate-original",
        "original_pair_created",
        0,
    );
    run(
        root,
        "check",
        "allocate-original",
        "original_pair_created",
        0,
    );
    assert_eq!(
        ObjectWitness::original(&File::open(&child).unwrap(), true).unwrap(),
        identity
    );
    assert_eq!(fs::read_dir(&child).unwrap().count(), 2);
    for name in [
        "applicant-registry.sqlite3",
        "applicant-registry.sqlite3-journal",
    ] {
        assert_eq!(fs::metadata(child.join(name)).unwrap().len(), 0);
    }
    let parent = child.parent().unwrap();
    assert_eq!(
        fs::read(parent.join("saved-goal")).unwrap(),
        b"legacy goal fixture"
    );
    assert_eq!(
        fs::read(parent.join("applicant-registry.sqlite3")).unwrap(),
        b"uncertain earlier registry"
    );
}
#[test]
fn interrupted_workspace_creation_recovers_only_a_durable_original_child_or_a_never_attempted_reservation()
 {
    for point in 61..=64 {
        let temp = allocation_fixture();
        let root = temp.path();
        run(
            root,
            "confirm",
            &format!("allocate-cut-{point}"),
            "unused",
            point,
        );
        let child = allocated_path(root);
        let observed = match point {
            61 => "original_workspace_reserved",
            64 => "original_workspace_created",
            _ => "unconfirmed",
        };
        run(root, "check", "allocate-original", observed, 0);
        assert_eq!(child.exists(), point >= 63);
        let result = if point == 61 || point == 64 {
            "original_reserved"
        } else {
            "unconfirmed"
        };
        run(root, "continue", "allocate-original", result, 0);
        if child.exists() {
            assert_eq!(fs::read_dir(child).unwrap().count(), 0);
        }
    }
}
#[test]
fn a_preexisting_child_cannot_claim_a_fresh_reservation_and_a_missing_durable_child_stays_held() {
    let temp = allocation_fixture();
    let root = temp.path();
    run(root, "confirm", "allocate-cut-61", "unused", 61);
    let child = allocated_path(root);
    fs::DirBuilder::new().mode(0o700).create(&child).unwrap();
    run(root, "continue", "allocate-original", "unconfirmed", 0);
    assert_eq!(fs::read_dir(&child).unwrap().count(), 0);
    let temp = allocation_fixture();
    let root = temp.path();
    run(root, "confirm", "allocate-original", "original_reserved", 0);
    let child = allocated_path(root);
    fs::rename(&child, root.join("retained-original-child")).unwrap();
    for action in ["check", "confirm", "continue"] {
        run(root, action, "allocate-original", "unconfirmed", 0);
    }
    assert!(!child.exists());
}

#[test]
fn a_renumbered_disk_keeps_the_original_preparation_checkable_and_continuable() {
    let temp = allocation_fixture();
    let root = temp.path();
    run(root, "confirm", "allocate-original", "original_reserved", 0);
    let control = account_control(root);
    let records = || {
        (
            fs::read(control.join("original.json")).unwrap(),
            fs::read(control.join("applicant-preparation.log")).unwrap(),
        )
    };
    let original = records();
    run_renumbered(root, "check", "allocate-original", "original_reserved");
    assert_eq!(records(), original);
    // The continuation records the new numbers beside the old ones.
    run_renumbered(
        root,
        "continue",
        "allocate-original",
        "original_pair_created",
    );
    let mixed = records();
    assert_eq!(mixed.0, original.0);
    assert!(mixed.1.starts_with(&original.1));
    run_renumbered(root, "check", "allocate-original", "original_pair_created");
    run(
        root,
        "check",
        "allocate-original",
        "original_pair_created",
        0,
    );
    assert_eq!(records(), mixed);
}

#[test]
fn a_renumbered_disk_finishes_a_half_made_workspace_and_registry_pair() {
    let temp = allocation_fixture();
    let root = temp.path();
    run(root, "confirm", "allocate-cut-64", "unused", 64);
    run_renumbered(
        root,
        "check",
        "allocate-original",
        "original_workspace_created",
    );
    run_renumbered(root, "continue", "allocate-original", "original_reserved");

    let temp = fixture();
    let root = temp.path();
    run(root, "confirm", "original", "original_reserved", 0);
    run(
        root,
        "continue",
        "withdraw-after-registry-admission",
        "unconfirmed",
        0,
    );
    run_renumbered(root, "check", "original", "original_registry_created");
    run_renumbered(root, "continue", "original", "original_pair_created");
}

#[test]
fn a_renumbered_disk_still_refuses_replaced_objects_and_foreign_records() {
    let prepared = || {
        let temp = allocation_fixture();
        let root = temp.path();
        run(root, "confirm", "allocate-original", "original_reserved", 0);
        run(
            root,
            "continue",
            "allocate-original",
            "original_pair_created",
            0,
        );
        temp
    };
    let temp = prepared();
    let root = temp.path();
    for variation in ["allocate-other-owner", "allocate-other-request"] {
        run_renumbered(root, "check", variation, "unconfirmed");
    }
    let child = allocated_path(root);
    let control = account_control(root);
    for leaf in [
        control.join("original.json"),
        control.join("applicant-preparation.log"),
        child.join("applicant-registry.sqlite3"),
    ] {
        let held = root.join("held-original");
        fs::rename(&leaf, &held).unwrap();
        fs::copy(&held, &leaf).unwrap();
        run_renumbered(root, "check", "allocate-original", "unconfirmed");
        fs::rename(&held, &leaf).unwrap();
        run_renumbered(root, "check", "allocate-original", "original_pair_created");
    }
    // Another profile's publication does not speak for this one.
    let foreign = prepared();
    let publication = control.join("original.json");
    fs::write(
        &publication,
        fs::read(account_control(foreign.path()).join("original.json")).unwrap(),
    )
    .unwrap();
    run_renumbered(root, "check", "allocate-original", "unconfirmed");
}

#[test]
fn a_live_review_lends_only_its_completed_original_inactive_pair_to_passive_sqlite() {
    const SELECTOR: &str = "applicant_enrollment_bootstrap::linux::anchor::tests::a_live_review_lends_only_its_completed_original_inactive_pair_to_passive_sqlite";
    const CHILD: &str = "KAREERO_PASSIVE_PAIR_TEST";
    const COMPLETE: &str = "Original passive registry assertions completed";

    // A concurrent fork can inherit a writable descriptor until exec. Its
    // last close can then arrive during the immutable read. Keep other
    // workspace tests parallel while this fixture owns its writers alone.
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", SELECTOR, "--test-threads=1", "--nocapture"])
            .env(CHILD, SELECTOR)
            .output()
            .unwrap();
        let diagnostics = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success()
                && diagnostics.lines().filter(|line| *line == COMPLETE).count() == 1,
            "The isolated registry assertions did not complete: {diagnostics}"
        );
        return;
    }
    assert_eq!(env::var(CHILD).unwrap(), SELECTOR);
    verify_passive_registry_read();
    verify_late_writable_close();
    eprintln!("{COMPLETE}");
}

fn verify_late_writable_close() {
    let dir = fixture();
    let path = dir.path().join("closed-writer");
    let writer = File::create_new(&path).unwrap();
    let last_writer = writer.try_clone().unwrap();
    drop(writer);
    let initial = fs::read(&path).unwrap();
    let reader = File::open(&path).unwrap();
    let continuity = OriginalContinuity::new().unwrap();
    continuity.observe(&reader, true).unwrap();
    assert!(continuity.current());
    drop(last_writer);
    assert!(!continuity.current());
    assert_eq!(fs::read(&path).unwrap(), initial);
    assert!(!continuity.current());
}

fn verify_passive_registry_read() {
    use super::super::registry::{OriginalRegistryPair, RecordedPair};
    use private_sqlite::{PreparedPairCustody, PreparedPairResult, PreparedPairUse};

    struct ControlledInitializer;
    impl PreparedPairCustody for ControlledInitializer {
        fn originals_current(&self, _: PreparedPairUse) -> bool {
            true
        }
    }

    let temp = allocation_fixture();
    let root = temp.path();
    let workspace = root.join("account/data/com.ejupilabs.kareero");
    let account = root.join("account");
    let account_path = || HeldPath {
        directories: vec![File::open(&account).unwrap()],
        edges: Vec::new(),
        private_from: 0,
    };
    let read_with_check = |withdrawn, inspect: fn(&HeldControl<'_>)| {
        let parent = ReviewWorkspace::below_home(&workspace, &account, account_path()).unwrap();
        let withdrawal = std::rc::Rc::new(Withdrawal::default());
        if withdrawn {
            withdrawal.withdraw();
        }
        let original = Box::new(Review {
            allocate_child: true,
            withdrawal,
            original_grant: root.join("original-first-use-consumed"),
            workspace: File::open(&workspace).unwrap(),
            workspace_witness: parent.original.clone(),
            reviewed: ReviewedPreparation {
                operation: [1; 16],
                review: [2; 16],
                applicant: [3; 16],
                intent_digest: [4; 32],
                expected: ApplicantContext::DistinctNew {
                    proof_generation: [5; 16],
                },
            },
            owner: [6; 16],
        });
        let held = hold_below_home(
            Some(parent),
            account_path(),
            &[c"config".to_owned(), c"com.ejupilabs.kareero".to_owned()],
            original,
            ControlRequest {
                operation: [1; 16],
                context: [8; 16],
                action: Action::Check,
            },
            |_| {},
        )?;
        inspect(&held);
        allocation::read_initialized_registry(&held)
    };
    let read = |withdrawn| read_with_check(withdrawn, |_| {});

    run(root, "confirm", "allocate-original", "original_reserved", 0);
    assert!(read(false).is_err());
    run(
        root,
        "continue",
        "allocate-original",
        "original_pair_created",
        0,
    );
    assert!(read(false).is_err());
    let child_path = allocated_path(root);
    let main_path = child_path.join("applicant-registry.sqlite3");
    let journal_path = child_path.join("applicant-registry.sqlite3-journal");
    assert_eq!(fs::metadata(&main_path).unwrap().len(), 0);
    assert_eq!(fs::metadata(&journal_path).unwrap().len(), 0);

    let published: PublishedControl =
        serde_json::from_slice(&fs::read(account_control(root).join("original.json")).unwrap())
            .unwrap();
    let parent = File::open(&workspace).unwrap();
    let child = File::open(&child_path).unwrap();
    let origin = ControlOrigin {
        workspace: ObjectWitness::original(&child, true).unwrap(),
        ..published.origin
    };
    let main = open_child(&child, REGISTRY, libc::O_PATH).unwrap();
    let journal = open_child(&child, JOURNAL, libc::O_RDWR).unwrap();
    let recorded_parent = ObjectWitness::original(&parent, true).unwrap();
    let recorded_main = ObjectWitness::original(&main, false).unwrap();
    let recorded_journal = ObjectWitness::original(&journal, false).unwrap();
    let pair = OriginalRegistryPair {
        recorded: RecordedPair {
            parent: &recorded_parent,
            main: &recorded_main,
            journal: &recorded_journal,
        },
        control: &origin,
        parent_path: &workspace,
        parent: &parent,
        workspace_name: child_path.file_name().unwrap().to_str().unwrap(),
        workspace: &child,
        main: &main,
        journal: &journal,
    };
    assert_eq!(
        pair.initialize(&ControlledInitializer),
        PreparedPairResult::CommittedCandidate(())
    );
    drop(journal);
    let original_bytes = fs::read(&main_path).unwrap();
    let original_journal = fs::read(&journal_path).unwrap();
    assert!(read(false).unwrap());
    assert!(read(true).is_err());
    {
        let _restarted = crate::recorded_object::renumbered_disk::restart();
        assert!(
            read(false).unwrap(),
            "the original scope survives renumbering"
        );
        let copied = child_path.join("renumbered-original-journal");
        fs::rename(&journal_path, &copied).unwrap();
        fs::copy(&copied, &journal_path).unwrap();
        assert!(read(false).is_err(), "a copy stays refused");
        fs::remove_file(&journal_path).unwrap();
        fs::rename(&copied, &journal_path).unwrap();
    }
    let retained = child_path.join("original-journal");
    fs::rename(&journal_path, &retained).unwrap();
    fs::copy(&retained, &journal_path).unwrap();
    assert!(read(false).is_err());
    fs::remove_file(&journal_path).unwrap();
    fs::rename(&retained, &journal_path).unwrap();
    assert!(read(false).unwrap());
    assert_eq!(fs::read(main_path).unwrap(), original_bytes);
    assert_eq!(fs::read(journal_path).unwrap(), original_journal);

    // This is the unextended registry. A change to the publication must
    // hold even if JSON decoding would produce an identical object.
    assert!(
        read_with_check(false, |held| {
            assert!(held.rejoin_publication().is_ok());
            let mut wrong = held.original.clone();
            wrong.reviewed.applicant[0] ^= 1;
            assert!(require_original_scope(&wrong, held.review.as_ref()).is_err());
            let mut file =
                open_child(held.path.last(), ORIGINAL, libc::O_WRONLY | libc::O_APPEND).unwrap();
            file.write_all(b" ").unwrap();
            drop(file);
            let receipt = open_child(held.path.last(), ORIGINAL, libc::O_RDONLY).unwrap();
            let (_, same, _) = read_published_control(&held.path, &receipt).unwrap();
            assert!(same == held.original);
            assert!(held.rejoin_publication().is_err());
        })
        .is_err()
    );
}

#[test]
fn the_complete_original_is_compared_without_moving_the_control_cursor() {
    use std::{io::SeekFrom, os::unix::fs::FileExt};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("observed-control");
    let mut file = File::create_new(&path).unwrap();
    let expected = vec![93u8; 20_017];
    file.write_all(&expected).unwrap();
    file.seek(SeekFrom::Start(7)).unwrap();
    assert!(matches_original_bytes(&file, &expected));
    assert_eq!(file.stream_position().unwrap(), 7);
    file.write_all_at(&[92], 18_000).unwrap();
    assert!(!matches_original_bytes(&file, &expected));
    file.write_all_at(&[93], 18_000).unwrap();
    assert!(matches_original_bytes(&file, &expected));
    file.write_all_at(&[0], expected.len() as u64).unwrap();
    assert!(!matches_original_bytes(&file, &expected));
    file.set_len(expected.len() as u64 - 1).unwrap();
    assert!(!matches_original_bytes(&file, &expected));
    assert_eq!(file.stream_position().unwrap(), 7);
    file.set_len(0).unwrap();
    assert!(matches_original_bytes(&file, &[]));
    let unreadable = OpenOptions::new().write(true).open(&path).unwrap();
    assert!(!matches_original_bytes(&unreadable, &[]));
}
