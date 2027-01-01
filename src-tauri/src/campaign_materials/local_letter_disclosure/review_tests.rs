use super::*;
use crate::{
    campaign::draft_order_fixture,
    campaign_document_packet::Scope,
    campaign_materials::local_letter_disclosure::{
        ByteSpan, FactVersion, FrozenLetterRequest, ObservationVersion, ProvidedLiteral,
        VacancyBinding, select_text,
        tests::{input, official_observation},
    },
    career_documents::{DocumentStore, inspect},
    goal_store::GoalStore,
    goals::CreateGoalInput,
    profile_fact_store::ProfileFactStore,
    profile_facts::{ConfirmationInput, ConfirmationResult, ProfileFact},
    vacancy_assessment::EvidenceSource,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{cell::Cell, collections::BTreeMap, fs, num::NonZeroU64, path::Path, time::Duration};

const LITERAL: &str = "Été 🔎\r\nConseil";
const SOURCE: &str = "Préface\r\nÉté 🔎\r\nConseil\r\nÉté 🔎\r\nConseil\r\nFin";

fn import(root: &Path, filename: &str) -> ProvidedLiteral {
    import_narrative(root, filename, SOURCE, LITERAL)
}

fn import_narrative(root: &Path, filename: &str, source: &str, literal: &str) -> ProvidedLiteral {
    let item = inspect(filename, source.as_bytes().to_vec()).unwrap();
    let stored = DocumentStore::new(root)
        .import(
            &item,
            &item.metadata().token,
            &item.metadata().content_digest,
            "narrative",
            None,
            &Uuid::new_v4().to_string(),
        )
        .unwrap();
    let start = source.rfind(literal).unwrap();
    ProvidedLiteral {
        version: stored.file_version_id.clone(),
        digest: stored.content_digest.clone(),
        span: ByteSpan {
            start,
            end: start + literal.len(),
        },
    }
}

fn capture(root: &Path) -> BTreeMap<String, [u8; 32]> {
    fs::read_dir(root)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().into_string().unwrap(),
                Sha256::digest(fs::read(entry.path()).unwrap()).into(),
            )
        })
        .collect()
}

#[derive(Clone, Copy)]
enum Change {
    None,
    EnrollmentMissing,
    ModelChoiceMissing,
    Principal,
    PhysicalRoot,
    Enrollment,
    Selection,
    Visit,
    Restored,
    Assessment,
    Publication,
    FactRevision,
    SourceVersion,
    SourceSpan,
    PostingSpan,
    Language,
    Destination,
    Program,
    Connection,
    Budget,
    SourceDeadline,
    VisitDeadline,
    InspectionDeadline,
    DestinationDeadline,
    DeadlineAfterCallback,
    SkippedCallback,
    EnclosingFailure,
    MissingMeasurement,
    CrossedMeasurement,
    ReverseMeasurement,
    RereadAttribution,
    RereadWords,
    RereadDeadline,
}

struct Owner<'a> {
    visit: Uuid,
    physical_root: Uuid,
    continuity: Uuid,
    deadline: Instant,
    input: DisclosureInput,
    destination: ReviewedDestination,
    worker: &'a LetterCountSource<'a>,
    time: &'a Cell<ReviewTime>,
    reads: usize,
    change_at: usize,
    change: Change,
    second_version: Option<&'a ProvidedLiteral>,
}

