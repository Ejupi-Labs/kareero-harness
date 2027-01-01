//! First creation and passive readback through the real current-applicant hold.
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::{
        Unconfirmed,
        anchor::{
            FirstApplicantAuthority, HeldWritingOwner, WritingAccess, route_checks,
            writing_store::{
                self, DirectionAction, DirectionContent, DirectionIntent, PendingWritingStore,
                WritingStoreInitialization, WritingStoreObservation, WritingStorePoint,
                WritingStoreRequest, WritingStoreState,
            },
        },
    },
    applicant_enrollment_review::owner::{
        Request as NamedReviewRequest, writing::ProtectedWritingCompletion,
    },
    saved_goal_entries::{
        ApplicantAuthority, ApplicantPurpose, ApplicantSelection, SavedGoalFeature,
        assert_personal_opening_directory_capacity, write_personal_opening_cycle,
    },
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::{io::ErrorKind, os::unix::fs::OpenOptionsExt, process::Command};

// The fixed sibling leaves the existing personal-assessment directory and its
// finite entry budget alone. The owner record is independent of the pair.
const NAMESPACE: &str = "writing-preferences";
const OWNER_RECORD: &str = "writing-preferences.owner.json";
const HISTORY_RECORD: &str = "writing-preferences.history";
const MAIN: &str = "direction.sqlite3";
const JOURNAL: &str = "direction.sqlite3-journal";

pub(super) struct StorePaths {
    pub(super) root: PathBuf,
    workspace: PathBuf,
    namespace: PathBuf,
    pub(super) record: PathBuf,
    pub(super) main: PathBuf,
    journal: PathBuf,
}

impl StorePaths {
    pub(super) fn original(config: &Path, location: &Path) -> Self {
        let root = writing_root(config, location);
        let workspace = reserved_child(config, location);
        let namespace = workspace.join(NAMESPACE);
        Self {
            root,
            workspace,
            record: config.join("applicant-enrollment").join(OWNER_RECORD),
            main: namespace.join(MAIN),
            journal: namespace.join(JOURNAL),
            namespace,
        }
    }

    pub(super) fn history(&self) -> PathBuf {
        self.record.with_file_name(HISTORY_RECORD)
    }

    fn absent(&self) {
        assert!(!self.record.exists());
        assert!(!self.namespace.exists());
    }

    fn owner_state(&self) -> Value {
        // Read the original record independently of the storage adapter. The
        // last complete JSON record identifies the durable reservation state.
        let contents = fs::read_to_string(&self.record).unwrap();
        assert!(contents.ends_with('\n'));
        serde_json::from_str(contents.lines().last().unwrap()).unwrap()
    }

