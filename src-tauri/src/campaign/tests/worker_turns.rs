//! The one loop of a worker, through the terminal's gate and a stand-in for the
//! device gate of Windows, beside damaged records and unreadable stores.
use super::*;
use crate::campaign::worker::{Gate, Pace, Refused, Steps};
use crate::campaign::worker_report::{self, Report};
use crate::profile_fact_store::ProfileFactStore;
use crate::profile_facts::{ConfirmationInput, ConfirmationResult};
use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;

/// Answers what a test tells it to, then admits every step.
#[derive(Default)]
struct DeviceGate {
    answers: RefCell<VecDeque<Option<Refused>>>,
    asked: Cell<usize>,
}

impl DeviceGate {
    fn answering(answers: impl IntoIterator<Item = Option<Refused>>) -> Self {
        Self {
            answers: RefCell::new(answers.into_iter().collect()),
            asked: Cell::new(0),
        }
    }
}

impl Gate for DeviceGate {
    fn admit<T>(&self, step: impl FnOnce() -> T) -> std::result::Result<T, Refused> {
        self.asked.set(self.asked.get() + 1);
        match self.answers.borrow_mut().pop_front().flatten() {
            Some(refused) => Err(refused),
            None => Ok(step()),
        }
    }
}

#[derive(Default)]
struct Seen {
    reads: RefCell<Vec<String>>,
    searches: RefCell<Vec<Uuid>>,
    mail_turns: Cell<usize>,
}

struct Profile {
    directory: tempfile::TempDir,
    matching: MatchingPlan,
}

impl Profile {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let fact = ProfileFactStore::new(directory.path())
            .confirm(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: None,
                expected_revision: None,
                kind: "employment".into(),
                contribution: "Confirmed skill: baking".into(),
                source: "Synthetic experience".into(),
            })
            .unwrap();
        let ConfirmationResult::Committed { current_fact, .. } = fact else {
            panic!("failed to save synthetic fact")
        };
        let matching = serde_json::from_value(json!({
            "criteria":[{"key":"hours","label":"Weekly hours","mode":"required","rule":{"kind":"offer",
                "accepted":"20 hours","values":{"kind":"number","unit":"hours","rangeSeparator":" to "},
                "phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}]}}],
            "selectedFacts":[{"id":current_fact.id,"revision":current_fact.revision}],
            "unknownEvidence":"ask","coverage":{
                "headings":["Requirements"],"obligationMarkers":["must"],
                "contextSentences":[],"noRequirementsSentences":["None"]
            }
        }))
        .unwrap();
        Self {
            directory,
            matching,
        }
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    /// A goal with a plan whose search is due, beside one saved result which the
    /// person approved for the background and which still needs its page.
    fn goal(&self, job: u32, next_due: i64) -> (Uuid, Uuid) {
        let root = self.root();
        let goal = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic goal".into(),
                aim: None,
            })
            .unwrap();
        let campaign = Uuid::new_v4();
        let operation = Uuid::new_v4();
        let plan = Plan {
            goal_id: goal,
            connection_id: Uuid::new_v4(),
            connection_generation: Uuid::new_v4(),
            query: "synthetic".into(),
            allowed_domains: vec!["boards.greenhouse.io".into()],
            max_candidates: 1,
            interval_minutes: 60,
            max_runs: 2,
            expires_at: 100_000,
            matching: Some(self.matching.clone()),
            search_budget: None,
            source_policy: None,
        };
        let evidence = Evidence {
            leads: vec![Lead {
                title: format!("Synthetic job {job}"),
                source_url: format!("https://boards.greenhouse.io/example/jobs/{job}"),
            }],
            discovery_diagnostic: Some(ResponseDiagnostic {
                provider_status: diagnostics::ProviderStatus::Completed,
                envelope_state: Some(diagnostics::EnvelopeState::Consistent),
                ..Default::default()
            }),
            ..Default::default()
        };
        let db = open(root, true).unwrap().unwrap();
        db.execute(
            "INSERT INTO campaigns VALUES(?1,1,?2,?3,1)",
            params![campaign.to_string(), wire(&plan).unwrap(), next_due],
        )
        .unwrap();
        db.execute(
            "INSERT INTO attempts VALUES(?1,?2,1,1,1,'completed',?3)",
            params![
                operation.to_string(),
                campaign.to_string(),
                wire(&evidence).unwrap()
            ],
        )
        .unwrap();
        drop(db);
        let scope = advance::Occurrence {
            version: 1,
            campaign_id: campaign,
            expected_revision: 1,
            operation_id: operation,
        };
        let review = advance::inspect(root, goal, scope, 10, true).unwrap();
        advance::approve(root, goal, scope, review["reviewDigest"].as_str().unwrap()).unwrap();
        control(root, goal, campaign, 0, "enable_background");
        (goal, campaign)
    }

    fn change(&self, sql: &str, campaign: Uuid) {
        let db = Connection::open(self.root().join(FILE)).unwrap();
        assert!(db.execute(sql, [campaign.to_string()]).unwrap() > 0);
    }

    fn report(&self) -> Report {
        worker_report::read(self.root()).unwrap()
    }

    /// The worker until it has made `turns` mail turns, with the clock at `at`.
    fn run(&self, gate: &impl Gate, pace: Pace, at: i64, turns: usize, seen: &Seen) -> Result<()> {
        self.run_reading(gate, pace, at, turns, seen, || ())
    }

    /// The same, with something which happens while a page is being read.
    fn run_reading(
        &self,
        gate: &impl Gate,
        pace: Pace,
        at: i64,
        turns: usize,
        seen: &Seen,
        during_read: impl Fn(),
    ) -> Result<()> {
        let root = self.root();
        let finished = tokio::sync::Notify::new();
        let steps = Steps {
            clock: || at,
            check_binding: accept,
            discover: |work: Discovery| {
                seen.searches.borrow_mut().push(work.plan.goal_id);
                std::future::ready(completed(Vec::new()))
            },
            reader: |request: verify::RouteRequest| {
                let verify::RouteRequest::Greenhouse(request) = request else {
                    panic!("unexpected route")
                };
                seen.reads.borrow_mut().push(request.source_url.clone());
                during_read();
                std::future::ready(verify::RouteOutcome::Greenhouse(posting(
                    request.source_url,
                )))
            },
            mail: || {
                seen.mail_turns.set(seen.mail_turns.get() + 1);
                if seen.mail_turns.get() == turns {
                    finished.notify_one();
                }
                std::future::ready(Ok(json!({"status":"idle"})))
            },
        };
        tauri::async_runtime::block_on(async {
            let stop = async {
                finished.notified().await;
                Ok(())
            };
            tokio::time::timeout(
                Duration::from_secs(20),
                worker::work(root, gate, pace, stop, &steps),
            )
            .await
            .expect("the worker did not stop")
        })
    }
}