impl ReviewOwner for Owner<'_> {
    fn with_current(&mut self, verify: impl FnOnce(CurrentReview<'_>)) -> Result<(), ReviewHold> {
        let window = self.reads;
        self.reads += 1;
        let change = if window == self.change_at {
            self.change
        } else {
            Change::None
        };
        let mut input = self.input.clone();
        let mut applicant = input.expected_applicant.clone();
        let mut destination = self.destination.clone();
        let mut worker = LetterCountSource { ..*self.worker };
        let mut physical_root = self.physical_root;
        let mut visit = self.visit;
        let mut continuity = self.continuity;
        let mut time = self.time.get();
        match change {
            Change::EnrollmentMissing => return Err(ReviewHold::Enrollment),
            Change::ModelChoiceMissing => return Err(ReviewHold::ModelChoice),
            Change::Principal => applicant.principal = "Another synthetic principal".into(),
            Change::PhysicalRoot => physical_root = Uuid::new_v4(),
            Change::Enrollment => applicant.enrollment_generation = Uuid::new_v4(),
            Change::Selection => applicant.selection_generation = Uuid::new_v4(),
            Change::Visit => visit = Uuid::new_v4(),
            Change::Restored => continuity = Uuid::new_v4(),
            Change::Assessment => applicant.vacancy.assessment = Uuid::new_v4(),
            Change::Publication => applicant.vacancy.publication.verification_id = Uuid::new_v4(),
            Change::FactRevision => {
                input.facts[0].revision = "new revision with identical words".into()
            }
            Change::SourceVersion => input.literal = self.second_version.cloned(),
            Change::SourceSpan => {
                let selected = input.literal.as_mut().unwrap();
                let start = SOURCE.find(LITERAL).unwrap();
                selected.span = ByteSpan {
                    start,
                    end: start + LITERAL.len(),
                };
            }
            Change::PostingSpan => input.posting_span = None,
            Change::Language => input.language = "de-CH".into(),
            Change::Destination => destination.address.set_port(8124),
            Change::Program => destination.receiving_program = "Replacement program".into(),
            Change::Connection => worker.worker_and_configuration_sha256 = [2; 32],
            Change::Budget => worker.context_tokens = NonZeroU64::new(4096).unwrap(),
            Change::SourceDeadline => time.wall += 60,
            Change::VisitDeadline => time.monotonic = self.deadline,
            Change::InspectionDeadline => time.monotonic = worker.expires_at,
            Change::DestinationDeadline => time.monotonic = destination.expires_at,
            Change::SkippedCallback => return Ok(()),
            _ => {}
        }
        self.time.set(time);
        verify(CurrentReview {
            physical_root,
            visit,
            continuity,
            expires_at: self.deadline,
            applicant: &applicant,
            input: &input,
            destination: &destination,
            worker: &worker,
        });
        if matches!(change, Change::EnclosingFailure) {
            return Err(ReviewHold::Inputs);
        }
        if matches!(change, Change::DeadlineAfterCallback) {
            time.wall += 60;
            self.time.set(time);
        }
        Ok(())
    }
}

fn destination(input: &DisclosureInput, expires: Instant) -> ReviewedDestination {
    ReviewedDestination {
        address: "127.0.0.1:8123".parse().unwrap(),
        model: "local-model".into(),
        receiving_program: "Synthetic local program".into(),
        inspection_id: input.expected_inspection,
        expires_at: expires,
    }
}

fn worker<'a>(
    destination: &'a ReviewedDestination,
    time: Instant,
    expires: Instant,
) -> LetterCountSource<'a> {
    LetterCountSource {
        inspection_id: destination.inspection_id,
        address: destination.address,
        model: &destination.model,
        worker_and_configuration_sha256: [1; 32],
        context_tokens: NonZeroU64::new(8192).unwrap(),
        inspected_at: time,
        expires_at: expires,
    }
}

fn measurement<'a>(
    worker: &'a LetterCountSource<'a>,
    disclosure: &Disclosure,
    time: Instant,
    tokens: u64,
) -> MeasuredLetterInput<'a> {
    MeasuredLetterInput {
        source: worker,
        request_sha256: Sha256::digest(disclosure.request.body()).into(),
        started_at: time,
        finished_at: time,
        input_tokens: NonZeroU64::new(tokens).unwrap(),
    }
}

fn source(input: &DisclosureInput) -> EvidenceSource {
    serde_json::from_value(json!({
        "goalId": input.expected_applicant.vacancy.selection.goal_id,
        "goalTitle": "Synthetic warehouse goal",
        "vacancyId": input.expected_applicant.vacancy.selection.vacancy_id,
        "listingId": "private-listing-id", "listingTitle": "Synthetic opportunity",
        "provider": "greenhouse", "postingIndex": null, "source": null,
        "observedAt": "synthetic observation time", "lastCheckedAt": null,
        "referenceState": "current", "advertisedType": null, "officialSource": null
    }))
    .unwrap()
}

struct Scenario {
    root: tempfile::TempDir,
    input: DisclosureInput,
    observation: crate::vacancy_assessment::official_observation::OfficialObservation,
    facts: Vec<ProfileFact>,
    second: ProvidedLiteral,
    model: String,
    goal_title: String,
}

