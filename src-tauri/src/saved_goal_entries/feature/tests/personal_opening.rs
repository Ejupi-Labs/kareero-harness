//! Cross-domain personal assessment controls under a genuinely settled applicant.
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::FirstApplicantAuthority,
    campaign::{
        ComputedPersonalOpening, ComputedPublicRead, Error as CampaignError, complete_read,
        personal_opening_fixture, read_error,
    },
    profile_fact_store::ProfileFactStore,
    profile_facts::{ConfirmationInput, ConfirmationResult, ProfileFact},
    vacancy_assessment::matching::{
        ClausePattern, Coverage, Criterion, EmployerClause, FactRef, Force, MatchingPlan, Mode,
        Rule, UnknownEvidence, ValueKind,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs};

const FEATURE: SavedGoalFeature = SavedGoalFeature::VerifiedOpenings;
const PROFILE_FILE: &str = "career-profile.sqlite3";

struct NativeVisit<'a> {
    entries: Entries,
    caller: Caller,
    issuer: &'a FirstApplicantAuthority,
    expected: ApplicantSelection,
}

impl<'a> NativeVisit<'a> {
    fn new(
        profile: &Path,
        issuer: &'a FirstApplicantAuthority,
        expected: ApplicantSelection,
    ) -> Self {
        Self {
            entries: Entries::default(),
            caller: Caller {
                window: "main".into(),
                profile: profile.to_owned(),
            },
            issuer,
            expected,
        }
    }

    fn open(&self, goal: Uuid, agent: bool) -> Uuid {
        let parent = self.entries.begin_open().unwrap();
        self.entries
            .accept_goal_with_applicant(&self.caller, parent, goal, Some(self.issuer))
            .unwrap();
        assert_eq!(
            self.entries.get(&self.caller, parent).unwrap().applicant,
            Some(self.expected)
        );
        let parent = if agent {
            Uuid::parse_str(
                &self
                    .entries
                    .transition(&self.caller, parent, Move::OpenAgent, |root, id| {
                        crate::goal_agent::original_person_session(root, &id.to_string())
                            .map(|_| ())
                            .map_err(|_| Unavailable)
                    })
                    .unwrap(),
            )
            .unwrap()
        } else {
            parent
        };
        let child = self
            .entries
            .change_feature(&self.caller, parent, FEATURE, false, self.issuer)
            .unwrap();
        self.entries
            .with_feature_for(&self.caller, child, FEATURE, self.issuer, |held| {
                assert_eq!(held.applicant, self.expected);
                assert_eq!(held.goal.id, goal.to_string());
                assert_eq!(held.parent_generation, parent);
                assert_eq!(
                    held.parent,
                    if agent {
                        FeatureParent::PersonAgent { session: parent }
                    } else {
                        FeatureParent::SavedGoal
                    }
                );
                assert!(held.assessment_root().is_err());
                held.check_current()
            })
            .unwrap();
        child
    }

    fn public(&self, child: Uuid, request: Value) -> std::result::Result<Value, CampaignError> {
        let purpose = ApplicantPurpose::Feature(FEATURE);
        let pending = self
            .entries
            .compute_read_for(self.caller.clone(), child, FEATURE, self.issuer, |held| {
                ComputedPublicRead::compute_json(held, request)
            })
            .map_err(|error| read_error(purpose, error))?;
        let wire = complete_read(
            purpose,
            self.entries.release_read_for(
                &self.caller,
                FEATURE,
                pending,
                self.issuer,
                |held, computed| computed.release(held),
            ),
        )?;
        serde_json::from_str(&wire).map_err(|_| CampaignError::ReviewUnavailable)
    }

    fn personal(&self, child: Uuid, request: Value) -> std::result::Result<Value, CampaignError> {
        personal_request(&self.entries, &self.caller, self.issuer, child, request)
    }

