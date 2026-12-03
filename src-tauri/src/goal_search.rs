use crate::goal_search_store::returning::{Checkpoint, ReturnSnapshot, ReturnState, Revision};
use crate::{
    goal_search_store::{SearchStore, StoreError, StoreIdentity},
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
    checkpoint: Option<Box<Checkpoint>>,
    checkpoint_store: Option<StoreIdentity>,
}
#[derive(Clone)]
enum PreparationRecord {
    Ready(PrepareInput, Review),
    Withdrawn(String),
    AdmissionUnknown(StartInput, Option<StoreIdentity>),
    Admitted(StartInput, StoreIdentity),
    Refused(StartInput),
}
impl PreparationRecord {
    fn settle_missing(&mut self, store: &SearchStore) -> Result<(), StoreError> {
        if let Self::AdmissionUnknown(attempt, Some(identity)) = self
            && store.admission_absent(attempt, *identity)?
        {
            *self = Self::Refused(attempt.clone());
            return Ok(());
        }
        Err(StoreError::Unavailable)
    }
}
const MAX_PREPARATIONS: usize = 4096;
#[derive(Default)]
struct Gate {
    return_store: Option<StoreIdentity>,
    review: Option<Review>,
    preparations: HashMap<String, PreparationRecord>,
    active: HashMap<String, SearchRun>,
    active_store: HashMap<String, StoreIdentity>,
    observed: HashMap<String, SearchRun>,
    observed_store: HashMap<String, StoreIdentity>,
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
fn retire_current(gate: &mut Gate) {
    if let Some(previous) = gate.review.take() {
        gate.preparations.insert(
            previous.preparation_id,
            PreparationRecord::Withdrawn(previous.goal_id),
        );
    }
}
fn validate_uuid(id: &str) -> Result<(), SearchError> {
    validate_id(id).map_err(|_| error(SearchErrorCode::Validation))
}

#[derive(serde::Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ReturnCommand {
    Read,
    Decide {
        expected: Option<Revision>,
        decision: LocationDecision,
    },
    Discard {
        expected: Revision,
    },
    Retry {
        run_id: String,
    },
    StopWaiting {
        run_id: String,
    },
}

impl SearchService {
    pub fn return_to(
        &self,
        goal: &str,
        command: ReturnCommand,
    ) -> Result<ReturnState, SearchError> {
        validate_uuid(goal)?;
        let saved_goal = GoalStore::new(&self.directory)
            .get_existing_goal(goal)
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?;
        let mut gate = self
            .gate
            .lock()
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?;
        let fail = |_| error(SearchErrorCode::StoreUnavailable);
        let history = self.validated_history(&mut gate, goal).map_err(fail)?;
        let store = SearchStore::new(&self.directory).bound_to(gate.return_store);
        match command {
            ReturnCommand::Read => {
                if let Some(run) = history.runs.last()
                    && run.outcome.is_none()
                    && !gate.active.contains_key(&run.run_id)
                    && !gate.observed.contains_key(&run.run_id)
                {
                    // Missing or busy ownership leaves the original attempt unresolved.
                    let _ = store.reconcile(run);
                } else {
                    return Ok(history.state);
                }
            }
            ReturnCommand::Decide { expected, decision } => {
                store
                    .change_decision(&saved_goal, expected.as_ref(), &decision, None)
                    .map_err(fail)?;
            }
            ReturnCommand::Discard { expected } => store.discard(goal, &expected).map_err(fail)?,
            ReturnCommand::Retry { run_id } => {
                validate_uuid(&run_id)?;
                let run = history
                    .runs
                    .iter()
                    .find(|r| r.run_id == run_id)
                    .ok_or_else(|| error(SearchErrorCode::Validation))?;
                let decision = match &run.fixture_input.location {
                    Some(required) => LocationDecision::Required(RequiredLocation {
                        required: required.clone(),
                    }),
                    None => LocationDecision::Choice(LocationChoice::Open),
                };
                store
                    .change_decision(&saved_goal, None, &decision, Some(&run_id))
                    .map_err(fail)?;
            }
            ReturnCommand::StopWaiting { run_id } => {
                validate_uuid(&run_id)?;
                store.stop_waiting(goal, &run_id).map_err(fail)?;
            }
        }
        Ok(self.validated_history(&mut gate, goal).map_err(fail)?.state)
    }

    fn validated_history(&self, gate: &mut Gate, goal: &str) -> Result<ReturnSnapshot, StoreError> {
        let store = SearchStore::new(&self.directory).bound_to(gate.return_store);
        let snapshot = match store.return_snapshot(goal) {
            Ok(snapshot) => snapshot,
            Err(_) if gate.return_store.is_none() && store.confirmed_pristine_empty()? => {
                ReturnSnapshot {
                    state: ReturnState {
                        goal_id: goal.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            }
            Err(error) => return Err(error),
        };
        // Check the request and outcome from the same SQLite snapshot as the displayed events.
        for run in &snapshot.runs {
            let identity = snapshot.identity.ok_or(StoreError::Unavailable)?;
            if Self::view(gate, run.clone(), identity).run.is_none() {
                return Err(StoreError::Unavailable);
            }
        }
        let run_ids: HashSet<_> = snapshot
            .runs
            .iter()
            .map(|run| run.run_id.as_str())
            .collect();
        let missing = |id: &str| !run_ids.contains(id);
        if gate
            .active
            .values()
            .chain(gate.observed.values())
            .any(|run| run.goal_id == goal && missing(&run.run_id))
        {
            return Err(StoreError::Unavailable);
        }
        for record in gate.preparations.values_mut() {
            if matches!(record, PreparationRecord::Admitted(attempt, _) |
                PreparationRecord::AdmissionUnknown(attempt, _) if attempt.goal_id == goal && missing(&attempt.run_id))
            {
                record.settle_missing(&store)?;
            }
        }
        gate.return_store = snapshot.identity;
        Ok(snapshot)
    }
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            directory: path.as_ref().to_owned(),
            gate: Mutex::new(Gate::default()),
        }
    }
    pub fn prepare(&self, input: PrepareInput) -> Result<Preparation, SearchError> {
        self.prepare_version(input, None)
    }