const AT_ONCE: Pace = Pace {
    cadence: Duration::ZERO,
    minute: Duration::ZERO,
};

fn control(root: &Path, goal: Uuid, campaign: Uuid, revision: i64, action: &str) {
    let input = serde_json::from_value(json!({"version":1,"requestId":Uuid::new_v4(),
        "campaignId":campaign,"goalId":goal,"expectedRevision":1,
        "expectedControlRevision":revision,"action":action}))
    .unwrap();
    worker::change(root, input, 10).unwrap();
}

fn posting(source_url: String) -> VerifyOutcome {
    let job = source_url.rsplit('/').next().unwrap().to_owned();
    VerifyOutcome::Verified(Box::new(PostingObservation {
        api_url: format!("https://boards-api.greenhouse.io/v1/boards/example/jobs/{job}"),
        source_url,
        tenant: "example".into(),
        posting_id: job,
        title: "Synthetic job".into(),
        company_name: None,
        location: Some("Synthetic market".into()),
        content: "<p>Weekly hours: 18 to 22 hours</p><h2>Requirements</h2><p>None</p>".into(),
        response_sha256: "d".repeat(64),
        contact_hints: Vec::new(),
        reported_posting_url: None,
    }))
}

fn assessed(root: &Path, campaign: Uuid) -> i64 {
    Connection::open(root.join(FILE))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM (SELECT CASE WHEN json_valid(receipt) THEN receipt END AS receipt
             FROM requests) WHERE json_extract(receipt,'$.kind')='vacancy_assessment'
             AND json_extract(receipt,'$.assessment.binding.campaignId')=?1",
            [campaign.to_string()],
            |row| row.get(0),
        )
        .unwrap()
}