    fn preview(&self, child: Uuid) -> (String, Value) {
        let page = self
            .public(
                child,
                json!({"action":"search","terms":"firmware","continuation":null}),
            )
            .unwrap();
        let rows = page["openings"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0]["originGoalLabel"].is_null());
        let reference = rows[0]["reference"].as_str().unwrap().to_owned();
        let preview = self
            .public(child, json!({"action":"preview","reference":reference}))
            .unwrap();
        assert_eq!(preview["status"], "available");
        assert_eq!(preview["opening"]["identity"]["postingId"], "41");
        assert!(
            preview["observation"]["text"]
                .as_str()
                .unwrap()
                .contains("We require at least 3 years of firmware testing.")
        );
        (reference, preview["observation"].clone())
    }

    fn history(&self, child: Uuid) -> Value {
        self.personal(child, json!({"action":"history","continuation":null}))
            .unwrap()
    }

    fn close(&self, child: Uuid) {
        let parent = self
            .entries
            .change_feature(&self.caller, child, FEATURE, true, self.issuer)
            .unwrap();
        assert_eq!(
            self.personal(child, json!({"action":"history","continuation":null})),
            Err(CampaignError::StaleParent)
        );
        self.entries.leave(&self.caller, parent).unwrap();
    }
}

pub(super) fn personal_request(
    entries: &Entries,
    caller: &Caller,
    issuer: &FirstApplicantAuthority,
    child: Uuid,
    request: Value,
) -> std::result::Result<Value, CampaignError> {
    let purpose = match request["action"].as_str().unwrap() {
        "facts" => ApplicantPurpose::OpeningFacts,
        "review" => ApplicantPurpose::OpeningReview,
        #[cfg(feature = "protected-employer-discovery")]
        "retire" => ApplicantPurpose::OpeningRetire,
        #[cfg(not(feature = "protected-employer-discovery"))]
        "retire" => ApplicantPurpose::OpeningReview,
        "assess" => ApplicantPurpose::OpeningCommit,
        "check" | "history" => ApplicantPurpose::OpeningHistory,
        _ => panic!("unknown personal fixture action"),
    };
    let pending = entries
        .compute_with_purpose(caller.clone(), child, FEATURE, purpose, issuer, |held| {
            ComputedPersonalOpening::compute_json(held, request)
        })
        .map_err(|_| CampaignError::StaleParent)?;
    let wire = entries
        .release_for(caller, FEATURE, pending, issuer, |held, computed| {
            Ok(computed.release(held))
        })
        .map_err(|_| CampaignError::StaleParent)??;
    serde_json::from_str(&wire).map_err(|_| CampaignError::ReviewUnavailable)
}

pub(super) fn fact_input(years: u8, source: &str) -> ConfirmationInput {
    ConfirmationInput {
        request_id: Uuid::new_v4().to_string(),
        fact_id: None,
        expected_revision: None,
        kind: "employment".into(),
        contribution: format!("Confirmed firmware testing: {years} years."),
        source: source.into(),
    }
}

pub(super) fn confirmed(store: &ProfileFactStore, input: ConfirmationInput) -> ProfileFact {
    let ConfirmationResult::Committed { current_fact, .. } = store.confirm(input).unwrap() else {
        panic!("synthetic confirmed contribution required")
    };
    current_fact
}

pub(super) fn plan(fact: Option<&ProfileFact>) -> MatchingPlan {
    MatchingPlan {
        criteria: vec![Criterion {
            key: "firmware_experience".into(),
            label: "Firmware testing experience".into(),
            mode: Mode::Required,
            rule: Rule::Employer {
                clauses: vec![EmployerClause {
                    force: Force::Required,
                    phrase: ClausePattern::Capture {
                        prefix: "We require at least ".into(),
                        suffix: " of firmware testing.".into(),
                    },
                }],
                fact_phrases: vec![ClausePattern::Capture {
                    prefix: "Confirmed firmware testing: ".into(),
                    suffix: ".".into(),
                }],
                fact_exhaustive: true,
                values: ValueKind::Number {
                    unit: "years".into(),
                    range_separator: None,
                },
            },
        }],
        selected_facts: fact
            .into_iter()
            .map(|fact| FactRef {
                id: fact.id.clone(),
                revision: fact.revision.clone(),
            })
            .collect(),
        unknown_evidence: UnknownEvidence::Ask,
        coverage: Coverage {
            headings: vec!["Requirements".into()],
            obligation_markers: vec!["We require".into()],
            context_sentences: vec![],
            no_requirements_sentences: vec![],
        },
        semantic: None,
    }
}