impl Scenario {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let mut input = input(root.path());
        let mut observation = official_observation();
        observation.text = "Unselected words | Board validation is required.".into();
        input.expected_applicant.vacancy.publication = ObservationVersion::from(&observation);
        input.posting_span = Some(ByteSpan {
            start: 19,
            end: observation.text.len(),
        });
        input.literal = Some(import(root.path(), "work-log.txt"));
        let second = import(root.path(), "another-version.md");
        let facts: Vec<_> = ["Selected A.", "Selected B.", "Unselected fact."]
            .into_iter()
            .enumerate()
            .map(|(index, text)| ProfileFact {
                id: format!("private-fact-{index}"),
                revision: "private-fact-revision".into(),
                contribution: text.into(),
                kind: "employment".into(),
                source: "Unselected fact source".into(),
                confirmed_at: "synthetic time".into(),
            })
            .collect();
        input.facts = facts[..2]
            .iter()
            .rev()
            .map(|fact| FactVersion {
                id: fact.id.clone(),
                revision: fact.revision.clone(),
            })
            .collect();
        Self {
            root,
            input,
            observation,
            facts,
            second,
            model: "local-model".into(),
            goal_title: "Synthetic warehouse goal".into(),
        }
    }

    fn resolve(
        &self,
        current: &CurrentReview<'_>,
        source_deadline: i64,
    ) -> Result<Disclosure, Hold> {
        let input = current.input;
        let (selected, provided_source) =
            select_text(self.root.path(), input, &self.observation, &self.facts)?;
        let request = FrozenLetterRequest::for_selected(&current.destination.model, &selected)
            .ok_or(Hold::InputTooLarge)?;
        let mut attribution = source(input);
        attribution.goal_title.clone_from(&self.goal_title);
        Ok(Disclosure {
            applicant: current.applicant.clone(),
            destination: current.destination.clone(),
            source: attribution,
            fact_versions: input.facts.clone(),
            literal: input.literal.clone(),
            posting_span: input.posting_span.clone(),
            selected,
            request,
            provided_source,
            source_expires_at: source_deadline,
        })
    }

    fn review(&self, window: usize, change: Change, tokens: u64) -> Vec<u8> {
        self.review_body(window, change, tokens, |_, _| {})
    }

    fn review_body(
        &self,
        window: usize,
        change: Change,
        tokens: u64,
        verify_body: impl FnOnce(&[u8], &mut MeasuredLetterInput<'_>),
    ) -> Vec<u8> {
        let before = capture(self.root.path());
        let started = Instant::now();
        let time = Cell::new(ReviewTime {
            monotonic: started,
            wall: 100,
        });
        let (worker_until, destination_until) = if matches!(change, Change::DestinationDeadline) {
            (30, 20)
        } else {
            (20, 30)
        };
        let mut destination = destination(
            &self.input,
            started + Duration::from_secs(destination_until),
        );
        destination.model.clone_from(&self.model);
        let worker = worker(
            &destination,
            started,
            started + Duration::from_secs(worker_until),
        );
        let visit = Uuid::new_v4();
        let mut owner = Owner {
            visit,
            physical_root: Uuid::new_v4(),
            continuity: Uuid::new_v4(),
            deadline: started + Duration::from_secs(40),
            input: self.input.clone(),
            destination: destination.clone(),
            worker: &worker,
            time: &time,
            reads: 0,
            change_at: window,
            change,
            second_version: Some(&self.second),
        };
        let mut resolved = 0;
        let bytes = serialize_review(
            &mut owner,
            visit,
            &worker,
            |disclosure| {
                if matches!(change, Change::MissingMeasurement) {
                    return Err(Hold::ModelUnavailable);
                }
                let mut result = measurement(&worker, disclosure, started, tokens);
                if matches!(change, Change::CrossedMeasurement) {
                    result.request_sha256 = [5; 32];
                }
                if matches!(change, Change::ReverseMeasurement) {
                    result.finished_at = started - Duration::from_millis(1);
                }
                verify_body(disclosure.request.body(), &mut result);
                Ok(result)
            },
            || time.get(),
            |current| {
                let mut disclosure = self.resolve(current, 160)?;
                if resolved == window {
                    match change {
                        Change::RereadAttribution => disclosure.source.goal_title.push('!'),
                        Change::RereadWords => {
                            disclosure.selected.facts.swap(0, 1);
                            disclosure.request = FrozenLetterRequest::for_selected(
                                &destination.model,
                                &disclosure.selected,
                            )
                            .unwrap();
                        }
                        Change::RereadDeadline => disclosure.source_expires_at = 165,
                        _ => {}
                    }
                }
                resolved += 1;
                Ok(disclosure)
            },
        );
        assert_eq!(capture(self.root.path()), before);
        bytes
    }
}

