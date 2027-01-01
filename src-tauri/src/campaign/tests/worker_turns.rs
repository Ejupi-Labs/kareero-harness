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