fn format(root: &Path) -> (i64, Vec<String>) {
    let db = Connection::open(root.join(FILE)).unwrap();
    let version = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    let tables = db
        .prepare("SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY sql")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    (version, tables)
}

const DAMAGE: [(&str, &str); 6] = [
    (
        "a plan which is not JSON",
        "UPDATE campaigns SET plan='{' WHERE id=?1",
    ),
    (
        "a plan with an unknown field",
        "UPDATE campaigns SET plan=json_set(plan,'$.unknown',1) WHERE id=?1",
    ),
    (
        "a damaged search result",
        "UPDATE attempts SET evidence='{' WHERE campaign=?1",
    ),
    (
        "a changed search result",
        "UPDATE attempts SET evidence=json_set(evidence,'$.leads[0].title','Changed') WHERE campaign=?1",
    ),
    (
        "a damaged earlier run",
        "INSERT INTO attempts VALUES('00000000-0000-4000-8000-000000000001',?1,1,8,8,'uncertain','{')",
    ),
    (
        "a saved record which is not JSON",
        "INSERT INTO requests VALUES('unreadable:' || ?1,'digest','{')",
    ),
];

#[test]
fn a_damaged_record_of_one_goal_leaves_the_other_goal_its_page_assessment_search_and_mail() {
    for (case, damage) in DAMAGE {
        for device in [false, true] {
            let profile = Profile::new();
            let (damaged_goal, damaged) = profile.goal(1, 5);
            let (goal, campaign) = profile.goal(2, 6);
            profile.change(damage, damaged);
            let before = format(profile.root());
            let seen = Seen::default();
            let ran = if device {
                // Busy once and once unable to read the device files, then open.
                let gate = DeviceGate::answering([
                    None,
                    Some(Refused::Busy),
                    None,
                    Some(Refused::Unreadable),
                ]);
                profile.run(&gate, AT_ONCE, 20, 6, &seen)
            } else {
                profile.run(&DeviceGate::default(), AT_ONCE, 20, 6, &seen)
            };
            ran.unwrap();
            let own = "https://boards.greenhouse.io/example/jobs/2";
            assert_eq!(
                seen.reads.borrow().iter().filter(|url| *url == own).count(),
                1,
                "{case}"
            );
            assert_eq!(assessed(profile.root(), campaign), 1, "{case}");
            assert_eq!(
                seen.searches
                    .borrow()
                    .iter()
                    .filter(|id| **id == goal)
                    .count(),
                1,
                "{case}"
            );
            assert_eq!(seen.mail_turns.get(), 6, "{case}");
            let holds = profile.report().holds;
            assert!(
                holds
                    .iter()
                    .all(|hold| hold.subject.campaign == damaged.to_string() && hold.failures == 1),
                "{case}"
            );
            if case == "a damaged search result" {
                assert!(
                    holds.iter().any(|hold| hold.subject.operation.is_some()),
                    "{case}"
                );
            }
            if case.starts_with("a plan") || case == "a damaged earlier run" {
                assert!(!seen.searches.borrow().contains(&damaged_goal), "{case}");
                assert!(!holds.is_empty(), "{case}");
            }
            // An earlier version opens the same tables of the same version.
            assert_eq!(format(profile.root()), before, "{case}");
        }
    }
}

#[test]
fn a_held_record_waits_for_its_delay_also_after_a_restart_and_a_change_releases_it() {
    let profile = Profile::new();
    let (goal, campaign) = profile.goal(1, 5);
    profile.change(
        "UPDATE campaigns SET plan=json_set(plan,'$.unknown',1) WHERE id=?1",
        campaign,
    );
    let failures = |at| {
        let seen = Seen::default();
        profile
            .run(&DeviceGate::default(), AT_ONCE, at, 3, &seen)
            .unwrap();
        assert!(seen.searches.borrow().is_empty());
        let holds = profile.report().holds;
        let search = holds.iter().find(|hold| hold.subject.operation.is_none());
        search.map(|hold| (hold.failures, hold.at, hold.until))
    };
    assert_eq!(failures(100), Some((1, 100, 160)));
    // A new worker keeps the count and the delay.
    assert_eq!(failures(159), Some((1, 100, 160)));
    assert_eq!(failures(160), Some((2, 160, 280)));
    // The clock was corrected to a time before the hold.
    assert_eq!(failures(150), Some((3, 150, 390)));
    control(profile.root(), goal, campaign, 1, "pause");
    control(profile.root(), goal, campaign, 2, "resume");
    assert_eq!(failures(151), Some((1, 151, 211)));
    // A success ends the hold.
    profile.change(
        "UPDATE campaigns SET plan=json_remove(plan,'$.unknown') WHERE id=?1",
        campaign,
    );
    let seen = Seen::default();
    profile
        .run(&DeviceGate::default(), AT_ONCE, 300, 4, &seen)
        .unwrap();
    assert_eq!(*seen.searches.borrow(), vec![goal]);
    assert!(profile.report().holds.is_empty());
}