fn decoded(bytes: Vec<u8>) -> Value {
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn a_same_words_reselection_after_count_withholds_the_proposal() {
    assert_eq!(
        decoded(Scenario::new().review(1, Change::Selection, 7680)),
        json!({"outcome":"selection"})
    );
}

#[test]
fn a_same_words_reselection_after_serialization_discards_the_staged_proposal() {
    assert_eq!(
        decoded(Scenario::new().review(2, Change::Selection, 7680)),
        json!({"outcome":"selection"})
    );
}

#[test]
fn each_late_window_checks_the_original_owners_sources_and_deadlines() {
    let fixture = Scenario::new();
    for window in [1, 2] {
        for (change, outcome) in [
            (Change::EnrollmentMissing, "enrollment"),
            (Change::ModelChoiceMissing, "modelChoice"),
            (Change::Principal, "selection"),
            (Change::PhysicalRoot, "selection"),
            (Change::Enrollment, "selection"),
            (Change::Selection, "selection"),
            (Change::Visit, "selection"),
            (Change::Restored, "selection"),
            (Change::Assessment, "selection"),
            (Change::Publication, "selection"),
            (Change::FactRevision, "inputs"),
            (Change::SourceVersion, "inputs"),
            (Change::SourceSpan, "inputs"),
            (Change::PostingSpan, "inputs"),
            (Change::Language, "inputs"),
            (Change::SourceDeadline, "inputs"),
            (Change::Destination, "modelProof"),
            (Change::Program, "modelProof"),
            (Change::Connection, "modelProof"),
            (Change::Budget, "modelProof"),
            (Change::InspectionDeadline, "modelProof"),
            (Change::DestinationDeadline, "modelProof"),
            (Change::VisitDeadline, "selection"),
            (Change::SkippedCallback, "selection"),
            (Change::EnclosingFailure, "inputs"),
            (Change::DeadlineAfterCallback, "inputs"),
            (Change::RereadAttribution, "inputs"),
            (Change::RereadWords, "inputs"),
            (Change::RereadDeadline, "inputs"),
        ] {
            assert_eq!(
                decoded(fixture.review(window, change, 7680)),
                json!({"outcome":outcome})
            );
        }
    }
    assert_eq!(
        decoded(fixture.review(0, Change::None, 7680))["outcome"],
        "available"
    );
}

#[test]
fn exact_budget_and_measurement_holds_serialize_without_any_proposal() {
    let scenario = Scenario::new();
    assert_eq!(
        decoded(scenario.review(0, Change::None, 7681)),
        json!({"outcome":"capacity"})
    );
    for change in [
        Change::MissingMeasurement,
        Change::CrossedMeasurement,
        Change::ReverseMeasurement,
    ] {
        assert_eq!(
            decoded(scenario.review(0, change, 7680)),
            json!({"outcome":"modelProof"})
        );
    }
}

/// The three request bodies kept in tests/fixtures/local-letter-requests. Set
/// KAREERO_WRITE_LETTER_FIXTURES to write them again after a deliberate change
/// of the request.
#[test]
fn recorded_equal_size_counts_and_escaped_request_limit_use_the_frozen_bytes() {
    macro_rules! recorded {
        ($name:literal) => {
            (
                $name,
                include_bytes!(concat!(
                    "../../../tests/fixtures/local-letter-requests/",
                    $name
                ))
                .as_slice(),
            )
        };
    }
    for ((name, recorded), size, heading, word, quotes, tokens, outcome) in [
        (
            recorded!("context-fits.json"),
            9372,
            "Stock clerk",
            "count ",
            0,
            7289,
            "available",
        ),
        (
            recorded!("context-exceeds.json"),
            9372,
            "Stock clerk",
            "check ",
            0,
            7917,
            "capacity",
        ),
        (
            recorded!("wire-last-byte.json"),
            24576,
            "Baker \"early\" shift \\ weekday",
            "knead ",
            1900,
            4948,
            "available",
        ),
    ] {
        // Quotation marks take four bytes each in the request. Plain words then
        // fill it to its exact size, within the limit of each selected part.
        let with_plain = |plain: usize| {
            let mut scenario = Scenario::new();
            let mut left = plain;
            let mut words = |limit: usize| {
                let length = left.clamp(1, limit);
                left = left.saturating_sub(length);
                let mut text = word.repeat(length / word.len() + 1);
                text.truncate(length - 1);
                text.push('.');
                text
            };
            scenario.observation.title = heading.into();
            scenario.observation.organization = Some("Synthetic employer".into());
            scenario.observation.text = words(3900);
            let mut contributions = vec![words(1990), words(1990), words(1990)];
            if quotes > 0 {
                contributions.extend(vec!["\"".repeat(quotes); 2]);
            }
            let template = scenario.facts.remove(0);
            scenario.facts = contributions
                .into_iter()
                .enumerate()
                .map(|(index, contribution)| {
                    let mut selected = template.clone();
                    selected.id = format!("frozen-fact-{index}");
                    selected.contribution = contribution;
                    selected
                })
                .collect();
            scenario.input.facts = scenario
                .facts
                .iter()
                .map(|fact| FactVersion {
                    id: fact.id.clone(),
                    revision: fact.revision.clone(),
                })
                .collect();
            scenario.input.expected_applicant.vacancy.publication =
                ObservationVersion::from(&scenario.observation);
            scenario.input.posting_span = Some(ByteSpan {
                start: 0,
                end: scenario.observation.text.len(),
            });
            scenario
        };
        let build = |plain: usize| {
            let mut body = Vec::new();
            with_plain(plain)
                .review_body(0, Change::None, tokens, |bytes, _| body = bytes.to_vec());
            assert!(
                !body.is_empty(),
                "the selected input no longer makes a request"
            );
            body
        };
        let mut plain = 1000;
        for _ in 0..3 {
            plain = plain + size - build(plain).len();
        }
        if let Some(folder) = std::env::var_os("KAREERO_WRITE_LETTER_FIXTURES") {
            fs::write(Path::new(&folder).join(name), build(plain)).unwrap();
            continue;
        }
        assert_eq!(recorded.len(), size);
        let mut scenario = with_plain(plain);
        let measured = decoded(scenario.review_body(0, Change::None, tokens, |body, _| {
            assert!(body == recorded, "{name} is no longer the request body")
        }));
        assert_eq!(measured["outcome"], outcome);
        if name == "context-fits.json" {
            let crossed = scenario.review_body(0, Change::None, tokens, |_, measurement| {
                measurement.request_sha256 = Sha256::digest(b"another request").into();
            });
            assert_eq!(decoded(crossed), json!({"outcome":"modelProof"}));
        }
        if name == "wire-last-byte.json" {
            scenario.observation.text.push('x');
            scenario.input.expected_applicant.vacancy.publication =
                ObservationVersion::from(&scenario.observation);
            scenario.input.posting_span.as_mut().unwrap().end += 1;
            let refusal = scenario.review_body(0, Change::None, tokens, |_, _| {
                panic!("a 24,577-byte request cannot count")
            });
            assert_eq!(decoded(refusal), json!({"outcome":"capacity"}));
        }
    }
}

fn confirm(root: &Path, wording: &str) -> FactVersion {
    let ConfirmationResult::Committed { current_fact, .. } = ProfileFactStore::new(root)
        .confirm(ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: None,
            expected_revision: None,
            kind: "employment".into(),
            contribution: wording.into(),
            source: "Synthetic private fact source".into(),
        })
        .unwrap()
    else {
        panic!("expected a confirmed fact")
    };
    FactVersion {
        id: current_fact.id,
        revision: current_fact.revision,
    }
}

