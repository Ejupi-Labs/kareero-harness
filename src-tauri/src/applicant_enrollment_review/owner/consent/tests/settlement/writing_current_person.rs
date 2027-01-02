//! Existing-only writing eligibility and private visit regression observations.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::read_returning;
use crate::applicant_enrollment_commands::EnrollmentReceipt;
use crate::applicant_enrollment_review::owner::returning::read_observer::{self, Point};
use crate::applicant_enrollment_review::owner::writing::{
    WritingCompletion, WritingEligibility as Eligibility, WritingVisit,
    read_current_writing_for_test,
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ffi::CString,
    os::{
        fd::FromRawFd,
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    rc::Rc,
};

fn observe_original(config: &Path, location: &Path, during: impl FnOnce()) -> Eligibility {
    read_current_writing_for_test(config, location, during)
}

struct WritingVisitFixture {
    owner: ApplicantSetupReviews,
}

impl WritingVisitFixture {
    fn new() -> Self {
        Self {
            owner: ApplicantSetupReviews::default(),
        }
    }

    fn enter(&self) -> WritingVisit {
        let document = self.owner.writing_document().unwrap();
        self.owner.enter_writing_visit(document).unwrap()
    }

    fn leave(&self, visit: WritingVisit) {
        self.owner.leave_writing_visit(visit);
    }

    fn worker(&self, config: &Path, location: &Path, visit: WritingVisit) -> WritingCompletion {
        let completion = self.owner.read_writing_visit(config, location, visit);
        assert_eq!(completion.fixture_visit(), visit);
        completion
    }

    fn deliver(&self, visit: WritingVisit, completion: WritingCompletion) -> Eligibility {
        let result = self.owner.deliver_writing_visit(completion);
        eprintln!(
            "WRITING_CURRENT_PERSON_VISIT token={} outcome={result:?}",
            visit.fixture_id()
        );
        result
    }

    fn read(&self, config: &Path, location: &Path, visit: WritingVisit) -> Eligibility {
        let completion = self.worker(config, location, visit);
        self.deliver(visit, completion)
    }
}

fn assert_available(result: Eligibility) {
    assert_eq!(result, Eligibility::Eligible);
}

fn assert_held(result: Eligibility) {
    assert_eq!(result, Eligibility::Unavailable);
}

// Ordinary broad test runs omit the special fixture. Exact isolated runs must
// preserve this entry marker (using --show-output), otherwise they are unproved.
fn fixture() -> (PathBuf, PathBuf) {
    let paths = isolated_application_paths();
    assert_eq!(
        fs::read(paths.0.join("old-saved-item")).unwrap().as_slice(),
        b"synthetic existing saved item"
    );
    eprintln!("WRITING_CURRENT_PERSON_FIXTURE_ENTERED");
    paths
}

#[derive(Debug, PartialEq, Eq)]
struct ObjectRecord {
    device: u64,
    inode: u64,
    mode: u32,
    links: u64,
    content: Option<[u8; 32]>,
}

fn collect(path: &Path, root: &Path, records: &mut BTreeMap<PathBuf, ObjectRecord>) {
    let meta = fs::symlink_metadata(path).unwrap();
    assert!(meta.is_dir() || meta.is_file());
    let content = meta
        .is_file()
        .then(|| Sha256::digest(fs::read(path).unwrap()).into());
    assert!(
        records
            .insert(
                path.strip_prefix(root).unwrap().to_path_buf(),
                ObjectRecord {
                    device: meta.dev(),
                    inode: meta.ino(),
                    mode: meta.mode(),
                    links: meta.nlink(),
                    content,
                }
            )
            .is_none()
    );
    if meta.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            collect(&entry.unwrap().path(), root, records);
        }
    }
}

fn snapshot(config: &Path, location: &Path) -> BTreeMap<PathBuf, ObjectRecord> {
    let root = config.parent().unwrap().parent().unwrap();
    assert_eq!(location.parent().unwrap().parent().unwrap(), root);
    let mut records = BTreeMap::new();
    for path in [config.parent().unwrap(), location.parent().unwrap()] {
        collect(path, root, &mut records);
    }
    records
}