#[test]
fn an_unreadable_shared_store_holds_no_record_and_ends_the_worker_at_the_eighth_turn() {
    for (file, store) in [
        ("goals.sqlite3", "goals"),
        ("career-profile.sqlite3", "profile_facts"),
        (FILE, "searches"),
    ] {
        let profile = Profile::new();
        profile.goal(1, 5);
        let path = profile.root().join(file);
        let sound = fs::read(&path).unwrap();
        fs::write(&path, vec![b'x'; sound.len()]).unwrap();
        let seen = Seen::default();
        let gate = DeviceGate::default();
        assert_eq!(
            profile.run(&gate, AT_ONCE, 20, 1, &seen),
            Err(Error::StoreUnavailable),
            "{store}"
        );
        // Each turn looks at the gate once while waiting and once before it begins.
        assert_eq!(gate.asked.get(), 16, "{store}");
        let report = profile.report();
        assert_eq!(report.ended.unwrap().reason, store);
        assert!(report.holds.is_empty(), "{store}");
        assert!(seen.searches.borrow().is_empty() && seen.mail_turns.get() == 0);
    }
}

#[test]
fn seven_unreadable_turns_do_not_end_the_worker_and_a_start_drops_the_earlier_reason() {
    let profile = Profile::new();
    let (goal, _) = profile.goal(1, 5);
    let path = profile.root().join("goals.sqlite3");
    let sound = fs::read(&path).unwrap();
    fs::write(&path, vec![b'x'; sound.len()]).unwrap();
    let seen = Seen::default();
    assert!(
        profile
            .run(&DeviceGate::default(), AT_ONCE, 20, 1, &seen)
            .is_err()
    );
    /// Repairs the file before the eighth turn begins.
    struct Repair(DeviceGate, PathBuf, Vec<u8>);
    impl Gate for Repair {
        fn admit<T>(&self, step: impl FnOnce() -> T) -> std::result::Result<T, Refused> {
            if self.0.asked.get() == 14 {
                fs::write(&self.1, &self.2).unwrap();
            }
            self.0.admit(step)
        }
    }
    let gate = Repair(DeviceGate::default(), path, sound);
    profile.run(&gate, AT_ONCE, 30, 3, &seen).unwrap();
    assert!(seen.searches.borrow().contains(&goal));
    let report = profile.report();
    assert_eq!(report.ended.unwrap().reason, "stopped");
    assert!(report.store.is_none());
}

#[test]
fn the_gate_is_looked_at_during_a_long_wait() {
    let profile = Profile::new();
    profile.goal(1, 5);
    let gate = DeviceGate::answering([
        None,
        Some(Refused::Unreadable),
        None,
        None,
        Some(Refused::Stopped),
    ]);
    let seen = Seen::default();
    let pace = Pace {
        cadence: Duration::from_millis(1),
        minute: Duration::from_secs(3600),
    };
    profile.run(&gate, pace, 20, 1, &seen).unwrap();
    assert_eq!(profile.report().ended.unwrap().reason, "gate_closed");
    assert!(seen.searches.borrow().is_empty() && seen.reads.borrow().is_empty());
}

#[test]
fn a_request_to_stop_which_cannot_be_heard_ends_the_worker() {
    let dir = tempfile::tempdir().unwrap();
    let steps = Steps {
        clock: || 5,
        check_binding: accept,
        discover: |_: Discovery| std::future::ready(DiscoveryResult::Uncertain),
        reader: |_: verify::RouteRequest| async { panic!("no read") },
        mail: || std::future::ready(Ok(json!({}))),
    };
    let stop = std::future::ready(Err(io::Error::other("synthetic")));
    let ended = tauri::async_runtime::block_on(worker::work(
        dir.path(),
        &DeviceGate::default(),
        AT_ONCE,
        stop,
        &steps,
    ));
    assert_eq!(ended, Err(Error::StoreUnavailable));
    let report = worker_report::read(dir.path()).unwrap();
    assert_eq!(report.ended.unwrap().reason, "stop_listener");
}