/// The interface tests render these recorded answers, so they must stay what
/// this code answers.
fn same_as_recorded(name: &str, recorded: &str, today: serde_json::Map<String, Value>) {
    if let Some(folder) = std::env::var_os("KAREERO_WRITE_LETTER_FIXTURES") {
        fs::write(
            Path::new(&folder).join(name),
            serde_json::to_vec(&today).unwrap(),
        )
        .unwrap();
        return;
    }
    let recorded: Value = serde_json::from_str(recorded).unwrap();
    assert!(
        comparable(&Value::Object(today)) == comparable(&recorded),
        "{name} is no longer what is answered"
    );
}

/// Each run names the imported file anew. Everything else must be the same.
fn comparable(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, value)| match name.as_str() {
                    "fileVersionId" => (name.clone(), Value::Null),
                    _ => (name.clone(), comparable(value)),
                })
                .collect(),
        ),
        Value::Array(values) => values.iter().map(comparable).collect(),
        Value::String(text) if text.starts_with('{') => {
            serde_json::from_str(text).map_or_else(|_| value.clone(), |inner| comparable(&inner))
        }
        _ => value.clone(),
    }
}

#[test]
fn guarded_typed_sources_and_serialized_answers() {
    tauri::async_runtime::block_on(async {
        let mut records = serde_json::Map::new();
        for (route, name) in ["retainedCampaign", "genericCampaign", "panta"]
            .into_iter()
            .enumerate()
        {
            // A letter needs a named employer, so each way is checked without and with one.
            for with_employer in [false, true] {
                let root = tempfile::tempdir().unwrap();
                let root = root.path();
                let goal = Uuid::new_v4();
                GoalStore::new(root)
                    .create_goal(CreateGoalInput {
                        id: goal.to_string(),
                        title: "Synthetic warehouse goal".into(),
                        aim: None,
                    })
                    .unwrap();
                let employer = "Synthetic employer";
                let adoption = match (route, with_employer) {
                    (0, false) => draft_order_fixture::current_campaign(root, goal, "42").await,
                    (1, false) => draft_order_fixture::assessment_only(root, goal, "42").await,
                    (_, false) => draft_order_fixture::retained_panta(root, goal).await,
                    (0, true) => {
                        draft_order_fixture::current_campaign_with_letter_employer(
                            root, goal, employer,
                        )
                        .await
                    }
                    (1, true) => {
                        draft_order_fixture::campaign_with_letter_employer(root, goal, employer)
                            .await
                    }
                    (_, true) => {
                        draft_order_fixture::panta_with_letter_employer(root, goal, employer).await
                    }
                };
                let observation = campaign::with_draft_evidence(
                    root,
                    adoption.scope,
                    adoption.assessment,
                    |evidence| Ok(evidence.observation),
                )
                .unwrap();
                let mut input = input(root);
                input.expected_applicant.vacancy = VacancyBinding {
                    scope: adoption.scope,
                    assessment: adoption.assessment,
                    selection: adoption.selection,
                    publication: ObservationVersion::from(&observation),
                };
                if route != 1 {
                    let first = confirm(root, "Selected first.");
                    let second = confirm(root, "Selected second.");
                    confirm(root, "Unselected private fact.");
                    input.facts = vec![second, first];
                    input.literal = Some(import(root, "work-log.txt"));
                    import(root, "another-version.md");
                    input.posting_span = Some(ByteSpan {
                        start: 0,
                        end: observation.text.char_indices().nth(10).unwrap().0,
                    });
                }
                let time = Cell::new(ReviewTime::now());
                let destination =
                    destination(&input, time.get().monotonic + Duration::from_secs(30));
                let worker = worker(&destination, time.get().monotonic, destination.expires_at);
                let visit = Uuid::new_v4();
                let mut owner = Owner {
                    visit,
                    physical_root: Uuid::new_v4(),
                    continuity: Uuid::new_v4(),
                    deadline: destination.expires_at,
                    input,
                    destination: destination.clone(),
                    worker: &worker,
                    time: &time,
                    reads: 0,
                    change_at: 0,
                    change: Change::None,
                    second_version: None,
                };
                let before = capture(root);
                let body = std::cell::RefCell::new(Vec::new());
                let wire = measured_review(&mut owner, visit, &worker, |disclosure| {
                    body.borrow_mut()
                        .extend_from_slice(disclosure.request.body());
                    Ok(measurement(&worker, disclosure, Instant::now(), 7680))
                });
                assert_eq!(capture(root), before);
                let value: Value = serde_json::from_slice(&wire).unwrap();
                if with_employer {
                    assert_eq!(value["outcome"], "available", "{name}: {value}");
                    records.insert(name.into(), json!({"answer":String::from_utf8(wire).unwrap(),"request":String::from_utf8(body.into_inner()).unwrap()}));
                } else {
                    assert_eq!(value, json!({"outcome":"inputs"}));
                    assert!(body.into_inner().is_empty());
                }
                let vacancy = root.join("goal-vacancies.sqlite3");
                let moved = root.join("held-vacancies.sqlite3");
                fs::rename(&vacancy, &moved).unwrap();
                for pristine in [false, true] {
                    if pristine {
                        fs::File::create_new(&vacancy).unwrap();
                    }
                    let before = capture(root);
                    assert_eq!(
                        decoded(measured_review(&mut owner, visit, &worker, |_| panic!(
                            "source hold cannot count"
                        ))),
                        json!({"outcome":"inputs"})
                    );
                    assert_eq!(capture(root), before);
                    assert_eq!(vacancy.exists(), pristine);
                }
            }
        }
        let scenario = Scenario::new();
        for (name, change, tokens) in [
            ("enrollment", Change::EnrollmentMissing, 7680),
            ("selection", Change::Selection, 7680),
            ("modelChoice", Change::ModelChoiceMissing, 7680),
            ("modelProof", Change::Connection, 7680),
            ("inputs", Change::EnclosingFailure, 7680),
            ("capacity", Change::None, 7681),
        ] {
            records.insert(
                name.into(),
                json!({"answer":String::from_utf8(scenario.review(2, change, tokens)).unwrap()}),
            );
        }
        same_as_recorded(
            "answers.json",
            include_str!("../../../tests/fixtures/local-letter-answers/answers.json"),
            records,
        );
    });
}

