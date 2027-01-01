//! The application command must use the existing protected original owner.
//! Each marked case starts from the actual independently initialized store.
mod restart;

use super::store_initialization::{StorePaths, independent_lock, initialized_command_applicant};
use super::*;
use crate::applicant_enrollment_bootstrap::linux::{
    Unconfirmed,
    anchor::{
        WritingAccess,
        writing_store::{
            self, DirectionAction, DirectionContent, DirectionIntent, DirectionReceipt,
            DirectionRevision, DirectionRevisionState, WritingStoreObservation, WritingStorePoint,
            WritingStoreRequest, WritingStoreState,
        },
    },
};
use crate::applicant_enrollment_review::writing_command::{
    self as native_command, CommandPoint, WritingAdmission, WritingCommandInput,
};
use serde_json::{Value, json};
use std::io::{BufRead, Write};

const FIRST_TEXT: &str = "Keep the wording direct.\nRetain the applicant's evidence.";
const SECOND_TEXT: &str = "Use a concise, careful tone.";

struct Fixture {
    config: PathBuf,
    location: PathBuf,
    receipt: EnrollmentReceipt,
    paths: StorePaths,
}

impl Fixture {
    fn new() -> Self {
        let (location, config, receipt) = initialized_command_applicant();
        let paths = StorePaths::original(&config, &location);
        assert_ne!(unsafe { libc::geteuid() }, 0);
        let fixture = Self {
            config,
            location,
            receipt,
            paths,
        };
        let genesis = fixture
            .native(WritingStoreRequest::Open, |_| Ok(()))
            .unwrap();
        assert_eq!(genesis.outcome, WritingStoreState::Open);
        assert_eq!(genesis.applicant_label, "Synthetic applicant");
        assert!(genesis.snapshot.current.is_none());
        assert!(genesis.snapshot.previous.is_empty());
        assert!(genesis.snapshot.pending.is_none());
        assert!(genesis.snapshot.recent_change.is_none());
        eprintln!("WRITING_COMMAND_FIXTURE_ENTERED");
        fixture
    }

    fn candidate(&self) -> Candidate {
        Candidate {
            owner: ApplicantSetupReviews::default(),
            config: self.config.clone(),
            location: self.location.clone(),
        }
    }

    fn snapshot(&self) -> BTreeMap<PathBuf, ObjectRecord> {
        snapshot(&self.config, &self.location)
    }

    // Independent existing entry for fixture preparation and postcondition
    // readback. The command tests never dispatch a user exchange through this.
    fn native(
        &self,
        request: WritingStoreRequest<'_>,
        observe: impl FnMut(WritingStorePoint) -> Result<(), Unconfirmed>,
    ) -> Option<WritingStoreObservation> {
        let owner = ApplicantSetupReviews::default();
        let visit = owner
            .enter_writing_visit(owner.writing_document().unwrap())
            .unwrap();
        let access = if matches!(&request, WritingStoreRequest::Commit(_)) {
            WritingAccess::Write
        } else {
            WritingAccess::Read
        };
        let pending =
            owner.use_protected_writing(&self.config, &self.location, visit, access, |held| {
                writing_store::prepare(held, request, observe)
            });
        owner
            .deliver_protected_writing_with(
                &self.config,
                &self.location,
                pending,
                |held, pending| pending.release(held),
            )?
            .outcome()
            .ok()
    }

    fn seed(&self, intent: DirectionIntent) -> DirectionReceipt {
        let observation = self
            .native(WritingStoreRequest::Commit(intent.clone()), |_| Ok(()))
            .unwrap();
        let WritingStoreState::Settled { receipt, current } = observation.outcome else {
            panic!("the independent native seed must settle");
        };
        assert_eq!(receipt.intent, intent);
        assert_eq!(current, receipt.revision);
        receipt
    }

    fn checked(&self, intent: &DirectionIntent) -> DirectionReceipt {
        let observation = self
            .native(WritingStoreRequest::CheckIntent(intent.clone()), |_| Ok(()))
            .unwrap();
        let WritingStoreState::Settled { receipt, .. } = observation.outcome else {
            panic!("the issued command must have the exact native settled receipt");
        };
        assert_eq!(receipt.intent, *intent);
        receipt
    }

    fn no_storage<T>(&self, run: impl FnOnce() -> T) -> T {
        let before = self.snapshot();
        let answer = observed_return(
            |_| panic!("rejected or bookkeeping exchange reached the protected opener"),
            || {
                without_opening(&self.paths.record, || {
                    without_opening(&self.paths.history(), || {
                        without_opening(&self.paths.main, run)
                    })
                })
            },
        );
        assert_eq!(self.snapshot(), before);
        answer
    }

    fn passive<T>(&self, run: impl FnOnce() -> T) -> T {
        let before = self.snapshot();
        let answer = run();
        assert_eq!(self.snapshot(), before);
        answer
    }
}

#[derive(Clone)]
struct Candidate {
    owner: ApplicantSetupReviews,
    config: PathBuf,
    location: PathBuf,
}

impl Candidate {
    // The isolated caller uses the application parser and synchronous
    // admission, then runs its actual protected worker against these roots.
    fn raw(
        &self,
        window: &str,
        input: Value,
        observe: impl FnMut(CommandPoint) -> Result<(), Unconfirmed>,
    ) -> Option<Value> {
        eprintln!(
            "WRITING_COMMAND_BOUNDARY_REACHED action={}",
            input["target"]["action"]
        );
        let input: WritingCommandInput = serde_json::from_value(input).ok()?;
        let reply = match native_command::admit(window, &self.owner, input)? {
            WritingAdmission::Reply(reply) => reply,
            WritingAdmission::Work(work) => {
                work.run(&self.owner, Some((&self.config, &self.location)), observe)
            }
        };
        Some(serde_json::to_value(reply).expect("typed writing command reply"))
    }

