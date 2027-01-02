//! The exact direction lifecycle on the initialized original applicant store.
//! Every fixture establishes the real native genesis before exercising a request.
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::writing_store::{
        DirectionAction, DirectionActor, DirectionContent, DirectionIntent, DirectionReceipt,
        DirectionRevision, DirectionRevisionState,
    },
    applicant_enrollment_review::owner::writing::WritingVisit,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const FIRST_WORDING: &str = " Keep the wording direct.\nUse the applicant's own evidence. ";
const REVISED_WORDING: &str = "Prefer a concise, careful tone.\nRetain the original facts.";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Content {
    wording: String,
    languages: Vec<String>,
}

impl Content {
    fn new(wording: impl Into<String>, languages: &[&str]) -> Self {
        Self {
            wording: wording.into(),
            languages: languages
                .iter()
                .map(|language| (*language).to_owned())
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum Action {
    Save(Content),
    Revise { direction: Uuid, content: Content },
    Withdraw { direction: Uuid },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Intent {
    operation: Uuid,
    expected_base: u64,
    action: Action,
}

impl Intent {
    fn save(operation: Uuid, expected_base: u64, content: Content) -> Self {
        Self {
            operation,
            expected_base,
            action: Action::Save(content),
        }
    }

    fn revise(operation: Uuid, previous: &Revision, content: Content) -> Self {
        Self {
            operation,
            expected_base: previous.revision,
            action: Action::Revise {
                direction: previous.direction,
                content,
            },
        }
    }

    fn withdraw(operation: Uuid, previous: &Revision) -> Self {
        Self {
            operation,
            expected_base: previous.revision,
            action: Action::Withdraw {
                direction: previous.direction,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum RevisionState {
    Confirmed,
    Withdrawn,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum Actor {
    Applicant,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Revision {
    direction: Uuid,
    revision: u64,
    predecessor: u64,
    operation: Uuid,
    state: RevisionState,
    content: Option<Content>,
    actor: Actor,
    confirmed_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Receipt {
    intent: Intent,
    revision: Revision,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum DirectionOutcome {
    Unavailable,
    Empty,
    OperationUnconfirmed,
    Current(Revision),
    Source(Revision),
    Settled {
        receipt: Receipt,
        current: Revision,
    },
    Pending {
        intent: Intent,
        current: Option<Revision>,
    },
    Conflict {
        intent: Intent,
        current: Option<Revision>,
    },
}

impl DirectionOutcome {
    fn status(&self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::Empty => "empty",
            Self::OperationUnconfirmed => "unconfirmed",
            Self::Current(_) => "current",
            Self::Source(_) => "source",
            Self::Settled { .. } => "settled",
            Self::Pending { .. } => "pending",
            Self::Conflict { .. } => "conflict",
        }
    }
}

enum DirectionRequest {
    Commit(Intent),
    Open,
    Check(Uuid),
    CheckIntent(Intent),
    Source { direction: Uuid, revision: u64 },
    Finish,
}

impl DirectionRequest {
    fn access(&self) -> WritingAccess {
        match self {
            Self::Commit(_) | Self::Finish => WritingAccess::Write,
            _ => WritingAccess::Read,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DirectionPoint {
    IntentStarted,
    IntentPairClosed,
    IntentDurable,
    SuccessorStarted,
    SuccessorPairClosed,
    SuccessorClosed,
    ReadClosed,
}

// Only this fixture adapter translates the independent contract into native
// types. Its expectations below still inspect the real stored history.
fn native_content(content: Content) -> DirectionContent {
    DirectionContent {
        wording: content.wording,
        languages: content.languages,
    }
}

fn native_intent(intent: Intent) -> DirectionIntent {
    let action = match intent.action {
        Action::Save(content) => DirectionAction::Save(native_content(content)),
        Action::Revise { direction, content } => DirectionAction::Revise {
            direction,
            content: native_content(content),
        },
        Action::Withdraw { direction } => DirectionAction::Withdraw { direction },
    };
    DirectionIntent {
        operation: intent.operation,
        expected_base: intent.expected_base,
        action,
    }
}

fn observed_content(content: DirectionContent) -> Content {
    Content {
        wording: content.wording,
        languages: content.languages,
    }
}

fn observed_intent(intent: DirectionIntent) -> Intent {
    let action = match intent.action {
        DirectionAction::Save(content) => Action::Save(observed_content(content)),
        DirectionAction::Revise { direction, content } => Action::Revise {
            direction,
            content: observed_content(content),
        },
        DirectionAction::Withdraw { direction } => Action::Withdraw { direction },
    };
    Intent {
        operation: intent.operation,
        expected_base: intent.expected_base,
        action,
    }
}

fn observed_revision(revision: DirectionRevision) -> Revision {
    Revision {
        direction: revision.direction,
        revision: revision.revision,
        predecessor: revision.predecessor,
        operation: revision.operation,
        state: match revision.state {
            DirectionRevisionState::Confirmed => RevisionState::Confirmed,
            DirectionRevisionState::Withdrawn => RevisionState::Withdrawn,
        },
        content: revision.content.map(observed_content),
        actor: match revision.actor {
            DirectionActor::Applicant => Actor::Applicant,
        },
        confirmed_at: revision.confirmed_at,
    }
}

fn observed_receipt(receipt: DirectionReceipt) -> Receipt {
    Receipt {
        intent: observed_intent(receipt.intent),
        revision: observed_revision(receipt.revision),
    }
}

fn observed_state(observation: WritingStoreObservation) -> DirectionOutcome {
    match observation.outcome {
        // Existing direction-history controls observe the effective head. The
        // reopen-history cases separately assert the full native snapshot.
        WritingStoreState::Open => observation
            .snapshot
            .current
            .map_or(DirectionOutcome::Empty, |revision| {
                DirectionOutcome::Current(observed_revision(revision))
            }),
        WritingStoreState::OperationUnconfirmed => DirectionOutcome::OperationUnconfirmed,
        WritingStoreState::Source(revision) => {
            DirectionOutcome::Source(observed_revision(revision))
        }
        WritingStoreState::Settled { receipt, current } => DirectionOutcome::Settled {
            receipt: observed_receipt(receipt),
            current: observed_revision(current),
        },
        WritingStoreState::Pending { intent, current } => DirectionOutcome::Pending {
            intent: observed_intent(intent),
            current: current.map(observed_revision),
        },
        WritingStoreState::Conflict { intent, current } => DirectionOutcome::Conflict {
            intent: observed_intent(intent),
            current: current.map(observed_revision),
        },
        WritingStoreState::Sources(_) => {
            unreachable!("these controls never ask for several revisions at once")
        }
    }
}

struct Computation {
    visit: WritingVisit,
    entered: bool,
    completion: ProtectedWritingCompletion<PendingWritingStore>,
}

struct DirectionCandidate<'a> {
    owner: ApplicantSetupReviews,
    config: &'a Path,
    location: &'a Path,
}

impl<'a> DirectionCandidate<'a> {
    fn new(config: &'a Path, location: &'a Path) -> Self {
        Self {
            owner: ApplicantSetupReviews::default(),
            config,
            location,
        }
    }

    // This is the single native candidate binding for the regression suite.
    // The following tests assert intended behavior independently of this seam.
    fn compute(
        &self,
        access: WritingAccess,
        request: DirectionRequest,
        mut observe: impl FnMut(DirectionPoint) -> Result<(), Unconfirmed>,
    ) -> Computation {
        let visit = self
            .owner
            .enter_writing_visit(self.owner.writing_document().unwrap())
            .unwrap();
        let mut entered = false;
        let completion = self.owner.use_protected_writing(
            self.config,
            self.location,
            visit,
            access,
            |held: &HeldWritingOwner<'_>| {
                entered = true;
                assert!(held.current());
                let request = match request {
                    DirectionRequest::Open => WritingStoreRequest::Open,
                    DirectionRequest::Finish => WritingStoreRequest::Finish,
                    DirectionRequest::Check(operation) => WritingStoreRequest::Check(operation),
                    DirectionRequest::CheckIntent(intent) => {
                        WritingStoreRequest::CheckIntent(native_intent(intent))
                    }
                    DirectionRequest::Commit(intent) => {
                        WritingStoreRequest::Commit(native_intent(intent))
                    }
                    DirectionRequest::Source {
                        direction,
                        revision,
                    } => WritingStoreRequest::Source {
                        direction,
                        revision,
                    },
                };
                writing_store::prepare(held, request, |point| {
                    let point = match point {
                        WritingStorePoint::ReadOriginalClosed => DirectionPoint::ReadClosed,
                        WritingStorePoint::IntentStarted => DirectionPoint::IntentStarted,
                        WritingStorePoint::IntentPairClosed => DirectionPoint::IntentPairClosed,
                        WritingStorePoint::IntentDurable => DirectionPoint::IntentDurable,
                        WritingStorePoint::SuccessorStarted => DirectionPoint::SuccessorStarted,
                        WritingStorePoint::SuccessorPairClosed => {
                            DirectionPoint::SuccessorPairClosed
                        }
                        WritingStorePoint::SuccessorClosed => DirectionPoint::SuccessorClosed,
                        _ => return Ok(()),
                    };
                    observe(point)
                })
            },
        );
        Computation {
            visit,
            entered,
            completion,
        }
    }

    fn release_observation(
        &self,
        computation: Computation,
    ) -> (bool, Option<WritingStoreObservation>) {
        let result = self
            .owner
            .deliver_protected_writing_with(
                self.config,
                self.location,
                computation.completion,
                |held, pending| pending.release(held),
            )
            .and_then(|released| released.outcome().ok());
        (computation.entered, result)
    }

    fn release(&self, computation: Computation) -> (bool, DirectionOutcome) {
        let (entered, observed) = self.release_observation(computation);
        (
            entered,
            observed
                .map(observed_state)
                .unwrap_or(DirectionOutcome::Unavailable),
        )
    }

    fn run_with(
        &self,
        request: DirectionRequest,
        observe: impl FnMut(DirectionPoint) -> Result<(), Unconfirmed>,
    ) -> (bool, DirectionOutcome) {
        self.release(self.compute(request.access(), request, observe))
    }

    fn run(&self, request: DirectionRequest) -> (bool, DirectionOutcome) {
        self.run_with(request, |_| Ok(()))
    }

    fn commit(&self, intent: &Intent) -> (bool, DirectionOutcome) {
        self.run(DirectionRequest::Commit(intent.clone()))
    }

    fn open(&self) -> (bool, DirectionOutcome) {
        self.run(DirectionRequest::Open)
    }

    fn check(&self, operation: Uuid) -> (bool, DirectionOutcome) {
        self.run(DirectionRequest::Check(operation))
    }

    fn source(&self, revision: &Revision) -> (bool, DirectionOutcome) {
        self.run(DirectionRequest::Source {
            direction: revision.direction,
            revision: revision.revision,
        })
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Ledger {
    head: u64,
    revisions: Vec<u64>,
    operations: BTreeSet<Uuid>,
}

fn ledger(paths: &StorePaths) -> Ledger {
    let db = Connection::open_with_flags(&paths.main, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let head = db
        .query_row(
            "SELECT revision FROM writing_direction_head WHERE slot=1",
            [],
            |row| row.get::<_, i64>(0),
        )
        .unwrap()
        .try_into()
        .unwrap();
    let revisions = {
        let mut query = db
            .prepare("SELECT revision FROM writing_direction_revisions ORDER BY revision")
            .unwrap();
        let rows = query.query_map([], |row| row.get::<_, i64>(0)).unwrap();
        rows.map(|row| u64::try_from(row.unwrap()).unwrap())
            .collect()
    };
    let operations = {
        let mut query = db
            .prepare("SELECT operation FROM writing_direction_operations")
            .unwrap();
        let rows = query
            .query_map([], |row| row.get::<_, Vec<u8>>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        rows.iter()
            .map(|bytes| Uuid::from_slice(bytes).unwrap())
            .collect()
    };
    db.close().unwrap();
    Ledger {
        head,
        revisions,
        operations,
    }
}

fn exact_ledger(paths: &StorePaths, head: u64, revisions: &[u64], operations: &[Uuid]) {
    assert_eq!(
        ledger(paths),
        Ledger {
            head,
            revisions: revisions.to_vec(),
            operations: operations.iter().copied().collect(),
        }
    );
}

struct DirectionFixture {
    location: PathBuf,
    config: PathBuf,
    paths: StorePaths,
    original: BTreeMap<PathBuf, ObjectRecord>,
    owner_bytes: Vec<u8>,
    pair: [ObjectWitness; 5],
}

impl DirectionFixture {
    fn new() -> Self {
        let (location, config, receipt, permit) = first_original();
        let paths = StorePaths::original(&config, &location);
        let original = snapshot(&config, &location);
        let initializer = Candidate::authorized(&config, &location, permit);
        require_created(&initializer, &paths, &receipt);
        exact_ledger(&paths, 0, &[], &[]);
        let pair = [
            witness(&paths.record, false),
            witness(&paths.namespace, true),
            witness(&paths.main, false),
            witness(&paths.journal, false),
            witness(&paths.history(), false),
        ];
        let owner_bytes = fs::read(&paths.record).unwrap();
        eprintln!("DIRECTION_HISTORY_FIXTURE_ENTERED");
        Self {
            location,
            config,
            paths,
            original,
            owner_bytes,
            pair,
        }
    }

    fn candidate(&self) -> DirectionCandidate<'_> {
        DirectionCandidate::new(&self.config, &self.location)
    }

    fn snapshot(&self) -> BTreeMap<PathBuf, ObjectRecord> {
        snapshot(&self.config, &self.location)
    }

    fn preserved(&self) {
        unchanged_outside_store(&self.original, &self.config, &self.location, &self.paths);
        self.paths.assert_pair();
        assert_eq!(fs::read(&self.paths.record).unwrap(), self.owner_bytes);
        assert_eq!(
            [
                witness(&self.paths.record, false),
                witness(&self.paths.namespace, true),
                witness(&self.paths.main, false),
                witness(&self.paths.journal, false),
                witness(&self.paths.history(), false),
            ],
            self.pair
        );
    }

    fn no_change(
        &self,
        run: impl FnOnce() -> (bool, DirectionOutcome),
        expected: DirectionOutcome,
    ) {
        let before = self.snapshot();
        assert_eq!(run(), (true, expected));
        assert_eq!(self.snapshot(), before);
        self.preserved();
    }
}

fn initial_intent(operation: Uuid) -> Intent {
    Intent::save(operation, 0, Content::new(FIRST_WORDING, &["it", "fr-CH"]))
}

fn assert_confirmed_revision(revision: &Revision, intent: &Intent, content: &Content) {
    assert!(!revision.direction.is_nil());
    assert_eq!(revision.revision, intent.expected_base + 1);
    assert_eq!(revision.predecessor, intent.expected_base);
    assert_eq!(revision.operation, intent.operation);
    assert_eq!(revision.state, RevisionState::Confirmed);
    assert_eq!(revision.content.as_ref(), Some(content));
    assert_eq!(revision.actor, Actor::Applicant);
    assert!(revision.confirmed_at > 0);
}

fn committed(candidate: &DirectionCandidate<'_>, intent: &Intent) -> Receipt {
    require_settlement(intent, candidate.commit(intent))
}

fn require_settlement(intent: &Intent, (entered, outcome): (bool, DirectionOutcome)) -> Receipt {
    eprintln!(
        "DIRECTION_HISTORY_COMMIT entered={entered} status={}",
        outcome.status()
    );
    assert!(
        entered,
        "the real protected mutation must enter the original owner"
    );
    let status = outcome.status();
    let DirectionOutcome::Settled { receipt, current } = outcome else {
        panic!("a deliberate native direction action must settle, observed {status}");
    };
    assert_eq!(receipt.intent, *intent);
    assert_eq!(receipt.revision, current);
    assert_eq!(current.operation, intent.operation);
    assert_eq!(
        (current.revision, current.predecessor),
        (intent.expected_base + 1, intent.expected_base)
    );
    assert_eq!(current.actor, Actor::Applicant);
    assert!(current.confirmed_at > 0);
    match &intent.action {
        Action::Save(content) => assert_confirmed_revision(&current, intent, content),
        Action::Revise { direction, content } => {
            assert_eq!(current.direction, *direction);
            assert_confirmed_revision(&current, intent, content);
        }
        Action::Withdraw { direction } => {
            assert_eq!(current.direction, *direction);
            assert_eq!(current.state, RevisionState::Withdrawn);
        }
    }
    receipt
}

fn settled(receipt: &Receipt, current: &Revision) -> DirectionOutcome {
    DirectionOutcome::Settled {
        receipt: receipt.clone(),
        current: current.clone(),
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn exact_first_save_records_one_operation_one_revision_and_readable_source() {
    let fixture = DirectionFixture::new();
    let candidate = fixture.candidate();
    fixture.no_change(|| candidate.open(), DirectionOutcome::Empty);
    fixture.no_change(
        || candidate.check(Uuid::new_v4()),
        DirectionOutcome::OperationUnconfirmed,
    );
    fixture.no_change(
        || {
            candidate.run(DirectionRequest::Source {
                direction: Uuid::new_v4(),
                revision: 1,
            })
        },
        DirectionOutcome::Unavailable,
    );
    let intent = initial_intent(Uuid::new_v4());
    let receipt = committed(&candidate, &intent);
    exact_ledger(&fixture.paths, 1, &[1], &[intent.operation]);
    fixture.preserved();
    let fresh = fixture.candidate();
    fixture.no_change(
        || fresh.open(),
        DirectionOutcome::Current(receipt.revision.clone()),
    );
    fixture.no_change(
        || fresh.source(&receipt.revision),
        DirectionOutcome::Source(receipt.revision.clone()),
    );
    fixture.no_change(
        || {
            fresh.run(DirectionRequest::Source {
                direction: Uuid::new_v4(),
                revision: receipt.revision.revision,
            })
        },
        DirectionOutcome::Unavailable,
    );
    fixture.no_change(
        || fresh.check(intent.operation),
        settled(&receipt, &receipt.revision),
    );
    fixture.no_change(
        || fresh.commit(&intent),
        settled(&receipt, &receipt.revision),
    );
    exact_ledger(&fixture.paths, 1, &[1], &[intent.operation]);
}

#[test]
#[ignore = "needs an isolated account"]
fn exact_unicode_scalar_limit_and_line_feed_are_preserved() {
    let fixture = DirectionFixture::new();
    let candidate = fixture.candidate();
    let wording = format!("{}\n{}", "𐐷".repeat(999), "é".repeat(1000));
    assert_eq!(wording.chars().count(), 2000);
    let limit = Intent::save(Uuid::new_v4(), 0, Content::new(&wording, &["fr-CH"]));
    let excessive = Intent::save(
        Uuid::new_v4(),
        0,
        Content::new(format!("{wording}x"), &["fr-CH"]),
    );
    fixture.no_change(
        || candidate.commit(&excessive),
        DirectionOutcome::Unavailable,
    );
    exact_ledger(&fixture.paths, 0, &[], &[]);
    let receipt = committed(&candidate, &limit);
    fixture.no_change(
        || candidate.source(&receipt.revision),
        DirectionOutcome::Source(receipt.revision.clone()),
    );
    exact_ledger(&fixture.paths, 1, &[1], &[limit.operation]);
}

#[test]
#[ignore = "needs an isolated account"]
fn invalid_wording_or_language_never_records_a_reusable_intent() {
    let fixture = DirectionFixture::new();
    let candidate = fixture.candidate();
    let invalid = [
        Content::new("", &["it"]),
        Content::new(" \n  ", &["it"]),
        Content::new("Synthetic\0text", &["it"]),
        Content::new("Synthetic\rtext", &["it"]),
        Content::new("Synthetic\ttext", &["it"]),
        Content::new("Synthetic\u{007f}text", &["it"]),
        Content::new("Synthetic direction", &[]),
        Content::new("Synthetic direction", &["it", "it"]),
        Content::new("Synthetic direction", &["fr"]),
        Content::new("Synthetic direction", &["it-IT"]),
        Content::new("Synthetic direction", &["fr-CH", "en"]),
        Content::new("𐐷".repeat(2001), &["it"]),
    ];
    for content in invalid {
        let intent = Intent::save(Uuid::new_v4(), 0, content);
        fixture.no_change(|| candidate.commit(&intent), DirectionOutcome::Unavailable);
        fixture.no_change(
            || candidate.check(intent.operation),
            DirectionOutcome::OperationUnconfirmed,
        );
        exact_ledger(&fixture.paths, 0, &[], &[]);
    }
    let missing_operation = initial_intent(Uuid::nil());
    fixture.no_change(
        || candidate.commit(&missing_operation),
        DirectionOutcome::Unavailable,
    );
    fixture.no_change(
        || candidate.check(Uuid::nil()),
        DirectionOutcome::Unavailable,
    );
    fixture.no_change(|| candidate.open(), DirectionOutcome::Empty);
}

#[test]
#[ignore = "needs an isolated account"]
fn read_access_and_real_contenders_never_admit_a_direction_mutation() {
    let fixture = DirectionFixture::new();
    let candidate = fixture.candidate();
    let intent = initial_intent(Uuid::new_v4());
    let before = fixture.snapshot();
    let computed = candidate.compute(
        WritingAccess::Read,
        DirectionRequest::Commit(intent.clone()),
        |_| Ok(()),
    );
    assert_eq!(
        candidate.release(computed),
        (true, DirectionOutcome::Unavailable)
    );
    let reader = independent_lock(&fixture.paths.root, libc::LOCK_SH).unwrap();
    assert_eq!(
        candidate.commit(&intent),
        (false, DirectionOutcome::Unavailable)
    );
    fixture.no_change(|| candidate.open(), DirectionOutcome::Empty);
    drop(reader);
    let writer = independent_lock(&fixture.paths.root, libc::LOCK_EX).unwrap();
    assert_eq!(
        candidate.commit(&intent),
        (false, DirectionOutcome::Unavailable)
    );
    assert_eq!(candidate.open(), (false, DirectionOutcome::Unavailable));
    assert_eq!(
        candidate.check(intent.operation),
        (false, DirectionOutcome::Unavailable)
    );
    drop(writer);
    assert_eq!(fixture.snapshot(), before);
    exact_ledger(&fixture.paths, 0, &[], &[]);
    fixture.preserved();
}

#[test]
#[ignore = "needs an isolated account"]
fn revise_withdraw_and_replay_keep_original_outcomes_separate_from_current_head() {
    let fixture = DirectionFixture::new();
    let candidate = fixture.candidate();
    let save = initial_intent(Uuid::new_v4());
    let first = committed(&candidate, &save);
    let revise = Intent::revise(
        Uuid::new_v4(),
        &first.revision,
        Content::new(REVISED_WORDING, &["it"]),
    );
    let second = committed(&candidate, &revise);
    let withdraw = Intent::withdraw(Uuid::new_v4(), &second.revision);
    let third = committed(&candidate, &withdraw);
    assert_eq!(first.revision.direction, third.revision.direction);
    exact_ledger(
        &fixture.paths,
        3,
        &[1, 2, 3],
        &[save.operation, revise.operation, withdraw.operation],
    );
    fixture.preserved();
    let cold = fixture.candidate();
    fixture.no_change(
        || cold.open(),
        DirectionOutcome::Current(third.revision.clone()),
    );
    for receipt in [&first, &second] {
        fixture.no_change(
            || cold.source(&receipt.revision),
            DirectionOutcome::Source(receipt.revision.clone()),
        );
        fixture.no_change(
            || cold.check(receipt.intent.operation),
            settled(receipt, &third.revision),
        );
        fixture.no_change(
            || cold.commit(&receipt.intent),
            settled(receipt, &third.revision),
        );
    }
    fixture.no_change(
        || cold.check(withdraw.operation),
        settled(&third, &third.revision),
    );
    fixture.no_change(|| cold.commit(&withdraw), settled(&third, &third.revision));
    // A changed request cannot disappear into the original receipt, including
    // when it reuses a stale base or an already withdrawn direction identity.
    let altered = [
        Intent::save(
            save.operation,
            0,
            Content::new("A different wording", &["it", "fr-CH"]),
        ),
        Intent::save(save.operation, 0, Content::new(FIRST_WORDING, &["it"])),
        Intent::save(
            save.operation,
            third.revision.revision,
            Content::new(FIRST_WORDING, &["it", "fr-CH"]),
        ),
        Intent::revise(
            save.operation,
            &third.revision,
            Content::new(FIRST_WORDING, &["it", "fr-CH"]),
        ),
        Intent::withdraw(revise.operation, &second.revision),
    ];
    for intent in altered {
        fixture.no_change(|| cold.commit(&intent), DirectionOutcome::Unavailable);
    }
    let stale = initial_intent(Uuid::new_v4());
    assert_eq!(
        cold.commit(&stale),
        (
            true,
            DirectionOutcome::Conflict {
                intent: stale,
                current: Some(third.revision.clone())
            }
        )
    );
    assert_eq!(ledger(&fixture.paths).revisions, vec![1, 2, 3]);
    assert_eq!(ledger(&fixture.paths).head, 3);
    fixture.no_change(
        || cold.check(Uuid::new_v4()),
        DirectionOutcome::OperationUnconfirmed,
    );
    let fresh_save = Intent::save(
        Uuid::new_v4(),
        third.revision.revision,
        Content::new(FIRST_WORDING, &["fr-CH"]),
    );
    let next = committed(&cold, &fresh_save);
    assert_eq!((next.revision.revision, next.revision.predecessor), (4, 3));
    assert_eq!(ledger(&fixture.paths).revisions, vec![1, 2, 3, 4]);
    fixture.no_change(
        || cold.check(save.operation),
        settled(&first, &next.revision),
    );
    fixture.preserved();
}

fn competing_order(italian_first: bool) {
    let fixture = DirectionFixture::new();
    let left = fixture.candidate();
    let right = fixture.candidate();
    let base = committed(&left, &initial_intent(Uuid::new_v4()));
    fixture.no_change(
        || right.open(),
        DirectionOutcome::Current(base.revision.clone()),
    );
    // Freeze distinct proposals against the same base before either commits.
    let italian = Intent::revise(
        Uuid::new_v4(),
        &base.revision,
        Content::new("Italian concise proposal", &["it"]),
    );
    let french = Intent::revise(
        Uuid::new_v4(),
        &base.revision,
        Content::new("Swiss French direct proposal", &["fr-CH"]),
    );
    let (winning_candidate, winning_intent, losing_candidate, losing_intent) = if italian_first {
        (&left, italian, &right, french)
    } else {
        (&right, french, &left, italian)
    };
    let mut contended = false;
    let result =
        winning_candidate.run_with(DirectionRequest::Commit(winning_intent.clone()), |point| {
            if point == DirectionPoint::IntentDurable {
                assert!(!contended);
                contended = true;
                assert_eq!(
                    losing_candidate.commit(&losing_intent),
                    (false, DirectionOutcome::Unavailable)
                );
            }
            Ok(())
        });
    let winner = require_settlement(&winning_intent, result);
    assert!(
        contended,
        "both requests must meet at actual native exclusive custody"
    );
    let before_loser = ledger(&fixture.paths);
    assert_eq!(
        losing_candidate.commit(&losing_intent),
        (
            true,
            DirectionOutcome::Conflict {
                intent: losing_intent.clone(),
                current: Some(winner.revision.clone())
            }
        )
    );
    let after_loser = ledger(&fixture.paths);
    assert_eq!(before_loser.head, 2);
    assert_eq!(after_loser.head, 2);
    assert_eq!(after_loser.revisions, vec![1, 2]);
    assert!(after_loser.operations.contains(&winning_intent.operation));
    fixture.no_change(
        || losing_candidate.open(),
        DirectionOutcome::Current(winner.revision.clone()),
    );
    fixture.no_change(
        || losing_candidate.source(&base.revision),
        DirectionOutcome::Source(base.revision.clone()),
    );
    fixture.no_change(
        || losing_candidate.check(winning_intent.operation),
        settled(&winner, &winner.revision),
    );
    // The losing proposal is still a separate exact intent. Only a new,
    // deliberate request against the observed winner may create the next revision.
    let Action::Revise { content, .. } = losing_intent.action else {
        unreachable!()
    };
    let reapply = Intent::revise(Uuid::new_v4(), &winner.revision, content);
    let next = committed(losing_candidate, &reapply);
    assert_eq!(next.revision.revision, 3);
    assert_eq!(ledger(&fixture.paths).revisions, vec![1, 2, 3]);
    fixture.preserved();
}

#[test]
#[ignore = "needs an isolated account"]
fn competing_revisions_italian_wins_then_swiss_french_is_reapplied() {
    competing_order(true);
}

#[test]
#[ignore = "needs an isolated account"]
fn competing_revisions_swiss_french_wins_then_italian_is_reapplied() {
    competing_order(false);
}

const INTERRUPTED_OPERATION: Uuid = Uuid::from_u128(0xa011);
const CLOSED_OPERATION: Uuid = Uuid::from_u128(0xa012);

fn interrupt_writer(fixture: &DirectionFixture, point: DirectionPoint) {
    let (label, exit_code) = match point {
        DirectionPoint::IntentDurable => ("intent", 101),
        DirectionPoint::SuccessorClosed => ("successor", 102),
        _ => unreachable!(),
    };
    let (_, module) = module_path!().split_once("::").unwrap();
    let selector = format!("{module}::interrupt_direction_writer_in_child");
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            selector.as_str(),
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("KAREERO_DIRECTION_HISTORY_CUT", label)
        .output()
        .unwrap();
    let trace = String::from_utf8_lossy(&child.stderr);
    eprintln!(
        "DIRECTION_HISTORY_INTERRUPT point={point:?} child={:?} trace={trace}",
        child.status.code()
    );
    assert_eq!(
        child.status.code(),
        Some(exit_code),
        "the actual durable native direction cut must be reached before interruption"
    );
    assert!(trace.contains("DIRECTION_HISTORY_DURABLE_CUT"));
    fixture.preserved();
}

#[test]
#[ignore = "launched by the isolated durable direction writer cases"]
fn interrupt_direction_writer_in_child() {
    let (location, config) = isolated_application_paths();
    let receipt = original_record(&config).0;
    let paths = StorePaths::original(&config, &location);
    paths.assert_settled(&receipt);
    let (point, exit_code, operation) = match std::env::var("KAREERO_DIRECTION_HISTORY_CUT")
        .unwrap()
        .as_str()
    {
        "intent" => (DirectionPoint::IntentDurable, 101, INTERRUPTED_OPERATION),
        "successor" => (DirectionPoint::SuccessorClosed, 102, CLOSED_OPERATION),
        _ => panic!("unknown synthetic direction interruption point"),
    };
    let candidate = DirectionCandidate::new(&config, &location);
    let request = DirectionRequest::Commit(initial_intent(operation));
    let (entered, outcome) = candidate.run_with(request, |at| {
        if at != point {
            return Ok(());
        }
        assert!(independent_lock(&paths.root, libc::LOCK_SH).is_none());
        assert!(independent_lock(&paths.root, libc::LOCK_EX).is_none());
        match at {
            DirectionPoint::IntentDurable => exact_ledger(&paths, 0, &[], &[operation]),
            DirectionPoint::SuccessorClosed => exact_ledger(&paths, 1, &[1], &[operation]),
            _ => unreachable!(),
        }
        eprintln!("DIRECTION_HISTORY_DURABLE_CUT point={point:?}");
        std::process::exit(exit_code);
    });
    eprintln!(
        "DIRECTION_HISTORY_INTERRUPT_CHILD entered={entered} status={}",
        outcome.status()
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn interrupted_durable_intent_is_checkable_but_has_no_effective_direction() {
    let fixture = DirectionFixture::new();
    interrupt_writer(&fixture, DirectionPoint::IntentDurable);
    let intent = initial_intent(INTERRUPTED_OPERATION);
    exact_ledger(&fixture.paths, 0, &[], &[intent.operation]);
    let cold = fixture.candidate();
    fixture.no_change(|| cold.open(), DirectionOutcome::Empty);
    fixture.no_change(
        || cold.check(intent.operation),
        DirectionOutcome::Pending {
            intent: intent.clone(),
            current: None,
        },
    );
    fixture.no_change(
        || cold.commit(&intent),
        DirectionOutcome::Pending {
            intent: intent.clone(),
            current: None,
        },
    );
    let operation = intent.operation;
    let altered = Intent::save(operation, 0, Content::new(FIRST_WORDING, &["it"]));
    fixture.no_change(|| cold.commit(&altered), DirectionOutcome::Unavailable);
    fixture.no_change(
        || cold.check(operation),
        DirectionOutcome::Pending {
            intent,
            current: None,
        },
    );
    exact_ledger(&fixture.paths, 0, &[], &[INTERRUPTED_OPERATION]);
    fixture.preserved();
}

#[test]
#[ignore = "needs an isolated account"]
fn interrupted_closed_successor_recovers_the_exact_receipt_and_source() {
    let fixture = DirectionFixture::new();
    interrupt_writer(&fixture, DirectionPoint::SuccessorClosed);
    let intent = initial_intent(CLOSED_OPERATION);
    exact_ledger(&fixture.paths, 1, &[1], &[intent.operation]);
    let cold = fixture.candidate();
    let before = fixture.snapshot();
    let (entered, outcome) = cold.check(intent.operation);
    assert!(entered);
    let DirectionOutcome::Settled { receipt, current } = outcome else {
        panic!("a closed successor must be recovered by passive Check");
    };
    assert_eq!(receipt.intent, intent);
    assert_eq!(receipt.revision, current);
    assert_confirmed_revision(
        &current,
        &intent,
        &Content::new(FIRST_WORDING, &["it", "fr-CH"]),
    );
    assert_eq!(fixture.snapshot(), before);
    fixture.no_change(|| cold.open(), DirectionOutcome::Current(current.clone()));
    fixture.no_change(
        || cold.source(&current),
        DirectionOutcome::Source(current.clone()),
    );
    fixture.no_change(|| cold.commit(&intent), settled(&receipt, &current));
    fixture.preserved();
}

#[test]
#[ignore = "needs an isolated account"]
fn retired_completion_cannot_publish_but_its_exact_settlement_remains_checkable() {
    let fixture = DirectionFixture::new();
    let candidate = fixture.candidate();
    let intent = initial_intent(Uuid::new_v4());
    let computation = candidate.compute(
        WritingAccess::Write,
        DirectionRequest::Commit(intent.clone()),
        |_| Ok(()),
    );
    eprintln!("DIRECTION_HISTORY_RETIRED entered={}", computation.entered);
    assert!(computation.entered);
    // The native computation returns with its SQL transaction closed. Its
    // exact result is still private until the current visit owns its release.
    exact_ledger(&fixture.paths, 1, &[1], &[intent.operation]);
    let before = fixture.snapshot();
    assert!(candidate.owner.leave_writing_visit(computation.visit));
    assert_eq!(
        candidate.release(computation),
        (true, DirectionOutcome::Unavailable)
    );
    assert_eq!(fixture.snapshot(), before);
    let fresh = fixture.candidate();
    // The new visit can deliberately withdraw what is current without yet
    // receiving the retired visit's original Save outcome.
    let (entered, opened) = fresh.open();
    assert!(entered);
    let DirectionOutcome::Current(active) = opened else {
        panic!("retirement cannot erase the durable current direction");
    };
    assert_confirmed_revision(
        &active,
        &intent,
        &Content::new(FIRST_WORDING, &["it", "fr-CH"]),
    );
    assert_eq!(fixture.snapshot(), before);
    let withdraw = Intent::withdraw(Uuid::new_v4(), &active);
    let withdrawn = committed(&fresh, &withdraw);
    exact_ledger(
        &fixture.paths,
        2,
        &[1, 2],
        &[intent.operation, withdraw.operation],
    );
    let recovered = Receipt {
        intent,
        revision: active.clone(),
    };
    fixture.no_change(
        || fresh.check(recovered.intent.operation),
        settled(&recovered, &withdrawn.revision),
    );
    fixture.no_change(
        || fresh.source(&active),
        DirectionOutcome::Source(active.clone()),
    );
    fixture.preserved();
}

#[test]
#[ignore = "needs an isolated account"]
fn another_same_named_selection_cannot_read_or_change_a_saved_direction() {
    let fixture = DirectionFixture::new();
    let candidate = fixture.candidate();
    let first = committed(&candidate, &initial_intent(Uuid::new_v4()));
    let enrollment = original_record(&fixture.config).0;
    add_distinct_same_name_selection(&fixture.config, &fixture.location, &enrollment);
    let before = fixture.snapshot();
    let foreign = fixture.candidate();
    let revise = Intent::revise(
        Uuid::new_v4(),
        &first.revision,
        Content::new("Other person's text", &["it"]),
    );
    without_opening(&fixture.paths.main, || {
        assert_eq!(foreign.open(), (false, DirectionOutcome::Unavailable));
        assert_eq!(
            foreign.check(first.intent.operation),
            (false, DirectionOutcome::Unavailable)
        );
        assert_eq!(
            foreign.source(&first.revision),
            (false, DirectionOutcome::Unavailable)
        );
        assert_eq!(
            foreign.commit(&revise),
            (false, DirectionOutcome::Unavailable)
        );
    });
    assert_eq!(fixture.snapshot(), before);
    exact_ledger(&fixture.paths, 1, &[1], &[first.intent.operation]);
}

#[test]
#[ignore = "needs an isolated account"]
fn cold_check_after_withdrawal_reopens_original_source_and_receipt_without_writes() {
    let fixture = DirectionFixture::new();
    let candidate = fixture.candidate();
    let first = committed(&candidate, &initial_intent(Uuid::new_v4()));
    let second = committed(
        &candidate,
        &Intent::revise(
            Uuid::new_v4(),
            &first.revision,
            Content::new(REVISED_WORDING, &["fr-CH"]),
        ),
    );
    let third = committed(
        &candidate,
        &Intent::withdraw(Uuid::new_v4(), &second.revision),
    );
    let before = fixture.snapshot();
    let (_, module) = module_path!().split_once("::").unwrap();
    let selector = format!("{module}::read_withdrawn_history_in_child");
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            selector.as_str(),
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(
            "KAREERO_DIRECTION_HISTORY_EXPECTED",
            serde_json::to_string(&[first, second, third]).unwrap(),
        )
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "cold direction child failed: {}",
        String::from_utf8_lossy(&child.stderr)
    );
    let stdout = String::from_utf8_lossy(&child.stdout);
    assert!(stdout.contains(selector.as_str()) && stdout.contains("1 passed"));
    assert!(String::from_utf8_lossy(&child.stderr).contains("DIRECTION_HISTORY_COLD_READ"));
    eprintln!("DIRECTION_HISTORY_COLD_SUBPROCESS_CONFIRMED");
    assert_eq!(fixture.snapshot(), before);
    fixture.preserved();
}

#[test]
#[ignore = "launched by the ordinary withdrawn direction recovery fixture"]
fn read_withdrawn_history_in_child() {
    let (location, config) = isolated_application_paths();
    let [first, second, third]: [Receipt; 3] =
        serde_json::from_str(&std::env::var("KAREERO_DIRECTION_HISTORY_EXPECTED").unwrap())
            .unwrap();
    let paths = StorePaths::original(&config, &location);
    exact_ledger(
        &paths,
        3,
        &[1, 2, 3],
        &[
            first.intent.operation,
            second.intent.operation,
            third.intent.operation,
        ],
    );
    let before = snapshot(&config, &location);
    let candidate = DirectionCandidate::new(&config, &location);
    assert_eq!(
        candidate.open(),
        (true, DirectionOutcome::Current(third.revision.clone()))
    );
    for historical in [&first, &second] {
        assert_eq!(
            candidate.source(&historical.revision),
            (true, DirectionOutcome::Source(historical.revision.clone()))
        );
        assert_eq!(
            candidate.check(historical.intent.operation),
            (true, settled(historical, &third.revision))
        );
    }
    assert_eq!(
        candidate.check(third.intent.operation),
        (true, settled(&third, &third.revision))
    );
    assert_eq!(snapshot(&config, &location), before);
    eprintln!("DIRECTION_HISTORY_COLD_READ");
}

#[test]
#[ignore = "needs an isolated account"]
fn actual_direction_changes_preserve_prior_assessments_and_authority_denials() {
    let (location, config, receipt, permit) = first_original();
    let paths = StorePaths::original(&config, &location);
    let selected = selection(&receipt);
    let previous = write_personal_opening_cycle(&location, &config, &paths.root, selected);
    previous.recover(&location, &config, &paths.root, selected);
    let original = snapshot(&config, &location);
    let initializer = Candidate::authorized(&config, &location, permit);
    require_created(&initializer, &paths, &receipt);
    exact_ledger(&paths, 0, &[], &[]);
    eprintln!("DIRECTION_HISTORY_FIXTURE_ENTERED");
    let candidate = DirectionCandidate::new(&config, &location);
    let saved = committed(&candidate, &initial_intent(Uuid::new_v4()));
    let withdrawn = committed(
        &candidate,
        &Intent::withdraw(Uuid::new_v4(), &saved.revision),
    );
    exact_ledger(
        &paths,
        2,
        &[1, 2],
        &[saved.intent.operation, withdrawn.intent.operation],
    );
    unchanged_outside_store(&original, &config, &location, &paths);
    let history = paths.history();
    let store_before = [&paths.record, &paths.main, &paths.journal, &history]
        .map(|file| (witness(file, false), fs::read(file).unwrap()));
    previous.recover(&location, &config, &paths.root, selected);
    assert_other_authorities(&config, &location, selected);
    assert_eq!(
        candidate.open(),
        (true, DirectionOutcome::Current(withdrawn.revision.clone()))
    );
    assert_eq!(
        candidate.check(saved.intent.operation),
        (true, settled(&saved, &withdrawn.revision))
    );
    assert_eq!(
        [&paths.record, &paths.main, &paths.journal, &history]
            .map(|file| { (witness(file, false), fs::read(file).unwrap()) }),
        store_before
    );
}

mod finish_interrupted;
mod reopen_history;
