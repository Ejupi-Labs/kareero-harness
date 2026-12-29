use super::{SearchStore, StoreError, now};
use crate::goal_search_types::{
    FixtureInput, LocationChoice, LocationDecision, SearchRun, StartInput,
};
use crate::goals::Goal;
use crate::recorded_object::RecordedObject;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use uuid::Uuid;
#[cfg(test)]
#[path = "search_return_tests.rs"]
mod tests;

pub(super) const TABLES: &[(&str, &str)] = &[
    (
        "pending_searches",
        "CREATE TABLE pending_searches (goal_id TEXT PRIMARY KEY, checkpoint_id TEXT NOT NULL, revision INTEGER NOT NULL CHECK(revision > 0), decision TEXT NOT NULL, fixture_input TEXT NOT NULL, parent_run TEXT) WITHOUT ROWID",
    ),
    (
        "attempt_owners",
        "CREATE TABLE attempt_owners (run_id TEXT PRIMARY KEY, search_id TEXT NOT NULL, parent_run TEXT, generation TEXT NOT NULL, owner_identity TEXT NOT NULL, fenced INTEGER NOT NULL CHECK(fenced IN (0,1))) WITHOUT ROWID",
    ),
    (
        "search_history",
        "CREATE TABLE search_history (run_id TEXT NOT NULL, position INTEGER NOT NULL CHECK(position > 0), kind TEXT NOT NULL, recorded_at TEXT NOT NULL, PRIMARY KEY(run_id,position)) WITHOUT ROWID",
    ),
    (
        "search_opportunities",
        "CREATE TABLE search_opportunities (search_id TEXT NOT NULL, source_ref TEXT NOT NULL, first_run TEXT NOT NULL, PRIMARY KEY(search_id, source_ref)) WITHOUT ROWID",
    ),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Revision {
    pub checkpoint_id: String,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Checkpoint {
    pub goal_id: String,
    pub version: Revision,
    pub decision: LocationDecision,
    pub fixture_input: FixtureInput,
    pub parent_run: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub kind: String,
    pub recorded_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub legacy: bool,
    pub fixture_input: FixtureInput,
    pub last_step: &'static str,
    pub run_id: String,
    pub search_id: String,
    pub parent_run: Option<String>,
    pub fenced: bool,
    pub retry_eligible: bool,
    pub events: Vec<Event>,
}

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReturnState {
    pub goal_id: String,
    pub checkpoint: Option<Checkpoint>,
    pub attempts: Vec<Attempt>,
}

#[derive(Default)]
pub(crate) struct ReturnSnapshot {
    pub state: ReturnState,
    pub runs: Vec<SearchRun>,
    pub identity: Option<super::StoreIdentity>,
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        StoreError::from_sqlite(error)
    }
}
fn migrate(tx: &Transaction<'_>) -> Result<(), StoreError> {
    if SearchStore::validate_schema(tx)? == 1 {
        for (_, sql) in TABLES {
            tx.execute(sql, [])?;
        }
        tx.pragma_update(None, "user_version", 2)?;
    }
    Ok(())
}
pub(super) fn version(db: &Connection) -> Result<i64, StoreError> {
    Ok(db.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}
fn validate_decision(d: &LocationDecision) -> Result<(), StoreError> {
    if let LocationDecision::Required(v) = d
        && (v.required.is_empty()
            || v.required.trim() != v.required
            || v.required.chars().count() > 120
            || v.required
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')))
    {
        return Err(StoreError::Unavailable);
    }
    Ok(())
}
fn checkpoint(db: &Connection, goal: &str) -> Result<Option<Checkpoint>, StoreError> {
    let row=db.query_row(
        "SELECT checkpoint_id, revision, decision, fixture_input, parent_run FROM pending_searches WHERE goal_id=?1",
        [goal],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?)),
    ).optional()?;
    row.map(|(checkpoint_id, revision, json, scope, parent_run)| {
        crate::goals::validate_id(&checkpoint_id).map_err(|_| StoreError::Unavailable)?;
        if revision <= 0
            || parent_run
                .as_deref()
                .is_some_and(|p| crate::goals::validate_id(p).is_err())
        {
            return Err(StoreError::Unavailable);
        }
        let decision = serde_json::from_str(&json).map_err(|_| StoreError::Unavailable)?;
        validate_decision(&decision)?;
        let fixture_input: FixtureInput =
            serde_json::from_str(&scope).map_err(|_| StoreError::Unavailable)?;
        let normalized = crate::goals::normalize_input(crate::goals::CreateGoalInput {
            id: goal.into(),
            title: fixture_input.title.clone(),
            aim: fixture_input.aim.clone(),
        })
        .map_err(|_| StoreError::Unavailable)?;
        if fixture_input.title != normalized.title
            || fixture_input.aim != normalized.aim
            || fixture_input.location.as_deref() != location(&decision)
        {
            return Err(StoreError::Unavailable);
        }
        Ok(Checkpoint {
            fixture_input,
            goal_id: goal.into(),
            version: Revision {
                checkpoint_id,
                revision,
            },
            decision,
            parent_run,
        })
    })
    .transpose()
}
fn retryable(db: &Connection, goal: &str, run: &str) -> Result<bool, StoreError> {
    // A legacy run has no positively joined owner generation or retry relationship.
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM search_runs r JOIN attempt_owners a ON a.run_id=r.run_id WHERE r.goal_id=?1 AND r.run_id=?2 AND ((a.fenced=1 AND r.outcome IS NULL) OR (r.phase='outcome_saved' AND json_extract(r.outcome,'$.kind')='failed')) AND NOT EXISTS(SELECT 1 FROM attempt_owners child WHERE child.parent_run=r.run_id))",params![goal,run],|r|r.get(0))?)
}
pub(super) fn event(db: &Connection, run: &str, kind: &str) -> Result<(), StoreError> {
    db.execute("INSERT INTO search_history(run_id,position,kind,recorded_at) SELECT ?1, COALESCE(MAX(position),0)+1, ?2, ?3 FROM search_history WHERE run_id=?1 HAVING NOT EXISTS(SELECT 1 FROM search_history WHERE run_id=?1 AND kind=?2)",params![run,kind,now()?])?;
    Ok(())
}