    fn assert_pair(&self) {
        for path in [&self.main, &self.journal] {
            let meta = fs::symlink_metadata(path).unwrap();
            assert!(meta.is_file());
            assert_eq!(meta.mode() & 0o7777, 0o600);
            assert_eq!(meta.uid(), unsafe { libc::geteuid() });
            assert_eq!(meta.nlink(), 1);
        }
        assert_ne!(witness(&self.main, false), witness(&self.journal, false));
        let entries = fs::read_dir(&self.namespace)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            entries,
            std::collections::BTreeSet::from([MAIN.to_owned(), JOURNAL.to_owned()])
        );
        assert_eq!(
            fs::metadata(&self.namespace).unwrap().mode() & 0o7777,
            0o700
        );
    }

    fn assert_genesis(&self, receipt: &EnrollmentReceipt) {
        self.assert_pair();
        // The real pager has closed. This independent SQLite reader does not
        // interpret an empty directory or an absent database as a genesis.
        let db = Connection::open_with_flags(&self.main, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(
            db.query_row("PRAGMA quick_check", [], |row| row.get::<_, String>(0))
                .unwrap(),
            "ok"
        );
        let subject: (u8, Vec<u8>, Vec<u8>, Vec<u8>) = db
            .query_row(
                "SELECT version, applicant, enrollment, selection
                   FROM writing_preference_store WHERE slot=1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            subject,
            (
                1,
                receipt.applicant_id.as_bytes().to_vec(),
                receipt.enrollment_generation.as_bytes().to_vec(),
                receipt.selection_generation.as_bytes().to_vec(),
            )
        );
        let counts: (i64, i64, i64, i64, i64) = db
            .query_row(
                "SELECT (SELECT count(*) FROM writing_preference_store),
                        (SELECT count(*) FROM writing_direction_head),
                        (SELECT revision FROM writing_direction_head WHERE slot=1),
                        (SELECT count(*) FROM writing_direction_revisions),
                        (SELECT count(*) FROM writing_direction_operations)",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(counts, (1, 1, 0, 0, 0));
        db.close().unwrap();
    }

    fn assert_settled(&self, receipt: &EnrollmentReceipt) {
        self.assert_genesis(receipt);
        let record = self.owner_state();
        assert_eq!(record["version"], 2);
        assert_eq!(record["state"], "complete");
        assert_eq!(record["principal"], unsafe { libc::geteuid() });
        assert_eq!(record["receipt"], to_value(receipt).unwrap());
        let history = self.history();
        for (field, path, directory) in [
            ("record", &self.record, false),
            ("workspace", &self.workspace, true),
            ("writing_directory", &self.root, true),
            ("namespace", &self.namespace, true),
            ("main", &self.main, false),
            ("journal", &self.journal, false),
            ("history", &history, false),
        ] {
            assert_eq!(record[field], to_value(witness(path, directory)).unwrap());
        }
        assert!(!fs::read(history).unwrap().is_empty());
    }
}

fn witness(path: &Path, directory: bool) -> ObjectWitness {
    ObjectWitness::original(&File::open(path).unwrap(), directory).unwrap()
}

#[derive(Clone, Copy)]
enum Request {
    Initialize,
    SetUp,
    Open,
    Check(Uuid),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum StoreResult {
    Unavailable,
    Empty,
    OperationUnconfirmed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum StorePoint {
    ReservationDurable,
    PairDurable,
    GenesisClosed,
    ReadOriginalClosed,
}

struct Candidate<'a> {
    owner: ApplicantSetupReviews,
    initialization: RefCell<Option<WritingStoreInitialization>>,
    config: &'a Path,
    location: &'a Path,
    /// A test which watches the answers itself turns the count off.
    counted: bool,
}

impl<'a> Candidate<'a> {
    fn new(config: &'a Path, location: &'a Path) -> Self {
        Self {
            owner: ApplicantSetupReviews::default(),
            initialization: RefCell::new(None),
            config,
            location,
            counted: true,
        }
    }

    fn authorized(
        config: &'a Path,
        location: &'a Path,
        initialization: WritingStoreInitialization,
    ) -> Self {
        Self {
            initialization: RefCell::new(Some(initialization)),
            ..Self::new(config, location)
        }
    }

    // Bind the fixture's independent observations to the real protected
    // storage operation, and its separate native release.
    fn compute(
        &self,
        access: WritingAccess,
        request: Request,
        mut observe: impl FnMut(StorePoint) -> Result<(), Unconfirmed>,
    ) -> (ProtectedWritingCompletion<PendingWritingStore>, bool) {
        let visit = self
            .owner
            .enter_writing_visit(self.owner.writing_document().unwrap())
            .unwrap();
        let mut entered = false;
        let completed = self.owner.use_protected_writing(
            self.config,
            self.location,
            visit,
            access,
            |held: &HeldWritingOwner<'_>| {
                entered = true;
                assert!(held.current());
                let mut initialization = self.initialization.borrow_mut();
                let request = match request {
                    Request::Initialize => WritingStoreRequest::Initialize(&mut initialization),
                    Request::SetUp => WritingStoreRequest::SetUp,
                    Request::Open => WritingStoreRequest::Open,
                    Request::Check(operation) => WritingStoreRequest::Check(operation),
                };
                let observe = |point: WritingStorePoint| {
                    let point = match point {
                        WritingStorePoint::ReservationDurable => StorePoint::ReservationDurable,
                        WritingStorePoint::PairDurable => StorePoint::PairDurable,
                        WritingStorePoint::GenesisClosed => StorePoint::GenesisClosed,
                        WritingStorePoint::ReadOriginalClosed => StorePoint::ReadOriginalClosed,
                        WritingStorePoint::IntentStarted
                        | WritingStorePoint::IntentPairClosed
                        | WritingStorePoint::IntentDurable
                        | WritingStorePoint::SuccessorStarted
                        | WritingStorePoint::SuccessorPairClosed
                        | WritingStorePoint::SuccessorClosed => {
                            return Ok(());
                        }
                    };
                    observe(point)
                };
                let run = || writing_store::prepare(held, request, observe);
                if self.counted {
                    route_checks::few_in_each_answer_unless_refused(run)
                } else {
                    run()
                }
            },
        );
        (completed, entered)
    }

    fn release(&self, completion: ProtectedWritingCompletion<PendingWritingStore>) -> StoreResult {
        match self
            .owner
            .deliver_protected_writing_with(
                self.config,
                self.location,
                completion,
                |held, pending| pending.release(held),
            )
            .and_then(|released| released.outcome().ok())
        {
            Some(WritingStoreObservation {
                outcome: WritingStoreState::Open,
                snapshot,
                ..
            }) if snapshot.current.is_none()
                && snapshot.pending.is_none()
                && snapshot.recent_change.is_none() =>
            {
                StoreResult::Empty
            }
            Some(WritingStoreObservation {
                outcome: WritingStoreState::OperationUnconfirmed,
                ..
            }) => StoreResult::OperationUnconfirmed,
            _ => StoreResult::Unavailable,
        }
    }

    fn run_with(
        &self,
        access: WritingAccess,
        request: Request,
        observe: impl FnMut(StorePoint) -> Result<(), Unconfirmed>,
    ) -> (bool, StoreResult) {
        let (completion, entered) = self.compute(access, request, observe);
        (entered, self.release(completion))
    }

    fn run(&self, access: WritingAccess, request: Request) -> (bool, StoreResult) {
        self.run_with(access, request, |_| Ok(()))
    }

    fn initialize(&self) -> (bool, StoreResult) {
        self.run(WritingAccess::Write, Request::Initialize)
    }

    fn open(&self) -> (bool, StoreResult) {
        self.run(WritingAccess::Read, Request::Open)
    }

    fn check(&self) -> (bool, StoreResult) {
        self.run(WritingAccess::Read, Request::Check(Uuid::new_v4()))
    }

    /// Save a writing preference through the protected store, and return the
    /// direction which it settled.
    fn save_preference(&self, base: u64, direction: Option<Uuid>) -> Option<Uuid> {
        let content = DirectionContent {
            wording: "Keep it short.".into(),
            languages: vec!["it".into()],
        };
        let intent = DirectionIntent {
            operation: Uuid::new_v4(),
            expected_base: base,
            action: match direction {
                Some(direction) => DirectionAction::Revise { direction, content },
                None => DirectionAction::Save(content),
            },
        };
        let visit = self
            .owner
            .enter_writing_visit(self.owner.writing_document().unwrap())
            .unwrap();
        let pending = self.owner.use_protected_writing(
            self.config,
            self.location,
            visit,
            WritingAccess::Write,
            |held| writing_store::prepare(held, WritingStoreRequest::Commit(intent), |_| Ok(())),
        );
        let released = self.owner.deliver_protected_writing_with(
            self.config,
            self.location,
            pending,
            |held, pending| pending.release(held),
        );
        match released?.outcome().ok()?.outcome {
            WritingStoreState::Settled { current, .. } => Some(current.direction),
            _ => None,
        }
    }

    /// Open the store with `change` made at `between` of one answer, and say
    /// whether that answer allowed the file operation.
    fn answer_while_opening(
        mut self,
        between: route_checks::Between,
        change: impl FnOnce() + 'static,
    ) -> bool {
        self.counted = false;
        let ((completion, _), allowed) = route_checks::answer_to_a_change(between, change, || {
            self.compute(WritingAccess::Read, Request::Open, |_| Ok(()))
        });
        assert_ne!(self.release(completion), StoreResult::Empty);
        allowed
    }
}

pub(super) fn begin_named_window_for_writing(
    owner: &ApplicantSetupReviews,
    location: &Path,
    config: &Path,
) -> (NamedReviewRequest, ApplicantReviewPresentation) {
    let ReviewStatus::Generation { generation } = owner.review(ReviewAction::ReadGeneration, None)
    else {
        panic!("review generation");
    };
    let request = NamedReviewRequest {
        predecessor: generation,
        request_id: Uuid::new_v4(),
    };
    let ReviewStatus::NamedProposal { presentation } = owner.review_for_window(
        ReviewAction::ReviewNamedNewForWriting {
            request,
            display_name: "Synthetic applicant".into(),
        },
        Some(location),
        Some(config),
    ) else {
        panic!("eligible original named Review with empty writing setup");
    };
    (request, presentation)
}

fn fresh_original_at(
    location: &Path,
    config: &Path,
) -> (EnrollmentReceipt, WritingStoreInitialization) {
    let owner = ApplicantSetupReviews::default();
    let (_, proposal) = begin_named_window_for_writing(&owner, location, config);
    let (receipt, permit) = owner
        .confirm_named_for_writing_store(config, location, proposal.review_id)
        .expect("a positively settled fresh applicant must enter this store fixture");
    assert_eq!(original_record(config).0, receipt);
    assert_eq!(original_settlement_counts(config, location), [1, 1, 1, 1]);
    // Even the original live confirmation can only perform a warm Check now.
    assert!(
        owner
            .confirm_named_for_writing_store(config, location, proposal.review_id)
            .is_err()
    );
    let paths = StorePaths::original(config, location);
    paths.absent();
    assert!(!paths.history().exists());
    (receipt, permit)
}

fn first_original() -> (
    PathBuf,
    PathBuf,
    EnrollmentReceipt,
    WritingStoreInitialization,
) {
    let (location, config) = fixture();
    let (receipt, permit) = fresh_original_at(&location, &config);
    eprintln!("STORE_WRITING_FIXTURE_ENTERED");
    (location, config, receipt, permit)
}

// The command-boundary fixture must start with the same independently
// authorized and positively checked synthetic store as the native cases.
pub(super) fn initialized_command_applicant() -> (PathBuf, PathBuf, EnrollmentReceipt) {
    let (location, config, receipt, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    let before = snapshot(&config, &location);
    let initializer = Candidate::authorized(&config, &location, permit);
    require_created(&initializer, &paths, &receipt);
    unchanged_outside_store(&before, &config, &location, &paths);
    (location, config, receipt)
}

#[test]
#[ignore = "needs an isolated account"]
fn each_fact_of_the_writing_pair_refuses_in_its_own_answer() {
    use route_checks::{Between, Waits};
    type Change = Box<dyn FnOnce()>;
    // The object and its name stay the same.
    fn add_one_byte(original: PathBuf) -> Change {
        Box::new(move || {
            let mut file = fs::OpenOptions::new().append(true).open(original).unwrap();
            std::io::Write::write_all(&mut file, b" ").unwrap();
        })
    }
    let (location, config, _) = initialized_command_applicant();
    let paths = StorePaths::original(&config, &location);
    let journal = paths.journal.clone();
    let away = paths.workspace.join("journal-away");
    let third = paths.namespace.join("a-third-file");
    let history = paths.history();
    let originals =
        [&paths.record, &history, &paths.main].map(|path| (path.clone(), fs::read(path).unwrap()));
    for between in [Between::RouteAndOwnFacts, Between::OwnFactsAndRoute] {
        let mut changes: Vec<(&str, Change)> = originals
            .iter()
            .map(|(path, _)| ("a longer file", add_one_byte(path.clone())))
            .collect();
        let (moved, kept) = (journal.clone(), away.clone());
        changes.push((
            "a journal moved away and back",
            Box::new(move || {
                fs::rename(&moved, &kept).unwrap();
                fs::rename(&kept, &moved).unwrap();
            }),
        ));
        let added = third.clone();
        changes.push((
            "a third file",
            Box::new(move || drop(File::create_new(added).unwrap())),
        ));
        for (index, (what, change)) in changes.into_iter().enumerate() {
            let candidate = Candidate::new(&config, &location);
            assert!(
                !candidate.answer_while_opening(between, change),
                "{what} ({index}) was accepted {between:?}"
            );
            for (path, bytes) in &originals {
                fs::write(path, bytes).unwrap();
            }
            if third.exists() {
                fs::remove_file(&third).unwrap();
            }
            assert_eq!(
                Candidate::new(&config, &location).open(),
                (true, StoreResult::Empty),
                "the store stayed refused after {what} ({index})"
            );
        }
    }
    // A save watches the contents until SQLite is admitted to change them. Its
    // last question before that, and the one which admits the change until it
    // moves the watch, must see a database which grew.
    let save =
        |base, direction| Candidate::new(&config, &location).save_preference(base, direction);
    let direction = save(0, None).expect("the first preference was not saved");
    // Count a save from the state from which the refused ones start.
    let files = [&paths.record, &history, &paths.main, &journal];
    let originals = files.map(|path| fs::read(path).unwrap());
    let restore = || {
        for (path, bytes) in files.into_iter().zip(&originals) {
            fs::write(path, bytes).unwrap();
        }
    };
    let (saved, first) = route_checks::first_change(|| save(1, Some(direction)));
    assert!(saved.is_some(), "the counted preference was not saved");
    restore();
    for (waits, between) in [
        (Waits::After(first - 1), Between::RouteAndOwnFacts),
        (Waits::After(first - 1), Between::OwnFactsAndRoute),
        (Waits::Admission, Between::RouteAndOwnFacts),
    ] {
        let candidate = Candidate::new(&config, &location);
        let (saved, allowed) = route_checks::answer_to_a_change_of(
            waits,
            between,
            add_one_byte(paths.main.clone()),
            || candidate.save_preference(1, Some(direction)),
        );
        assert!(
            !allowed,
            "a save accepted a longer database {between:?} {waits:?}"
        );
        assert!(
            saved.is_none(),
            "a preference was saved into a longer database"
        );
        let mut longer = originals[2].clone();
        longer.push(b' ');
        assert!(
            fs::read(&paths.main).unwrap() == longer,
            "SQLite wrote the database"
        );
        restore();
    }
    assert!(save(1, Some(direction)).is_some());
    println!("\nKAREERO_WRITING_CHECK each_fact_of_the_writing_pair_refuses_in_its_own_answer");
}

fn selection(receipt: &EnrollmentReceipt) -> ApplicantSelection {
    ApplicantSelection {
        applicant_id: receipt.applicant_id,
        enrollment_generation: receipt.enrollment_generation,
        selection_generation: receipt.selection_generation,
    }
}

fn assert_other_authorities(config: &Path, location: &Path, selected: ApplicantSelection) {
    let issuer = FirstApplicantAuthority::new(config.to_owned());
    let root = writing_root(config, location);
    for (purpose, assessment) in [
        (ApplicantPurpose::Capture, false),
        (
            ApplicantPurpose::Feature(SavedGoalFeature::VerifiedOpenings),
            false,
        ),
        (ApplicantPurpose::OpeningFacts, false),
        (ApplicantPurpose::OpeningReview, false),
        (ApplicantPurpose::OpeningCommit, true),
        (ApplicantPurpose::OpeningHistory, true),
    ] {
        issuer
            .with_purpose_hold(purpose, location, Uuid::new_v4(), &mut |held| {
                assert_eq!(held.selection()?, selected);
                assert_eq!(held.assessment_writing_root().is_some(), assessment);
                if let Some(assessment) = held.assessment_writing_root() {
                    assert_eq!(
                        ObjectWitness::original(assessment, true).unwrap(),
                        witness(&root, true)
                    );
                }
                Ok(())
            })
            .unwrap();
    }
    let company = ApplicantPurpose::Feature(SavedGoalFeature::FollowedCompanies);
    issuer
        .with_purpose_hold(company, location, Uuid::new_v4(), &mut |held| {
            assert_eq!(held.selection()?, selected);
            assert!(held.company_writing_root().is_none());
            assert!(held.assessment_writing_root().is_none());
            Ok(())
        })
        .unwrap();
    assert!(issuer.permits(ApplicantPurpose::PriorApplicationHistory));
    assert!(!issuer.permits(ApplicantPurpose::AssessmentHistory));
}

fn unchanged_outside_store(
    before: &BTreeMap<PathBuf, ObjectRecord>,
    config: &Path,
    location: &Path,
    paths: &StorePaths,
) {
    let case = config.parent().unwrap().parent().unwrap();
    let namespace = paths.namespace.strip_prefix(case).unwrap();
    let record = paths.record.strip_prefix(case).unwrap();
    let history_path = paths.history();
    let history = history_path.strip_prefix(case).unwrap();
    let mut after = snapshot(config, location);
    // The verified workspace gains exactly one child directory. Its link
    // count is the only expected change outside the new fixed names.
    if paths.namespace.is_dir() {
        let parent = paths.workspace.strip_prefix(case).unwrap();
        let old = &before[parent];
        let current = after.get_mut(parent).unwrap();
        assert!(current.links == old.links || current.links == old.links + 1);
        current.links = old.links;
    }
    after.retain(|name, _| name != record && name != history && !name.starts_with(namespace));
    assert_eq!(&after, before);
}

fn original_inventory(config: &Path, location: &Path, paths: &StorePaths) -> (String, u64) {
    let case = config.parent().unwrap().parent().unwrap();
    let namespace = paths.namespace.strip_prefix(case).unwrap();
    let record = paths.record.strip_prefix(case).unwrap();
    let history_path = paths.history();
    let history = history_path.strip_prefix(case).unwrap();
    let workspace = paths.workspace.strip_prefix(case).unwrap();
    let mut objects = snapshot(config, location);
    let workspace_entry = objects.get_mut(workspace).unwrap();
    let workspace_links = workspace_entry.links;
    // The sibling changes only its parent link count on supporting filesystems.
    // Carry that count separately, and hash every other original field.
    workspace_entry.links = 0;
    objects.retain(|name, _| name != record && name != history && !name.starts_with(namespace));
    let rows = objects
        .iter()
        .map(|(name, entry)| {
            (
                name,
                entry.device,
                entry.inode,
                entry.mode,
                entry.links,
                entry.content,
            )
        })
        .collect::<Vec<_>>();
    let bytes = serde_json::to_vec(&rows).unwrap();
    (format!("{:x}", Sha256::digest(bytes)), workspace_links)
}

fn assert_passively_unavailable(candidate: &Candidate<'_>) {
    let before = snapshot(candidate.config, candidate.location);
    assert_eq!(candidate.open(), (true, StoreResult::Unavailable));
    assert_eq!(candidate.check(), (true, StoreResult::Unavailable));
    assert_eq!(snapshot(candidate.config, candidate.location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn passive_open_and_check_never_create_a_store() {
    let (location, config, _, permit) = first_original();
    let candidate = Candidate::authorized(&config, &location, permit);
    let paths = StorePaths::original(&config, &location);
    assert_passively_unavailable(&candidate);
    paths.absent();
    assert!(!paths.history().exists());
    assert_available(observe_original(&config, &location, || {}));
}

#[test]
#[ignore = "needs an isolated account"]
fn explicit_initialization_creates_a_closed_original_pair_and_cold_empty() {
    let (location, config, receipt, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    let selected = selection(&receipt);
    assert_other_authorities(&config, &location, selected);
    let before = snapshot(&config, &location);
    let candidate = Candidate::authorized(&config, &location, permit);
    let outcome = candidate.initialize();
    eprintln!("STORE_WRITING_INITIALIZE outcome={outcome:?}");
    assert_eq!(
        outcome,
        (true, StoreResult::Empty),
        "explicit native creation must establish the empty genesis"
    );
    paths.assert_settled(&receipt);
    unchanged_outside_store(&before, &config, &location, &paths);
    assert_other_authorities(&config, &location, selected);
    let settled = snapshot(&config, &location);
    let cold = Candidate::new(&config, &location);
    let other_reader = independent_lock(&paths.root, libc::LOCK_SH).unwrap();
    assert_eq!(cold.open(), (true, StoreResult::Empty));
    assert_eq!(cold.check(), (true, StoreResult::OperationUnconfirmed));
    assert_eq!(cold.initialize(), (false, StoreResult::Unavailable));
    drop(other_reader);
    // Reinitialization may never replace or reset the existing owner and pair.
    let repeated = cold.initialize();
    assert!(matches!(
        repeated,
        (true, StoreResult::Empty | StoreResult::Unavailable)
    ));
    assert_eq!(snapshot(&config, &location), settled);
    let (_, module) = module_path!().split_once("::").unwrap();
    let selector = format!("{module}::read_completed_store_in_child");
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            selector.as_str(),
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "cold read child failed: {}",
        String::from_utf8_lossy(&child.stderr)
    );
    let stdout = String::from_utf8_lossy(&child.stdout);
    assert!(stdout.contains(selector.as_str()) && stdout.contains("1 passed"));
    assert!(String::from_utf8_lossy(&child.stderr).contains("STORE_WRITING_COLD_READ"));
    eprintln!("STORE_WRITING_COLD_SUBPROCESS_CONFIRMED");
    assert_eq!(snapshot(&config, &location), settled);
}

#[test]
#[ignore = "launched by the completed ordinary writing-store fixture"]
fn read_completed_store_in_child() {
    let (location, config) = isolated_application_paths();
    let receipt = original_record(&config).0;
    StorePaths::original(&config, &location).assert_settled(&receipt);
    let candidate = Candidate::new(&config, &location);
    assert_eq!(candidate.open(), (true, StoreResult::Empty));
    assert_eq!(candidate.check(), (true, StoreResult::OperationUnconfirmed));
    eprintln!("STORE_WRITING_COLD_READ");
}

fn run_interrupted_writer(point: StorePoint, config: &Path, location: &Path) {
    let (label, exit_code) = match point {
        StorePoint::ReservationDurable => ("reservation", 91),
        StorePoint::PairDurable => ("pair", 92),
        StorePoint::GenesisClosed => ("genesis", 93),
        StorePoint::ReadOriginalClosed => unreachable!(),
    };
    let (_, module) = module_path!().split_once("::").unwrap();
    let selector = format!("{module}::interrupt_store_writer_in_child");
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            selector.as_str(),
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("KAREERO_WRITING_STORE_CUT", label)
        .output()
        .unwrap();
    let trace = String::from_utf8_lossy(&child.stderr);
    eprintln!(
        "STORE_WRITING_INTERRUPT point={point:?} child={:?} trace={trace}",
        child.status.code()
    );
    assert_eq!(
        child.status.code(),
        Some(exit_code),
        "a durable native creation cut must be reached before interruption"
    );
    assert!(trace.contains("STORE_WRITING_DURABLE_CUT"));
    assert!(trace.contains("STORE_WRITING_FIXTURE_ENTERED"));
    let original = trace
        .lines()
        .find_map(|line| line.strip_prefix("STORE_WRITING_ORIGINAL_INVENTORY "))
        .expect("the child retained the independently settled original inventory");
    let (expected_digest, expected_links) = original.split_once(' ').unwrap();
    let paths = StorePaths::original(config, location);
    let (actual_digest, actual_links) = original_inventory(config, location, &paths);
    assert_eq!(actual_digest, expected_digest);
    let expected_links: u64 = expected_links.parse().unwrap();
    if paths.namespace.is_dir() {
        assert!(actual_links == expected_links || actual_links == expected_links + 1);
    } else {
        assert_eq!(actual_links, expected_links);
    }
}

fn interrupted_at(point: StorePoint) {
    let (location, config) = fixture();
    run_interrupted_writer(point, &config, &location);
    let partial = snapshot(&config, &location);
    let cold = Candidate::new(&config, &location);
    assert_passively_unavailable(&cold);
    assert_eq!(cold.initialize(), (true, StoreResult::Unavailable));
    assert_eq!(snapshot(&config, &location), partial);
}

#[test]
#[ignore = "launched by the ordinary interrupted writing-store fixture"]
fn interrupt_store_writer_in_child() {
    let (location, config) = isolated_application_paths();
    // The new process performs the original enrollment itself. The one-use
    // permit is never serialized or reconstructed by a returned applicant.
    let (receipt, permit) = fresh_original_at(&location, &config);
    eprintln!("STORE_WRITING_FIXTURE_ENTERED");
    let paths = StorePaths::original(&config, &location);
    let (digest, links) = original_inventory(&config, &location, &paths);
    eprintln!("STORE_WRITING_ORIGINAL_INVENTORY {digest} {links}");
    let (point, exit_code) = match std::env::var("KAREERO_WRITING_STORE_CUT").unwrap().as_str() {
        "reservation" => (StorePoint::ReservationDurable, 91),
        "pair" => (StorePoint::PairDurable, 92),
        "genesis" => (StorePoint::GenesisClosed, 93),
        _ => panic!("unknown synthetic interruption point"),
    };
    let candidate = Candidate::authorized(&config, &location, permit);
    let result = candidate.run_with(WritingAccess::Write, Request::Initialize, |at| {
        if at != point {
            return Ok(());
        }
        assert!(independent_lock(&paths.root, libc::LOCK_SH).is_none());
        assert!(independent_lock(&paths.root, libc::LOCK_EX).is_none());
        assert!(paths.record.is_file());
        assert_ne!(paths.owner_state()["state"], "complete");
        if matches!(at, StorePoint::PairDurable | StorePoint::GenesisClosed) {
            paths.assert_pair();
        }
        if at == StorePoint::GenesisClosed {
            paths.assert_genesis(&receipt);
        }
        eprintln!("STORE_WRITING_DURABLE_CUT point={point:?}");
        std::process::exit(exit_code);
    });
    eprintln!("STORE_WRITING_INTERRUPT_CHILD outcome={result:?}");
}

#[test]
#[ignore = "needs an isolated account"]
fn interrupted_reservation_never_qualifies_as_empty_or_reusable_creation() {
    interrupted_at(StorePoint::ReservationDurable);
}

#[test]
#[ignore = "needs an isolated account"]
fn interrupted_prepared_pair_never_qualifies_as_empty_or_reusable_creation() {
    interrupted_at(StorePoint::PairDurable);
}

#[test]
#[ignore = "needs an isolated account"]
fn closed_genesis_without_settled_owner_never_qualifies_as_empty() {
    interrupted_at(StorePoint::GenesisClosed);
}

#[test]
#[ignore = "needs an isolated account"]
fn lost_reservation_does_not_authorize_another_initialization() {
    let (location, config) = fixture();
    run_interrupted_writer(StorePoint::ReservationDurable, &config, &location);
    let paths = StorePaths::original(&config, &location);
    assert_eq!(paths.owner_state()["state"], "reserved");
    assert!(!paths.namespace.exists());

    let displaced = paths.record.with_extension("synthetic-lost-reservation");
    fs::rename(&paths.record, &displaced).unwrap();
    paths.absent();
    let before = snapshot(&config, &location);
    let cold = Candidate::new(&config, &location);
    let (opened, checked, initialized) = without_opening(&displaced, || {
        (cold.open(), cold.check(), cold.initialize())
    });
    eprintln!(
        "STORE_WRITING_LOST_RESERVATION open={opened:?} check={checked:?} initialize={initialized:?}"
    );
    assert_eq!(opened, (true, StoreResult::Unavailable));
    assert_eq!(checked, (true, StoreResult::Unavailable));
    assert_eq!(
        initialized,
        (true, StoreResult::Unavailable),
        "a missing durable reservation cannot confer another first-use authorization"
    );
    paths.absent();
    assert_eq!(snapshot(&config, &location), before);
}

pub(super) fn independent_lock(path: &Path, mode: libc::c_int) -> Option<File> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(path.join("."))
        .unwrap();
    if unsafe { libc::flock(file.as_raw_fd(), mode | libc::LOCK_NB) } == 0 {
        Some(file)
    } else {
        assert_eq!(
            std::io::Error::last_os_error().kind(),
            ErrorKind::WouldBlock
        );
        None
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn shared_or_contended_custody_cannot_initialize() {
    let (location, config, _, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    let candidate = Candidate::authorized(&config, &location, permit);
    let before = snapshot(&config, &location);
    assert_eq!(
        candidate.run(WritingAccess::Read, Request::Initialize),
        (true, StoreResult::Unavailable)
    );
    let reader = independent_lock(&paths.root, libc::LOCK_SH).unwrap();
    assert_eq!(candidate.initialize(), (false, StoreResult::Unavailable));
    assert_passively_unavailable(&candidate);
    drop(reader);
    let writer = independent_lock(&paths.root, libc::LOCK_EX).unwrap();
    assert_eq!(candidate.initialize(), (false, StoreResult::Unavailable));
    assert_eq!(candidate.open(), (false, StoreResult::Unavailable));
    drop(writer);
    paths.absent();
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn same_named_replacement_cannot_initialize_the_original_namespace() {
    let (location, config, receipt, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    add_distinct_same_name_selection(&config, &location, &receipt);
    let before = snapshot(&config, &location);
    let candidate = Candidate::authorized(&config, &location, permit);
    assert_eq!(candidate.initialize(), (false, StoreResult::Unavailable));
    assert_eq!(candidate.open(), (false, StoreResult::Unavailable));
    assert_eq!(candidate.check(), (false, StoreResult::Unavailable));
    paths.absent();
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn unconfirmed_named_applicant_cannot_create_a_namespace() {
    let (location, config) = fixture();
    let owner = ApplicantSetupReviews::default();
    let _proposal = begin_named_window(&owner, &location, &config);
    eprintln!("STORE_WRITING_FIXTURE_ENTERED");
    let before = snapshot(&config, &location);
    let candidate = Candidate::new(&config, &location);
    assert_eq!(candidate.initialize(), (false, StoreResult::Unavailable));
    assert_eq!(candidate.open(), (false, StoreResult::Unavailable));
    assert_eq!(candidate.check(), (false, StoreResult::Unavailable));
    assert_eq!(snapshot(&config, &location), before);
}

fn private_file(path: &Path, content: &[u8]) {
    fs::write(path, content).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
#[ignore = "needs an isolated account"]
fn unqualified_existing_pair_and_unsupported_witness_are_never_adopted() {
    let (location, config, receipt, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    fs::create_dir(&paths.namespace).unwrap();
    fs::set_permissions(&paths.namespace, fs::Permissions::from_mode(0o700)).unwrap();
    // An independently prepared SQLite pair, with no owner record, cannot
    // confer authority or be silently overwritten by initialization.
    private_file(&paths.main, b"");
    private_file(&paths.journal, b"");
    let db = Connection::open(&paths.main).unwrap();
    db.execute_batch(
        "PRAGMA journal_mode=PERSIST;
         CREATE TABLE old_direction(value TEXT);
         INSERT INTO old_direction VALUES('Synthetic unqualified prior preference');",
    )
    .unwrap();
    db.close().unwrap();
    paths.assert_pair();
    let candidate = Candidate::authorized(&config, &location, permit);
    assert_passively_unavailable(&candidate);
    let previous = snapshot(&config, &location);
    assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
    assert_eq!(snapshot(&config, &location), previous);
    private_file(
        &paths.record,
        format!(
            "{}\n",
            json!({
                "version": 3,
                "state": "complete",
                "receipt": receipt,
                "writing_directory": witness(&paths.root, true),
                "namespace": witness(&paths.namespace, true),
                "main": witness(&paths.main, false),
                "journal": witness(&paths.journal, false),
            })
        )
        .as_bytes(),
    );
    assert_passively_unavailable(&candidate);
    let unsupported = snapshot(&config, &location);
    assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
    assert_eq!(snapshot(&config, &location), unsupported);
}

#[test]
#[ignore = "needs an isolated account"]
fn hard_linked_original_candidates_never_gain_custody() {
    let (location, config, _, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    fs::create_dir(&paths.namespace).unwrap();
    fs::set_permissions(&paths.namespace, fs::Permissions::from_mode(0o700)).unwrap();
    private_file(&paths.main, b"synthetic wrong file");
    fs::hard_link(&paths.main, &paths.journal).unwrap();
    assert_eq!(fs::metadata(&paths.main).unwrap().nlink(), 2);
    assert_eq!(
        fs::metadata(&paths.main).unwrap().ino(),
        fs::metadata(&paths.journal).unwrap().ino()
    );
    private_file(&paths.record, b"{}\n");
    let candidate = Candidate::authorized(&config, &location, permit);
    assert_passively_unavailable(&candidate);
    let before = snapshot(&config, &location);
    assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn symlink_namespace_cannot_open_or_adopt_an_unrelated_target() {
    let (location, config, _, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    let unrelated = paths.workspace.join("synthetic-unrelated-directory");
    fs::create_dir(&unrelated).unwrap();
    fs::set_permissions(&unrelated, fs::Permissions::from_mode(0o700)).unwrap();
    let sentinel = unrelated.join(MAIN);
    private_file(&sentinel, b"synthetic content outside the writing store");
    std::os::unix::fs::symlink(&unrelated, &paths.namespace).unwrap();
    let link = fs::symlink_metadata(&paths.namespace).unwrap();
    assert!(link.file_type().is_symlink());
    let target_before = witness(&sentinel, false);
    let candidate = Candidate::authorized(&config, &location, permit);
    without_opening(&sentinel, || {
        assert_eq!(candidate.open(), (true, StoreResult::Unavailable));
        assert_eq!(candidate.check(), (true, StoreResult::Unavailable));
        assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
    });
    assert_eq!(fs::read_link(&paths.namespace).unwrap(), unrelated);
    assert_eq!(
        fs::symlink_metadata(&paths.namespace).unwrap().ino(),
        link.ino()
    );
    assert_eq!(witness(&sentinel, false), target_before);
    assert_eq!(
        fs::read(&sentinel).unwrap(),
        b"synthetic content outside the writing store"
    );
    assert!(!paths.record.exists());
}

fn require_created(candidate: &Candidate<'_>, paths: &StorePaths, receipt: &EnrollmentReceipt) {
    let outcome = candidate.initialize();
    eprintln!("STORE_WRITING_REQUIRED_CREATION outcome={outcome:?}");
    assert_eq!(
        outcome,
        (true, StoreResult::Empty),
        "first creation is prerequisite for this later custody assertion"
    );
    paths.assert_settled(receipt);
}

#[test]
#[ignore = "needs an isolated account"]
fn displaced_complete_owner_and_pair_do_not_authorize_another_initialization() {
    let (location, config, receipt, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    let candidate = Candidate::authorized(&config, &location, permit);
    require_created(&candidate, &paths, &receipt);

    let displaced_record = paths.record.with_extension("synthetic-lost-owner");
    let displaced_history = paths.history().with_extension("synthetic-lost-history");
    let displaced_namespace = paths.namespace.with_extension("synthetic-lost-pair");
    fs::rename(&paths.record, &displaced_record).unwrap();
    fs::rename(paths.history(), &displaced_history).unwrap();
    fs::rename(&paths.namespace, &displaced_namespace).unwrap();
    paths.absent();
    let before = snapshot(&config, &location);
    let cold = Candidate::new(&config, &location);
    let (opened, checked, initialized, repeated) = without_opening(&displaced_record, || {
        without_opening(&displaced_history, || {
            without_opening(&displaced_namespace, || {
                without_opening(&displaced_namespace.join(MAIN), || {
                    without_opening(&displaced_namespace.join(JOURNAL), || {
                        (
                            cold.open(),
                            cold.check(),
                            cold.initialize(),
                            candidate.initialize(),
                        )
                    })
                })
            })
        })
    });
    eprintln!(
        "STORE_WRITING_LOST_COMPLETE open={opened:?} check={checked:?} initialize={initialized:?} repeated={repeated:?}"
    );
    assert_eq!(opened, (true, StoreResult::Unavailable));
    assert_eq!(checked, (true, StoreResult::Unavailable));
    assert_eq!(
        initialized,
        (true, StoreResult::Unavailable),
        "loss of all fixed names cannot recreate the saved owner's history"
    );
    assert_eq!(repeated, (true, StoreResult::Unavailable));
    paths.absent();
    assert!(!paths.history().exists());
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn missing_or_replaced_settlement_and_pair_are_never_reported_empty() {
    let (location, config, receipt, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    let candidate = Candidate::authorized(&config, &location, permit);
    require_created(&candidate, &paths, &receipt);
    for path in [&paths.record, &paths.main, &paths.journal] {
        let alias = path.with_extension("synthetic-alias");
        fs::hard_link(path, &alias).unwrap();
        assert_passively_unavailable(&candidate);
        let aliased = snapshot(&config, &location);
        assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
        assert_eq!(snapshot(&config, &location), aliased);
        fs::remove_file(alias).unwrap();
        assert_eq!(candidate.open(), (true, StoreResult::Empty));
        let displaced = path.with_extension("synthetic-original");
        fs::rename(path, &displaced).unwrap();
        assert_passively_unavailable(&candidate);
        let missing = snapshot(&config, &location);
        assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
        assert_eq!(snapshot(&config, &location), missing);
        fs::copy(&displaced, path).unwrap();
        assert_ne!(witness(path, false), witness(&displaced, false));
        assert_passively_unavailable(&candidate);
        let replaced = snapshot(&config, &location);
        assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
        assert_eq!(snapshot(&config, &location), replaced);
        fs::remove_file(path).unwrap();
        fs::rename(&displaced, path).unwrap();
        assert_eq!(candidate.open(), (true, StoreResult::Empty));
    }
    let displaced = paths.namespace.with_extension("synthetic-original");
    fs::rename(&paths.namespace, &displaced).unwrap();
    assert_passively_unavailable(&candidate);
    let missing = snapshot(&config, &location);
    assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
    assert_eq!(snapshot(&config, &location), missing);
    fs::create_dir(&paths.namespace).unwrap();
    fs::set_permissions(&paths.namespace, fs::Permissions::from_mode(0o700)).unwrap();
    for name in [MAIN, JOURNAL] {
        fs::copy(displaced.join(name), paths.namespace.join(name)).unwrap();
    }
    assert_passively_unavailable(&candidate);
    let replaced = snapshot(&config, &location);
    assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
    assert_eq!(snapshot(&config, &location), replaced);
    fs::remove_dir_all(&paths.namespace).unwrap();
    fs::rename(&displaced, &paths.namespace).unwrap();
    assert_eq!(candidate.open(), (true, StoreResult::Empty));

    let original = fs::read_to_string(&paths.record).unwrap();
    let mut lines: Vec<_> = original.lines().map(str::to_owned).collect();
    let mut unsupported = paths.owner_state();
    unsupported["version"] = json!(1);
    *lines.last_mut().unwrap() = serde_json::to_string(&unsupported).unwrap();
    fs::write(&paths.record, format!("{}\n", lines.join("\n"))).unwrap();
    assert_passively_unavailable(&candidate);
    let unsupported = snapshot(&config, &location);
    assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
    assert_eq!(snapshot(&config, &location), unsupported);
    fs::write(&paths.record, original).unwrap();
    assert_eq!(candidate.open(), (true, StoreResult::Empty));
}

#[test]
#[ignore = "needs an isolated account"]
fn movement_and_restoration_during_read_and_before_release_withhold_empty() {
    let (location, config, receipt, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    let candidate = Candidate::authorized(&config, &location, permit);
    require_created(&candidate, &paths, &receipt);
    let before = snapshot(&config, &location);
    for path in [&paths.main, &paths.journal, &paths.record, &paths.namespace] {
        let temporarily_moved = path.with_extension("synthetic-moved");
        let move_and_restore = || {
            fs::rename(path, &temporarily_moved).unwrap();
            fs::rename(&temporarily_moved, path).unwrap();
        };
        let mut reached = false;
        let during = candidate.run_with(WritingAccess::Read, Request::Open, |point| {
            if point == StorePoint::ReadOriginalClosed {
                assert!(!reached);
                reached = true;
                move_and_restore();
            }
            Ok(())
        });
        assert_eq!((reached, during), (true, (true, StoreResult::Unavailable)));
        assert_eq!(candidate.open(), (true, StoreResult::Empty));
        let (pending, entered) = candidate.compute(WritingAccess::Read, Request::Open, |_| Ok(()));
        assert!(entered);
        assert_eq!(pending.fixture_outcome(), Eligibility::Eligible);
        move_and_restore();
        assert_eq!(candidate.release(pending), StoreResult::Unavailable);
        assert_eq!(candidate.open(), (true, StoreResult::Empty));
        assert_eq!(snapshot(&config, &location), before);
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn incoherent_initial_head_is_unavailable_without_repair() {
    let (location, config, receipt, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    let candidate = Candidate::authorized(&config, &location, permit);
    require_created(&candidate, &paths, &receipt);
    let owner_before = fs::read(&paths.record).unwrap();
    let writer = independent_lock(&paths.root, libc::LOCK_EX).unwrap();
    let db = Connection::open_with_flags(&paths.main, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    db.execute_batch(
        "PRAGMA journal_mode=PERSIST;
         PRAGMA ignore_check_constraints=ON;
         UPDATE writing_direction_head SET revision=7 WHERE slot=1;",
    )
    .unwrap();
    db.close().unwrap();
    drop(writer);
    assert_eq!(fs::read(&paths.record).unwrap(), owner_before);
    assert_passively_unavailable(&candidate);
    let corrupt = snapshot(&config, &location);
    assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
    assert_eq!(snapshot(&config, &location), corrupt);
}

#[test]
#[ignore = "needs an isolated account"]
fn new_namespace_preserves_existing_assessments_and_other_authority_denials() {
    let (location, config, receipt, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    let selected = selection(&receipt);
    let previous = write_personal_opening_cycle(&location, &config, &paths.root, selected);
    previous.recover(&location, &config, &paths.root, selected);
    let before = snapshot(&config, &location);
    let candidate = Candidate::authorized(&config, &location, permit);
    require_created(&candidate, &paths, &receipt);
    unchanged_outside_store(&before, &config, &location, &paths);
    previous.recover(&location, &config, &paths.root, selected);
    assert_other_authorities(&config, &location, selected);
    assert_eq!(candidate.open(), (true, StoreResult::Empty));
    eprintln!(
        "KAREERO_WRITING_CHECK new_namespace_preserves_existing_assessments_and_other_authority_denials"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn temporary_movement_during_an_assessment_visit_retires_first_use() {
    let (location, config, receipt, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    let issuer = FirstApplicantAuthority::new(config.clone());
    // An actual personal History admission observes a transient move of the original directory.
    let moved = paths.root.with_extension("synthetic-displaced");
    assert!(
        issuer
            .with_purpose_hold(
                ApplicantPurpose::OpeningHistory,
                &location,
                Uuid::new_v4(),
                &mut |held| {
                    assert_eq!(held.selection()?, selection(&receipt));
                    assert!(held.assessment_writing_root().is_some());
                    fs::rename(&paths.root, &moved).unwrap();
                    fs::rename(&moved, &paths.root).unwrap();
                    assert!(held.selection().is_err());
                    Ok(())
                }
            )
            .is_err()
    );
    let before = snapshot(&config, &location);
    let candidate = Candidate::authorized(&config, &location, permit);
    assert_passively_unavailable(&candidate);
    assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
    assert_eq!(candidate.initialize(), (true, StoreResult::Unavailable));
    paths.absent();
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn new_namespace_keeps_the_existing_assessment_directory_capacity_boundary() {
    let (location, config, receipt, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    let candidate = Candidate::authorized(&config, &location, permit);
    assert_personal_opening_directory_capacity(
        &location,
        &config,
        &paths.root,
        selection(&receipt),
        || {
            let before = snapshot(&config, &location);
            require_created(&candidate, &paths, &receipt);
            unchanged_outside_store(&before, &config, &location, &paths);
        },
    );
    assert_eq!(candidate.open(), (true, StoreResult::Empty));
    eprintln!(
        "KAREERO_WRITING_CHECK new_namespace_keeps_the_existing_assessment_directory_capacity_boundary"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn explicit_fresh_confirmation_prepares_empty_writing_and_replay_stays_passive() {
    let (location, config) = fixture();
    let owner = ApplicantSetupReviews::default();
    let (request, proposal) = begin_named_window_for_writing(&owner, &location, &config);
    let before = snapshot(&config, &location);
    assert!(matches!(
        owner.confirm_named(&config, &location, proposal.review_id),
        NamedEnrollmentResult::Held
    ));
    assert_eq!(
        owner.review_for_window(
            ReviewAction::ReviewNamedNew {
                request,
                display_name: proposal.display_name.clone(),
            },
            Some(&location),
            Some(&config)
        ),
        ReviewStatus::Unavailable
    );
    assert_eq!(
        owner.review_for_window(
            ReviewAction::ReviewNamedNewForWriting {
                request,
                display_name: proposal.display_name.clone(),
            },
            Some(&location),
            Some(&config)
        ),
        ReviewStatus::NamedProposal {
            presentation: proposal.clone()
        }
    );
    assert_eq!(snapshot(&config, &location), before);
    let (result, writing) =
        owner.confirm_named_with_writing(&config, &location, proposal.review_id);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = result
    else {
        panic!("expected independently verified enrollment");
    };
    assert_eq!(writing, Some(true));
    let paths = StorePaths::original(&config, &location);
    paths.assert_settled(&receipt);
    let before = snapshot(&config, &location);
    let (replay, writing) =
        owner.confirm_named_with_writing(&config, &location, proposal.review_id);
    assert!(
        matches!(replay, NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: true, .. } if same == receipt)
    );
    assert_eq!(writing, None);
    assert!(matches!(
        owner.confirm_named(&config, &location, proposal.review_id),
        NamedEnrollmentResult::Held
    ));
    assert!(
        matches!(owner.check_named(&config, &location, proposal.review_id), NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: true, .. } if same == receipt)
    );
    assert_eq!(
        Candidate::new(&config, &location).open(),
        (true, StoreResult::Empty)
    );
    assert_eq!(snapshot(&config, &location), before);
    eprintln!(
        "KAREERO_WRITING_CHECK explicit_fresh_confirmation_prepares_empty_writing_and_replay_stays_passive"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn cancelled_and_existing_enrollment_never_authorize_writing_genesis() {
    let (location, config) = fixture();
    let owner = ApplicantSetupReviews::default();
    let (request, cancelled) = begin_named_window_for_writing(&owner, &location, &config);
    assert_eq!(
        owner.review(ReviewAction::Withdraw { request }, None),
        ReviewStatus::Withdrawn
    );
    let (result, writing) =
        owner.confirm_named_with_writing(&config, &location, cancelled.review_id);
    assert!(matches!(result, NamedEnrollmentResult::Held));
    assert_eq!(writing, None);
    assert!(!config.exists());
    let (request, original) = begin_named_window(&owner, &location, &config);
    let before = snapshot(&config, &location);
    let (mixed, writing) = owner.confirm_named_with_writing(&config, &location, original.review_id);
    assert!(matches!(mixed, NamedEnrollmentResult::Held));
    assert_eq!(writing, None);
    assert_eq!(
        owner.review_for_window(
            ReviewAction::ReviewNamedNewForWriting {
                request,
                display_name: original.display_name.clone(),
            },
            Some(&location),
            Some(&config)
        ),
        ReviewStatus::Unavailable
    );
    assert_eq!(
        owner.review_for_window(
            ReviewAction::ReviewNamedNew {
                request,
                display_name: original.display_name.clone(),
            },
            Some(&location),
            Some(&config)
        ),
        ReviewStatus::NamedProposal {
            presentation: original.clone()
        }
    );
    assert_eq!(snapshot(&config, &location), before);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = owner.confirm_named(&config, &location, original.review_id)
    else {
        panic!("existing enrollment is independently verified");
    };
    let paths = StorePaths::original(&config, &location);
    paths.absent();
    let before = snapshot(&config, &location);
    let (replay, writing) =
        owner.confirm_named_with_writing(&config, &location, original.review_id);
    assert!(matches!(replay, NamedEnrollmentResult::Held));
    assert_eq!(writing, None);
    assert!(
        matches!(owner.confirm_named(&config, &location, original.review_id), NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: true, .. } if same == receipt)
    );
    assert!(
        matches!(owner.check_named(&config, &location, original.review_id), NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: true, .. } if same == receipt)
    );
    assert_passively_unavailable(&Candidate::new(&config, &location));
    assert_eq!(snapshot(&config, &location), before);
    eprintln!(
        "KAREERO_WRITING_CHECK cancelled_and_existing_enrollment_never_authorize_writing_genesis"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn competing_check_and_withdrawal_between_holds_never_prepare_writing() {
    let (location, config) = fixture();
    let owner = ApplicantSetupReviews::default();
    let (request, proposal) = begin_named_window_for_writing(&owner, &location, &config);
    let (result, writing) =
        owner.confirm_named_with_writing_observed(&config, &location, proposal.review_id, || {
            let before = snapshot(&config, &location);
            assert!(matches!(
                owner.check_named(&config, &location, proposal.review_id),
                NamedEnrollmentResult::Confirmed {
                    restart_verified: true,
                    ..
                }
            ));
            let (replay, writing) =
                owner.confirm_named_with_writing(&config, &location, proposal.review_id);
            assert!(matches!(
                replay,
                NamedEnrollmentResult::Confirmed {
                    restart_verified: true,
                    ..
                }
            ));
            assert_eq!(writing, None);
            assert_eq!(snapshot(&config, &location), before);
            assert_eq!(
                owner.review(ReviewAction::Withdraw { request }, None),
                ReviewStatus::Withdrawn
            );
        });
    assert!(matches!(
        result,
        NamedEnrollmentResult::Confirmed {
            restart_verified: true,
            ..
        }
    ));
    assert_eq!(writing, Some(false));
    StorePaths::original(&config, &location).absent();
    assert_passively_unavailable(&Candidate::new(&config, &location));
    eprintln!(
        "KAREERO_WRITING_CHECK competing_check_and_withdrawal_between_holds_never_prepare_writing"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn writing_failure_preserves_fresh_enrollment_and_never_licenses_a_retry() {
    let (location, config) = fixture();
    let owner = ApplicantSetupReviews::default();
    let (_, proposal) = begin_named_window_for_writing(&owner, &location, &config);
    let mut lock = None;
    let (result, writing) =
        owner.confirm_named_with_writing_observed(&config, &location, proposal.review_id, || {
            let root = writing_root(&config, &location);
            lock = Some(independent_lock(&root, libc::LOCK_EX).unwrap());
        });
    assert!(matches!(
        result,
        NamedEnrollmentResult::Confirmed {
            restart_verified: true,
            ..
        }
    ));
    assert_eq!(writing, Some(false));
    drop(lock.take());
    let before = snapshot(&config, &location);
    let (replay, writing) =
        owner.confirm_named_with_writing(&config, &location, proposal.review_id);
    assert!(matches!(
        replay,
        NamedEnrollmentResult::Confirmed {
            restart_verified: true,
            ..
        }
    ));
    assert_eq!(writing, None);
    StorePaths::original(&config, &location).absent();
    assert_passively_unavailable(&Candidate::new(&config, &location));
    assert_eq!(snapshot(&config, &location), before);
    eprintln!(
        "KAREERO_WRITING_CHECK writing_failure_preserves_fresh_enrollment_and_never_licenses_a_retry"
    );
}

mod direction_history;
mod setup;