#[test]
fn an_answer_which_cannot_be_saved_at_once_is_saved_at_a_later_try() {
    let profile = Profile::new();
    let (_, campaign) = profile.goal(1, 5);
    let root = profile.root();
    let claimed = claim(root, 20, worker::Mode::Manual).unwrap().unwrap();
    let id = claimed.id;
    let (locked, wait) = std::sync::mpsc::channel();
    let path = root.join(FILE);
    let other = std::thread::spawn(move || {
        let db = Connection::open(path).unwrap();
        db.execute_batch("BEGIN EXCLUSIVE").unwrap();
        locked.send(()).unwrap();
        // Longer than one save waits for another.
        std::thread::sleep(Duration::from_millis(2600));
        db.execute_batch("COMMIT").unwrap();
    });
    wait.recv().unwrap();
    let receipt = tauri::async_runtime::block_on(keep_answer(root, claimed, completed(Vec::new())));
    other.join().unwrap();
    assert_eq!(receipt.unwrap()["status"], "completed");
    let db = open(root, false).unwrap().unwrap();
    let saved: (i64, String) = db
        .query_row(
            "SELECT used,(SELECT status FROM attempts WHERE id=?2) FROM campaigns WHERE id=?1",
            params![campaign.to_string(), id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(saved, (2, "completed".into()));
}

/// Overwrite the page on which a table of the searches begins, and no other.
fn damage_table(root: &Path, table: &str) {
    let db = Connection::open(root.join(FILE)).unwrap();
    let page: u32 = db
        .query_row(
            "SELECT rootpage FROM sqlite_schema WHERE name=?1",
            [table],
            |row| row.get(0),
        )
        .unwrap();
    let size: u32 = db
        .pragma_query_value(None, "page_size", |row| row.get(0))
        .unwrap();
    drop(db);
    let mut bytes = fs::read(root.join(FILE)).unwrap();
    let (page, size) = (page as usize, size as usize);
    bytes[(page - 1) * size..page * size].fill(b'x');
    fs::write(root.join(FILE), bytes).unwrap();
}

fn overwrite(path: &Path) {
    let length = fs::read(path).unwrap().len();
    fs::write(path, vec![b'x'; length]).unwrap();
}

#[test]
fn a_damaged_part_of_the_searches_holds_no_record_and_stops_the_searches() {
    for table in ["requests", "attempts"] {
        let profile = Profile::new();
        profile.goal(1, 5);
        profile.goal(2, 6);
        damage_table(profile.root(), table);
        let seen = Seen::default();
        assert_eq!(
            profile.run(&DeviceGate::default(), AT_ONCE, 20, 1, &seen),
            Err(Error::StoreUnavailable),
            "{table}"
        );
        let report = profile.report();
        assert_eq!(report.ended.unwrap().reason, "searches", "{table}");
        assert!(report.holds.is_empty(), "{table}");
        assert!(seen.searches.borrow().is_empty(), "{table}");
        assert_eq!(seen.mail_turns.get(), 0, "{table}");
    }
}

/// Keeps the searches from being saved until the worker has said so.
struct Reading<'a> {
    root: &'a Path,
    reader: RefCell<Option<Connection>>,
    said: RefCell<Option<String>>,
}

impl Gate for Reading<'_> {
    fn admit<T>(&self, step: impl FnOnce() -> T) -> std::result::Result<T, Refused> {
        if let Some(notice) = worker_report::read(self.root).and_then(|report| report.store) {
            *self.said.borrow_mut() = Some(notice.reason);
            self.reader.borrow_mut().take();
        }
        Ok(step())
    }
}