pub(super) fn review_request(reference: &str, plan: &MatchingPlan, complete: bool) -> Value {
    let completeness = if complete {
        json!([{"criterion":"firmware_experience","selectedFacts":plan.selected_facts}])
    } else {
        json!([])
    };
    json!({"action":"review","reference":reference,"criteria":plan,"completeness":completeness})
}

pub(super) fn reviewed_original(review: &Value) -> Value {
    json!({"review":review["receipt"]["review"],"reviewDigest":review["receipt"]["reviewDigest"]})
}

pub(super) fn assess_request(original: &Value) -> Value {
    json!({"action":"assess","original":original})
}

pub(super) fn check_request(original: &Value) -> Value {
    json!({"action":"check","original":original})
}

fn profile_bytes(profile: &Path) -> Vec<Vec<u8>> {
    ["campaigns.sqlite3", "goals.sqlite3", PROFILE_FILE]
        .iter()
        .map(|leaf| fs::read(profile.join(leaf)).unwrap())
        .collect()
}

fn decisions(writing: &Path) -> BTreeMap<std::ffi::OsString, Vec<u8>> {
    fs::read_dir(writing)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name();
            assert!(
                name.to_str()
                    .unwrap()
                    .starts_with("personal-assessment-v1-")
            );
            assert!(entry.file_type().unwrap().is_file());
            (name, fs::read(entry.path()).unwrap())
        })
        .collect()
}

fn assert_history_row(history: &Value, goal: Uuid, original: &Value, observation: &Value) {
    let row = history["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["request"] == *original)
        .unwrap();
    assert_eq!(row["goalId"], goal.to_string());
    assert_eq!(
        row["source"]["verificationId"],
        observation["verificationId"]
    );
    assert_eq!(row["source"]["textSha256"], observation["textSha256"]);
    assert_eq!(row["source"]["text"], observation["text"]);
    assert_eq!(row["source"]["observedAt"], observation["observedAt"]);
}

/// The existing assessment history accepts 8,192 directory entries and
/// declines 8,193. Test the actual native reader on both sides of a separate
/// domain's initialization, without treating any unrelated name as free.
pub(crate) fn assert_personal_opening_directory_capacity(
    profile: &Path,
    config: &Path,
    writing: &Path,
    selected: ApplicantSelection,
    between: impl FnOnce(),
) {
    const CAPACITY: usize = 8192;
    assert_eq!(fs::read_dir(writing).unwrap().count(), 0);
    let goal = Uuid::new_v4();
    GoalStore::new(profile)
        .create_goal(CreateGoalInput {
            id: goal.to_string(),
            title: "Synthetic assessment capacity goal".into(),
            aim: None,
        })
        .unwrap();
    let issuer = FirstApplicantAuthority::new(config.to_owned());
    let live = NativeVisit::new(profile, &issuer, selected);
    let child = live.open(goal, false);
    for ordinal in 0..CAPACITY {
        fs::write(
            writing.join(format!("synthetic-unrelated-capacity-{ordinal}")),
            b"",
        )
        .unwrap();
    }
    let assert_boundary = || {
        assert_eq!(fs::read_dir(writing).unwrap().count(), CAPACITY);
        assert!(live.history(child)["rows"].as_array().unwrap().is_empty());
        let extra = writing.join("synthetic-unrelated-over-capacity");
        fs::write(&extra, b"").unwrap();
        assert_eq!(
            live.personal(child, json!({"action":"history","continuation":null})),
            Err(CampaignError::StoreUnavailable)
        );
        fs::remove_file(extra).unwrap();
        assert!(live.history(child)["rows"].as_array().unwrap().is_empty());
    };
    assert_boundary();
    between();
    assert_boundary();
    live.close(child);
}

pub(crate) fn assert_personal_opening_cycle(
    profile: &Path,
    config: &Path,
    writing: &Path,
    selected: ApplicantSelection,
) {
    write_personal_opening_cycle(profile, config, writing, selected)
        .recover(profile, config, writing, selected);
}

/// Synthetic assertions carried between disposable test processes. No live
/// authority or filesystem path is serialized here.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PersonalOpeningEvidence {
    goals: [Uuid; 2],
    receipts: [Value; 3],
    profile_hashes: Vec<String>,
    record_hashes: BTreeMap<String, String>,
}

