use crate::{
    goal_search_store::SearchStore,
    goal_search_types::*,
    goal_store::GoalStore,
    goals::{ErrorCode, validate_id},
    listing_fixture,
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use uuid::Uuid;

#[derive(Clone)]
struct Review {
    preparation_id: String,
    review_id: String,
    goal_id: String,
    input: FixtureInput,
}
#[derive(Clone)]
enum PreparationRecord {
    Ready(PrepareInput, Review),
    Withdrawn(String),
    AdmissionUnknown(String),
    Admitted(String),
}
const MAX_PREPARATIONS: usize = 4096;
#[derive(Default)]
struct Gate {
    review: Option<Review>,
    preparations: HashMap<String, PreparationRecord>,
    active: HashSet<String>,
    observed: HashMap<String, SearchRun>,
}
pub struct SearchService {
    directory: PathBuf,
    gate: Mutex<Gate>,
}
#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Preparation {
    Clarification {
        question: String,
    },
    Review {
        review_id: String,
        goal_id: String,
        tool: String,
        fixture_input: FixtureInput,
    },
}
fn error(code: SearchErrorCode) -> SearchError {
    SearchError::new(code)
}
fn result(status: &'static str, run: Option<SearchRun>) -> SearchResult {
    SearchResult { status, run }
}
fn same(run: &SearchRun, input: &StartInput) -> bool {
    run.run_id == input.run_id
        && run.goal_id == input.goal_id
        && run.review_id == input.review_id
        && run.tool == input.tool
        && run.fixture_input == input.fixture_input
}
fn validate_uuid(id: &str) -> Result<(), SearchError> {
    validate_id(id).map_err(|_| error(SearchErrorCode::Validation))
}