    fn exchange(&self, input: Value) -> Option<Value> {
        self.raw("main", input, |_| Ok(()))
    }

    fn ask(&self, target: Value) -> Value {
        self.ask_with(target, |_| Ok(()))
    }

    fn ask_with(
        &self,
        target: Value,
        observe: impl FnMut(CommandPoint) -> Result<(), Unconfirmed>,
    ) -> Value {
        let input = request(target);
        let reply = self.raw("main", input.clone(), observe);
        correlated(&input, reply)
    }

    fn document(&self) -> Uuid {
        let reply = self.ask(json!({"action":"document"}));
        assert_eq!(reply["kind"], "available");
        non_nil(&reply["document"])
    }

    fn open(&self, doc: Uuid, attempt: &Attempt) -> Pane {
        let reply = self.ask(attempt.target("open", doc));
        assert_eq!(reply["kind"], "available");
        assert_eq!(reply["applicantLabel"], "Synthetic applicant");
        Pane {
            document: doc,
            visit: non_nil(&reply["visit"]),
            snapshot: reply["snapshot"].clone(),
        }
    }
}

fn request(target: Value) -> Value {
    json!({"version":1,"requestId":Uuid::new_v4(),"target":target})
}

fn correlated(input: &Value, response: Option<Value>) -> Value {
    let action = &input["target"]["action"];
    let reply = response
        .unwrap_or_else(|| panic!("missing versioned writing command response for {action}"));
    assert_eq!(reply["version"], 1);
    assert_eq!(reply["requestId"], input["requestId"]);
    assert_eq!(reply["action"], *action);
    for key in ["document", "attempt", "visit"] {
        if let Some(expected) = input["target"].get(key) {
            assert_eq!(reply[key], *expected, "response must correlate {key}");
        }
    }
    reply
}

fn non_nil(value: &Value) -> Uuid {
    let text = value.as_str().expect("opaque native UUID string");
    let id = Uuid::parse_str(text).unwrap();
    assert!(!id.is_nil());
    assert_eq!(id.hyphenated().to_string(), text);
    id
}

#[derive(Clone)]
struct Attempt {
    id: Uuid,
    sequence: u64,
}

impl Attempt {
    fn new(sequence: u64) -> Self {
        Self {
            id: Uuid::new_v4(),
            sequence,
        }
    }

    fn target(&self, action: &str, document: Uuid) -> Value {
        json!({"action":action,"document":document,"attempt":{"id":self.id,"sequence":self.sequence.to_string()}})
    }
}

struct Pane {
    document: Uuid,
    visit: Uuid,
    snapshot: Value,
}

impl Pane {
    fn target(&self, action: &str) -> Value {
        json!({"action":action,"document":self.document,"visit":self.visit})
    }

    fn change(&self, action: &str, change: &Value) -> Value {
        let mut target = self.target(action);
        target["change"] = change.clone();
        target
    }

    fn source(&self, id: &str) -> Value {
        let mut target = self.target("source");
        target["revision"] = json!(id);
        target
    }
}

fn content(text: &str, languages: &[&str]) -> DirectionContent {
    DirectionContent {
        wording: text.to_owned(),
        languages: languages
            .iter()
            .map(|language| (*language).to_owned())
            .collect(),
    }
}

fn save(operation: Uuid, base: u64, text: &str, languages: &[&str]) -> DirectionIntent {
    DirectionIntent {
        operation,
        expected_base: base,
        action: DirectionAction::Save(content(text, languages)),
    }
}

fn revision_id(revision: &DirectionRevision) -> String {
    format!("{}:{}", revision.direction.hyphenated(), revision.revision)
}

fn change(
    operation: Uuid,
    action: &str,
    base: Option<&str>,
    text: &str,
    languages: &[&str],
) -> Value {
    json!({"operation":operation,"action":action,"base":base,"text":text,"languages":languages})
}

fn wire_revision(revision: &DirectionRevision, source: &DirectionContent) -> Value {
    let timestamp = time::OffsetDateTime::from_unix_timestamp(revision.confirmed_at)
        .unwrap()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    json!({"id":revision_id(revision),"state":if revision.state == DirectionRevisionState::Withdrawn {"withdrawn"} else {"current"},"languages":source.languages,"confirmedAt":timestamp,"text":source.wording})
}

fn reference(revision: &Value) -> Value {
    let mut reference = revision.clone();
    reference.as_object_mut().unwrap().remove("text");
    reference
}

fn snapshot_value(current: Value, previous: Vec<Value>, pending: Value, recent: Value) -> Value {
    json!({"current":current,"previous":previous,"pending":pending,"recentChange":recent})
}

fn empty_snapshot() -> Value {
    snapshot_value(Value::Null, Vec::new(), Value::Null, Value::Null)
}

fn unavailable(reply: &Value) {
    assert_eq!(reply["kind"], "unavailable");
    for forbidden in ["snapshot", "receipt", "revision", "applicantLabel"] {
        assert!(
            reply.get(forbidden).is_none(),
            "unavailable leaked {forbidden}"
        );
    }
}

fn busy(reply: &Value) {
    assert_eq!(reply["kind"], "busy");
    for forbidden in ["snapshot", "receipt", "revision", "applicantLabel"] {
        assert!(reply.get(forbidden).is_none(), "busy leaked {forbidden}");
    }
}

fn rejected(input: Value, response: Option<Value>) {
    if let Some(reply) = response {
        unavailable(&correlated(&input, Some(reply)));
    }
}

fn settled_reply(reply: &Value, change: &Value, revision: &Value, expected_snapshot: &Value) {
    assert_eq!(reply["kind"], "settled");
    assert_eq!(
        reply["receipt"],
        json!({"change":change,"revision":revision})
    );
    assert_eq!(reply["snapshot"], *expected_snapshot);
}