#[test]
fn searches_which_cannot_be_saved_hold_no_record_and_are_named() {
    let profile = Profile::new();
    let (goal, _) = profile.goal(1, 5);
    let reader = Connection::open(profile.root().join(FILE)).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    reader
        .query_row("SELECT count(*) FROM campaigns", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap();
    let gate = Reading {
        root: profile.root(),
        reader: RefCell::new(Some(reader)),
        said: RefCell::new(None),
    };
    let seen = Seen::default();
    profile.run(&gate, AT_ONCE, 20, 6, &seen).unwrap();
    assert_eq!(gate.said.borrow().as_deref(), Some("searches_save"));
    let report = profile.report();
    assert!(report.holds.is_empty() && report.store.is_none());
    assert_eq!(seen.reads.borrow().len(), 1);
    assert_eq!(*seen.searches.borrow(), vec![goal]);
}

#[test]
fn a_busy_device_lock_is_not_counted() {
    let profile = Profile::new();
    profile.goal(1, 5);
    let busy = (0..10).flat_map(|_| [None, Some(Refused::Busy)]);
    let seen = Seen::default();
    profile
        .run(&DeviceGate::answering(busy), AT_ONCE, 20, 1, &seen)
        .unwrap();
    assert_eq!(profile.report().ended.unwrap().reason, "stopped");
}

#[test]
fn found_jobs_which_fail_are_held_with_a_growing_delay() {
    let profile = Profile::new();
    let (_, campaign) = profile.goal(1, 5);
    // The page is read, and what it gave cannot be saved beside the damaged result.
    let seen = Seen::default();
    profile
        .run_reading(&DeviceGate::default(), AT_ONCE, 100, 1, &seen, || {
            profile.change(
                "UPDATE attempts SET evidence='{' WHERE campaign=?1",
                campaign,
            );
        })
        .unwrap();
    assert_eq!(seen.reads.borrow().len(), 1);
    let found = || {
        let holds = profile.report().holds;
        let hold = holds.iter().find(|hold| hold.subject.operation.is_some());
        hold.map(|hold| (hold.failures, hold.at, hold.until))
    };
    assert_eq!(found(), Some((1, 100, 160)));
    // New workers keep the delay, and the selection which fails counts like the step.
    for (at, expected) in [(159, (1, 100, 160)), (160, (2, 160, 280))] {
        let seen = Seen::default();
        profile
            .run(&DeviceGate::default(), AT_ONCE, at, 3, &seen)
            .unwrap();
        assert!(seen.reads.borrow().is_empty());
        assert_eq!(found(), Some(expected), "{at}");
    }
}

#[test]
fn a_store_which_stops_reading_during_a_step_holds_nothing() {
    let profile = Profile::new();
    profile.goal(1, 5);
    let seen = Seen::default();
    let ended = profile.run_reading(&DeviceGate::default(), AT_ONCE, 20, 1, &seen, || {
        overwrite(&profile.root().join("goals.sqlite3"));
    });
    assert_eq!(ended, Err(Error::StoreUnavailable));
    let report = profile.report();
    assert_eq!(report.ended.unwrap().reason, "goals");
    assert!(report.holds.is_empty());
}

/// Damages the goals as soon as a search has been claimed.
struct AfterClaim<'a>(&'a Path, Cell<bool>);

impl Gate for AfterClaim<'_> {
    fn admit<T>(&self, step: impl FnOnce() -> T) -> std::result::Result<T, Refused> {
        let value = step();
        let claimed: i64 = Connection::open(self.0.join(FILE))
            .unwrap()
            .query_row(
                "SELECT count(*) FROM attempts WHERE status='claimed'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        if claimed > 0 && !self.1.replace(true) {
            overwrite(&self.0.join("goals.sqlite3"));
        }
        Ok(value)
    }
}