impl SearchService {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            directory: path.as_ref().to_owned(),
            gate: Mutex::new(Gate::default()),
        }
    }
    pub fn prepare(&self, input: PrepareInput) -> Result<Preparation, SearchError> {
        validate_uuid(&input.goal_id)?;
        validate_uuid(&input.preparation_id)?;
        let mut gate = self
            .gate
            .lock()
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?;
        if let Some(record) = gate.preparations.get(&input.preparation_id) {
            if let PreparationRecord::Ready(previous, review) = record
                && previous == &input
                && gate
                    .review
                    .as_ref()
                    .is_some_and(|r| r.review_id == review.review_id)
            {
                return Ok(Preparation::Review {
                    review_id: review.review_id.clone(),
                    goal_id: review.goal_id.clone(),
                    tool: TOOL.into(),
                    fixture_input: review.input.clone(),
                });
            }
            return Err(error(SearchErrorCode::Validation));
        }
        if gate.preparations.len() >= MAX_PREPARATIONS {
            return Err(error(SearchErrorCode::StoreUnavailable));
        }
        // Record this token before any fallible read; a later cancellation can never be undone by this request.
        gate.preparations.insert(
            input.preparation_id.clone(),
            PreparationRecord::Withdrawn(input.goal_id.clone()),
        );
        if let Some(previous) = gate.review.take() {
            gate.preparations.insert(
                previous.preparation_id,
                PreparationRecord::Withdrawn(previous.goal_id),
            );
        }
        let goal = GoalStore::new(&self.directory)
            .get_goal(&input.goal_id)
            .map_err(|e| {
                error(if e.code == ErrorCode::GoalNotFound {
                    SearchErrorCode::GoalNotFound
                } else {
                    SearchErrorCode::StoreUnavailable
                })
            })?;
        let normalized = crate::goals::normalize_input(crate::goals::CreateGoalInput {
            id: goal.id.clone(),
            title: goal.title.clone(),
            aim: goal.aim.clone(),
        })
        .map_err(|_| error(SearchErrorCode::StoreUnavailable))?;
        if normalized.title != goal.title || normalized.aim != goal.aim {
            return Err(error(SearchErrorCode::StoreUnavailable));
        }
        let location=match input.location_decision.clone() {
            LocationDecision::Choice(LocationChoice::NeedsLocation)=>return Ok(Preparation::Clarification{question:"Which city or region should I use for “near campus”, or should I leave location open?".into()}),
            LocationDecision::Choice(LocationChoice::Open)=>None,
            LocationDecision::Required(v)=>{let text=v.required.trim();if text.is_empty() || text.chars().count()>120 || text.chars().any(|c|c.is_control()||matches!(c,'\u{2028}'|'\u{2029}')) {return Err(error(SearchErrorCode::Validation));} Some(text.to_owned())},
        };
        let review = Review {
            preparation_id: input.preparation_id.clone(),
            review_id: Uuid::new_v4().to_string(),
            goal_id: goal.id,
            input: FixtureInput {
                title: goal.title,
                aim: goal.aim,
                location,
            },
        };
        let output = Preparation::Review {
            review_id: review.review_id.clone(),
            goal_id: review.goal_id.clone(),
            tool: TOOL.into(),
            fixture_input: review.input.clone(),
        };
        gate.preparations.insert(
            input.preparation_id.clone(),
            PreparationRecord::Ready(input, review.clone()),
        );
        gate.review = Some(review);
        Ok(output)
    }
    pub fn withdraw(&self, input: WithdrawInput) -> Result<Withdrawal, SearchError> {
        let mut gate = self
            .gate
            .lock()
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?;
        match input {
            WithdrawInput::Preparation(value) => {
                let id = value.preparation_id;
                let goal_id = value.goal_id;
                validate_uuid(&id)?;
                validate_uuid(&goal_id)?;
                match gate.preparations.get(&id) {
                    Some(PreparationRecord::Admitted(goal)) if goal == &goal_id => {
                        return Ok(Withdrawal {
                            status: "already_admitted",
                        });
                    }
                    Some(PreparationRecord::AdmissionUnknown(goal)) if goal == &goal_id => {
                        return Ok(Withdrawal {
                            status: "unavailable",
                        });
                    }
                    Some(PreparationRecord::Ready(previous, _)) if previous.goal_id != goal_id => {
                        return Err(error(SearchErrorCode::Validation));
                    }
                    Some(
                        PreparationRecord::Withdrawn(goal)
                        | PreparationRecord::AdmissionUnknown(goal)
                        | PreparationRecord::Admitted(goal),
                    ) if goal != &goal_id => return Err(error(SearchErrorCode::Validation)),
                    Some(_) => (),
                    None if gate.preparations.len() >= MAX_PREPARATIONS => {
                        // This non-evicting gate is permanently full: no unseen token can ever be admitted.
                        return Ok(Withdrawal {
                            status: "withdrawn",
                        });
                    }
                    None => (),
                }
                if gate.review.as_ref().is_some_and(|r| r.preparation_id == id) {
                    gate.review = None;
                }
                gate.preparations
                    .insert(id, PreparationRecord::Withdrawn(goal_id));
                Ok(Withdrawal {
                    status: "withdrawn",
                })
            }
            WithdrawInput::Review(value) => {
                let id = value.review_id;
                validate_uuid(&id)?;
                if gate.review.as_ref().is_some_and(|r| r.review_id == id) {
                    let review = gate.review.take().expect("review checked");
                    gate.preparations.insert(
                        review.preparation_id,
                        PreparationRecord::Withdrawn(review.goal_id),
                    );
                    return Ok(Withdrawal {
                        status: "withdrawn",
                    });
                }
                let admitted = SearchStore::new(&self.directory)
                    .by_review(&id)
                    .map_err(|_| error(SearchErrorCode::StoreUnavailable))?
                    .is_some();
                Ok(Withdrawal {
                    status: if admitted {
                        "already_admitted"
                    } else {
                        "stale"
                    },
                })
            }
        }
    }
    pub fn start(self: &Arc<Self>, input: StartInput) -> Result<SearchResult, SearchError> {
        validate_uuid(&input.goal_id)?;
        validate_uuid(&input.run_id)?;
        validate_uuid(&input.review_id)?;
        let store = SearchStore::new(&self.directory);
        let mut gate = self
            .gate
            .lock()
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?;
        match store.find_run(&input.run_id) {
            Ok(Some(run)) => {
                return Ok(if same(&run, &input) {
                    Self::view(&gate, run)
                } else {
                    result("conflict", None)
                });
            }
            Err(_) => return Ok(result("unavailable", None)),
            _ => (),
        }
        if store
            .by_review(&input.review_id)
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?
            .is_some()
        {
            return Ok(result("conflict", None));
        }
        let Some(review) = gate.review.as_ref() else {
            return Ok(result("not_started", None));
        };
        if input.tool != TOOL
            || review.review_id != input.review_id
            || review.goal_id != input.goal_id
            || review.input != input.fixture_input
        {
            return Ok(result("conflict", None));
        }
        let goal = GoalStore::new(&self.directory)
            .get_goal(&input.goal_id)
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?;
        if goal.title != review.input.title || goal.aim != review.input.aim {
            gate.review = None;
            return Ok(result("not_started", None));
        }
        // Once an authorization write is attempted, never use this review for a second run.
        let preparation_id = review.preparation_id.clone();
        gate.review = None;
        gate.preparations.insert(
            preparation_id.clone(),
            PreparationRecord::AdmissionUnknown(input.goal_id.clone()),
        );
        if store.authorize(&input).is_err() {
            return Ok(result("unresolved", None));
        }
        let Some(mut run) = store
            .find_run(&input.run_id)
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?
        else {
            return Ok(result("unresolved", None));
        };
        if !same(&run, &input) {
            return Ok(result("conflict", None));
        }
        if !matches!(store.claim(&input), Ok(true)) {
            return Ok(result("unresolved", Some(run)));
        }
        run.phase = "dispatch_claimed".into();
        // Entry is serialized with retirement and must positively commit its own witness.
        let job = match listing_fixture::enter(&store, &input, &self.directory) {
            Ok(job) => job,
            Err(_) => return Ok(result("unresolved", Some(run))),
        };
        gate.preparations.insert(
            preparation_id,
            PreparationRecord::Admitted(input.goal_id.clone()),
        );
        run = match store.find_run(&input.run_id) {
            Ok(Some(current)) if same(&current, &input) => current,
            _ => return Ok(result("unresolved", Some(run))),
        };
        gate.active.insert(input.run_id.clone());
        let service = Arc::clone(self);
        let worker_run = run.clone();
        let worker_input = input.clone();
        let id = input.run_id.clone();
        let spawned = std::thread::Builder::new()
            .name("goal-search-fixture".into())
            .spawn(move || {
                if let Ok(outcome) = job.run() {
                    let mut observed = worker_run;
                    observed.outcome = Some(outcome.clone());
                    if let Ok(mut gate) = service.gate.lock() {
                        gate.observed.insert(id.clone(), observed);
                    }
                    let saved = SearchStore::new(&service.directory)
                        .save(&worker_input, &outcome)
                        .is_ok();
                    if let Ok(mut gate) = service.gate.lock() {
                        gate.active.remove(&id);
                        if saved {
                            gate.observed.remove(&id);
                        }
                    }
                } else if let Ok(mut gate) = service.gate.lock() {
                    gate.active.remove(&id);
                }
            });
        if spawned.is_err() {
            gate.active.remove(&input.run_id);
            return Ok(result("unresolved", Some(run)));
        }
        Ok(result("pending", Some(run)))
    }
    fn view(gate: &Gate, run: SearchRun) -> SearchResult {
        if run.outcome.is_some() {
            if gate.observed.get(&run.run_id).is_some_and(|observed| {
                observed.outcome != run.outcome
                    || !same(
                        &run,
                        &StartInput {
                            run_id: observed.run_id.clone(),
                            goal_id: observed.goal_id.clone(),
                            review_id: observed.review_id.clone(),
                            tool: observed.tool.clone(),
                            fixture_input: observed.fixture_input.clone(),
                        },
                    )
            }) {
                return result("conflict", None);
            }
            return result("saved", Some(run));
        }
        if let Some(observed) = gate.observed.get(&run.run_id) {
            return result("observed_save_unconfirmed", Some(observed.clone()));
        }
        let status = if gate.active.contains(&run.run_id) {
            "pending"
        } else {
            "unresolved"
        };
        result(status, Some(run))
    }
    pub fn get(&self, input: GetSearchInput) -> Result<SearchResult, SearchError> {
        validate_uuid(&input.goal_id)?;
        if let Some(id) = &input.run_id {
            validate_uuid(id)?;
        }
        let gate = self
            .gate
            .lock()
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?;
        let store = SearchStore::new(&self.directory);
        match store.find(&input.goal_id, input.run_id.as_deref()) {
            Ok(Some(run)) => Ok(Self::view(&gate, run)),
            Ok(None) => {
                if let Some(id) = &input.run_id {
                    match store.find_run(id) {
                        Ok(Some(_)) => return Ok(result("conflict", None)),
                        Err(_) => return Ok(result("unavailable", None)),
                        Ok(None) => (),
                    }
                }
                Ok(result("absent", None))
            }
            Err(_) => {
                if let Some(id) = &input.run_id
                    && let Some(run) = gate.observed.get(id).filter(|r| r.goal_id == input.goal_id)
                {
                    return Ok(result("observed_save_unconfirmed", Some(run.clone())));
                }
                Ok(result("unavailable", None))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        goal_search_types::{
            GetSearchInput, LocationChoice, LocationDecision, PrepareInput, StartInput,
            WithdrawInput,
        },
        goals::CreateGoalInput,
        listing_fixture,
    };
    use std::{
        sync::{Arc, Barrier},
        thread,
        time::{Duration, Instant},
    };
    const GOAL: &str = "11111111-1111-4111-8111-111111111111";
    const RUN: &str = "22222222-2222-4222-8222-222222222222";
    fn setup() -> (tempfile::TempDir, Arc<SearchService>) {
        let temp = tempfile::tempdir().unwrap();
        GoalStore::new(temp.path())
            .create_goal(CreateGoalInput {
                id: GOAL.into(),
                title: "Environmental data internship".into(),
                aim: Some("Use Python to analyze water-quality data".into()),
            })
            .unwrap();
        let service = Arc::new(SearchService::new(temp.path()));
        (temp, service)
    }
    fn review(service: &SearchService) -> StartInput {
        match service
            .prepare(PrepareInput {
                preparation_id: uuid::Uuid::new_v4().to_string(),
                goal_id: GOAL.into(),
                location_decision: LocationDecision::Choice(LocationChoice::Open),
            })
            .unwrap()
        {
            Preparation::Review {
                review_id,
                goal_id,
                tool,
                fixture_input,
            } => StartInput {
                review_id,
                run_id: RUN.into(),
                goal_id,
                tool,
                fixture_input,
            },
            _ => panic!("expected review"),
        }
    }
    fn read(service: &SearchService) -> SearchResult {
        service
            .get(GetSearchInput {
                goal_id: GOAL.into(),
                run_id: Some(RUN.into()),
            })
            .unwrap()
    }
    #[test]
    fn review_and_clarification_do_not_create_a_ledger_and_withdrawal_prevents_entry() {
        let (temp, service) = setup();
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: GOAL.into(),
                    run_id: None
                })
                .unwrap()
                .status,
            "absent"
        );
        assert!(matches!(
            service
                .prepare(PrepareInput {
                    preparation_id: uuid::Uuid::new_v4().to_string(),
                    goal_id: GOAL.into(),
                    location_decision: LocationDecision::Choice(LocationChoice::NeedsLocation)
                })
                .unwrap(),
            Preparation::Clarification { .. }
        ));
        let mut input = review(&service);
        input.run_id = "55555555-5555-4555-8555-555555555555".into();
        assert!(!temp.path().join("goal-search.sqlite3").exists());
        assert_eq!(
            service
                .withdraw(WithdrawInput::Review(
                    crate::goal_search_types::WithdrawReview {
                        review_id: input.review_id.clone()
                    }
                ))
                .unwrap()
                .status,
            "withdrawn"
        );
        assert_eq!(service.start(input).unwrap().status, "not_started");
        assert_eq!(
            listing_fixture::test_entry_count("55555555-5555-4555-8555-555555555555"),
            0
        );
    }
    #[test]
    fn competing_exact_starts_have_one_winner_and_replay_saved_result() {
        let (temp, service) = setup();
        let input = review(&service);
        let mut wrong = input.clone();
        wrong.fixture_input.title.push('!');
        assert_eq!(service.start(wrong).unwrap().status, "conflict");
        assert!(!temp.path().join("goal-search.sqlite3").exists());
        let barrier = Arc::new(Barrier::new(8));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let service = Arc::clone(&service);
            let barrier = Arc::clone(&barrier);
            let input = input.clone();
            handles.push(thread::spawn(move || {
                barrier.wait();
                service.start(input).unwrap()
            }));
        }
        for handle in handles {
            let value = handle.join().unwrap();
            assert!(matches!(
                value.status,
                "pending" | "saved" | "observed_save_unconfirmed"
            ));
        }
        let deadline = Instant::now() + Duration::from_secs(8);
        let saved = loop {
            let value = read(&service);
            if value.status == "saved" {
                break value;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(listing_fixture::test_entry_count(RUN), 1);
        let run = saved.run.unwrap();
        assert_eq!(run.goal_id, GOAL);
        assert_eq!(run.outcome.as_ref().unwrap().kind, "match");
        assert_eq!(
            run.outcome
                .as_ref()
                .unwrap()
                .observation
                .as_ref()
                .unwrap()
                .reasons
                .len(),
            2
        );
        assert_eq!(service.start(input.clone()).unwrap().status, "saved");
        assert_eq!(
            service
                .withdraw(WithdrawInput::Review(
                    crate::goal_search_types::WithdrawReview {
                        review_id: input.review_id.clone()
                    }
                ))
                .unwrap()
                .status,
            "already_admitted"
        );
        let mut other = input;
        other.run_id = "33333333-3333-4333-8333-333333333333".into();
        assert_eq!(service.start(other).unwrap().status, "conflict");
        assert_eq!(listing_fixture::test_entry_count(RUN), 1);
        let cold = SearchService::new(temp.path());
        assert_eq!(read(&cold).status, "saved");
        assert_eq!(listing_fixture::test_entry_count(RUN), 1);
    }
    #[test]
    fn cold_claim_without_entry_is_unresolved_and_never_redispatched() {
        let (temp, service) = setup();
        let mut input = review(&service);
        input.run_id = "44444444-4444-4444-8444-444444444444".into();
        let store = SearchStore::new(temp.path());
        store.authorize(&input).unwrap();
        assert!(store.claim(&input).unwrap());
        let cold = Arc::new(SearchService::new(temp.path()));
        let readback = cold
            .get(GetSearchInput {
                goal_id: GOAL.into(),
                run_id: Some(input.run_id.clone()),
            })
            .unwrap();
        assert_eq!(readback.status, "unresolved");
        assert!(readback.run.unwrap().connector_entered_at.is_none());
        assert_eq!(cold.start(input).unwrap().status, "unresolved");
        assert_eq!(
            listing_fixture::test_entry_count("44444444-4444-4444-8444-444444444444"),
            0
        );
    }
    fn wait_saved(service: &SearchService, run_id: &str) {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let value = service
                .get(GetSearchInput {
                    goal_id: GOAL.into(),
                    run_id: Some(run_id.into()),
                })
                .unwrap();
            if value.status == "saved" {
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
        }
    }
    #[test]
    fn fenced_preparation_cannot_resurrect_or_replace_a_newer_same_goal_review() {
        use crate::goal_search_types::WithdrawPreparation;
        let (temp, service) = setup();
        let old = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
        let make = |id: &str| PrepareInput {
            preparation_id: id.into(),
            goal_id: GOAL.into(),
            location_decision: LocationDecision::Choice(LocationChoice::Open),
        };
        // Simulate a reply lost after native installed the review.
        assert!(matches!(
            service.prepare(make(old)).unwrap(),
            Preparation::Review { .. }
        ));
        let cancel = || {
            WithdrawInput::Preparation(WithdrawPreparation {
                goal_id: GOAL.into(),
                preparation_id: old.into(),
            })
        };
        assert_eq!(service.withdraw(cancel()).unwrap().status, "withdrawn");
        assert_eq!(service.withdraw(cancel()).unwrap().status, "withdrawn");
        let mut newer = review(&service);
        newer.run_id = "77777777-7777-4777-8777-777777777777".into();
        assert!(service.prepare(make(old)).is_err());
        let wrong = WithdrawInput::Preparation(WithdrawPreparation {
            goal_id: "99999999-9999-4999-8999-999999999999".into(),
            preparation_id: old.into(),
        });
        assert!(service.withdraw(wrong).is_err());
        assert!(!temp.path().join("goal-search.sqlite3").exists());
        let run_id = newer.run_id.clone();
        assert_eq!(service.start(newer).unwrap().status, "pending");
        wait_saved(&service, &run_id);
    }
    #[test]
    fn retirement_before_delivery_and_strict_alternatives_preserve_current_review() {
        use crate::goal_search_types::WithdrawPreparation;
        let (temp, service) = setup();
        let old = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        let retire = || {
            WithdrawInput::Preparation(WithdrawPreparation {
                goal_id: GOAL.into(),
                preparation_id: old.into(),
            })
        };
        assert_eq!(service.withdraw(retire()).unwrap().status, "withdrawn");
        let mut newer = review(&service);
        newer.run_id = "88888888-8888-4888-8888-888888888888".into();
        assert!(
            service
                .prepare(PrepareInput {
                    preparation_id: old.into(),
                    goal_id: GOAL.into(),
                    location_decision: LocationDecision::Choice(LocationChoice::Open)
                })
                .is_err()
        );
        assert_eq!(service.withdraw(retire()).unwrap().status, "withdrawn");
        assert!(
            serde_json::from_str::<WithdrawInput>(r#"{"reviewId":"x","goalId":null}"#).is_err()
        );
        assert!(
            serde_json::from_str::<WithdrawInput>(
                r#"{"goalId":"x","preparationId":"y","reviewId":"z"}"#
            )
            .is_err()
        );
        assert!(!temp.path().join("goal-search.sqlite3").exists());
        let run_id = newer.run_id.clone();
        assert_eq!(service.start(newer).unwrap().status, "pending");
        wait_saved(&service, &run_id);
    }
    #[test]
    fn saturated_non_evicting_gate_fences_unseen_operations_without_displacing_current_review() {
        use crate::goal_search_types::WithdrawPreparation;
        let (_temp, service) = setup();
        let mut current = review(&service);
        current.run_id = "99999999-9999-4999-8999-999999999999".into();
        {
            let mut gate = service.gate.lock().unwrap();
            while gate.preparations.len() < MAX_PREPARATIONS {
                gate.preparations.insert(
                    Uuid::new_v4().to_string(),
                    PreparationRecord::Withdrawn(GOAL.into()),
                );
            }
        }
        let unknown = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
        assert_eq!(
            service
                .withdraw(WithdrawInput::Preparation(WithdrawPreparation {
                    goal_id: GOAL.into(),
                    preparation_id: unknown.into()
                }))
                .unwrap()
                .status,
            "withdrawn"
        );
        assert!(
            service
                .prepare(PrepareInput {
                    goal_id: GOAL.into(),
                    preparation_id: unknown.into(),
                    location_decision: LocationDecision::Choice(LocationChoice::Open)
                })
                .is_err()
        );
        let run_id = current.run_id.clone();
        assert_eq!(service.start(current).unwrap().status, "pending");
        wait_saved(&service, &run_id);
    }
    #[test]
    fn outcome_lock_preserves_only_exact_observed_evidence_and_cold_read_never_reenters() {
        let (temp, service) = setup();
        std::fs::write(
            temp.path().join("goal-search-fixture.txt"),
            b"KAREERO_FIXTURE_V1 DELAYED_POSITIVE\n",
        )
        .unwrap();
        let mut input = review(&service);
        input.run_id = "66666666-6666-4666-8666-666666666666".into();
        let run_id = input.run_id.clone();
        assert_eq!(service.start(input.clone()).unwrap().status, "pending");
        let entered = service
            .get(GetSearchInput {
                goal_id: GOAL.into(),
                run_id: Some(run_id.clone()),
            })
            .unwrap();
        assert!(entered.run.unwrap().connector_entered_at.is_some());
        let lock = rusqlite::Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        let deadline = Instant::now() + Duration::from_secs(14);
        loop {
            if !service.gate.lock().unwrap().active.contains(&run_id) {
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(50));
        }
        let observed = service
            .get(GetSearchInput {
                goal_id: GOAL.into(),
                run_id: Some(run_id.clone()),
            })
            .unwrap();
        assert_eq!(observed.status, "observed_save_unconfirmed");
        assert_eq!(observed.run.unwrap().outcome.unwrap().kind, "match");
        assert_eq!(
            service.start(input.clone()).unwrap().status,
            "observed_save_unconfirmed"
        );
        lock.execute_batch("ROLLBACK").unwrap();
        drop(lock);
        let cold = Arc::new(SearchService::new(temp.path()));
        let readback = cold
            .get(GetSearchInput {
                goal_id: GOAL.into(),
                run_id: Some(run_id.clone()),
            })
            .unwrap();
        assert_eq!(readback.status, "unresolved");
        assert!(readback.run.unwrap().outcome.is_none());
        assert_eq!(cold.start(input).unwrap().status, "unresolved");
        assert_eq!(listing_fixture::test_entry_count(&run_id), 1);
    }
    #[test]
    fn blocked_authorization_never_enters_and_consumes_only_its_review() {
        let (temp, service) = setup();
        let seed = review(&service);
        let store = SearchStore::new(temp.path());
        store.authorize(&seed).unwrap();
        let mut input = review(&service);
        input.run_id = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee".into();
        let run_id = input.run_id.clone();
        let lock = rusqlite::Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        assert_eq!(service.start(input.clone()).unwrap().status, "unresolved");
        lock.execute_batch("ROLLBACK").unwrap();
        drop(lock);
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: GOAL.into(),
                    run_id: Some(run_id.clone())
                })
                .unwrap()
                .status,
            "absent"
        );
        assert_eq!(service.start(input).unwrap().status, "not_started");
        assert_eq!(listing_fixture::test_entry_count(&run_id), 0);
    }
    #[test]
    fn committed_read_settles_only_the_exact_observed_request_and_result() {
        let (temp, service) = setup();
        let mut input = review(&service);
        input.run_id = "ffffffff-ffff-4fff-8fff-ffffffffffff".into();
        let store = SearchStore::new(temp.path());
        store.authorize(&input).unwrap();
        assert!(store.claim(&input).unwrap());
        assert!(store.enter(&input).unwrap());
        let mut pending = store.find_run(&input.run_id).unwrap().unwrap();
        let outcome = crate::goal_search_types::SearchOutcome {
            kind: "match".into(),
            completed_at: crate::goal_search_store::now().unwrap(),
            result_count: Some(1),
            observation: crate::listing_fixture::expected_observation(&input.fixture_input),
        };
        pending.outcome = Some(outcome.clone());
        service
            .gate
            .lock()
            .unwrap()
            .observed
            .insert(input.run_id.clone(), pending.clone());
        store.save(&input, &outcome).unwrap();
        let query = || GetSearchInput {
            goal_id: GOAL.into(),
            run_id: Some(input.run_id.clone()),
        };
        assert_eq!(service.get(query()).unwrap().status, "saved");
        pending.outcome.as_mut().unwrap().kind = "failed".into();
        service
            .gate
            .lock()
            .unwrap()
            .observed
            .insert(input.run_id.clone(), pending);
        assert_eq!(service.get(query()).unwrap().status, "conflict");
        assert_eq!(listing_fixture::test_entry_count(&input.run_id), 0);
    }
    #[test]
    fn same_title_goals_and_exact_run_reads_never_exchange_results() {
        let (temp, service) = setup();
        let other = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
        GoalStore::new(temp.path())
            .create_goal(CreateGoalInput {
                id: other.into(),
                title: "Environmental data internship".into(),
                aim: Some("Explore GIS".into()),
            })
            .unwrap();
        let mut first = review(&service);
        first.run_id = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".into();
        let first_id = first.run_id.clone();
        assert_eq!(service.start(first).unwrap().status, "pending");
        wait_saved(&service, &first_id);
        let other_review = service
            .prepare(PrepareInput {
                preparation_id: Uuid::new_v4().to_string(),
                goal_id: other.into(),
                location_decision: LocationDecision::Choice(LocationChoice::Open),
            })
            .unwrap();
        let Preparation::Review {
            review_id,
            goal_id,
            tool,
            fixture_input,
        } = other_review
        else {
            panic!("review required")
        };
        let second = StartInput {
            review_id,
            goal_id,
            tool,
            fixture_input,
            run_id: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".into(),
        };
        let second_id = second.run_id.clone();
        assert_eq!(service.start(second).unwrap().status, "pending");
        let deadline = Instant::now() + Duration::from_secs(8);
        let second_saved = loop {
            let value = service
                .get(GetSearchInput {
                    goal_id: other.into(),
                    run_id: Some(second_id.clone()),
                })
                .unwrap();
            if value.status == "saved" {
                break value;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(second_saved.run.unwrap().outcome.unwrap().kind, "empty");
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: other.into(),
                    run_id: Some(first_id.clone())
                })
                .unwrap()
                .status,
            "conflict"
        );
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: GOAL.into(),
                    run_id: Some(first_id.clone())
                })
                .unwrap()
                .run
                .unwrap()
                .outcome
                .unwrap()
                .kind,
            "match"
        );
        assert_eq!(listing_fixture::test_entry_count(&first_id), 1);
        assert_eq!(listing_fixture::test_entry_count(&second_id), 1);
        assert_eq!(
            GoalStore::new(temp.path())
                .get_today()
                .unwrap()
                .recent_goal
                .unwrap()
                .id,
            other
        );
    }
    #[test]
    fn changed_saved_goal_retires_review_before_any_authorization() {
        let (temp, service) = setup();
        let mut input = review(&service);
        input.run_id = "cccccccc-cccc-4ccc-8ccc-cccccccccccc".into();
        let run_id = input.run_id.clone();
        let db = rusqlite::Connection::open(temp.path().join("goals.sqlite3")).unwrap();
        db.execute("UPDATE goals SET aim='Changed' WHERE id=?1", [GOAL])
            .unwrap();
        drop(db);
        assert_eq!(service.start(input).unwrap().status, "not_started");
        assert_eq!(listing_fixture::test_entry_count(&run_id), 0);
        assert!(!temp.path().join("goal-search.sqlite3").exists());
    }
}