#[test]
#[ignore = "needs an isolated account"]
fn strict_versioned_command_joins_the_literal_wire_corpus_without_opening_rejected_input() {
    let fixture = Fixture::new();
    let candidate = fixture.candidate();
    let corpus: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/writing-preferences/command-wire.json"
    )))
    .unwrap();
    let entries = corpus["exchanges"].as_array().unwrap();
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry["request"]["target"]["action"].as_str().unwrap())
            .collect::<std::collections::BTreeSet<_>>(),
        std::collections::BTreeSet::from([
            "document",
            "open",
            "set_up",
            "finish_save",
            "current",
            "source",
            "commit",
            "check",
            "retire_attempt",
            "retire_visit"
        ])
    );
    for exchange in entries {
        let input = exchange["request"].clone();
        assert_eq!(
            correlated(&input, Some(exchange["reply"].clone())),
            exchange["reply"]
        );
    }
    let valid = entries
        .iter()
        .find(|exchange| exchange["name"] == "document")
        .unwrap()["request"]
        .clone();
    let mut invalid = Vec::new();
    let mut wrong_version = valid.clone();
    wrong_version["version"] = json!(2);
    invalid.push(wrong_version);
    let mut extra = valid.clone();
    extra["profile"] = json!(Uuid::new_v4());
    invalid.push(extra);
    let mut extra = valid.clone();
    extra["target"]["path"] = json!("synthetic wrong root");
    invalid.push(extra);
    let mut extra = valid.clone();
    extra["target"]["receipt"] = json!({});
    invalid.push(extra);
    let mut wrong_action = valid.clone();
    wrong_action["target"]["action"] = json!("initialize");
    invalid.push(wrong_action);
    let mut nil = valid.clone();
    nil["requestId"] = json!(Uuid::nil());
    invalid.push(nil);
    for mut input in invalid {
        if input["requestId"] != json!(Uuid::nil()) {
            input["requestId"] = json!(Uuid::new_v4());
        }
        fixture.no_storage(|| rejected(input.clone(), candidate.exchange(input)));
    }
    let foreign_window = request(json!({"action":"document"}));
    fixture.no_storage(|| {
        rejected(
            foreign_window.clone(),
            candidate.raw("secondary", foreign_window, |_| Ok(())),
        )
    });
    // A missing parser/command cannot pass the refusal controls by itself.
    let document_reply =
        fixture.no_storage(|| correlated(&valid, candidate.exchange(valid.clone())));
    assert_eq!(document_reply["kind"], "available");
    let doc = non_nil(&document_reply["document"]);
    let pane = fixture.passive(|| candidate.open(doc, &Attempt::new(1)));
    assert_eq!(pane.snapshot, empty_snapshot());

    let valid_source_id = format!("{}:1", Uuid::new_v4());
    let malformed = [
        format!("{}:0", Uuid::new_v4()),
        format!("{}:01", Uuid::new_v4()),
        format!("{}:18446744073709551616", Uuid::new_v4()),
        format!("{}:1", Uuid::nil()),
        format!("{}:1", Uuid::new_v4().simple()),
    ];
    for reference in malformed {
        let input = request(pane.source(&reference));
        fixture.no_storage(|| rejected(input.clone(), candidate.exchange(input)));
    }
    let mut wrong_visit = pane.source(&valid_source_id);
    wrong_visit["visit"] = json!(doc);
    fixture.no_storage(|| unavailable(&candidate.ask(wrong_visit)));
    let mut wrong_document = pane.target("current");
    wrong_document["document"] = json!(pane.visit);
    fixture.no_storage(|| unavailable(&candidate.ask(wrong_document)));
    let good = change(Uuid::new_v4(), "create", None, FIRST_TEXT, &["it"]);
    for (field, invalid_value) in [
        ("languages", json!(["fr-CH", "it"])),
        ("languages", json!(["fr-FR"])),
        ("languages", json!(["it", "it"])),
        ("languages", json!([])),
        ("operation", json!(Uuid::nil())),
        ("text", json!("\n   ")),
        ("text", json!("line\tcontrol")),
        ("base", json!(valid_source_id)),
        ("applicant", json!(Uuid::new_v4())),
    ] {
        let mut bad = good.clone();
        bad[field] = invalid_value;
        let input = request(pane.change("commit", &bad));
        fixture.no_storage(|| rejected(input.clone(), candidate.exchange(input)));
    }
    assert_eq!(
        fixture.passive(|| candidate.ask(pane.target("current")))["snapshot"],
        empty_snapshot()
    );
    eprintln!(
        "KAREERO_WRITING_CHECK strict_versioned_command_joins_the_literal_wire_corpus_without_opening_rejected_input"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn a_confirmed_applicant_sets_up_missing_storage_and_keeps_what_is_saved() {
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
    let paths = StorePaths::original(&config, &location);
    let candidate = Candidate {
        owner: ApplicantSetupReviews::default(),
        config: config.clone(),
        location: location.clone(),
    };
    eprintln!("WRITING_COMMAND_FIXTURE_ENTERED");
    let document = candidate.document();
    let before = snapshot(&config, &location);
    let reply = candidate.ask(Attempt::new(1).target("open", document));
    assert_eq!(reply["kind"], "not_set_up");
    assert!(reply.get("visit").is_none());
    assert_eq!(snapshot(&config, &location), before);

    // An interrupted setup is unconfirmed and can be asked for again.
    let reply = candidate.ask_with(
        Attempt::new(2).target("set_up", document),
        |point| match point {
            CommandPoint::Store(WritingStorePoint::PairDurable) => Err(Unconfirmed),
            _ => Ok(()),
        },
    );
    assert_eq!(reply["kind"], "unavailable");
    let reply = candidate.ask(Attempt::new(3).target("set_up", document));
    assert_eq!(reply["kind"], "available");
    assert_eq!(reply["applicantLabel"], "Synthetic applicant");
    assert_eq!(reply["snapshot"]["current"], Value::Null);
    let pane = Pane {
        document,
        visit: non_nil(&reply["visit"]),
        snapshot: reply["snapshot"].clone(),
    };
    let saved = change(Uuid::new_v4(), "create", None, FIRST_TEXT, &["it"]);
    assert_eq!(
        candidate.ask(pane.change("commit", &saved))["kind"],
        "settled"
    );

    // A later setup request opens the saved direction and writes nothing.
    let before = snapshot(&config, &location);
    let reply = candidate.ask(Attempt::new(4).target("set_up", document));
    assert_eq!(reply["snapshot"]["current"]["text"], FIRST_TEXT);
    assert_eq!(snapshot(&config, &location), before);

    // Without its completion line a store with a saved direction is refused.
    let record = fs::read(&paths.record).unwrap();
    let reserved = record.iter().position(|byte| *byte == b'\n').unwrap() + 1;
    fs::write(&paths.record, &record[..reserved]).unwrap();
    let before = snapshot(&config, &location);
    for (sequence, action) in [(5, "open"), (6, "set_up")] {
        let reply = candidate.ask(Attempt::new(sequence).target(action, document));
        assert_eq!(reply["kind"], "refused");
    }
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn an_interrupted_save_is_finished_only_by_its_own_command() {
    let fixture = Fixture::new();
    let intent = save(Uuid::new_v4(), 0, FIRST_TEXT, &["it"]);
    assert!(
        fixture
            .native(WritingStoreRequest::Commit(intent), |point| match point {
                WritingStorePoint::SuccessorPairClosed => Err(Unconfirmed),
                _ => Ok(()),
            })
            .is_none()
    );
    let candidate = fixture.candidate();
    let document = candidate.document();
    let before = fixture.snapshot();
    let reply = candidate.ask(Attempt::new(1).target("open", document));
    assert_eq!(reply["kind"], "interrupted");
    assert!(reply.get("visit").is_none());
    let reply = candidate.ask(Attempt::new(2).target("set_up", document));
    assert_eq!(reply["kind"], "unavailable");
    assert_eq!(fixture.snapshot(), before);

    let reply = candidate.ask(Attempt::new(3).target("finish_save", document));
    assert_eq!(reply["kind"], "available");
    assert_eq!(reply["snapshot"]["current"]["text"], FIRST_TEXT);
}

#[test]
#[ignore = "needs an isolated account"]
fn verified_genesis_and_multiple_reads_share_one_exact_pane() {
    let fixture = Fixture::new();
    let candidate = fixture.candidate();
    let doc = fixture.no_storage(|| candidate.document());
    let pane = fixture.passive(|| candidate.open(doc, &Attempt::new(1)));
    assert_eq!(pane.snapshot, empty_snapshot());
    for _ in 0..2 {
        let current = fixture.passive(|| candidate.ask(pane.target("current")));
        assert_eq!(current["kind"], "available");
        assert_eq!(current["snapshot"], empty_snapshot());
    }
    let unknown = change(Uuid::new_v4(), "create", None, FIRST_TEXT, &["it"]);
    let checked = fixture.passive(|| candidate.ask(pane.change("check", &unknown)));
    assert_eq!(checked["kind"], "not_found");
    assert_eq!(checked["change"], unknown);
    assert!(independent_lock(&fixture.paths.root, libc::LOCK_EX).is_some());
    assert_eq!(
        fixture.no_storage(|| candidate.ask(pane.target("retire_visit")))["kind"],
        "retired"
    );
    fixture.no_storage(|| unavailable(&candidate.ask(pane.target("current"))));
    eprintln!("KAREERO_WRITING_CHECK verified_genesis_and_multiple_reads_share_one_exact_pane");
}

#[test]
#[ignore = "needs an isolated account"]
fn first_durable_pending_recovers_without_an_operation_identifier_or_second_save() {
    let fixture = Fixture::new();
    let operation = Uuid::new_v4();
    let intent = save(operation, 0, FIRST_TEXT, &["it", "fr-CH"]);
    let mut cut_reached = false;
    let value = fixture.native(WritingStoreRequest::Commit(intent.clone()), |point| {
        if point == WritingStorePoint::IntentDurable {
            cut_reached = true;
            return Err(Unconfirmed);
        }
        Ok(())
    });
    assert!(cut_reached && value.is_none());
    let native = fixture
        .native(WritingStoreRequest::Open, |_| Ok(()))
        .unwrap();
    assert_eq!(native.snapshot.pending, Some(intent.clone()));
    assert!(native.snapshot.current.is_none());
    let expected = change(operation, "create", None, FIRST_TEXT, &["it", "fr-CH"]);
    // The independently created command owner has no operation ID before Open.
    let candidate = fixture.candidate();
    let document = fixture.no_storage(|| candidate.document());
    let pane = fixture.passive(|| candidate.open(document, &Attempt::new(1)));
    assert_eq!(
        pane.snapshot,
        snapshot_value(Value::Null, Vec::new(), expected.clone(), Value::Null)
    );
    let recovered = pane.snapshot["pending"].clone();
    for action in ["check", "commit", "check"] {
        let response = fixture.passive(|| candidate.ask(pane.change(action, &recovered)));
        assert_eq!(response["kind"], "unconfirmed");
        assert_eq!(response["change"], recovered);
    }
    let different = change(Uuid::new_v4(), "create", None, SECOND_TEXT, &["fr-CH"]);
    fixture.passive(|| unavailable(&candidate.ask(pane.change("commit", &different))));
    let latest = fixture.passive(|| candidate.ask(pane.target("current")));
    assert_eq!(latest["snapshot"], pane.snapshot);
    assert_eq!(
        fixture.no_storage(|| candidate.ask(pane.target("retire_visit")))["kind"],
        "retired"
    );
    let fresh = fixture.candidate();
    let doc = fixture.no_storage(|| fresh.document());
    assert_eq!(
        fixture
            .passive(|| fresh.open(doc, &Attempt::new(1)))
            .snapshot,
        pane.snapshot
    );
    eprintln!(
        "KAREERO_WRITING_CHECK first_durable_pending_recovers_without_an_operation_identifier_or_second_save"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn lost_closed_reply_discovers_the_exact_change_and_keeps_old_receipts_passive() {
    let fixture = Fixture::new();
    let operation = Uuid::new_v4();
    let intent = save(operation, 0, FIRST_TEXT, &["it", "fr-CH"]);
    let mut cut_reached = false;
    let value = fixture.native(WritingStoreRequest::Commit(intent.clone()), |point| {
        if point == WritingStorePoint::SuccessorClosed {
            cut_reached = true;
            return Err(Unconfirmed);
        }
        Ok(())
    });
    assert!(cut_reached && value.is_none());
    let receipt = fixture.checked(&intent);
    let first = wire_revision(
        &receipt.revision,
        receipt.revision.content.as_ref().unwrap(),
    );
    let expected = change(operation, "create", None, FIRST_TEXT, &["it", "fr-CH"]);
    let candidate = fixture.candidate();
    let doc = fixture.no_storage(|| candidate.document());
    let pane = fixture.passive(|| candidate.open(doc, &Attempt::new(1)));
    let current = snapshot_value(first.clone(), Vec::new(), Value::Null, expected.clone());
    assert_eq!(pane.snapshot, current);
    let actual_change = pane.snapshot["recentChange"].clone();
    for action in ["check", "commit", "check"] {
        let result = fixture.passive(|| candidate.ask(pane.change(action, &actual_change)));
        settled_reply(&result, &expected, &first, &current);
    }
    let source = fixture.passive(|| candidate.ask(pane.source(first["id"].as_str().unwrap())));
    assert_eq!(source["kind"], "available");
    assert_eq!(source["revision"], first);
    let mut altered = actual_change.clone();
    altered["text"] = json!(SECOND_TEXT);
    fixture.passive(|| unavailable(&candidate.ask(pane.change("check", &altered))));
    assert_eq!(
        fixture.no_storage(|| candidate.ask(pane.target("retire_visit")))["kind"],
        "retired"
    );
    eprintln!(
        "KAREERO_WRITING_CHECK lost_closed_reply_discovers_the_exact_change_and_keeps_old_receipts_passive"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn withdrawal_checks_its_own_source_and_add_starts_a_new_direction_after_conflict() {
    let fixture = Fixture::new();
    let initial_intent = save(Uuid::new_v4(), 0, FIRST_TEXT, &["it", "fr-CH"]);
    let initial = fixture.seed(initial_intent.clone());
    let first_id = revision_id(&initial.revision);
    let first = wire_revision(
        &initial.revision,
        initial.revision.content.as_ref().unwrap(),
    );
    let initial_change = change(
        initial_intent.operation,
        "create",
        None,
        FIRST_TEXT,
        &["it", "fr-CH"],
    );
    let revise_intent = DirectionIntent {
        operation: Uuid::new_v4(),
        expected_base: 1,
        action: DirectionAction::Revise {
            direction: initial.revision.direction,
            content: content(SECOND_TEXT, &["fr-CH"]),
        },
    };
    let revised = fixture.seed(revise_intent.clone());
    let revised_id = revision_id(&revised.revision);
    let second = wire_revision(
        &revised.revision,
        revised.revision.content.as_ref().unwrap(),
    );
    let revised_change = change(
        revise_intent.operation,
        "revise",
        Some(&first_id),
        SECOND_TEXT,
        &["fr-CH"],
    );
    let candidate = fixture.candidate();
    let doc = fixture.no_storage(|| candidate.document());
    let pane = fixture.passive(|| candidate.open(doc, &Attempt::new(1)));
    assert_eq!(
        pane.snapshot,
        snapshot_value(
            second.clone(),
            vec![reference(&first)],
            Value::Null,
            revised_change
        )
    );

    let withdrawal_op = Uuid::new_v4();
    let foreign_base = format!("{}:2", Uuid::new_v4());
    let wrong_direction = change(
        Uuid::new_v4(),
        "revise",
        Some(&foreign_base),
        FIRST_TEXT,
        &["it"],
    );
    fixture.passive(|| unavailable(&candidate.ask(pane.change("commit", &wrong_direction))));
    let withdrawal = change(
        withdrawal_op,
        "withdraw",
        Some(&revised_id),
        SECOND_TEXT,
        &["fr-CH"],
    );
    let bad_text = change(
        withdrawal_op,
        "withdraw",
        Some(&revised_id),
        FIRST_TEXT,
        &["fr-CH"],
    );
    let bad_language = change(
        withdrawal_op,
        "withdraw",
        Some(&revised_id),
        SECOND_TEXT,
        &["it", "fr-CH"],
    );
    for wrong in [bad_text, bad_language] {
        fixture.passive(|| unavailable(&candidate.ask(pane.change("commit", &wrong))));
    }
    let reply = candidate.ask(pane.change("commit", &withdrawal));
    let withdrawn = fixture.checked(&DirectionIntent {
        operation: withdrawal_op,
        expected_base: 2,
        action: DirectionAction::Withdraw {
            direction: revised.revision.direction,
        },
    });
    let withdrawn_id = revision_id(&withdrawn.revision);
    let third = wire_revision(
        &withdrawn.revision,
        revised.revision.content.as_ref().unwrap(),
    );
    assert!(withdrawn.revision.content.is_none());
    let retired = snapshot_value(
        third.clone(),
        vec![reference(&second), reference(&first)],
        Value::Null,
        withdrawal.clone(),
    );
    settled_reply(&reply, &withdrawal, &third, &retired);
    let historical = fixture.passive(|| candidate.ask(pane.change("check", &initial_change)));
    settled_reply(&historical, &initial_change, &first, &retired);
    for revision in [&first, &second, &third] {
        let source =
            fixture.passive(|| candidate.ask(pane.source(revision["id"].as_str().unwrap())));
        assert_eq!(source["kind"], "available");
        assert_eq!(source["revision"], *revision);
    }
    // The stale confirmed base conflicts before a new deliberate comparison.
    let stale = change(
        Uuid::new_v4(),
        "revise",
        Some(&revised_id),
        FIRST_TEXT,
        &["it"],
    );
    let conflicted = candidate.ask(pane.change("commit", &stale));
    assert_eq!(conflicted["kind"], "conflict");
    assert_eq!(conflicted["change"], stale);
    assert_eq!(
        fixture.passive(|| candidate.ask(pane.change("check", &stale)))["kind"],
        "conflict"
    );
    let after_conflict = fixture.passive(|| candidate.ask(pane.target("current")));
    assert_eq!(
        after_conflict["snapshot"],
        snapshot_value(
            third.clone(),
            vec![reference(&second), reference(&first)],
            Value::Null,
            stale
        )
    );

    let add_operation = Uuid::new_v4();
    let add = change(
        add_operation,
        "revise",
        Some(&withdrawn_id),
        FIRST_TEXT,
        &["it"],
    );
    let added_reply = candidate.ask(pane.change("commit", &add));
    let added = fixture.checked(&save(add_operation, 3, FIRST_TEXT, &["it"]));
    assert_ne!(added.revision.direction, initial.revision.direction);
    assert_eq!(
        (added.revision.revision, added.revision.predecessor),
        (4, 3)
    );
    let fourth = wire_revision(&added.revision, added.revision.content.as_ref().unwrap());
    let latest = snapshot_value(
        fourth.clone(),
        vec![reference(&third), reference(&second), reference(&first)],
        Value::Null,
        add.clone(),
    );
    settled_reply(&added_reply, &add, &fourth, &latest);
    let checked_withdrawal = fixture.passive(|| candidate.ask(pane.change("check", &withdrawal)));
    settled_reply(&checked_withdrawal, &withdrawal, &third, &latest);
    let mut wrong_historical = withdrawal.clone();
    wrong_historical["languages"] = json!(["it"]);
    fixture.passive(|| unavailable(&candidate.ask(pane.change("check", &wrong_historical))));
    eprintln!(
        "KAREERO_WRITING_CHECK withdrawal_checks_its_own_source_and_add_starts_a_new_direction_after_conflict"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn early_and_delayed_attempt_retirement_cannot_displace_the_newer_pane() {
    let fixture = Fixture::new();
    let candidate = fixture.candidate();
    let doc = fixture.no_storage(|| candidate.document());
    let earlier = Attempt::new(1);
    let later = Attempt::new(2);
    assert_eq!(
        fixture.no_storage(|| candidate.ask(earlier.target("retire_attempt", doc)))["kind"],
        "retired"
    );
    let newer = fixture.passive(|| candidate.open(doc, &later));
    fixture.no_storage(|| unavailable(&candidate.ask(earlier.target("open", doc))));
    assert_eq!(
        fixture.no_storage(|| candidate.ask(earlier.target("retire_attempt", doc)))["kind"],
        "retired"
    );
    assert_eq!(
        fixture.passive(|| candidate.ask(newer.target("current")))["snapshot"],
        empty_snapshot()
    );
    let latest = fixture.passive(|| candidate.open(doc, &Attempt::new(3)));
    assert_ne!(latest.visit, newer.visit);
    fixture.no_storage(|| unavailable(&candidate.ask(newer.target("current"))));
    fixture.no_storage(|| candidate.ask(newer.target("retire_visit")));
    fixture.no_storage(|| candidate.ask(later.target("retire_attempt", doc)));
    assert_eq!(
        fixture.passive(|| candidate.ask(latest.target("current")))["snapshot"],
        empty_snapshot()
    );
    eprintln!(
        "KAREERO_WRITING_CHECK early_and_delayed_attempt_retirement_cannot_displace_the_newer_pane"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn retirement_winning_before_native_open_admission_touches_no_store() {
    let fixture = Fixture::new();
    let candidate = fixture.candidate();
    let doc = fixture.no_storage(|| candidate.document());
    let attempt = Attempt::new(1);
    let retirement = attempt.target("retire_attempt", doc);
    let retiring = candidate.clone();
    let reached = Rc::new(RefCell::new(false));
    let during = reached.clone();
    let before = fixture.snapshot();
    let result = observed_return(
        move |point| match point {
            Point::BeforeOpen => {
                assert!(!*during.borrow());
                *during.borrow_mut() = true;
                assert_eq!(retiring.ask(retirement.clone())["kind"], "retired");
            }
            _ => panic!("retirement before admission reached protected storage"),
        },
        || {
            without_opening(&fixture.paths.record, || {
                without_opening(&fixture.paths.history(), || {
                    candidate.ask(attempt.target("open", doc))
                })
            })
        },
    );
    assert!(*reached.borrow());
    unavailable(&result);
    assert_eq!(fixture.snapshot(), before);
    let fresh = fixture.passive(|| candidate.open(doc, &Attempt::new(2)));
    assert_eq!(fresh.snapshot, empty_snapshot());
    eprintln!(
        "KAREERO_WRITING_CHECK retirement_winning_before_native_open_admission_touches_no_store"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn retired_admitted_open_suppresses_its_late_reply_and_newer_open_qualifies() {
    let fixture = Fixture::new();
    let candidate = fixture.candidate();
    let doc = fixture.no_storage(|| candidate.document());
    let attempt = Attempt::new(1);
    let mut reached = false;
    let reply = fixture.passive(|| {
        candidate.ask_with(attempt.target("open", doc), |point| {
            if point == CommandPoint::Store(WritingStorePoint::ReadOriginalClosed) {
                assert!(!reached);
                reached = true;
                assert_eq!(
                    candidate.ask(attempt.target("retire_attempt", doc))["kind"],
                    "retired"
                );
            }
            Ok(())
        })
    });
    assert!(reached);
    unavailable(&reply);
    let fresh = fixture.passive(|| candidate.open(doc, &Attempt::new(2)));
    assert_eq!(fresh.snapshot, empty_snapshot());
    fixture.no_storage(|| candidate.ask(attempt.target("retire_attempt", doc)));
    assert_eq!(
        fixture.passive(|| candidate.ask(fresh.target("current")))["snapshot"],
        empty_snapshot()
    );
    eprintln!(
        "KAREERO_WRITING_CHECK retired_admitted_open_suppresses_its_late_reply_and_newer_open_qualifies"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn retirement_after_durable_commit_withholds_response_and_new_visit_discovers_it() {
    let fixture = Fixture::new();
    let candidate = fixture.candidate();
    let doc = fixture.no_storage(|| candidate.document());
    let pane = fixture.passive(|| candidate.open(doc, &Attempt::new(1)));
    let operation = Uuid::new_v4();
    let submitted = change(operation, "create", None, FIRST_TEXT, &["it", "fr-CH"]);
    let mut reached = false;
    let reply = candidate.ask_with(pane.change("commit", &submitted), |point| {
        if point == CommandPoint::Store(WritingStorePoint::SuccessorClosed) {
            assert!(!reached);
            reached = true;
            assert!(independent_lock(&fixture.paths.root, libc::LOCK_SH).is_none());
            assert_eq!(
                candidate.ask(pane.target("retire_visit"))["kind"],
                "retired"
            );
        }
        Ok(())
    });
    assert!(
        reached,
        "retirement must occur after the actual durable effect"
    );
    unavailable(&reply);
    fixture.no_storage(|| unavailable(&candidate.ask(pane.target("current"))));
    let receipt = fixture.checked(&save(operation, 0, FIRST_TEXT, &["it", "fr-CH"]));
    let revision = wire_revision(
        &receipt.revision,
        receipt.revision.content.as_ref().unwrap(),
    );
    let next = fixture.passive(|| candidate.open(doc, &Attempt::new(2)));
    let expected = snapshot_value(revision.clone(), Vec::new(), Value::Null, submitted.clone());
    assert_eq!(next.snapshot, expected);
    let recovered = next.snapshot["recentChange"].clone();
    let checked = fixture.passive(|| candidate.ask(next.change("check", &recovered)));
    settled_reply(&checked, &submitted, &revision, &expected);
    eprintln!(
        "KAREERO_WRITING_CHECK retirement_after_durable_commit_withholds_response_and_new_visit_discovers_it"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn same_label_selection_and_return_to_original_never_revive_a_visit() {
    let fixture = Fixture::new();
    let operation = Uuid::new_v4();
    let seeded = fixture.seed(save(operation, 0, FIRST_TEXT, &["it"]));
    let submitted = change(operation, "create", None, FIRST_TEXT, &["it"]);
    let candidate = fixture.candidate();
    let doc = fixture.no_storage(|| candidate.document());
    let pane = fixture.passive(|| candidate.open(doc, &Attempt::new(1)));
    let mut before_release_reached = false;
    let switched = candidate.ask_with(pane.target("current"), |point| {
        if point == CommandPoint::BeforeRelease {
            assert!(!before_release_reached);
            before_release_reached = true;
            add_distinct_same_name_selection(&fixture.config, &fixture.location, &fixture.receipt);
        }
        Ok(())
    });
    assert!(
        before_release_reached,
        "selection must win after computation and before the command's release"
    );
    unavailable(&switched);
    read_returning(&fixture.config, &fixture.location, |snapshot| {
        assert_eq!(snapshot.original, fixture.receipt);
        assert_ne!(snapshot.active, snapshot.original);
    })
    .unwrap();
    fixture.no_storage(|| unavailable(&candidate.ask(pane.target("current"))));
    for returned in [false, true] {
        if returned {
            super::protected_operation::select_original_again(
                &fixture.config,
                &fixture.location,
                &fixture.receipt,
            );
            read_returning(&fixture.config, &fixture.location, |snapshot| {
                assert_eq!(snapshot.active.applicant_id, fixture.receipt.applicant_id);
                assert_ne!(
                    snapshot.active.selection_generation,
                    fixture.receipt.selection_generation
                );
            })
            .unwrap();
            fixture.no_storage(|| unavailable(&candidate.ask(pane.target("current"))));
        }
        let attempted = change(
            Uuid::new_v4(),
            "revise",
            Some(&revision_id(&seeded.revision)),
            SECOND_TEXT,
            &["fr-CH"],
        );
        for target in [
            pane.target("current"),
            pane.source(&revision_id(&seeded.revision)),
            pane.change("check", &submitted),
            pane.change("commit", &attempted),
        ] {
            fixture.passive(|| unavailable(&candidate.ask(target)));
        }
        let attempt = Attempt::new(if returned { 3 } else { 2 });
        fixture.passive(|| unavailable(&candidate.ask(attempt.target("open", doc))));
    }
    eprintln!(
        "KAREERO_WRITING_CHECK same_label_selection_and_return_to_original_never_revive_a_visit"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn restored_original_route_does_not_readmit_a_pane_that_lost_continuity() {
    let fixture = Fixture::new();
    let candidate = fixture.candidate();
    let doc = fixture.no_storage(|| candidate.document());
    let pane = fixture.passive(|| candidate.open(doc, &Attempt::new(1)));
    let before = fixture.snapshot();
    let moved = fixture.paths.root.with_extension("synthetic-moved");
    fs::rename(&fixture.paths.root, &moved).unwrap();
    fs::rename(&moved, &fixture.paths.root).unwrap();
    assert_eq!(fixture.snapshot(), before);
    // The original identity and active selection still read successfully,
    // but their movement during the live pane cannot become new authority.
    for _ in 0..2 {
        fixture.no_storage(|| unavailable(&candidate.ask(pane.target("current"))));
    }
    let fresh = fixture.passive(|| candidate.open(doc, &Attempt::new(2)));
    assert_eq!(fresh.snapshot, empty_snapshot());
    fixture.no_storage(|| unavailable(&candidate.ask(pane.target("current"))));
    eprintln!(
        "KAREERO_WRITING_CHECK restored_original_route_does_not_readmit_a_pane_that_lost_continuity"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn document_replacement_invalidates_previous_visit_without_displacing_a_fresh_one() {
    let fixture = Fixture::new();
    let candidate = fixture.candidate();
    let old_doc = fixture.no_storage(|| candidate.document());
    let attempt = Attempt::new(1);
    let old = fixture.passive(|| candidate.open(old_doc, &attempt));
    candidate.owner.page_replaced();
    fixture.no_storage(|| unavailable(&candidate.ask(old.target("current"))));
    fixture.no_storage(|| unavailable(&candidate.ask(attempt.target("open", old_doc))));
    let doc = fixture.no_storage(|| candidate.document());
    assert_ne!(old_doc, doc);
    let new = fixture.passive(|| candidate.open(doc, &Attempt::new(1)));
    assert_ne!(old.visit, new.visit);
    fixture.no_storage(|| candidate.ask(old.target("retire_visit")));
    fixture.no_storage(|| candidate.ask(attempt.target("retire_attempt", old_doc)));
    assert_eq!(
        fixture.passive(|| candidate.ask(new.target("current")))["snapshot"],
        empty_snapshot()
    );
    eprintln!(
        "KAREERO_WRITING_CHECK document_replacement_invalidates_previous_visit_without_displacing_a_fresh_one"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn native_command_read_shares_custody_and_mutation_requires_exclusive_custody() {
    let fixture = Fixture::new();
    let candidate = fixture.candidate();
    let doc = fixture.no_storage(|| candidate.document());
    let pane = fixture.passive(|| candidate.open(doc, &Attempt::new(1)));
    let submitted = change(Uuid::new_v4(), "create", None, FIRST_TEXT, &["it"]);
    let reader = independent_lock(&fixture.paths.root, libc::LOCK_SH).unwrap();
    assert_eq!(
        fixture.passive(|| candidate.ask(pane.target("current")))["snapshot"],
        empty_snapshot()
    );
    fixture.passive(|| busy(&candidate.ask(pane.change("commit", &submitted))));
    drop(reader);
    let writer = independent_lock(&fixture.paths.root, libc::LOCK_EX).unwrap();
    fixture.passive(|| busy(&candidate.ask(pane.target("current"))));
    fixture.passive(|| busy(&candidate.ask(pane.change("commit", &submitted))));
    drop(writer);
    // Contention keeps the pane and never consumes the pending change.
    assert_eq!(
        fixture.passive(|| candidate.ask(pane.target("current")))["snapshot"],
        empty_snapshot()
    );
    let next = fixture.passive(|| candidate.open(doc, &Attempt::new(2)));
    assert_eq!(next.snapshot, empty_snapshot());
    let settled = candidate.ask(next.change("commit", &submitted));
    let operation = non_nil(&submitted["operation"]);
    let receipt = fixture.checked(&save(operation, 0, FIRST_TEXT, &["it"]));
    let revision = wire_revision(
        &receipt.revision,
        receipt.revision.content.as_ref().unwrap(),
    );
    settled_reply(
        &settled,
        &submitted,
        &revision,
        &snapshot_value(revision.clone(), Vec::new(), Value::Null, submitted.clone()),
    );
    eprintln!(
        "KAREERO_WRITING_CHECK native_command_read_shares_custody_and_mutation_requires_exclusive_custody"
    );
}

// A later mounted synthetic caller can exchange actual serialized native
// replies across process boundaries without a production command registration.
#[test]
#[ignore = "started by the isolated native and mounted exchange acceptance"]
fn exchange_writing_commands_in_child() {
    let fixture = Fixture::new();
    // These optional scenarios use the same real store preparation and never
    // tell the client an operation identifier before it opens the document.
    let scenario =
        std::env::var("KAREERO_WRITING_COMMAND_SEED").unwrap_or_else(|_| "genesis".to_owned());
    match scenario.as_str() {
        "genesis" => {}
        "pending" | "settled" => {
            let stop = if scenario == "pending" {
                WritingStorePoint::IntentDurable
            } else {
                WritingStorePoint::SuccessorClosed
            };
            let mut reached = false;
            let intent = save(Uuid::new_v4(), 0, FIRST_TEXT, &["it", "fr-CH"]);
            let value = fixture.native(WritingStoreRequest::Commit(intent), |point| {
                if point == stop {
                    reached = true;
                    return Err(Unconfirmed);
                }
                Ok(())
            });
            assert!(reached && value.is_none());
        }
        _ => panic!("unknown synthetic exchange seed"),
    }
    let candidate = fixture.candidate();
    eprintln!("WRITING_COMMAND_EXCHANGE_READY scenario={scenario}");
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    for line in stdin.lock().lines() {
        let input: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let response = candidate.exchange(input);
        writeln!(
            output,
            "WRITING_COMMAND_REPLY {}",
            serde_json::to_string(&response).unwrap()
        )
        .unwrap();
        output.flush().unwrap();
    }
}