    pub fn prepare_version(
        &self,
        input: PrepareInput,
        version: Option<Revision>,
    ) -> Result<Preparation, SearchError> {
        validate_uuid(&input.goal_id)?;
        validate_uuid(&input.preparation_id)?;
        let mut gate = self
            .gate
            .lock()
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?;
        let (checkpoint, checkpoint_store) = if let Some(version) = &version {
            let (current, store) = SearchStore::new(&self.directory)
                .bound_to(gate.return_store)
                .bound_checkpoint(&input.goal_id)
                .map_err(|_| error(SearchErrorCode::StoreUnavailable))?
                .ok_or_else(|| error(SearchErrorCode::Validation))?;
            if &current.version != version || current.decision != input.location_decision {
                return Err(error(SearchErrorCode::Validation));
            }
            gate.return_store = Some(store);
            (Some(Box::new(current)), Some(store))
        } else {
            (None, None)
        };
        if let Some(record) = gate.preparations.get(&input.preparation_id) {
            if let PreparationRecord::Ready(previous, review) = record
                && previous == &input
                && review.checkpoint == checkpoint
                && review.checkpoint_store == checkpoint_store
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
        let goal = GoalStore::new(&self.directory)
            .get_existing_goal(&input.goal_id)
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
        if checkpoint
            .as_ref()
            .is_some_and(|c| c.fixture_input.title != goal.title || c.fixture_input.aim != goal.aim)
        {
            return Err(error(SearchErrorCode::Validation));
        }
        let location = match input.location_decision.clone() {
            LocationDecision::Choice(LocationChoice::NeedsLocation) => {
                retire_current(&mut gate);
                return Ok(Preparation::Clarification{question:"Which city or region should I use for “near campus”, or should I leave location open?".into()});
            }
            LocationDecision::Choice(LocationChoice::Open) => None,
            LocationDecision::Required(v) => {
                let text = v.required.trim();
                if text.is_empty()
                    || text.chars().count() > 120
                    || text
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
                {
                    return Err(error(SearchErrorCode::Validation));
                }
                Some(text.to_owned())
            }
        };
        retire_current(&mut gate);
        let review = Review {
            checkpoint,
            checkpoint_store,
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
                    Some(PreparationRecord::Refused(attempt)) if attempt.goal_id == goal_id => {
                        return Ok(Withdrawal {
                            status: "withdrawn",
                        });
                    }
                    Some(PreparationRecord::Refused(attempt)) if attempt.goal_id != goal_id => {
                        return Err(error(SearchErrorCode::Validation));
                    }
                    Some(PreparationRecord::Admitted(attempt, identity))
                        if attempt.goal_id == goal_id =>
                    {
                        let store = SearchStore::new(&self.directory);
                        let admitted = store.matches_identity(*identity)
                            && matches!(store.find_run_bound(&attempt.run_id), Ok(Some((run, bound))) if bound==*identity && same(&run,attempt));
                        return Ok(Withdrawal {
                            status: if admitted {
                                "already_admitted"
                            } else {
                                "unavailable"
                            },
                        });
                    }
                    Some(PreparationRecord::AdmissionUnknown(attempt, identity))
                        if attempt.goal_id == goal_id =>
                    {
                        let attempt = attempt.clone();
                        let identity = *identity;
                        let store = SearchStore::new(&self.directory);
                        let Some(identity) = identity else {
                            return Ok(Withdrawal {
                                status: "unavailable",
                            });
                        };
                        if !store.matches_identity(identity) {
                            return Ok(Withdrawal {
                                status: "unavailable",
                            });
                        }
                        match store.find_run_bound(&attempt.run_id) {
                            Ok(Some((run, bound))) if bound == identity && same(&run, &attempt) => {
                                gate.preparations
                                    .insert(id, PreparationRecord::Admitted(attempt, identity));
                                return Ok(Withdrawal {
                                    status: "already_admitted",
                                });
                            }
                            Ok(None)
                                if matches!(
                                    store.admission_absent(&attempt, identity),
                                    Ok(true)
                                ) =>
                            {
                                gate.preparations
                                    .insert(id, PreparationRecord::Refused(attempt));
                                return Ok(Withdrawal {
                                    status: "withdrawn",
                                });
                            }
                            _ => {
                                return Ok(Withdrawal {
                                    status: "unavailable",
                                });
                            }
                        }
                    }
                    Some(PreparationRecord::Ready(previous, _)) if previous.goal_id != goal_id => {
                        return Err(error(SearchErrorCode::Validation));
                    }
                    Some(PreparationRecord::Withdrawn(goal)) if goal != &goal_id => {
                        return Err(error(SearchErrorCode::Validation));
                    }
                    Some(PreparationRecord::Admitted(attempt, _)) if attempt.goal_id != goal_id => {
                        return Err(error(SearchErrorCode::Validation));
                    }
                    Some(PreparationRecord::AdmissionUnknown(attempt, _))
                        if attempt.goal_id != goal_id =>
                    {
                        return Err(error(SearchErrorCode::Validation));
                    }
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
                let store = SearchStore::new(&self.directory);
                let known =
                    gate.preparations
                        .iter()
                        .find_map(|(preparation, record)| match record {
                            PreparationRecord::Refused(attempt)
                            | PreparationRecord::AdmissionUnknown(attempt, _)
                            | PreparationRecord::Admitted(attempt, _)
                                if attempt.review_id == id =>
                            {
                                Some((preparation.clone(), record.clone()))
                            }
                            _ => None,
                        });
                if let Some((preparation, record)) = known {
                    let (attempt, identity, was_admitted) = match record {
                        PreparationRecord::Refused(_) => {
                            return Ok(Withdrawal {
                                status: "withdrawn",
                            });
                        }
                        PreparationRecord::AdmissionUnknown(attempt, identity) => {
                            (attempt, identity, false)
                        }
                        PreparationRecord::Admitted(attempt, identity) => {
                            (attempt, Some(identity), true)
                        }
                        _ => unreachable!("matched known preparation"),
                    };
                    let Some(identity) = identity else {
                        return Ok(Withdrawal {
                            status: "unavailable",
                        });
                    };
                    if !store.matches_identity(identity) {
                        return Ok(Withdrawal {
                            status: "unavailable",
                        });
                    }
                    return Ok(Withdrawal {
                        status: match store.find_run_bound(&attempt.run_id) {
                            Ok(Some((run, bound))) if bound == identity && same(&run, &attempt) => {
                                if !was_admitted {
                                    gate.preparations.insert(
                                        preparation,
                                        PreparationRecord::Admitted(attempt.clone(), identity),
                                    );
                                }
                                "already_admitted"
                            }
                            Ok(None)
                                if !was_admitted
                                    && matches!(
                                        store.admission_absent(&attempt, identity),
                                        Ok(true)
                                    ) =>
                            {
                                "stale"
                            }
                            _ => "unavailable",
                        },
                    });
                }
                let admitted = store
                    .bound_to(gate.return_store)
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
        self.start_with_claim(input, SearchStore::claim_bound)
    }

    fn start_with_claim(
        self: &Arc<Self>,
        input: StartInput,
        claim: impl FnOnce(&SearchStore, &StartInput, StoreIdentity) -> Result<bool, StoreError>,
    ) -> Result<SearchResult, SearchError> {
        validate_uuid(&input.goal_id)?;
        validate_uuid(&input.run_id)?;
        validate_uuid(&input.review_id)?;
        let store = SearchStore::new(&self.directory);
        let mut gate = self
            .gate
            .lock()
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?;
        // A definitely refused attempt remains fenced even if the store later becomes unreadable.
        for record in gate.preparations.values() {
            if let PreparationRecord::Refused(attempt) = record
                && attempt.run_id == input.run_id
            {
                return Ok(result(
                    if attempt == &input {
                        "not_started"
                    } else {
                        "conflict"
                    },
                    None,
                ));
            }
        }
        let pristine = match store.find_run_bound(&input.run_id) {
            Ok(Some((run, identity))) => {
                return Ok(if same(&run, &input) {
                    Self::view(&mut gate, run, identity)
                } else {
                    result("conflict", None)
                });
            }
            _ if gate
                .return_store
                .is_some_and(|id| !store.matches_identity(id))
                && !gate.review.as_ref().is_some_and(|review| {
                    review.review_id == input.review_id
                        && review.goal_id == input.goal_id
                        && review.input == input.fixture_input
                        && input.tool == TOOL
                }) =>
            {
                return Ok(result("unavailable", None));
            }
            Err(_) => match store.confirmed_pristine_empty() {
                Ok(true) => true,
                _ => return Ok(result("unavailable", None)),
            },
            _ => false,
        };
        for record in gate.preparations.values() {
            let attempt = match record {
                PreparationRecord::AdmissionUnknown(attempt, _)
                | PreparationRecord::Admitted(attempt, _)
                    if attempt.run_id == input.run_id =>
                {
                    attempt
                }
                _ => continue,
            };
            return Ok(result(
                if attempt == &input {
                    "unresolved"
                } else {
                    "conflict"
                },
                None,
            ));
        }
        if !pristine
            && store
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
            .get_existing_goal(&input.goal_id)
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?;
        if goal.title != review.input.title || goal.aim != review.input.aim {
            gate.review = None;
            return Ok(result("not_started", None));
        }
        // Once an authorization write is attempted, never use this review for a second run.
        let preparation_id = review.preparation_id.clone();
        let checkpoint = review.checkpoint.clone();
        let checkpoint_store = review.checkpoint_store;
        gate.review = None;
        gate.preparations.insert(
            preparation_id.clone(),
            PreparationRecord::AdmissionUnknown(input.clone(), None),
        );
        let (authorized, identity) = store.bound_to(gate.return_store).admit_tracked(
            &input,
            checkpoint.as_deref(),
            checkpoint_store,
        );
        let store = SearchStore::new(&self.directory);
        if let Some(identity) = identity {
            gate.return_store = Some(identity);
        }
        if authorized.is_err() && identity.is_none() {
            // Opening failed before an authorization transaction could be attempted.
            gate.preparations
                .insert(preparation_id, PreparationRecord::Refused(input.clone()));
            return Ok(result("not_started", None));
        }
        gate.preparations.insert(
            preparation_id.clone(),
            PreparationRecord::AdmissionUnknown(input.clone(), identity),
        );
        let owner = match authorized {
            Ok(owner) => owner,
            Err(_) => {
                let record = gate
                    .preparations
                    .get_mut(&preparation_id)
                    .ok_or_else(|| error(SearchErrorCode::StoreUnavailable))?;
                let status = if record.settle_missing(&store).is_ok() {
                    "not_started"
                } else {
                    "unresolved"
                };
                return Ok(result(status, None));
            }
        };
        let Some(identity) = identity else {
            return Ok(result("unresolved", None));
        };
        // Admission committed in this ledger. Later read or dispatch failures cannot undo it.
        gate.preparations.insert(
            preparation_id,
            PreparationRecord::Admitted(input.clone(), identity),
        );
        let Some((mut run, bound)) = store
            .find_run_bound(&input.run_id)
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?
        else {
            return Ok(result("unresolved", None));
        };
        if bound != identity || !same(&run, &input) {
            return Ok(result("conflict", None));
        }
        if !matches!(claim(&store, &input, identity), Ok(true)) {
            return Ok(result("unresolved", Some(run)));
        }
        run.phase = "dispatch_claimed".into();
        // Entry is serialized with retirement and must positively commit its own witness.
        let (job, entry_identity) =
            match listing_fixture::enter(&store, &input, &self.directory, identity) {
                Ok((job, entry_identity)) if entry_identity == identity => (job, entry_identity),
                _ => return Ok(result("unresolved", Some(run))),
            };
        let witness = match store.find_bound(&input.goal_id, Some(&input.run_id)) {
            Ok(Some((current, identity)))
                if identity == entry_identity && same(&current, &input) =>
            {
                run = current;
                identity
            }
            _ => return Ok(result("unresolved", Some(run))),
        };
        gate.active.insert(input.run_id.clone(), run.clone());
        gate.active_store.insert(input.run_id.clone(), witness);
        let service = Arc::clone(self);
        let worker_run = run.clone();
        let worker_input = input.clone();
        let id = input.run_id.clone();
        let spawned = std::thread::Builder::new()
            .name("goal-search-fixture".into())
            .spawn(move || {
                if let Ok(Ok(outcome)) =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job.run()))
                    && crate::goal_search_store::valid_observation(&worker_run, &outcome)
                {
                    let mut observed = worker_run.clone();
                    observed.outcome = Some(outcome.clone());
                    if let Ok(mut gate) = service.gate.lock() {
                        gate.observed.insert(id.clone(), observed);
                        gate.observed_store.insert(id.clone(), witness);
                    }
                    let saved = SearchStore::new(&service.directory)
                        .finish(
                            &worker_input,
                            &worker_run,
                            &outcome,
                            witness,
                            Some(owner.generation()),
                        )
                        .is_ok();
                    if let Ok(mut gate) = service.gate.lock() {
                        gate.active.remove(&id);
                        gate.active_store.remove(&id);
                        if saved {
                            gate.observed.remove(&id);
                            gate.observed_store.remove(&id);
                        }
                    }
                } else if let Ok(mut gate) = service.gate.lock() {
                    gate.active.remove(&id);
                    gate.active_store.remove(&id);
                }
                drop(owner);
            });
        if spawned.is_err() {
            gate.active.remove(&input.run_id);
            gate.active_store.remove(&input.run_id);
            return Ok(result("unresolved", Some(run)));
        }
        Ok(result("pending", Some(run)))
    }
    fn view(gate: &mut Gate, run: SearchRun, identity: StoreIdentity) -> SearchResult {
        if gate
            .return_store
            .is_some_and(|expected| expected != identity)
        {
            return result("conflict", None);
        }
        let mut promote = Vec::new();
        for (preparation, record) in &gate.preparations {
            let (attempt, expected) = match record {
                PreparationRecord::Refused(attempt)
                    if attempt.run_id == run.run_id || attempt.review_id == run.review_id =>
                {
                    return result("conflict", None);
                }
                PreparationRecord::AdmissionUnknown(attempt, expected)
                    if attempt.run_id == run.run_id || attempt.review_id == run.review_id =>
                {
                    (attempt, *expected)
                }
                PreparationRecord::Admitted(attempt, expected)
                    if attempt.run_id == run.run_id || attempt.review_id == run.review_id =>
                {
                    (attempt, Some(*expected))
                }
                _ => continue,
            };
            if expected != Some(identity) || !same(&run, attempt) {
                return result("conflict", None);
            }
            if matches!(record, PreparationRecord::AdmissionUnknown(_, _)) {
                promote.push((preparation.clone(), attempt.clone()));
            }
        }
        let same_bound = |cached: &SearchRun| {
            run.run_id == cached.run_id
                && run.goal_id == cached.goal_id
                && run.review_id == cached.review_id
                && run.tool == cached.tool
                && run.fixture_input == cached.fixture_input
                && run.authorized_at == cached.authorized_at
                && run.connector_entered_at.is_some()
                && run.connector_entered_at == cached.connector_entered_at
                && cached.phase == "dispatch_claimed"
        };
        // A completed replacement cannot inherit an active worker's authority.
        // A same-file completed row may still settle a lost save acknowledgement.
        if gate.active.get(&run.run_id).is_some_and(|active| {
            gate.active_store.get(&run.run_id) != Some(&identity) || !same_bound(active)
        }) {
            return result("conflict", None);
        }
        if gate.observed.get(&run.run_id).is_some_and(|observed| {
            gate.observed_store.get(&run.run_id) != Some(&identity)
                || !same_bound(observed)
                || if run.outcome.is_some() {
                    observed.outcome != run.outcome
                } else {
                    run.phase != "dispatch_claimed"
                }
        }) || (run.outcome.is_none()
            && gate.active.contains_key(&run.run_id)
            && run.phase != "dispatch_claimed")
        {
            return result("conflict", None);
        }
        for (preparation, attempt) in promote {
            gate.preparations
                .insert(preparation, PreparationRecord::Admitted(attempt, identity));
        }
        gate.return_store = Some(identity);
        if run.outcome.is_some() {
            if gate.observed.get(&run.run_id).is_some_and(|observed| {
                gate.observed_store.get(&run.run_id) != Some(&identity)
                    || !same_bound(observed)
                    || observed.outcome != run.outcome
            }) {
                return result("conflict", None);
            }
            return result("saved", Some(run));
        }
        if let Some(observed) = gate.observed.get(&run.run_id) {
            if gate.observed_store.get(&run.run_id) != Some(&identity)
                || run.phase != "dispatch_claimed"
                || !same_bound(observed)
            {
                return result("conflict", None);
            }
            return result("observed_save_unconfirmed", Some(observed.clone()));
        }
        if let Some(active) = gate.active.get(&run.run_id) {
            if gate.active_store.get(&run.run_id) != Some(&identity)
                || run.phase != "dispatch_claimed"
                || !same_bound(active)
            {
                return result("conflict", None);
            }
            return result("pending", Some(run));
        }
        result("unresolved", Some(run))
    }
    pub fn get(&self, input: GetSearchInput) -> Result<SearchResult, SearchError> {
        validate_uuid(&input.goal_id)?;
        if let Some(id) = &input.run_id {
            validate_uuid(id)?;
        }
        let mut gate = self
            .gate
            .lock()
            .map_err(|_| error(SearchErrorCode::StoreUnavailable))?;
        let store = SearchStore::new(&self.directory);
        match store.find_bound(&input.goal_id, input.run_id.as_deref()) {
            Ok(Some((run, identity))) => Ok(Self::view(&mut gate, run, identity)),
            Ok(None) => {
                if gate
                    .return_store
                    .is_some_and(|expected| !store.matches_identity(expected))
                {
                    return Ok(result("unavailable", None));
                }
                if input.run_id.as_ref().is_some_and(|id| {
                    gate.active.contains_key(id) || gate.observed.contains_key(id)
                }) {
                    return Ok(result("unavailable", None));
                }
                let store = store.bound_to(gate.return_store);
                for record in gate.preparations.values_mut() {
                    if matches!(record, PreparationRecord::Admitted(attempt, _) |
                        PreparationRecord::AdmissionUnknown(attempt, _) if attempt.goal_id == input.goal_id &&
                        input.run_id.as_ref().is_none_or(|id| id == &attempt.run_id))
                        && record.settle_missing(&store).is_err()
                    {
                        return Ok(result("unavailable", None));
                    }
                    if matches!(record, PreparationRecord::Refused(attempt)
                        if attempt.goal_id == input.goal_id && input.run_id.as_ref() == Some(&attempt.run_id))
                    {
                        return Ok(result("not_started", None));
                    }
                }
                if let Some(id) = &input.run_id {
                    match store.find_run(id) {
                        Ok(Some(_)) => return Ok(result("conflict", None)),
                        Err(_) => return Ok(result("unavailable", None)),
                        Ok(None) => (),
                    }
                }
                Ok(result("absent", None))
            }
            Err(StoreError::Busy) => {
                // A locked authoritative read cannot validate latest; only the
                // exact previously bound observation may be shown provisionally.
                if let Some(id) = &input.run_id
                    && let Some(observed) = gate.observed.get(id)
                    && observed.goal_id == input.goal_id
                    && observed.run_id == *id
                    && gate
                        .observed_store
                        .get(id)
                        .is_some_and(|identity| store.matches_identity(*identity))
                    && observed.outcome.as_ref().is_some_and(|outcome| {
                        crate::goal_search_store::valid_observation(observed, outcome)
                    })
                {
                    return Ok(result("observed_save_unconfirmed", Some(observed.clone())));
                }
                Ok(result("unavailable", None))
            }
            Err(StoreError::Unavailable) => {
                // The exact observation remains private until an authoritative matching read succeeds.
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
    fn a_cold_reader_binds_start_history_and_individual_results_to_one_ledger() {
        let (temp, author) = setup();
        let input = review(&author);
        let store = SearchStore::new(temp.path());
        store.authorize(&input).unwrap();
        assert!(store.claim(&input).unwrap());
        assert!(store.enter(&input).unwrap());
        let (entered, identity) = store.find_run_bound(&input.run_id).unwrap().unwrap();
        store
            .save(
                &input,
                &entered,
                &SearchOutcome {
                    kind: "empty".into(),
                    completed_at: crate::goal_search_store::now().unwrap(),
                    result_count: Some(0),
                    observation: None,
                },
                identity,
            )
            .unwrap();
        let path = temp.path().join("goal-search.sqlite3");
        let original = temp.path().join("original.sqlite3");
        for read_first in ["history", "get", "start"] {
            let reader = Arc::new(SearchService::new(temp.path()));
            match read_first {
                "history" => assert_eq!(
                    reader
                        .return_to(GOAL, ReturnCommand::Read)
                        .unwrap()
                        .attempts[0]
                        .last_step,
                    "outcome_saved"
                ),
                "get" => assert_eq!(read(&reader).status, "saved"),
                _ => assert_eq!(reader.start(input.clone()).unwrap().status, "saved"),
            }
            std::fs::rename(&path, &original).unwrap();
            assert_eq!(read(&reader).status, "unavailable");
            assert_eq!(reader.start(input.clone()).unwrap().status, "unavailable");
            std::fs::copy(&original, &path).unwrap();
            assert_eq!(
                std::fs::read(&path).unwrap(),
                std::fs::read(&original).unwrap()
            );
            assert_eq!(reader.start(input.clone()).unwrap().status, "conflict");
            assert_eq!(read(&reader).status, "conflict");
            assert!(reader.return_to(GOAL, ReturnCommand::Read).is_err());
            std::fs::remove_file(&path).unwrap();
            std::fs::rename(&original, &path).unwrap();
            assert_eq!(reader.start(input.clone()).unwrap().status, "saved");
            assert_eq!(read(&reader).run.unwrap().run_id, input.run_id);
        }
    }

    #[test]
    fn optional_read_ids_reject_null_but_allow_omission() {
        assert!(serde_json::from_str::<GetSearchInput>(r#"{"goalId":"x","runId":null}"#).is_err());
        assert!(
            serde_json::from_str::<GetSearchInput>(r#"{"goalId":"x"}"#)
                .unwrap()
                .run_id
                .is_none()
        );
        assert!(
            serde_json::from_str::<crate::goals::ListSavedGoalsInput>(r#"{"afterGoalId":null}"#)
                .is_err()
        );
        assert!(
            serde_json::from_str::<crate::goals::ListSavedGoalsInput>(r#"{}"#)
                .unwrap()
                .after_goal_id
                .is_none()
        );
    }

    #[test]
    fn cold_location_review_and_one_explicit_start_restore_the_same_saved_observation() {
        let (dir, original) = setup();
        let decision = LocationDecision::Choice(LocationChoice::NeedsLocation);
        let question = original
            .return_to(
                GOAL,
                ReturnCommand::Decide {
                    expected: None,
                    decision: decision.clone(),
                },
            )
            .unwrap()
            .checkpoint
            .unwrap();
        drop(original);
        let resumed = Arc::new(SearchService::new(dir.path()));
        assert_eq!(
            resumed
                .return_to(GOAL, ReturnCommand::Read)
                .unwrap()
                .checkpoint,
            Some(question.clone())
        );
        let open = LocationDecision::Choice(LocationChoice::Open);
        let chosen = resumed
            .return_to(
                GOAL,
                ReturnCommand::Decide {
                    expected: Some(question.version),
                    decision: open.clone(),
                },
            )
            .unwrap()
            .checkpoint
            .unwrap();
        drop(resumed);
        let fresh = Arc::new(SearchService::new(dir.path()));
        let state = fresh.return_to(GOAL, ReturnCommand::Read).unwrap();
        assert_eq!(state.checkpoint, Some(chosen.clone()));
        assert!(state.attempts.is_empty());
        let prepare = PrepareInput {
            goal_id: GOAL.into(),
            preparation_id: Uuid::new_v4().to_string(),
            location_decision: open,
        };
        let Preparation::Review {
            review_id,
            goal_id,
            tool,
            fixture_input,
        } = fresh
            .prepare_version(prepare, Some(chosen.version))
            .unwrap()
        else {
            panic!("Expected explicit review");
        };
        let start = StartInput {
            goal_id,
            review_id,
            tool,
            fixture_input,
            run_id: Uuid::new_v4().to_string(),
        };
        assert_eq!(listing_fixture::test_entry_count(&start.run_id), 0);
        assert_eq!(fresh.start(start.clone()).unwrap().status, "pending");
        let deadline = Instant::now() + Duration::from_secs(8);
        let completed = loop {
            let result = fresh
                .get(GetSearchInput {
                    goal_id: GOAL.into(),
                    run_id: Some(start.run_id.clone()),
                })
                .unwrap();
            if result.status == "saved" {
                break result.run.unwrap();
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(completed.outcome.as_ref().unwrap().kind, "match");
        let cold = Arc::new(SearchService::new(dir.path()));
        assert_eq!(
            cold.start(start.clone()).unwrap().run,
            Some(completed.clone())
        );
        let state = cold.return_to(GOAL, ReturnCommand::Read).unwrap();
        assert!(state.checkpoint.is_none());
        assert_eq!(state.attempts.len(), 1);
        assert!(!state.attempts[0].retry_eligible);
        assert_eq!(listing_fixture::test_entry_count(&start.run_id), 1);
        assert_eq!(
            cold.get(GetSearchInput {
                goal_id: GOAL.into(),
                run_id: None
            })
            .unwrap()
            .run,
            Some(completed)
        );
    }

    #[test]
    fn a_reviewed_location_cannot_be_consumed_from_a_byte_identical_replacement() {
        let (dir, service) = setup();
        let choice = LocationDecision::Choice(LocationChoice::Open);
        let cp = service
            .return_to(
                GOAL,
                ReturnCommand::Decide {
                    expected: None,
                    decision: choice.clone(),
                },
            )
            .unwrap()
            .checkpoint
            .unwrap();
        let prep = PrepareInput {
            goal_id: GOAL.into(),
            preparation_id: Uuid::new_v4().to_string(),
            location_decision: choice,
        };
        let Preparation::Review {
            review_id,
            goal_id,
            tool,
            fixture_input,
        } = service
            .prepare_version(prep, Some(cp.version.clone()))
            .unwrap()
        else {
            panic!("Expected reviewed search")
        };
        let first = dir.path().join("goal-search.sqlite3");
        let original = dir.path().join("original.sqlite3");
        std::fs::rename(&first, &original).unwrap();
        assert!(service.return_to(GOAL, ReturnCommand::Read).is_err());
        assert!(
            service
                .return_to(
                    GOAL,
                    ReturnCommand::Discard {
                        expected: cp.version.clone()
                    }
                )
                .is_err()
        );
        assert!(!first.exists());
        std::fs::copy(&original, &first).unwrap();
        assert!(service.return_to(GOAL, ReturnCommand::Read).is_err());
        let start = StartInput {
            goal_id,
            review_id,
            tool,
            fixture_input,
            run_id: Uuid::new_v4().to_string(),
        };
        assert_eq!(service.start(start.clone()).unwrap().status, "not_started");
        assert_eq!(listing_fixture::test_entry_count(&start.run_id), 0);
        assert_eq!(
            std::fs::read(&first).unwrap(),
            std::fs::read(original).unwrap()
        );
        assert_eq!(
            SearchStore::new(dir.path())
                .return_state(GOAL)
                .unwrap()
                .checkpoint,
            Some(cp)
        );
    }
    #[test]
    fn actual_review_start_recovers_a_pristine_empty_first_ledger() {
        let (temp, service) = setup();
        let mut input = review(&service);
        input.run_id = uuid::Uuid::new_v4().to_string();
        let path = temp.path().join("goal-search.sqlite3");
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        drop(options.open(&path).unwrap());
        assert!(
            SearchStore::new(temp.path())
                .confirmed_pristine_empty()
                .unwrap()
        );
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
        assert!(!temp.path().join("goal-search.sqlite3-journal").exists());
        assert!(!temp.path().join("goal-search.sqlite3-wal").exists());
        assert!(!temp.path().join("goal-search.sqlite3-shm").exists());
        assert_eq!(service.start(input.clone()).unwrap().status, "pending");
        wait_saved(&service, &input.run_id);
        assert_eq!(listing_fixture::test_entry_count(&input.run_id), 1);
    }
    #[test]
    fn uncertain_admission_is_not_retired_by_an_unbound_empty_ledger() {
        use crate::goal_search_types::WithdrawPreparation;
        let (temp, service) = setup();
        let mut input = review(&service);
        input.run_id = uuid::Uuid::new_v4().to_string();
        let preparation = {
            let mut gate = service.gate.lock().unwrap();
            let preparation = gate.review.take().unwrap().preparation_id;
            gate.preparations.insert(
                preparation.clone(),
                PreparationRecord::AdmissionUnknown(input.clone(), None),
            );
            preparation
        };
        let path = temp.path().join("goal-search.sqlite3");
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        drop(options.open(&path).unwrap());
        assert_eq!(
            service
                .withdraw(WithdrawInput::Preparation(WithdrawPreparation {
                    goal_id: input.goal_id.clone(),
                    preparation_id: preparation
                }))
                .unwrap()
                .status,
            "unavailable"
        );
        assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
        assert_eq!(listing_fixture::test_entry_count(&input.run_id), 0);
    }
    #[test]
    fn uncertain_admission_cannot_be_retired_from_an_initialized_replacement() {
        use crate::goal_search_types::WithdrawPreparation;
        for committed in [false, true] {
            let (temp, service) = setup();
            let mut attempt = review(&service);
            attempt.run_id = uuid::Uuid::new_v4().to_string();
            let mut seed = attempt.clone();
            seed.run_id = uuid::Uuid::new_v4().to_string();
            seed.review_id = uuid::Uuid::new_v4().to_string();
            let store = SearchStore::new(temp.path());
            store.authorize(&seed).unwrap();
            if committed {
                store.authorize(&attempt).unwrap();
            }
            let identity = store
                .find_bound(&seed.goal_id, Some(&seed.run_id))
                .unwrap()
                .unwrap()
                .1;
            let preparation = {
                let mut gate = service.gate.lock().unwrap();
                let preparation = gate.review.take().unwrap().preparation_id;
                gate.preparations.insert(
                    preparation.clone(),
                    PreparationRecord::AdmissionUnknown(attempt.clone(), Some(identity)),
                );
                preparation
            };
            let path = temp.path().join("goal-search.sqlite3");
            let replacement = temp.path().join("copy.sqlite3");
            std::fs::copy(&path, &replacement).unwrap();
            std::fs::rename(&path, temp.path().join("original.sqlite3")).unwrap();
            std::fs::rename(replacement, &path).unwrap();
            assert_eq!(
                service
                    .withdraw(WithdrawInput::Preparation(WithdrawPreparation {
                        goal_id: attempt.goal_id.clone(),
                        preparation_id: preparation
                    }))
                    .unwrap()
                    .status,
                "unavailable"
            );
            assert_eq!(listing_fixture::test_entry_count(&attempt.run_id), 0);
        }
    }
    #[test]
    fn worker_clock_reversal_never_publishes_a_provisional_completion() {
        let (_temp, service) = setup();
        let mut input = review(&service);
        input.run_id = uuid::Uuid::new_v4().to_string();
        let id = input.run_id.clone();
        listing_fixture::set_test_clock(&id, "2000-01-01T00:00:00Z");
        assert_eq!(service.start(input).unwrap().status, "pending");
        let deadline = Instant::now() + Duration::from_secs(5);
        while service.gate.lock().unwrap().active.contains_key(&id) {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        let value = service
            .get(GetSearchInput {
                goal_id: GOAL.into(),
                run_id: Some(id.clone()),
            })
            .unwrap();
        assert_eq!(value.status, "unresolved");
        assert!(value.run.unwrap().outcome.is_none());
        assert_eq!(listing_fixture::test_entry_count(&id), 1);
        assert!(!service.gate.lock().unwrap().observed.contains_key(&id));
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
            if !service.gate.lock().unwrap().active.contains_key(&run_id) {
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
            "not_started"
        );
        assert_eq!(service.start(input).unwrap().status, "not_started");
        assert_eq!(listing_fixture::test_entry_count(&run_id), 0);
    }
    #[test]
    fn definite_refusal_keeps_exact_retirement_and_run_identity_fenced() {
        let (_temp, service) = setup();
        let mut input = review(&service);
        input.run_id = Uuid::new_v4().to_string();
        let preparation = service
            .gate
            .lock()
            .unwrap()
            .review
            .as_ref()
            .unwrap()
            .preparation_id
            .clone();
        {
            let mut gate = service.gate.lock().unwrap();
            gate.review = None;
            gate.preparations.insert(
                preparation.clone(),
                PreparationRecord::Refused(input.clone()),
            );
        }
        // The known refusal remains definitive even if a later ledger is malformed.
        std::fs::write(_temp.path().join("goal-search.sqlite3"), b"x").unwrap();
        assert_eq!(
            service
                .withdraw(WithdrawInput::Review(WithdrawReview {
                    review_id: input.review_id.clone()
                }))
                .unwrap()
                .status,
            "withdrawn"
        );
        assert_eq!(
            service
                .withdraw(WithdrawInput::Preparation(WithdrawPreparation {
                    goal_id: input.goal_id.clone(),
                    preparation_id: preparation
                }))
                .unwrap()
                .status,
            "withdrawn"
        );
        assert_eq!(service.start(input.clone()).unwrap().status, "not_started");
        let mut next = review(&service);
        next.run_id = input.run_id.clone();
        assert_eq!(service.start(next).unwrap().status, "conflict");
        assert_eq!(listing_fixture::test_entry_count(&input.run_id), 0);
    }
    #[test]
    #[cfg(unix)]
    fn refused_pre_authorization_open_leaves_review_retirable() {
        use std::os::unix::fs::PermissionsExt;
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let (temp, service) = setup();
        let mut input = review(&service);
        input.run_id = uuid::Uuid::new_v4().to_string();
        let preparation = service
            .gate
            .lock()
            .unwrap()
            .review
            .as_ref()
            .unwrap()
            .preparation_id
            .clone();
        let path = temp.path().join("goal-search.sqlite3");
        std::fs::write(&path, []).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400)).unwrap();
        assert_eq!(service.start(input.clone()).unwrap().status, "not_started");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(
            service
                .withdraw(WithdrawInput::Preparation(WithdrawPreparation {
                    goal_id: input.goal_id.clone(),
                    preparation_id: preparation
                }))
                .unwrap()
                .status,
            "withdrawn"
        );
        assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
        assert_eq!(listing_fixture::test_entry_count(&input.run_id), 0);
    }
    #[test]
    fn completed_replacement_cannot_settle_an_active_original() {
        let (temp, service) = setup();
        let input = review(&service);
        let store = SearchStore::new(temp.path());
        store.authorize(&input).unwrap();
        assert!(store.claim(&input).unwrap());
        assert!(store.enter(&input).unwrap());
        let (active, identity) = store
            .find_bound(&input.goal_id, Some(&input.run_id))
            .unwrap()
            .unwrap();
        let outcome = SearchOutcome {
            kind: "empty".into(),
            completed_at: crate::goal_search_store::now().unwrap(),
            result_count: Some(0),
            observation: None,
        };
        store.save(&input, &active, &outcome, identity).unwrap();
        {
            let mut gate = service.gate.lock().unwrap();
            gate.active.insert(input.run_id.clone(), active);
            gate.active_store.insert(input.run_id.clone(), identity);
        }
        let read = || {
            service
                .get(GetSearchInput {
                    goal_id: input.goal_id.clone(),
                    run_id: Some(input.run_id.clone()),
                })
                .unwrap()
                .status
        };
        assert_eq!(read(), "saved");
        let path = temp.path().join("goal-search.sqlite3");
        std::fs::rename(&path, temp.path().join("original.sqlite3")).unwrap();
        std::fs::copy(temp.path().join("original.sqlite3"), &path).unwrap();
        assert_eq!(read(), "conflict");
        assert_eq!(service.start(input).unwrap().status, "conflict");
    }
    #[test]
    fn review_retirement_and_absence_do_not_use_a_replacement_ledger() {
        let (temp, service) = setup();
        let input = review(&service);
        let store = SearchStore::new(temp.path());
        store.authorize(&input).unwrap();
        let (_, identity) = store.find_run_bound(&input.run_id).unwrap().unwrap();
        let preparation = "77777777-7777-4777-8777-777777777777".to_owned();
        {
            let mut gate = service.gate.lock().unwrap();
            gate.review = None;
            gate.preparations.insert(
                preparation.clone(),
                PreparationRecord::AdmissionUnknown(input.clone(), Some(identity)),
            );
        }
        let withdraw_review = || {
            service
                .withdraw(WithdrawInput::Review(WithdrawReview {
                    review_id: input.review_id.clone(),
                }))
                .unwrap()
                .status
        };
        assert_eq!(withdraw_review(), "already_admitted");
        let path = temp.path().join("goal-search.sqlite3");
        std::fs::rename(&path, temp.path().join("original.sqlite3")).unwrap();
        std::fs::copy(temp.path().join("original.sqlite3"), &path).unwrap();
        assert_eq!(withdraw_review(), "unavailable");
        assert_eq!(
            service
                .withdraw(WithdrawInput::Preparation(WithdrawPreparation {
                    goal_id: input.goal_id.clone(),
                    preparation_id: preparation
                }))
                .unwrap()
                .status,
            "unavailable"
        );
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute("DELETE FROM search_runs", []).unwrap();
        drop(db);
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: input.goal_id.clone(),
                    run_id: Some(input.run_id.clone())
                })
                .unwrap()
                .status,
            "unavailable"
        );
        assert_eq!(service.start(input.clone()).unwrap().status, "unresolved");
        let mut next = review(&service);
        next.run_id = input.run_id.clone();
        assert_eq!(service.start(next).unwrap().status, "conflict");
        assert!(store.find_run(&input.run_id).unwrap().is_none());
    }
    #[test]
    fn failed_dispatch_claim_preserves_confirmed_admission_after_row_loss() {
        let (temp, service) = setup();
        let mut input = review(&service);
        input.run_id = Uuid::new_v4().to_string();
        let preparation_id = service
            .gate
            .lock()
            .unwrap()
            .review
            .as_ref()
            .unwrap()
            .preparation_id
            .clone();
        let ledger = temp.path().join("goal-search.sqlite3");
        let started = service
            .start_with_claim(input.clone(), |store, attempt, identity| {
                let db = rusqlite::Connection::open(&ledger).unwrap();
                db.execute_batch("BEGIN IMMEDIATE").unwrap();
                let claim = store.claim_bound(attempt, identity);
                db.execute_batch("ROLLBACK").unwrap();
                assert!(claim.is_err());
                claim
            })
            .unwrap();
        assert_eq!(started.status, "unresolved");
        let run = started.run.unwrap();
        assert_eq!(run.phase, "authorized");
        assert!(run.connector_entered_at.is_none());
        assert_eq!(listing_fixture::test_entry_count(&input.run_id), 0);
        let db = rusqlite::Connection::open(&ledger).unwrap();
        assert_eq!(
            db.execute("DELETE FROM search_runs WHERE run_id=?1", [&input.run_id])
                .unwrap(),
            1
        );
        let read = GetSearchInput {
            goal_id: input.goal_id.clone(),
            run_id: Some(input.run_id.clone()),
        };
        assert_eq!(service.get(read).unwrap().status, "unavailable");
        assert_eq!(
            service
                .withdraw(WithdrawInput::Review(WithdrawReview {
                    review_id: input.review_id
                }))
                .unwrap()
                .status,
            "unavailable"
        );
        assert_eq!(
            service
                .withdraw(WithdrawInput::Preparation(WithdrawPreparation {
                    goal_id: input.goal_id,
                    preparation_id
                }))
                .unwrap()
                .status,
            "unavailable"
        );
    }

    #[test]
    fn admitted_withdrawal_requires_the_original_request_in_the_original_file() {
        let (temp, service) = setup();
        let input = review(&service);
        let store = SearchStore::new(temp.path());
        store.authorize(&input).unwrap();
        let (_, identity) = store.find_run_bound(&input.run_id).unwrap().unwrap();
        let preparation = Uuid::new_v4().to_string();
        {
            let mut gate = service.gate.lock().unwrap();
            gate.review = None;
            gate.preparations.insert(
                preparation.clone(),
                PreparationRecord::Admitted(input.clone(), identity),
            );
        }
        let review = || {
            WithdrawInput::Review(WithdrawReview {
                review_id: input.review_id.clone(),
            })
        };
        let prep = || {
            WithdrawInput::Preparation(WithdrawPreparation {
                goal_id: input.goal_id.clone(),
                preparation_id: preparation.clone(),
            })
        };
        assert_eq!(
            service.withdraw(review()).unwrap().status,
            "already_admitted"
        );
        assert_eq!(service.withdraw(prep()).unwrap().status, "already_admitted");
        let db = rusqlite::Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        db.execute("DELETE FROM search_runs", []).unwrap();
        drop(db);
        assert_eq!(service.withdraw(review()).unwrap().status, "unavailable");
        assert_eq!(service.withdraw(prep()).unwrap().status, "unavailable");
    }
    #[test]
    fn review_acknowledgement_retains_admitted_state_after_row_loss() {
        let (temp, service) = setup();
        let input = review(&service);
        let store = SearchStore::new(temp.path());
        store.authorize(&input).unwrap();
        let (_, identity) = store.find_run_bound(&input.run_id).unwrap().unwrap();
        let preparation = Uuid::new_v4().to_string();
        {
            let mut gate = service.gate.lock().unwrap();
            gate.review = None;
            gate.preparations.insert(
                preparation.clone(),
                PreparationRecord::AdmissionUnknown(input.clone(), Some(identity)),
            );
        }
        let review = || {
            WithdrawInput::Review(WithdrawReview {
                review_id: input.review_id.clone(),
            })
        };
        let prep = || {
            WithdrawInput::Preparation(WithdrawPreparation {
                goal_id: input.goal_id.clone(),
                preparation_id: preparation.clone(),
            })
        };
        assert_eq!(
            service.withdraw(review()).unwrap().status,
            "already_admitted"
        );
        let db = rusqlite::Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        db.execute("DELETE FROM search_runs", []).unwrap();
        drop(db);
        assert_eq!(service.withdraw(review()).unwrap().status, "unavailable");
        assert_eq!(service.withdraw(prep()).unwrap().status, "unavailable");
    }
    #[test]
    fn refused_review_cannot_project_a_saved_alias_with_another_run() {
        let (temp, service) = setup();
        let input = review(&service);
        {
            let mut gate = service.gate.lock().unwrap();
            gate.review = None;
            gate.preparations.insert(
                Uuid::new_v4().to_string(),
                PreparationRecord::Refused(input.clone()),
            );
        }
        let mut alias = input.clone();
        alias.run_id = Uuid::new_v4().to_string();
        let store = SearchStore::new(temp.path());
        store.authorize(&alias).unwrap();
        assert!(store.claim(&alias).unwrap());
        assert!(store.enter(&alias).unwrap());
        let (pending, identity) = store
            .find_bound(&alias.goal_id, Some(&alias.run_id))
            .unwrap()
            .unwrap();
        let outcome = SearchOutcome {
            kind: "empty".into(),
            completed_at: crate::goal_search_store::now().unwrap(),
            result_count: Some(0),
            observation: None,
        };
        store.save(&alias, &pending, &outcome, identity).unwrap();
        assert_eq!(service.start(alias.clone()).unwrap().status, "conflict");
        let mut later = review(&service);
        later.run_id = Uuid::new_v4().to_string();
        store.authorize(&later).unwrap();
        assert_eq!(
            store.return_state(&alias.goal_id).unwrap().attempts.len(),
            2
        );
        assert!(
            service
                .return_to(&alias.goal_id, ReturnCommand::Read)
                .is_err()
        );
        assert!(
            service
                .return_to(
                    &alias.goal_id,
                    ReturnCommand::Decide {
                        expected: None,
                        decision: LocationDecision::Choice(LocationChoice::Open)
                    }
                )
                .is_err()
        );
        assert!(store.bound_checkpoint(&alias.goal_id).unwrap().is_none());
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: alias.goal_id,
                    run_id: Some(alias.run_id)
                })
                .unwrap()
                .status,
            "conflict"
        );
    }
    #[test]
    fn saved_reads_retain_admission_after_same_file_row_loss() {
        enum Read {
            Start,
            Get,
            History,
        }
        for read in [Read::Start, Read::Get, Read::History] {
            let (temp, service) = setup();
            let input = review(&service);
            let store = SearchStore::new(temp.path());
            store.authorize(&input).unwrap();
            assert!(store.claim(&input).unwrap());
            assert!(store.enter(&input).unwrap());
            let (pending, identity) = store
                .find_bound(&input.goal_id, Some(&input.run_id))
                .unwrap()
                .unwrap();
            let outcome = SearchOutcome {
                kind: "empty".into(),
                completed_at: crate::goal_search_store::now().unwrap(),
                result_count: Some(0),
                observation: None,
            };
            store.save(&input, &pending, &outcome, identity).unwrap();
            let preparation = Uuid::new_v4().to_string();
            {
                let mut gate = service.gate.lock().unwrap();
                gate.review = None;
                gate.preparations.insert(
                    preparation.clone(),
                    PreparationRecord::AdmissionUnknown(input.clone(), Some(identity)),
                );
            }
            match read {
                Read::Start => assert_eq!(service.start(input.clone()).unwrap().status, "saved"),
                Read::Get => assert_eq!(
                    service
                        .get(GetSearchInput {
                            goal_id: input.goal_id.clone(),
                            run_id: Some(input.run_id.clone()),
                        })
                        .unwrap()
                        .status,
                    "saved"
                ),
                Read::History => {
                    let history = service
                        .return_to(&input.goal_id, ReturnCommand::Read)
                        .unwrap();
                    assert_eq!(history.attempts.len(), 1);
                    assert_eq!(history.attempts[0].run_id, input.run_id);
                    assert_eq!(history.attempts[0].last_step, "outcome_saved");
                }
            }
            let db = rusqlite::Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
            db.execute("DELETE FROM search_runs", []).unwrap();
            drop(db);
            assert!(
                service
                    .return_to(&input.goal_id, ReturnCommand::Read)
                    .is_err()
            );
            assert_eq!(
                service
                    .withdraw(WithdrawInput::Review(WithdrawReview {
                        review_id: input.review_id.clone()
                    }))
                    .unwrap()
                    .status,
                "unavailable"
            );
            assert_eq!(
                service
                    .withdraw(WithdrawInput::Preparation(WithdrawPreparation {
                        goal_id: input.goal_id.clone(),
                        preparation_id: preparation
                    }))
                    .unwrap()
                    .status,
                "unavailable"
            );
        }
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
        service.gate.lock().unwrap().observed_store.insert(
            input.run_id.clone(),
            store
                .find_bound(&input.goal_id, Some(&input.run_id))
                .unwrap()
                .unwrap()
                .1,
        );
        store
            .save(
                &input,
                &store.find_run(&input.run_id).unwrap().unwrap(),
                &outcome,
                store
                    .find_bound(&input.goal_id, Some(&input.run_id))
                    .unwrap()
                    .unwrap()
                    .1,
            )
            .unwrap();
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
    #[ignore = "child-only exclusive SQLite writer"]
    fn exclusive_writer_probe() {
        use std::io::{BufRead, Write};
        let path = std::env::var_os("KAREERO_SEARCH_EXCLUSIVE_PROBE").expect("owned child path");
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute_batch("BEGIN EXCLUSIVE").unwrap();
        println!("READY");
        std::io::stdout().flush().unwrap();
        let mut line = String::new();
        std::io::stdin().lock().read_line(&mut line).unwrap();
        db.execute_batch("ROLLBACK").unwrap();
    }
    #[test]
    fn exclusive_lock_preserves_only_exact_previously_observed_evidence() {
        use std::io::{BufRead, BufReader, Write};
        use std::process::Stdio;
        let (temp, service) = setup();
        let input = review(&service);
        let store = SearchStore::new(temp.path());
        store.authorize(&input).unwrap();
        assert!(store.claim(&input).unwrap());
        assert!(store.enter(&input).unwrap());
        let (mut observed, witness) = store
            .find_bound(&input.goal_id, Some(&input.run_id))
            .unwrap()
            .unwrap();
        let active = observed.clone();
        observed.outcome = Some(crate::goal_search_types::SearchOutcome {
            kind: "empty".into(),
            completed_at: crate::goal_search_store::now().unwrap(),
            result_count: Some(0),
            observation: None,
        });
        let cached = observed.clone();
        service
            .gate
            .lock()
            .unwrap()
            .observed
            .insert(input.run_id.clone(), observed);
        service
            .gate
            .lock()
            .unwrap()
            .observed_store
            .insert(input.run_id.clone(), witness);
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "goal_search::tests::exclusive_writer_probe",
                "--ignored",
                "--nocapture",
            ])
            .env(
                "KAREERO_SEARCH_EXCLUSIVE_PROBE",
                temp.path().join("goal-search.sqlite3"),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        while !line.contains("READY") {
            line.clear();
            assert_ne!(
                output.read_line(&mut line).unwrap(),
                0,
                "lock holder exited"
            );
        }
        let exact = service
            .get(GetSearchInput {
                goal_id: input.goal_id.clone(),
                run_id: Some(input.run_id.clone()),
            })
            .unwrap();
        assert_eq!(exact.status, "observed_save_unconfirmed");
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: input.goal_id.clone(),
                    run_id: None
                })
                .unwrap()
                .status,
            "unavailable"
        );
        child.stdin.take().unwrap().write_all(b"release\n").unwrap();
        assert!(child.wait().unwrap().success());

        // A persistent replacement locked by a different writer cannot inherit
        // the cached observation from the original physical ledger.
        let path = temp.path().join("goal-search.sqlite3");
        std::fs::rename(&path, temp.path().join("original.sqlite3")).unwrap();
        // Copy the original exact request/entry, so row equality alone would pass.
        std::fs::copy(temp.path().join("original.sqlite3"), &path).unwrap();
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: input.goal_id.clone(),
                    run_id: Some(input.run_id.clone())
                })
                .unwrap()
                .status,
            "conflict"
        );
        assert_eq!(service.start(input.clone()).unwrap().status, "conflict");
        {
            let mut gate = service.gate.lock().unwrap();
            gate.observed.remove(&input.run_id);
            gate.observed_store.remove(&input.run_id);
            gate.active.insert(input.run_id.clone(), active);
            gate.active_store.insert(input.run_id.clone(), witness);
        }
        assert_eq!(service.start(input.clone()).unwrap().status, "conflict");
        {
            let mut gate = service.gate.lock().unwrap();
            gate.active.remove(&input.run_id);
            gate.active_store.remove(&input.run_id);
            gate.observed.insert(input.run_id.clone(), cached);
            gate.observed_store.insert(input.run_id.clone(), witness);
        }
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "goal_search::tests::exclusive_writer_probe",
                "--ignored",
                "--nocapture",
            ])
            .env("KAREERO_SEARCH_EXCLUSIVE_PROBE", &path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        while !line.contains("READY") {
            line.clear();
            assert_ne!(
                output.read_line(&mut line).unwrap(),
                0,
                "replacement lock holder exited"
            );
        }
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: input.goal_id.clone(),
                    run_id: Some(input.run_id.clone())
                })
                .unwrap()
                .status,
            "unavailable"
        );
        child.stdin.take().unwrap().write_all(b"release\n").unwrap();
        assert!(child.wait().unwrap().success());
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
    #[test]
    fn missing_goal_and_invalid_replacement_leave_accepted_review_usable_without_goal_writes() {
        let (temp, service) = setup();
        let mut original = review(&service);
        original.run_id = "99999999-9999-4999-8999-999999999998".into();
        let run_id = original.run_id.clone();
        let missing = PrepareInput {
            preparation_id: Uuid::new_v4().to_string(),
            goal_id: "99999999-9999-4999-8999-999999999997".into(),
            location_decision: LocationDecision::Choice(LocationChoice::Open),
        };
        assert!(service.prepare(missing).is_err());
        let invalid = PrepareInput {
            preparation_id: Uuid::new_v4().to_string(),
            goal_id: GOAL.into(),
            location_decision: LocationDecision::Required(
                crate::goal_search_types::RequiredLocation {
                    required: "bad\nlocation".into(),
                },
            ),
        };
        assert!(service.prepare(invalid).is_err());
        assert!(!temp.path().join("goal-search.sqlite3").exists());
        assert_eq!(service.start(original).unwrap().status, "pending");
        wait_saved(&service, &run_id);
        let fresh = tempfile::tempdir().unwrap();
        let empty = SearchService::new(fresh.path());
        assert!(
            empty
                .prepare(PrepareInput {
                    preparation_id: Uuid::new_v4().to_string(),
                    goal_id: GOAL.into(),
                    location_decision: LocationDecision::Choice(LocationChoice::Open)
                })
                .is_err()
        );
        assert!(!fresh.path().join("goals.sqlite3").exists());
    }
    #[test]
    fn a_released_writer_lock_settles_only_the_absent_attempt_and_keeps_saved_history() {
        for check_history_first in [false, true] {
            let (temp, service) = setup();
            let mut first = review(&service);
            first.run_id = Uuid::new_v4().to_string();
            assert_eq!(service.start(first.clone()).unwrap().status, "pending");
            wait_saved(&service, &first.run_id);
            let mut next = review(&service);
            next.run_id = Uuid::new_v4().to_string();
            let check = || {
                service
                    .get(GetSearchInput {
                        goal_id: next.goal_id.clone(),
                        run_id: Some(next.run_id.clone()),
                    })
                    .unwrap()
                    .status
            };
            let writer =
                rusqlite::Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
            writer.execute_batch("BEGIN IMMEDIATE").unwrap();
            assert_eq!(service.start(next.clone()).unwrap().status, "unresolved");
            assert_eq!(check(), "unavailable");
            assert!(
                service
                    .return_to(
                        GOAL,
                        ReturnCommand::StopWaiting {
                            run_id: next.run_id.clone()
                        }
                    )
                    .is_err()
            );
            writer.execute_batch("ROLLBACK").unwrap();
            let history = || {
                let state = service.return_to(GOAL, ReturnCommand::Read).unwrap();
                assert_eq!(state.attempts.len(), 1);
                assert_eq!(state.attempts[0].run_id, first.run_id);
                assert_eq!(state.attempts[0].last_step, "outcome_saved");
                assert!(
                    !state.attempts[0]
                        .events
                        .iter()
                        .any(|e| e.kind == "stopped_waiting")
                );
            };
            if check_history_first {
                history();
            }
            assert_eq!(check(), "not_started");
            history();
            assert_eq!(service.start(next.clone()).unwrap().status, "not_started");
            assert_eq!(listing_fixture::test_entry_count(&next.run_id), 0);
            assert_eq!(listing_fixture::test_entry_count(&first.run_id), 1);
        }
    }

    #[test]
    fn starting_a_superseded_review_preserves_the_newer_location_decision() {
        let (_directory, service) = setup();
        let open = LocationDecision::Choice(LocationChoice::Open);
        let decision = service
            .return_to(
                GOAL,
                ReturnCommand::Decide {
                    expected: None,
                    decision: open.clone(),
                },
            )
            .unwrap()
            .checkpoint
            .unwrap();
        let Preparation::Review {
            review_id,
            goal_id,
            tool,
            fixture_input,
        } = service
            .prepare_version(
                PrepareInput {
                    preparation_id: Uuid::new_v4().to_string(),
                    goal_id: GOAL.into(),
                    location_decision: open,
                },
                Some(decision.version.clone()),
            )
            .unwrap()
        else {
            panic!("expected review")
        };
        let input = StartInput {
            review_id,
            goal_id,
            tool,
            fixture_input,
            run_id: Uuid::new_v4().to_string(),
        };
        let newer = service
            .return_to(
                GOAL,
                ReturnCommand::Decide {
                    expected: Some(decision.version),
                    decision: LocationDecision::Required(RequiredLocation {
                        required: "Bern".into(),
                    }),
                },
            )
            .unwrap()
            .checkpoint
            .unwrap();
        assert_eq!(service.start(input.clone()).unwrap().status, "not_started");
        let current = service.return_to(GOAL, ReturnCommand::Read).unwrap();
        assert_eq!(current.checkpoint, Some(newer));
        assert!(current.attempts.is_empty());
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: GOAL.into(),
                    run_id: Some(input.run_id.clone())
                })
                .unwrap()
                .status,
            "not_started"
        );
        assert_eq!(listing_fixture::test_entry_count(&input.run_id), 0);
    }

    #[test]
    fn blocked_authorization_can_be_settled_by_exact_preparation_without_replay() {
        use crate::goal_search_types::WithdrawPreparation;
        let (temp, service) = setup();
        let mut seed = review(&service);
        seed.run_id = Uuid::new_v4().to_string();
        assert_eq!(service.start(seed.clone()).unwrap().status, "pending");
        wait_saved(&service, &seed.run_id);
        let prep = Uuid::new_v4().to_string();
        let Preparation::Review {
            review_id,
            goal_id,
            tool,
            fixture_input,
        } = service
            .prepare(PrepareInput {
                preparation_id: prep.clone(),
                goal_id: GOAL.into(),
                location_decision: LocationDecision::Choice(LocationChoice::Open),
            })
            .unwrap()
        else {
            panic!("review")
        };
        let input = StartInput {
            review_id,
            goal_id,
            tool,
            fixture_input,
            run_id: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaba".into(),
        };
        let lock = rusqlite::Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        assert_eq!(service.start(input.clone()).unwrap().status, "unresolved");
        lock.execute_batch("ROLLBACK").unwrap();
        drop(lock);
        let retire = || {
            WithdrawInput::Preparation(WithdrawPreparation {
                goal_id: GOAL.into(),
                preparation_id: prep.clone(),
            })
        };
        assert_eq!(service.withdraw(retire()).unwrap().status, "withdrawn");
        assert_eq!(service.withdraw(retire()).unwrap().status, "withdrawn");
        assert_eq!(
            service
                .withdraw(WithdrawInput::Review(WithdrawReview {
                    review_id: input.review_id.clone()
                }))
                .unwrap()
                .status,
            "withdrawn"
        );
        assert_eq!(service.start(input.clone()).unwrap().status, "not_started");
        assert_eq!(listing_fixture::test_entry_count(&input.run_id), 0);
        let mut next = review(&service);
        next.run_id = input.run_id.clone();
        assert_eq!(service.start(next.clone()).unwrap().status, "conflict");
        next.run_id = Uuid::new_v4().to_string();
        assert_eq!(service.start(next.clone()).unwrap().status, "pending");
        wait_saved(&service, &next.run_id);
        assert_eq!(listing_fixture::test_entry_count(&next.run_id), 1);
    }
    #[test]
    fn cache_does_not_override_a_different_authoritative_request() {
        let (temp, service) = setup();
        let input = review(&service);
        let store = SearchStore::new(temp.path());
        store.authorize(&input).unwrap();
        assert!(store.claim(&input).unwrap());
        assert!(store.enter(&input).unwrap());
        let original = store.find_run(&input.run_id).unwrap().unwrap();
        let mut observed = original.clone();
        observed.outcome = Some(crate::goal_search_types::SearchOutcome {
            kind: "empty".into(),
            completed_at: crate::goal_search_store::now().unwrap(),
            result_count: Some(0),
            observation: None,
        });
        service
            .gate
            .lock()
            .unwrap()
            .observed
            .insert(input.run_id.clone(), observed);
        let mut changed = input.clone();
        changed.fixture_input.title = "Different internship".into();
        let db = rusqlite::Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        db.execute(
            "UPDATE search_runs SET request=?1",
            [serde_json::to_string(&changed).unwrap()],
        )
        .unwrap();
        drop(db);
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: GOAL.into(),
                    run_id: Some(input.run_id.clone())
                })
                .unwrap()
                .status,
            "conflict"
        );
        let mut malformed = changed.clone();
        malformed.tool = "unsupported".into();
        let db = rusqlite::Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        db.execute(
            "UPDATE search_runs SET request=?1",
            [serde_json::to_string(&malformed).unwrap()],
        )
        .unwrap();
        drop(db);
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: GOAL.into(),
                    run_id: Some(input.run_id.clone())
                })
                .unwrap()
                .status,
            "unavailable"
        );
        let db = rusqlite::Connection::open(temp.path().join("goal-search.sqlite3")).unwrap();
        db.execute(
            "UPDATE search_runs SET request=?1",
            [serde_json::to_string(&changed).unwrap()],
        )
        .unwrap();
        drop(db);
        service.gate.lock().unwrap().observed.clear();
        service
            .gate
            .lock()
            .unwrap()
            .active
            .insert(input.run_id.clone(), original);
        assert_eq!(
            service
                .get(GetSearchInput {
                    goal_id: GOAL.into(),
                    run_id: Some(input.run_id)
                })
                .unwrap()
                .status,
            "conflict"
        );
    }
    #[test]
    fn wire_requires_nullable_aim_and_omitted_location() {
        use crate::goal_search_types::FixtureInput;
        assert!(serde_json::from_str::<FixtureInput>(r#"{"title":"A"}"#).is_err());
        assert!(
            serde_json::from_str::<FixtureInput>(r#"{"title":"A","aim":null,"location":null}"#)
                .is_err()
        );
        assert!(serde_json::from_str::<FixtureInput>(r#"{"title":"A","aim":null}"#).is_ok());
    }
    #[test]
    fn lost_authorization_ack_is_settled_as_admitted_only_for_exact_record() {
        use crate::goal_search_types::WithdrawPreparation;
        let (temp, service) = setup();
        let preparation = Uuid::new_v4().to_string();
        let Preparation::Review {
            review_id,
            goal_id,
            tool,
            fixture_input,
        } = service
            .prepare(PrepareInput {
                preparation_id: preparation.clone(),
                goal_id: GOAL.into(),
                location_decision: LocationDecision::Choice(LocationChoice::Open),
            })
            .unwrap()
        else {
            panic!("review")
        };
        let input = StartInput {
            review_id,
            goal_id,
            tool,
            fixture_input,
            run_id: "12121212-1212-4212-8212-121212121212".into(),
        };
        let store = SearchStore::new(temp.path());
        store.authorize(&input).unwrap();
        let identity = store
            .find_bound(&input.goal_id, Some(&input.run_id))
            .unwrap()
            .unwrap()
            .1;
        {
            let mut gate = service.gate.lock().unwrap();
            gate.review = None;
            gate.preparations.insert(
                preparation.clone(),
                PreparationRecord::AdmissionUnknown(input.clone(), Some(identity)),
            );
        }
        let retire = || {
            WithdrawInput::Preparation(WithdrawPreparation {
                goal_id: GOAL.into(),
                preparation_id: preparation.clone(),
            })
        };
        assert_eq!(
            service.withdraw(retire()).unwrap().status,
            "already_admitted"
        );
        assert_eq!(service.start(input.clone()).unwrap().status, "unresolved");
        assert_eq!(listing_fixture::test_entry_count(&input.run_id), 0);
    }
}