fn checksum(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn profile_hashes(bytes: &[Vec<u8>]) -> Vec<String> {
    bytes.iter().map(|bytes| checksum(bytes)).collect()
}

fn record_hashes(records: BTreeMap<std::ffi::OsString, Vec<u8>>) -> BTreeMap<String, String> {
    records
        .into_iter()
        .map(|(name, bytes)| (name.into_string().unwrap(), checksum(&bytes)))
        .collect()
}

pub(crate) fn write_personal_opening_cycle(
    profile: &Path,
    config: &Path,
    writing: &Path,
    selected: ApplicantSelection,
) -> PersonalOpeningEvidence {
    let campaign = personal_opening_fixture(profile);
    let goals = [Uuid::new_v4(), Uuid::new_v4()];
    for goal in goals {
        GoalStore::new(profile)
            .create_goal(CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic firmware role".into(),
                aim: None,
            })
            .unwrap();
    }
    let facts = ProfileFactStore::new(profile);
    let chosen = confirmed(&facts, fact_input(4, "Synthetic project review"));
    let decoy = confirmed(&facts, fact_input(4, "Synthetic alternate source"));
    let brief = confirmed(&facts, fact_input(1, "Synthetic initial experience"));
    let offered = serde_json::to_value(facts.list().unwrap()).unwrap();
    let original_profile = profile_bytes(profile);
    assert_eq!(original_profile[0], campaign);
    assert!(decisions(writing).is_empty());

    let issuer = FirstApplicantAuthority::new(config.to_owned());
    let live = NativeVisit::new(profile, &issuer, selected);
    let child = live.open(goals[0], false);
    let (reference, observation) = live.preview(child);
    let plan = plan(Some(&chosen));
    assert_eq!(
        live.personal(child, review_request(&reference, &plan, false)),
        Err(CampaignError::StaleEvidence)
    );
    assert_eq!(
        live.personal(child, json!({"action":"facts","reference":reference}))
            .unwrap(),
        offered
    );
    let first = live
        .personal(child, review_request(&reference, &plan, false))
        .unwrap();
    assert_eq!(first["facts"], json!([chosen]));
    assert_eq!(
        first["receipt"]["criteria"]["criteria"][0]["rule"]["factExhaustive"],
        false
    );
    assert!(first["facts"].to_string().contains(&chosen.id));
    assert!(!first["facts"].to_string().contains(&decoy.id));
    let retired = reviewed_original(&first);
    assert_eq!(
        live.personal(child, json!({"action":"retire","original":retired}))
            .unwrap(),
        Value::Null
    );
    assert_eq!(
        live.personal(child, assess_request(&retired)),
        Err(CampaignError::StaleRevision)
    );
    assert_eq!(
        live.personal(child, check_request(&retired)).unwrap(),
        Value::Null
    );
    assert!(live.history(child)["rows"].as_array().unwrap().is_empty());
    assert!(decisions(writing).is_empty());
    assert_eq!(profile_bytes(profile), original_profile);

    let review = live
        .personal(child, review_request(&reference, &plan, true))
        .unwrap();
    let original = reviewed_original(&review);
    assert_ne!(
        original["review"]["operationId"],
        retired["review"]["operationId"]
    );
    assert_eq!(review["receipt"]["observation"], observation);
    assert_eq!(
        review["receipt"]["criteria"]["criteria"][0]["rule"]["factExhaustive"],
        true
    );
    let receipt = live.personal(child, assess_request(&original)).unwrap();
    assert_eq!(receipt["decision"]["goalId"], goals[0].to_string());
    assert_eq!(receipt["decision"]["request"], original);
    assert_eq!(receipt["decision"]["observation"], observation);
    assert_eq!(receipt["decision"]["personal"]["facts"], json!([chosen]));
    assert_eq!(receipt["decision"]["assessment"]["status"], "eligible");
    assert_eq!(
        receipt["decision"]["assessment"]["findings"][0]["reason"],
        "match"
    );
    let citations = receipt["decision"]["assessment"]["findings"][0]["citations"]
        .as_array()
        .unwrap();
    assert!(
        citations
            .iter()
            .any(|citation| citation["kind"] == "source_text"
                && citation["quote"] == "We require at least 3 years of firmware testing.")
    );
    assert!(
        citations
            .iter()
            .any(|citation| citation["kind"] == "profile"
                && citation["fact"]["id"] == chosen.id
                && citation["fact"]["revision"] == chosen.revision)
    );
    let saved = decisions(writing);
    assert_eq!(saved.len(), 1);
    assert_eq!(
        live.personal(child, check_request(&original)).unwrap(),
        receipt
    );
    assert_eq!(
        live.personal(child, assess_request(&original)).unwrap(),
        receipt
    );
    let mut conflicting = original.clone();
    conflicting["reviewDigest"] = json!("ab".repeat(32));
    assert_eq!(
        live.personal(child, assess_request(&conflicting)),
        Err(CampaignError::RequestConflict)
    );
    assert_eq!(decisions(writing), saved);
    let first_history = live.history(child);
    assert_eq!(first_history["rows"].as_array().unwrap().len(), 1);
    assert_eq!(first_history["next"], Value::Null);
    assert_history_row(&first_history, goals[0], &original, &observation);
    live.close(child);
    assert_eq!(profile_bytes(profile), original_profile);

    // The person-operated Agent opens the same posting under a same-title goal.
    let agent = live.open(goals[1], true);
    let (agent_reference, agent_observation) = live.preview(agent);
    assert_eq!(agent_observation, observation);
    assert!(live.history(agent)["rows"].as_array().unwrap().is_empty());
    assert_eq!(
        live.personal(agent, check_request(&original)).unwrap(),
        Value::Null
    );
    assert_eq!(
        live.personal(agent, json!({"action":"facts","reference":agent_reference}))
            .unwrap(),
        offered
    );
    let before_edit = live
        .personal(
            agent,
            review_request(&agent_reference, &self::plan(Some(&brief)), true),
        )
        .unwrap();
    let changed = reviewed_original(&before_edit);
    assert_eq!(profile_bytes(profile), original_profile);
    let revised = confirmed(
        &facts,
        ConfirmationInput {
            fact_id: Some(brief.id.clone()),
            expected_revision: Some(brief.revision.clone()),
            ..fact_input(2, "Synthetic corrected experience")
        },
    );
    assert_ne!(revised.revision, brief.revision);
    let edited_profile = profile_bytes(profile);
    assert_eq!(edited_profile[..2], original_profile[..2]);
    assert_ne!(edited_profile[2], original_profile[2]);
    assert!(live.personal(agent, assess_request(&changed)).is_err());
    assert_eq!(
        live.personal(agent, check_request(&changed)).unwrap(),
        Value::Null
    );
    assert_eq!(decisions(writing), saved);
    assert_eq!(profile_bytes(profile), edited_profile);

    // One explicitly complete shortfall is different from having no selected facts.
    let now_offered = live
        .personal(agent, json!({"action":"facts","reference":agent_reference}))
        .unwrap();
    assert_eq!(
        now_offered,
        serde_json::to_value(facts.list().unwrap()).unwrap()
    );
    let gap_review = live
        .personal(
            agent,
            review_request(&agent_reference, &self::plan(Some(&revised)), true),
        )
        .unwrap();
    let gap_original = reviewed_original(&gap_review);
    let gap = live.personal(agent, assess_request(&gap_original)).unwrap();
    assert_eq!(gap["decision"]["assessment"]["status"], "skipped");
    assert_eq!(
        gap["decision"]["assessment"]["findings"][0]["reason"],
        "gap"
    );
    assert_eq!(gap["decision"]["personal"]["facts"], json!([revised]));
    let no_fact_review = live
        .personal(
            agent,
            review_request(&agent_reference, &self::plan(None), false),
        )
        .unwrap();
    let no_fact_original = reviewed_original(&no_fact_review);
    let no_fact = live
        .personal(agent, assess_request(&no_fact_original))
        .unwrap();
    assert_eq!(no_fact["decision"]["assessment"]["status"], "needs_review");
    assert_eq!(
        no_fact["decision"]["assessment"]["findings"][0]["reason"],
        "missing_evidence"
    );
    assert_eq!(no_fact["decision"]["personal"]["facts"], json!([]));
    assert_eq!(profile_bytes(profile), edited_profile);
    let saved_all = decisions(writing);
    assert_eq!(saved_all.len(), 3);
    for (name, bytes) in saved {
        assert_eq!(saved_all.get(&name), Some(&bytes));
    }
    live.close(agent);
    PersonalOpeningEvidence {
        goals,
        receipts: [receipt, gap, no_fact],
        profile_hashes: profile_hashes(&edited_profile),
        record_hashes: record_hashes(saved_all),
    }
}