pub struct WorkerOwner {
    _file: File,
    identity: String,
    pub(super) generation: String,
}
impl WorkerOwner {
    pub fn generation(&self) -> &str {
        &self.generation
    }
}

pub(super) fn live_for_dispatch(db: &Connection, run: &str) -> Result<bool, StoreError> {
    if version(db)? == 1 {
        return Ok(true);
    }
    Ok(!db.query_row(
        "SELECT EXISTS(SELECT 1 FROM attempt_owners WHERE run_id=?1 AND fenced=1)",
        [run],
        |r| r.get::<_, bool>(0),
    )?)
}
pub(super) fn tracked_event(db: &Connection, run: &str, kind: &str) -> Result<(), StoreError> {
    if version(db)? == 2
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM attempt_owners WHERE run_id=?1)",
            [run],
            |r| r.get::<_, bool>(0),
        )?
    {
        event(db, run, kind)?;
    }
    Ok(())
}

impl SearchStore {
    pub fn bound_checkpoint(
        &self,
        goal: &str,
    ) -> Result<Option<(Checkpoint, super::StoreIdentity)>, StoreError> {
        let Some(db) = self.open(false)? else {
            return Ok(None);
        };
        if version(&db)? != 2 {
            return Ok(None);
        }
        let current = checkpoint(&db, goal)?;
        let witness = db.binding.witness().map_err(|_| StoreError::Unavailable)?;
        Ok(current.map(|c| (c, witness)))
    }
    #[cfg(test)]
    pub fn return_state(&self, goal: &str) -> Result<ReturnState, StoreError> {
        self.return_snapshot(goal).map(|snapshot| snapshot.state)
    }
    pub(crate) fn return_snapshot(&self, goal: &str) -> Result<ReturnSnapshot, StoreError> {
        let Some(mut db) = self.open(false)? else {
            return Ok(ReturnSnapshot {
                state: ReturnState {
                    goal_id: goal.into(),
                    ..Default::default()
                },
                ..Default::default()
            });
        };
        let tx = db.transaction()?;
        let has_return_tables = version(&tx)? == 2;
        let checkpoint = if has_return_tables {
            checkpoint(&tx, goal)?
        } else {
            None
        };
        let list = if has_return_tables {
            "SELECT r.run_id,a.search_id,a.parent_run,COALESCE(a.fenced,0)
             FROM search_runs r LEFT JOIN attempt_owners a ON a.run_id=r.run_id
             WHERE r.goal_id=?1 ORDER BY r.sequence"
        } else {
            "SELECT run_id,NULL,NULL,0 FROM search_runs WHERE goal_id=?1 ORDER BY sequence"
        };
        let mut history = tx.prepare(list)?;
        let rows = history.query_map([goal], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, bool>(3)?,
            ))
        })?;
        let mut attempts = Vec::new();
        let mut runs = Vec::new();
        for row in rows {
            let (run_id, search_id, parent_run, fenced) = row?;
            let run = Self::stored_run(&tx, goal, Some(&run_id))?.ok_or(StoreError::Unavailable)?;
            let last_step = if run.outcome.is_some() {
                "outcome_saved"
            } else if run.connector_entered_at.is_some() {
                "connector_entered"
            } else if run.phase == "dispatch_claimed" {
                "dispatch_claimed"
            } else {
                "authorized"
            };
            let legacy = search_id.is_none();
            let events = if legacy {
                Vec::new()
            } else {
                let mut query = tx.prepare(
                    "SELECT kind,recorded_at FROM search_history WHERE run_id=?1 ORDER BY position",
                )?;
                query
                    .query_map([&run_id], |r| {
                        Ok(Event {
                            kind: r.get(0)?,
                            recorded_at: r.get(1)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?
            };
            attempts.push(Attempt {
                legacy,
                fixture_input: run.fixture_input.clone(),
                last_step,
                retry_eligible: !legacy && retryable(&tx, goal, &run_id)?,
                search_id: search_id.unwrap_or_else(|| run_id.clone()),
                run_id,
                parent_run,
                fenced,
                events,
            });
            runs.push(run);
        }
        drop(history);
        tx.commit()?;
        db.recheck()?;
        let witness = db.binding.witness().map_err(|_| StoreError::Unavailable)?;
        Ok(ReturnSnapshot {
            state: ReturnState {
                goal_id: goal.into(),
                checkpoint,
                attempts,
            },
            runs,
            identity: Some(witness),
        })
    }

    pub fn change_decision(
        &self,
        saved_goal: &Goal,
        expected: Option<&Revision>,
        decision: &LocationDecision,
        parent: Option<&str>,
    ) -> Result<Checkpoint, StoreError> {
        validate_decision(decision)?;
        let goal = saved_goal.id.as_str();
        let fixture_input = FixtureInput {
            title: saved_goal.title.clone(),
            aim: saved_goal.aim.clone(),
            location: location(decision).map(str::to_owned),
        };
        let mut db = self
            .open_inner(true, expected.is_none() && parent.is_none(), None)?
            .ok_or(StoreError::Unavailable)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migrate(&tx)?;
        let current = checkpoint(&tx, goal)?;
        if current.as_ref().map(|c| &c.version) != expected
            || current.as_ref().is_some_and(|c| {
                c.parent_run.as_deref() != parent
                    || c.fixture_input.title != fixture_input.title
                    || c.fixture_input.aim != fixture_input.aim
            })
        {
            return Err(StoreError::Unavailable);
        }
        if let Some(run) = parent {
            if !retryable(&tx, goal, run)? {
                return Err(StoreError::Unavailable);
            }
            let json: String = tx.query_row(
                "SELECT request FROM search_runs WHERE goal_id=?1 AND run_id=?2",
                params![goal, run],
                |r| r.get(0),
            )?;
            let input: StartInput =
                serde_json::from_str(&json).map_err(|_| StoreError::Unavailable)?;
            if decision != &decision_for(&input) || input.fixture_input != fixture_input {
                return Err(StoreError::Unavailable);
            }
        }
        let revision = match current {
            Some(c) => Revision {
                checkpoint_id: c.version.checkpoint_id,
                revision: c
                    .version
                    .revision
                    .checked_add(1)
                    .ok_or(StoreError::Unavailable)?,
            },
            None => Revision {
                checkpoint_id: Uuid::new_v4().to_string(),
                revision: 1,
            },
        };
        let json = serde_json::to_string(decision).map_err(|_| StoreError::Unavailable)?;
        let scope = serde_json::to_string(&fixture_input).map_err(|_| StoreError::Unavailable)?;
        tx.execute("INSERT INTO pending_searches(goal_id,checkpoint_id,revision,decision,fixture_input,parent_run)
                    VALUES (?1,?2,?3,?4,?5,?6) ON CONFLICT(goal_id) DO UPDATE
                    SET revision=excluded.revision, decision=excluded.decision, fixture_input=excluded.fixture_input",
                    params![goal,revision.checkpoint_id,revision.revision,json,scope,parent])?;
        tx.commit()?;
        db.recheck()?;
        Ok(Checkpoint {
            fixture_input,
            goal_id: goal.into(),
            version: revision,
            decision: decision.clone(),
            parent_run: parent.map(str::to_owned),
        })
    }
    pub fn discard(&self, goal: &str, v: &Revision) -> Result<(), StoreError> {
        // Stale/discard on an absent store is an unavailable operation and creates nothing.
        let Some((current, witness)) = self.bound_checkpoint(goal)? else {
            return Err(StoreError::Unavailable);
        };
        if &current.version != v {
            return Err(StoreError::Unavailable);
        }
        let mut db = self
            .open_inner(true, false, Some(witness))?
            .ok_or(StoreError::Unavailable)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute(
            "DELETE FROM pending_searches WHERE goal_id=?1 AND checkpoint_id=?2 AND revision=?3",
            params![goal, v.checkpoint_id, v.revision],
        )? != 1
        {
            return Err(StoreError::Unavailable);
        }
        tx.commit()?;
        db.recheck()
    }

    fn owner_path(&self, run: &str) -> Result<String, StoreError> {
        crate::goals::validate_id(run).map_err(|_| StoreError::Unavailable)?;
        if !crate::store_file::directory_exists(&self.directory)
            .map_err(|_| StoreError::Unavailable)?
        {
            return Err(StoreError::Unavailable);
        }
        Ok(format!("search-worker-{run}.lock"))
    }
    fn create_owner(&self, run: &str) -> Result<WorkerOwner, StoreError> {
        let name = self.owner_path(run)?;
        let path = self.directory.join(&name);
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path).map_err(|_| StoreError::Unavailable)?;
        file.try_lock().map_err(|_| StoreError::Unavailable)?;
        let generation = Uuid::new_v4().to_string();
        file.write_all(generation.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|_| StoreError::Unavailable)?;
        let binding = crate::store_file::StoreFile::bind(&self.directory, &name, true)
            .map_err(|_| StoreError::Unavailable)?;
        if !binding
            .matches_handle(&file)
            .map_err(|_| StoreError::Unavailable)?
        {
            return Err(StoreError::Unavailable);
        }
        let identity =
            serde_json::to_string(&binding.witness().map_err(|_| StoreError::Unavailable)?)
                .map_err(|_| StoreError::Unavailable)?;
        Ok(WorkerOwner {
            _file: file,
            identity,
            generation,
        })
    }
    #[cfg(test)]
    pub fn admit(
        &self,
        input: &StartInput,
        review: Option<&Checkpoint>,
    ) -> Result<WorkerOwner, StoreError> {
        let expected = match review {
            Some(_) => self.bound_checkpoint(&input.goal_id)?.map(|(_, w)| w),
            None => None,
        };
        self.admit_tracked(input, review, expected).0
    }
    pub fn admit_tracked(
        &self,
        input: &StartInput,
        review: Option<&Checkpoint>,
        expected: Option<super::StoreIdentity>,
    ) -> (
        Result<WorkerOwner, StoreError>,
        Option<super::StoreIdentity>,
    ) {
        let mut db = match self.open_inner(true, review.is_none(), expected) {
            Ok(Some(db)) => db,
            Ok(None) => return (Err(StoreError::Unavailable), None),
            Err(error) => return (Err(error), None),
        };
        let Ok(identity) = db.binding.witness() else {
            return (Err(StoreError::Unavailable), None);
        };
        (self.admit_on(&mut db, input, review), Some(identity))
    }
    fn admit_on(
        &self,
        db: &mut super::BoundDb,
        input: &StartInput,
        review: Option<&Checkpoint>,
    ) -> Result<WorkerOwner, StoreError> {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migrate(&tx)?;
        let pending = checkpoint(&tx, &input.goal_id)?;
        if pending.as_ref() != review
            || review.is_some_and(|c| {
                c.decision != decision_for(input) || c.fixture_input != input.fixture_input
            })
        {
            return Err(StoreError::Unavailable);
        }
        let parent = review.and_then(|c| c.parent_run.as_deref());
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM search_runs r LEFT JOIN attempt_owners a ON a.run_id=r.run_id WHERE goal_id=?1 AND outcome IS NULL AND (a.fenced IS NULL OR a.fenced=0))",[&input.goal_id],|r|r.get::<_,bool>(0))? { return Err(StoreError::Unavailable); }
        let search_id = if let Some(run) = parent {
            if !retryable(&tx, &input.goal_id, run)? {
                return Err(StoreError::Unavailable);
            }
            tx.query_row(
                "SELECT search_id FROM attempt_owners WHERE run_id=?1",
                [run],
                |r| r.get::<_, String>(0),
            )?
        } else {
            review
                .map(|c| c.version.checkpoint_id.clone())
                .unwrap_or_else(|| input.run_id.clone())
        };
        let owner = self.create_owner(&input.run_id)?;
        let request = serde_json::to_string(input).map_err(|_| StoreError::Unavailable)?;
        tx.execute("INSERT INTO search_runs(run_id,goal_id,review_id,request,authorized_at,phase) VALUES (?1,?2,?3,?4,?5,'authorized')",params![input.run_id,input.goal_id,input.review_id,request,now()?])?;
        tx.execute("INSERT INTO attempt_owners(run_id,search_id,parent_run,generation,owner_identity,fenced) VALUES (?1,?2,?3,?4,?5,0)",params![input.run_id,search_id,parent,owner.generation,owner.identity])?;
        tx.execute(
            "DELETE FROM pending_searches WHERE goal_id=?1",
            [&input.goal_id],
        )?;
        event(&tx, &input.run_id, "authorized")?;
        tx.commit()?;
        db.recheck()?;
        Ok(owner)
    }
    pub fn stop_waiting(&self, goal: &str, run: &str) -> Result<(), StoreError> {
        let (_, witness) = self
            .find_bound(goal, Some(run))?
            .ok_or(StoreError::Unavailable)?;
        let mut db = self
            .open_inner(true, false, Some(witness))?
            .ok_or(StoreError::Unavailable)?;
        if db.binding.witness().map_err(|_| StoreError::Unavailable)? != witness {
            return Err(StoreError::Unavailable);
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let matched: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM search_runs r JOIN attempt_owners a ON r.run_id=a.run_id
                           WHERE r.run_id=?1 AND r.goal_id=?2)",
            params![run, goal],
            |r| r.get(0),
        )?;
        if matched {
            event(&tx, run, "stopped_waiting")?;
        }
        tx.commit()?;
        db.recheck()
    }
    pub fn reconcile(&self, run: &SearchRun) -> Result<(), StoreError> {
        let Some(db) = self.open(false)? else {
            return Ok(());
        };
        if version(&db)? != 2 || run.outcome.is_some() {
            return Ok(());
        }
        let generation:Option<(String,String)>=db.query_row("SELECT a.generation,a.owner_identity FROM attempt_owners a JOIN search_runs r ON r.run_id=a.run_id WHERE a.run_id=?1 AND r.goal_id=?2 AND a.fenced=0 AND r.outcome IS NULL",params![run.run_id,run.goal_id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
        let expected = db.binding.witness().map_err(|_| StoreError::Unavailable)?;
        drop(db);
        let Some((generation, identity)) = generation else {
            return Ok(());
        };
        let name = self.owner_path(&run.run_id)?;
        let binding = crate::store_file::StoreFile::bind(&self.directory, &name, true)
            .map_err(|_| StoreError::Unavailable)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.custom_flags(
                windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
            );
        }
        let mut file = options
            .open(self.directory.join(name))
            .map_err(|_| StoreError::Unavailable)?;
        // The record only names the lock file. The lock below still decides whether
        // its worker is alive.
        let recorded: super::StoreIdentity =
            serde_json::from_str(&identity).map_err(|_| StoreError::Unavailable)?;
        if !binding
            .matches_handle(&file)
            .map_err(|_| StoreError::Unavailable)?
            || !recorded.is_same_object(&binding.witness().map_err(|_| StoreError::Unavailable)?)
        {
            return Err(StoreError::Unavailable);
        }
        match file.try_lock() {
            Ok(()) => (),
            Err(std::fs::TryLockError::WouldBlock) => return Ok(()),
            Err(_) => return Err(StoreError::Unavailable),
        }
        let mut token = Vec::new();
        (&mut file)
            .take(37)
            .read_to_end(&mut token)
            .map_err(|_| StoreError::Unavailable)?;
        binding.recheck().map_err(|_| StoreError::Unavailable)?;
        if token != generation.as_bytes() {
            return Err(StoreError::Unavailable);
        }
        let mut db = self
            .open_inner(true, false, Some(expected))?
            .ok_or(StoreError::Unavailable)?;
        if db.binding.witness().map_err(|_| StoreError::Unavailable)? != expected {
            return Err(StoreError::Unavailable);
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed=tx.execute("UPDATE attempt_owners SET fenced=1 WHERE run_id=?1 AND generation=?2 AND fenced=0 AND EXISTS(SELECT 1 FROM search_runs WHERE run_id=?1 AND goal_id=?3 AND review_id=?4 AND outcome IS NULL)",params![run.run_id,generation,run.goal_id,run.review_id])?;
        if changed == 1 {
            event(&tx, &run.run_id, "interrupted")?;
        }
        binding.recheck().map_err(|_| StoreError::Unavailable)?;
        tx.commit()?;
        db.recheck()
    }
}
fn decision_for(input: &StartInput) -> LocationDecision {
    match &input.fixture_input.location {
        None => LocationDecision::Choice(LocationChoice::Open),
        Some(city) => LocationDecision::Required(crate::goal_search_types::RequiredLocation {
            required: city.clone(),
        }),
    }
}
fn location(decision: &LocationDecision) -> Option<&str> {
    match decision {
        LocationDecision::Required(city) => Some(city.required.as_str()),
        LocationDecision::Choice(_) => None,
    }
}