#[test]
fn structured_review_preserves_vacancy_and_employer_even_when_joined_attribution_collides() {
    let mut records = serde_json::Map::new();
    let mut expected = Vec::new();
    for route in ["Campaign", "Panta"] {
        let goal = Uuid::new_v4();
        let scope = match route {
            "Campaign" => Scope::Campaign(Uuid::new_v4()),
            _ => Scope::Panta {
                goal,
                context: Uuid::new_v4(),
            },
        };
        let goal_title = "Recherche · Développement";
        for (pair, variants) in [
            [("A · B", "C"), ("A", "B · C")],
            [
                ("Support · North", "Labs · Field"),
                ("Support", "North · Labs · Field"),
            ],
        ]
        .into_iter()
        .enumerate()
        {
            for (variant, (title, employer)) in variants.into_iter().enumerate() {
                let mut fixture = Scenario::new();
                fixture.goal_title = goal_title.into();
                fixture.observation.title = title.into();
                fixture.observation.organization = Some(employer.into());
                fixture.input.expected_applicant.vacancy.scope = scope;
                fixture.input.expected_applicant.vacancy.publication =
                    ObservationVersion::from(&fixture.observation);
                let mut request = Vec::new();
                let answer = fixture.review_body(0, Change::None, 7680, |bytes, _| {
                    request.extend_from_slice(bytes)
                });
                let raw: Value = serde_json::from_slice(&answer).unwrap();
                assert_eq!(raw["outcome"], "available");
                let attribution = json!({
                    "route": route, "goalTitle": goal_title, "vacancyTitle": title, "employer": employer,
                    "officialIdentity": {"authority": "greenhouse", "tenant": "synthetic", "postingId": "42"},
                });
                let key = format!("{route}-{}-{}", pair + 1, variant + 1);
                expected.push((key.clone(), raw["proposal"]["source"].clone(), attribution));
                records.insert(
                    key,
                    json!({
                        "answer": String::from_utf8(answer).unwrap(),
                        "request": String::from_utf8(request).unwrap(),
                    }),
                );
            }
        }
    }
    same_as_recorded(
        "collisions.json",
        include_str!("../../../tests/fixtures/local-letter-answers/collisions.json"),
        records,
    );
    for (key, actual, wanted) in expected {
        assert_eq!(actual, wanted, "{key}");
    }
}