impl PersonalOpeningEvidence {
    pub(crate) fn assert_files(&self, profile: &Path, writing: &Path) {
        assert_eq!(profile_hashes(&profile_bytes(profile)), self.profile_hashes);
        assert_eq!(record_hashes(decisions(writing)), self.record_hashes);
        assert_eq!(self.record_hashes.len(), 3);
        let scopes = self
            .receipts
            .iter()
            .map(|receipt| {
                let operation = receipt["decision"]["request"]["review"]["operationId"]
                    .as_str()
                    .unwrap();
                assert_eq!(Uuid::parse_str(operation).unwrap().to_string(), operation);
                let suffix = format!("-{operation}.json");
                let mut matching = self
                    .record_hashes
                    .keys()
                    .filter_map(|name| name.strip_suffix(suffix.as_str()));
                let scope = matching
                    .next()
                    .unwrap()
                    .strip_prefix("personal-assessment-v1-")
                    .unwrap();
                assert!(matching.next().is_none());
                assert_eq!(scope.len(), 64);
                assert!(
                    scope
                        .bytes()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                );
                scope
            })
            .collect::<Vec<_>>();
        assert_ne!(scopes[0], scopes[1]);
        assert_eq!(scopes[1], scopes[2]);
    }

    pub(crate) fn recover(
        &self,
        profile: &Path,
        config: &Path,
        writing: &Path,
        selected: ApplicantSelection,
    ) {
        self.assert_files(profile, writing);
        let [receipt, gap, no_fact] = &self.receipts;
        let original = &receipt["decision"]["request"];
        let gap_original = &gap["decision"]["request"];
        let no_fact_original = &no_fact["decision"]["request"];
        let observation = &receipt["decision"]["observation"];
        let goals = self.goals;
        // New native navigation owner and newly constructed enrollment issuer.
        // History identifies the original request before Check opens its receipt.
        let cold_issuer = FirstApplicantAuthority::new(config.to_owned());
        let cold = NativeVisit::new(profile, &cold_issuer, selected);
        let direct = cold.open(goals[0], false);
        let history = cold.history(direct);
        assert_eq!(history["rows"].as_array().unwrap().len(), 1);
        assert_history_row(&history, goals[0], original, observation);
        assert_eq!(
            cold.personal(direct, check_request(&history["rows"][0]["request"]))
                .unwrap(),
            *receipt
        );
        assert_eq!(
            cold.personal(direct, check_request(gap_original)).unwrap(),
            Value::Null
        );
        cold.close(direct);
        let agent = cold.open(goals[1], true);
        let history = cold.history(agent);
        assert_eq!(history["rows"].as_array().unwrap().len(), 2);
        assert_history_row(&history, goals[1], gap_original, observation);
        assert_history_row(&history, goals[1], no_fact_original, observation);
        for row in history["rows"].as_array().unwrap() {
            let request = &row["request"];
            let expected = if request == gap_original {
                gap
            } else {
                no_fact
            };
            assert_eq!(
                cold.personal(agent, check_request(request)).unwrap(),
                *expected
            );
        }
        assert_eq!(
            cold.personal(agent, check_request(original)).unwrap(),
            Value::Null
        );
        cold.close(agent);
        self.assert_files(profile, writing);
    }
}