#[test]
fn a_claimed_search_is_made_when_a_store_fails_right_after_the_claim() {
    let profile = Profile::new();
    let (_, damaged) = profile.goal(1, 5);
    let (goal, _) = profile.goal(2, 6);
    profile.change(
        "UPDATE campaigns SET plan=json_set(plan,'$.unknown',1) WHERE id=?1",
        damaged,
    );
    let seen = Seen::default();
    let gate = AfterClaim(profile.root(), Cell::new(false));
    assert!(profile.run(&gate, AT_ONCE, 20, 20, &seen).is_err());
    assert_eq!(*seen.searches.borrow(), vec![goal]);
    let db = open(profile.root(), false).unwrap().unwrap();
    let claimed: i64 = db
        .query_row(
            "SELECT count(*) FROM attempts WHERE status='claimed'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(claimed, 0);
}

#[test]
fn an_answer_is_saved_beside_a_damaged_earlier_run() {
    let profile = Profile::new();
    let (_, campaign) = profile.goal(1, 5);
    let root = profile.root();
    let claimed = claim(root, 20, worker::Mode::Manual).unwrap().unwrap();
    profile.change(
        "INSERT INTO attempts VALUES('00000000-0000-4000-8000-000000000001',?1,1,4,4,'uncertain','{')",
        campaign,
    );
    let receipt = finish(root, claimed, DiscoveryResult::Uncertain).unwrap();
    assert_eq!(receipt["status"], "uncertain");
}

#[test]
fn a_damaged_result_of_another_goal_leaves_a_saved_job_readable() {
    let profile = Profile::new();
    let (_, damaged) = profile.goal(1, 5);
    let (_, campaign) = profile.goal(2, 6);
    let seen = Seen::default();
    profile
        .run(&DeviceGate::default(), AT_ONCE, 20, 6, &seen)
        .unwrap();
    profile.change(
        "UPDATE attempts SET evidence='{' WHERE campaign=?1",
        damaged,
    );
    let mut db = open(profile.root(), false).unwrap().unwrap();
    let tx = db.transaction().unwrap();
    let id: String = tx
        .query_row(
            "SELECT id FROM requests WHERE json_extract(receipt,'$.kind')='vacancy_assessment'
             AND json_extract(receipt,'$.assessment.binding.campaignId')=?1",
            [campaign.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    let saved = matching::read_receipt(&tx, campaign, Uuid::parse_str(&id).unwrap()).unwrap();
    let binding = &saved.assessment.binding;
    assert!(verify::load_for_draft(&tx, binding).unwrap().is_some());
}

#[test]
fn a_search_whose_answer_cannot_be_saved_is_noted_as_that() {
    let profile = Profile::new();
    let (goal, campaign) = profile.goal(1, 5);
    let root = profile.root();
    let searched = tokio::sync::Notify::new();
    let steps = Steps {
        clock: || 20,
        check_binding: accept,
        // The claim is damaged while the provider answers, so that no save can read it.
        discover: |work: Discovery| {
            assert_eq!(work.plan.goal_id, goal);
            profile.change(
                "UPDATE attempts SET evidence='{' WHERE campaign=?1 AND status='claimed'",
                campaign,
            );
            searched.notify_one();
            std::future::ready(completed(Vec::new()))
        },
        reader: |request: verify::RouteRequest| {
            let verify::RouteRequest::Greenhouse(request) = request else {
                panic!("unexpected route")
            };
            std::future::ready(verify::RouteOutcome::Greenhouse(posting(
                request.source_url,
            )))
        },
        mail: || std::future::ready(Ok(json!({"status":"idle"}))),
    };
    tauri::async_runtime::block_on(async {
        let stop = async {
            searched.notified().await;
            // Heard once the turn with its tries to save has ended.
            Ok(())
        };
        let pace = Pace {
            cadence: Duration::from_millis(20),
            minute: Duration::from_millis(20),
        };
        worker::work(root, &DeviceGate::default(), pace, stop, &steps).await
    })
    .unwrap();
    let holds = profile.report().holds;
    assert!(
        holds
            .iter()
            .any(|hold| hold.subject.operation.is_none() && hold.answer_unsaved)
    );
}

#[test]
fn a_claim_which_fails_as_a_whole_holds_its_plan_and_the_next_one_is_searched() {
    let profile = Profile::new();
    // Due at the very time of the run which is recorded, so that no claim of it is saved.
    let (_, refused) = profile.goal(1, 1);
    let (goal, _) = profile.goal(2, 6);
    let seen = Seen::default();
    profile
        .run(&DeviceGate::default(), AT_ONCE, 20, 6, &seen)
        .unwrap();
    assert_eq!(*seen.searches.borrow(), vec![goal]);
    let holds = profile.report().holds;
    assert_eq!(holds.len(), 1);
    assert_eq!(holds[0].subject.campaign, refused.to_string());
    assert!(holds[0].subject.operation.is_none());
    assert_eq!(holds[0].failures, 1);
}

/// A goal whose found jobs are done and whose next search is due at 4000.
fn searched_before() -> (Profile, Uuid) {
    let profile = Profile::new();
    let (goal, campaign) = profile.goal(1, 5);
    profile
        .run(&DeviceGate::default(), AT_ONCE, 20, 6, &Seen::default())
        .unwrap();
    profile.change("UPDATE campaigns SET used=1 WHERE id=?1", campaign);
    (profile, goal)
}

#[test]
fn a_claim_which_fails_beside_searches_which_cannot_be_saved_holds_nothing() {
    let (profile, _) = searched_before();
    let reader = Connection::open(profile.root().join(FILE)).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    reader
        .query_row("SELECT count(*) FROM campaigns", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap();
    let gate = Reading {
        root: profile.root(),
        reader: RefCell::new(Some(reader)),
        said: RefCell::new(None),
    };
    profile
        .run(&gate, AT_ONCE, 4000, 1, &Seen::default())
        .unwrap();
    assert_eq!(gate.said.borrow().as_deref(), Some("searches_save"));
    assert!(profile.report().holds.is_empty());
}

#[test]
fn an_unsaved_answer_beside_searches_which_cannot_be_saved_counts_the_turn() {
    let (profile, goal) = searched_before();
    let root = profile.root();
    let gate = Reading {
        root,
        reader: RefCell::new(None),
        said: RefCell::new(None),
    };
    let finished = tokio::sync::Notify::new();
    let steps = Steps {
        clock: || 4000,
        check_binding: accept,
        // Another program keeps reading the searches from here on.
        discover: |work: Discovery| {
            assert_eq!(work.plan.goal_id, goal);
            let reader = Connection::open(root.join(FILE)).unwrap();
            reader.execute_batch("BEGIN").unwrap();
            reader
                .query_row("SELECT count(*) FROM campaigns", [], |row| {
                    row.get::<_, i64>(0)
                })
                .unwrap();
            *gate.reader.borrow_mut() = Some(reader);
            std::future::ready(completed(Vec::new()))
        },
        reader: |_: verify::RouteRequest| async { panic!("no read") },
        mail: || {
            finished.notify_one();
            std::future::ready(Ok(json!({"status":"idle"})))
        },
    };
    tauri::async_runtime::block_on(async {
        let stop = async {
            finished.notified().await;
            Ok(())
        };
        worker::work(root, &gate, AT_ONCE, stop, &steps).await
    })
    .unwrap();
    assert_eq!(gate.said.borrow().as_deref(), Some("searches_save"));
}

#[test]
fn a_turn_which_ends_well_starts_the_count_of_unreadable_ones_again() {
    let profile = Profile::new();
    let seven = || (0..7).flat_map(|_| [None, Some(Refused::Unreadable)]);
    // Seven turns which cannot read, one which can, and seven more.
    let gate = DeviceGate::answering(seven().chain([None; 4]).chain(seven()));
    profile
        .run(&gate, AT_ONCE, 20, 2, &Seen::default())
        .unwrap();
    assert_eq!(profile.report().ended.unwrap().reason, "stopped");
}

#[test]
fn a_worker_which_ended_without_a_reason_is_told_apart_from_one_which_runs() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let gone = || worker_report::read_with_end(root).1;
    // No worker has run.
    assert!(!gone());
    let running = worker_report::running_lock(root).unwrap();
    let mut keeper = worker_report::Keeper::start(root, 10);
    keeper.keeps_lock(true);
    assert!(!gone());
    // The process ends, and the system releases what it held.
    drop(running);
    assert!(gone());
    // A reason was saved, or the worker could not take the lock.
    keeper.ended("stopped", 20);
    assert!(!gone());
    let mut keeper = worker_report::Keeper::start(root, 30);
    keeper.keeps_lock(false);
    assert!(!gone());
}

#[test]
fn only_the_terminal_worker_holds_the_lock_of_a_running_one() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let held = Cell::new(None);
    tauri::async_runtime::block_on(async {
        let finished = tokio::sync::Notify::new();
        let stop = async {
            finished.notified().await;
            Ok(())
        };
        worker::serve_until_with(
            root,
            Duration::ZERO,
            stop,
            |_| std::future::ready(DiscoveryResult::Uncertain),
            |_| async { panic!("no read") },
            || {
                let probe = fs::File::open(root.join("campaign-worker.lock")).unwrap();
                held.set(Some(probe.try_lock().is_err()));
                finished.notify_one();
                std::future::ready(Ok(json!({"status":"idle"})))
            },
        )
        .await
        .unwrap();
    });
    assert_eq!(held.get(), Some(true));
}