// Watch only the one owned synthetic fixture object, never a real profile.
// The watch spans the actual tested opener. Inventory reads happen outside it.
fn observed_open<T>(path: &Path, run: impl FnOnce() -> T) -> (T, bool) {
    let path = CString::new(path.as_os_str().as_bytes()).unwrap();
    let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    assert!(fd >= 0);
    let mut watch = unsafe { File::from_raw_fd(fd) };
    let registered =
        unsafe { libc::inotify_add_watch(fd, path.as_ptr(), libc::IN_OPEN | libc::IN_ACCESS) };
    assert!(registered >= 0);
    let result = run();
    let mut bytes = [0; 4096];
    let touched = match watch.read(&mut bytes) {
        Ok(n) => {
            assert!(n > 0);
            true
        }
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => false,
        Err(error) => panic!("watch failed: {error}"),
    };
    (result, touched)
}

fn without_opening<T>(path: &Path, run: impl FnOnce() -> T) -> T {
    let (result, touched) = observed_open(path, run);
    assert!(
        !touched,
        "an unexpected fixture object was opened, accessed or its watch was lost"
    );
    result
}

fn original_record(config: &Path) -> (EnrollmentReceipt, Uuid) {
    let body = completed_body(&config.join("applicant-enrollment").join(PUBLISHED)).unwrap();
    (
        serde_json::from_value(body["enrollment"]["receipt"].clone()).unwrap(),
        Uuid::parse_str(body["enrollment"]["writing_child"].as_str().unwrap()).unwrap(),
    )
}

fn writing_root(config: &Path, location: &Path) -> PathBuf {
    let (_, child) = original_record(config);
    reserved_child(config, location).join(format!("applicant-writing-{}", child.simple()))
}

fn assert_unchanged(config: &Path, location: &Path, expected: Eligibility) {
    let before = snapshot(config, location);
    let observed = observe_original(config, location, || {});
    assert_eq!(snapshot(config, location), before);
    assert_eq!(observed, expected);
}

#[test]
#[ignore = "needs an isolated account"]
fn first_settled_original_is_eligible_without_reading_writing_contents() {
    let (location, config) = fixture();
    let owner = ApplicantSetupReviews::default();
    let (_, proposal) = begin_named_window(&owner, &location, &config);
    assert!(matches!(
        owner.confirm_named(&config, &location, proposal.review_id),
        NamedEnrollmentResult::Confirmed {
            restart_verified: true,
            ..
        }
    ));
    let root = writing_root(&config, &location);
    let sentinel = root.join("synthetic-unrelated-opaque-marker");
    fs::write(&sentinel, b"synthetic metadata probe only").unwrap();
    fs::set_permissions(&sentinel, fs::Permissions::from_mode(0o600)).unwrap();
    let before = snapshot(&config, &location);
    assert_eq!(
        without_opening(&sentinel, || observe_original(&config, &location, || {})),
        Eligibility::Eligible
    );
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn independently_settled_original_is_eligible_after_cold_reopening() {
    let (location, config) = fixture();
    interrupt("complete", 86);
    assert_unchanged(&config, &location, Eligibility::Eligible);
}

#[test]
#[ignore = "needs an isolated account"]
fn absent_original_is_held_without_bootstrap() {
    let (location, config) = fixture();
    assert_unchanged(&config, &location, Eligibility::Unavailable);
}

#[test]
#[ignore = "needs an isolated account"]
fn committed_but_unpublished_original_is_held_without_recovery() {
    let (location, config) = fixture();
    interrupt("closed", 82);
    assert_unchanged(&config, &location, Eligibility::Unavailable);
}

#[test]
#[ignore = "needs an isolated account"]
fn incomplete_publication_is_held_without_repair() {
    let (location, config) = fixture();
    interrupt("renamed", 84);
    assert_unchanged(&config, &location, Eligibility::Unavailable);
}

#[test]
#[ignore = "needs an isolated account"]
fn moved_and_restored_original_during_projection_cannot_release_eligible() {
    let (location, config) = fixture();
    interrupt("complete", 86);
    let root = writing_root(&config, &location);
    let moved = root.with_extension("synthetic-moved");
    let before = snapshot(&config, &location);
    let mut calls = 0;
    let result = observe_original(&config, &location, || {
        calls += 1;
        fs::rename(&root, &moved).unwrap();
        fs::rename(&moved, &root).unwrap();
    });
    assert_eq!(
        calls, 1,
        "the native movement boundary must be reached once"
    );
    assert_eq!(result, Eligibility::Unavailable);
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn different_workspace_or_busy_original_is_held() {
    let (location, config) = fixture();
    interrupt("complete", 86);
    let alternate = location.with_extension("synthetic-alternate");
    fs::create_dir(&alternate).unwrap();
    fs::set_permissions(&alternate, fs::Permissions::from_mode(0o700)).unwrap();
    let before = snapshot(&config, &location);
    assert_eq!(
        observe_original(&config, &alternate, || {}),
        Eligibility::Unavailable
    );
    let lock = File::open(&config).unwrap();
    assert_eq!(
        unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
    assert_eq!(
        observe_original(&config, &location, || {}),
        Eligibility::Unavailable
    );
    drop(lock);
    assert_eq!(snapshot(&config, &location), before);
}

fn add_distinct_same_name_selection(config: &Path, location: &Path, original: &EnrollmentReceipt) {
    use rusqlite::params;
    let registry = reserved_child(config, location);
    let [operation, applicant, enrollment, selection, owner, child] =
        [42, 43, 44, 45, 46, 47].map(|v| [v; 16]);
    let intent = [60u8; 32];
    let directory = registry.join(format!(
        "applicant-writing-{}",
        Uuid::from_bytes(child).simple()
    ));
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
    let witness = serde_json::to_vec(
        &ObjectWitness::original(&File::open(directory).unwrap(), true).unwrap(),
    )
    .unwrap();
    // Select a different applicant only through the controlled enrollment fixture.
    with_selection_fixture(config, &registry, |db| {
        db.execute_batch("PRAGMA foreign_keys=ON; BEGIN IMMEDIATE;")
            .unwrap();
        db.execute(
            "INSERT INTO applicant_namespace_intents VALUES (?1,?2,?3,?4,?5,?6,?7,NULL,?8,?9)",
            params![
                operation,
                applicant,
                owner,
                intent,
                original.applicant_id.as_bytes().as_slice(),
                original.enrollment_generation.as_bytes().as_slice(),
                original.selection_generation.as_bytes().as_slice(),
                child,
                &witness
            ],
        )
        .unwrap();
        db.execute("INSERT INTO applicant_bindings VALUES (?1,?2,?3,?4,'Synthetic applicant','654321-abcdef')",
            params![applicant, enrollment, operation, &witness]).unwrap();
        db.execute(
            "INSERT INTO applicant_receipts VALUES (?1,1,'enrollment','selected',?2,?3,?4,?5,?6)",
            params![operation, owner, intent, applicant, enrollment, selection],
        )
        .unwrap();
        db.execute(
            "UPDATE applicant_selection SET applicant=?1,enrollment=?2,generation=?3 WHERE slot=1",
            params![applicant, enrollment, selection],
        )
        .unwrap();
        db.execute_batch("COMMIT;").unwrap();
    });
}

#[test]
#[ignore = "needs an isolated account"]
fn historical_original_is_held_when_distinct_same_name_applicant_is_selected() {
    let (location, config) = fixture();
    interrupt("complete", 86);
    let (original, _) = original_record(&config);
    add_distinct_same_name_selection(&config, &location, &original);
    // Verify independently that the historical enrollment still authenticates.
    read_returning(&config, &location, |value| {
        assert_eq!(value.original, original);
        assert_ne!(value.original, value.active);
    })
    .unwrap();
    assert_unchanged(&config, &location, Eligibility::Unavailable);
}

#[test]
#[ignore = "needs an isolated account"]
fn returning_to_original_with_later_selection_is_held() {
    use rusqlite::params;
    let (location, config) = fixture();
    interrupt("complete", 86);
    let (original, _) = original_record(&config);
    add_distinct_same_name_selection(&config, &location, &original);
    let registry = reserved_child(&config, &location);
    let later = [70u8; 16];
    with_selection_fixture(&config, &registry, |db| {
        db.execute_batch("PRAGMA foreign_keys=ON; BEGIN IMMEDIATE;")
            .unwrap();
        db.execute(
            "INSERT INTO applicant_receipts VALUES (?1,1,'selection','selected',?2,?3,?4,?5,?6)",
            params![
                [71u8; 16],
                [73u8; 16],
                [74u8; 32],
                original.applicant_id.as_bytes().as_slice(),
                original.enrollment_generation.as_bytes().as_slice(),
                later
            ],
        )
        .unwrap();
        db.execute(
            "UPDATE applicant_selection SET applicant=?1,enrollment=?2,generation=?3 WHERE slot=1",
            params![
                original.applicant_id.as_bytes().as_slice(),
                original.enrollment_generation.as_bytes().as_slice(),
                later
            ],
        )
        .unwrap();
        db.execute_batch("COMMIT;").unwrap();
    });
    read_returning(&config, &location, |value| {
        assert_eq!(value.original, original);
        assert_eq!(value.active.applicant_id, original.applicant_id);
        assert_eq!(
            value.active.enrollment_generation,
            original.enrollment_generation
        );
        assert_eq!(value.active.selection_generation, Uuid::from_bytes(later));
        assert_ne!(
            value.active.selection_generation,
            original.selection_generation
        );
    })
    .unwrap();
    assert_unchanged(&config, &location, Eligibility::Unavailable);
}

fn observed_return<T>(callback: impl FnMut(Point) + 'static, run: impl FnOnce() -> T) -> T {
    read_observer::install(callback);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
    read_observer::clear();
    match result {
        Ok(result) => result,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn retired_visit_does_not_open_and_existing_return_conflates_held() {
    let (location, config) = fixture();
    let visit = WritingVisitFixture::new();
    let unavailable = visit.enter();
    let before = snapshot(&config, &location);
    assert_held(visit.read(&config, &location, unavailable));
    assert_eq!(snapshot(&config, &location), before);
    interrupt("complete", 86);
    let token = visit.enter();
    assert_ne!(token, unavailable);
    visit.leave(token);
    let before = snapshot(&config, &location);
    let result = observed_return(
        |_| panic!("retired work reached an opener boundary"),
        || {
            without_opening(&config.join("applicant-enrollment").join(PUBLISHED), || {
                visit.read(&config, &location, token)
            })
        },
    );
    assert_held(result);
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn completed_old_return_remains_a_success_value_after_retirement() {
    let (location, config) = fixture();
    interrupt("complete", 86);
    let visit = WritingVisitFixture::new();
    let token = visit.enter();
    let before = snapshot(&config, &location);
    // The historical API keeps its original completed named-return value.
    let historical = ApplicantSetupReviews::default();
    let entry = historical
        .admit_return(NamedCheckTarget::ReturnEligibility {})
        .unwrap();
    let named = historical.returning_admitted(&config, &location, entry);
    assert!(
        historical
            .admit_return(NamedCheckTarget::LeaveReturn { reference: entry })
            .is_none()
    );
    assert!(
        matches!(named, NamedEnrollmentResult::ReturnAvailable { entry: value } if value == entry)
    );

    // The writing worker really observed eligibility, but an older completion
    // must not be delivered after retirement or change a newer visit.
    let completed = visit.worker(&config, &location, token);
    let observed = completed.fixture_outcome();
    assert_available(observed);
    eprintln!(
        "WRITING_CURRENT_PERSON_WORKER token={} outcome={observed:?}",
        token.fixture_id()
    );
    visit.leave(token);
    let newer = visit.enter();
    assert_ne!(token, newer);
    let newer_completion = visit.worker(&config, &location, newer);
    assert_available(newer_completion.fixture_outcome());
    let duplicate = observed_return(
        |_| panic!("a duplicate worker reached the opener boundary"),
        || visit.worker(&config, &location, newer),
    );
    assert_held(visit.owner.deliver_writing_visit(duplicate));
    visit.leave(token);
    assert_held(visit.deliver(token, completed));
    assert_available(visit.deliver(newer, newer_completion));
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn stale_leave_and_old_completion_preserve_new_visit_and_page_replacement_stops_open() {
    let (location, config) = fixture();
    interrupt("complete", 86);
    let visit = WritingVisitFixture::new();
    let older = visit.enter();
    let before = snapshot(&config, &location);
    let newer = visit.enter();
    assert_ne!(older, newer);
    visit.leave(older);
    assert_held(observed_return(
        |_| panic!("superseded work reached an opener boundary"),
        || visit.read(&config, &location, older),
    ));
    assert_available(visit.read(&config, &location, newer));
    let current = visit.enter();
    let document = visit.owner.writing_document().unwrap();
    visit.owner.page_replaced();
    assert_ne!(visit.owner.writing_document().unwrap(), document);
    assert!(visit.owner.enter_writing_visit(document).is_none());
    assert_held(observed_return(
        |_| panic!("replaced page reached an opener boundary"),
        || {
            without_opening(&config.join("applicant-enrollment").join(PUBLISHED), || {
                visit.read(&config, &location, current)
            })
        },
    ));
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn suspension_winning_before_native_opener_never_opens_the_settlement() {
    let (location, config) = fixture();
    interrupt("complete", 86);
    let visit = WritingVisitFixture::new();
    let token = visit.enter();
    let owner = visit.owner.clone();
    let before = snapshot(&config, &location);
    let points = Rc::new(RefCell::new(Vec::new()));
    let recorded = points.clone();
    let (result, touched) = observed_return(
        move |point| {
            recorded.borrow_mut().push(point);
            if point == Point::BeforeOpen {
                assert!(owner.leave_writing_visit(token));
            }
        },
        || {
            observed_open(&config.join("applicant-enrollment").join(PUBLISHED), || {
                visit.read(&config, &location, token)
            })
        },
    );
    assert_held(result);
    assert_eq!(snapshot(&config, &location), before);
    let points = points.borrow();
    assert_eq!(
        points.iter().filter(|&&p| p == Point::BeforeOpen).count(),
        1
    );
    let admitted = points.iter().filter(|&&p| p == Point::OpenCall).count();
    let projected = points
        .iter()
        .filter(|&&p| p == Point::BeforeProjection)
        .count();
    assert_eq!(
        (admitted, projected, touched),
        (0, 0, false),
        "retirement must precede the real native opener call"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn suspension_while_original_custody_is_held_preserves_new_visit_and_cleans_up() {
    let (location, config) = fixture();
    interrupt("complete", 86);
    let visit = WritingVisitFixture::new();
    let token = visit.enter();
    let owner = visit.owner.clone();
    let account = config.clone();
    let points = Rc::new(RefCell::new(Vec::new()));
    let recorded = points.clone();
    let replacement = Rc::new(RefCell::new(None));
    let created = replacement.clone();
    let before = snapshot(&config, &location);
    let result = observed_return(
        move |point| {
            recorded.borrow_mut().push(point);
            if point == Point::BeforeProjection {
                let competing = File::open(&account).unwrap();
                assert_eq!(
                    unsafe { libc::flock(competing.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
                    -1
                );
                assert_eq!(
                    std::io::Error::last_os_error().kind(),
                    std::io::ErrorKind::WouldBlock
                );
                assert!(owner.leave_writing_visit(token));
                let next = owner
                    .enter_writing_visit(owner.writing_document().unwrap())
                    .unwrap();
                assert_ne!(next, token);
                assert!(created.replace(Some(next)).is_none());
            }
        },
        || visit.read(&config, &location, token),
    );
    assert_held(result);
    assert_eq!(
        &*points.borrow(),
        &[Point::BeforeOpen, Point::OpenCall, Point::BeforeProjection]
    );
    let after_lock = File::open(&config).unwrap();
    assert_eq!(
        unsafe { libc::flock(after_lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
    drop(after_lock);
    let newer = replacement
        .borrow()
        .expect("replacement admitted at the held projection");
    visit.leave(token);
    assert_available(visit.read(&config, &location, newer));
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn same_named_replacement_writing_root_is_held_without_repair() {
    let (location, config) = fixture();
    interrupt("complete", 86);
    let original = writing_root(&config, &location);
    let held = original.with_extension("synthetic-original");
    fs::rename(&original, &held).unwrap();
    fs::create_dir(&original).unwrap();
    fs::set_permissions(&original, fs::Permissions::from_mode(0o700)).unwrap();
    assert_unchanged(&config, &location, Eligibility::Unavailable);
    fs::remove_dir(&original).unwrap();
    fs::rename(&held, &original).unwrap();
}

#[test]
#[ignore = "needs an isolated account"]
fn another_config_route_does_not_inherit_the_original() {
    let (location, config) = fixture();
    interrupt("complete", 86);
    let alternate = config.with_extension("synthetic-alternate-config");
    fs::create_dir(&alternate).unwrap();
    fs::set_permissions(&alternate, fs::Permissions::from_mode(0o700)).unwrap();
    let before = snapshot(&config, &location);
    assert_eq!(
        observe_original(&alternate, &location, || {}),
        Eligibility::Unavailable
    );
    assert_eq!(snapshot(&config, &location), before);
}

mod local_letter_preparation;
pub(crate) use local_letter_preparation::local_letter_test_owner;

mod protected_operation;

mod store_initialization;

mod writing_command;
