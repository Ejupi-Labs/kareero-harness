use super::super::tests::request;
use super::*;
use crate::goal_search_types::{RequiredLocation, SearchOutcome};
use std::io::BufRead;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn open() -> LocationDecision {
    LocationDecision::Choice(LocationChoice::Open)
}
fn saved_goal(id: &str) -> Goal {
    let input = request().fixture_input;
    Goal {
        id: id.into(),
        title: input.title,
        aim: input.aim,
        created_at: "2026-12-01T10:00:00Z".into(),
    }
}
fn city(name: &str) -> LocationDecision {
    LocationDecision::Required(RequiredLocation {
        required: name.into(),
    })
}
fn matched(input: &StartInput) -> SearchOutcome {
    SearchOutcome {
        kind: "match".into(),
        completed_at: now().unwrap(),
        result_count: Some(1),
        observation: crate::listing_fixture::expected_observation(&input.fixture_input),
    }
}
fn history(store: &SearchStore, goal: &str) -> serde_json::Value {
    serde_json::to_value(store.return_state(goal).unwrap()).unwrap()
}

fn wait_for_worker_release(store: &SearchStore, run_id: &str) {
    let lock = store.directory.join(store.owner_path(run_id).unwrap());
    crate::lock_release::wait_for_lock_release(&lock);
}

fn new_attempt(input: &StartInput) -> StartInput {
    StartInput {
        run_id: Uuid::new_v4().to_string(),
        review_id: Uuid::new_v4().to_string(),
        ..input.clone()
    }
}

#[test]
fn location_decisions_survive_restart_and_stale_changes_cannot_consume_them() {
    let tmp = tempfile::tempdir().unwrap();
    let store = SearchStore::new(tmp.path());
    let mut input = request();
    let goal = input.goal_id.clone();
    let other = Uuid::new_v4().to_string();
    assert!(store.return_state(&goal).unwrap().checkpoint.is_none());
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    let initial = store
        .change_decision(
            &saved_goal(&goal),
            None,
            &LocationDecision::Choice(LocationChoice::NeedsLocation),
            None,
        )
        .unwrap();
    let returned = SearchStore::new(tmp.path());
    assert_eq!(
        returned.return_state(&goal).unwrap().checkpoint,
        Some(initial.clone())
    );
    let bern = returned
        .change_decision(
            &saved_goal(&goal),
            Some(&initial.version),
            &city("Bern"),
            None,
        )
        .unwrap();
    let basel = returned
        .change_decision(
            &saved_goal(&goal),
            Some(&bern.version),
            &city("Basel"),
            None,
        )
        .unwrap();
    assert_eq!(basel.fixture_input.location.as_deref(), Some("Basel"));
    let mut renamed = saved_goal(&goal);
    renamed.aim = Some("A different objective".into());
    assert!(
        returned
            .change_decision(&renamed, Some(&basel.version), &open(), None)
            .is_err()
    );
    let changed_input = StartInput {
        fixture_input: FixtureInput {
            aim: renamed.aim,
            location: Some("Basel".into()),
            ..input.fixture_input.clone()
        },
        ..input.clone()
    };
    assert!(returned.admit(&changed_input, Some(&basel)).is_err());
    assert_eq!(basel.version.checkpoint_id, initial.version.checkpoint_id);
    assert!(
        returned
            .change_decision(&saved_goal(&goal), Some(&bern.version), &open(), None)
            .is_err()
    );
    assert!(returned.discard(&goal, &bern.version).is_err());
    input.fixture_input.location = Some("Bern".into());
    assert!(returned.admit(&input, Some(&bern)).is_err());
    assert!(returned.find(&goal, None).unwrap().is_none());
    assert!(returned.return_state(&other).unwrap().checkpoint.is_none());
    returned.discard(&goal, &basel.version).unwrap();
    let current = returned
        .change_decision(&saved_goal(&goal), None, &open(), None)
        .unwrap();
    assert_ne!(current.version.checkpoint_id, initial.version.checkpoint_id);
    input.fixture_input.location = None;
    let owner = returned.admit(&input, Some(&current)).unwrap();
    assert!(
        returned
            .admit(&new_attempt(&input), Some(&current))
            .is_err()
    );
    assert!(returned.return_state(&goal).unwrap().checkpoint.is_none());
    assert!(!owner.generation().is_empty());
}

#[test]
fn saved_evidence_wins_over_reconciliation_and_duplicate_or_conflicting_responses() {
    let dir = tempfile::tempdir().unwrap();
    let store = SearchStore::new(dir.path());
    let input = request();
    let owner = store.admit(&input, None).unwrap();
    assert!(store.claim(&input).unwrap());
    assert!(store.enter(&input).unwrap());
    let (run, witness) = store
        .find_bound(&input.goal_id, Some(&input.run_id))
        .unwrap()
        .unwrap();
    let outcome = matched(&input);
    store.stop_waiting(&input.goal_id, &input.run_id).unwrap();
    let generation = owner.generation().to_owned();
    store
        .finish(&input, &run, &outcome, witness, Some(&generation))
        .unwrap();
    drop(owner);
    store.reconcile(&run).unwrap();
    let exact = history(&store, &input.goal_id);
    assert_eq!(exact["attempts"][0]["retryEligible"], false);
    store
        .finish(&input, &run, &outcome, witness, Some(&generation))
        .unwrap();
    assert_eq!(exact, history(&store, &input.goal_id));
    let conflict = SearchOutcome {
        kind: "failed".into(),
        completed_at: now().unwrap(),
        result_count: None,
        observation: None,
    };
    assert!(
        store
            .finish(&input, &run, &conflict, witness, Some(&generation))
            .is_err()
    );
    let after = history(&store, &input.goal_id);
    let events = after["attempts"][0]["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        events,
        [
            "authorized",
            "dispatch_claimed",
            "connector_entered",
            "stopped_waiting",
            "outcome_saved",
            "conflicting_response"
        ]
    );
    assert!(
        store
            .finish(
                &new_attempt(&input),
                &run,
                &outcome,
                witness,
                Some(&generation)
            )
            .is_err()
    );
    assert_eq!(after, history(&store, &input.goal_id));
    assert_eq!(
        store.find(&input.goal_id, None).unwrap().unwrap().outcome,
        Some(outcome)
    );
    let db = store.open(false).unwrap().unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM search_opportunities", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn released_result_then_stop_waiting_records_the_actual_order_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = SearchStore::new(dir.path());
    let input = request();
    let owner = store.admit(&input, None).unwrap();
    assert!(store.claim(&input).unwrap());
    assert!(store.enter(&input).unwrap());
    let (observed, witness) = store
        .find_bound(&input.goal_id, Some(&input.run_id))
        .unwrap()
        .unwrap();
    store
        .finish(
            &input,
            &observed,
            &matched(&input),
            witness,
            Some(owner.generation()),
        )
        .unwrap();
    store.stop_waiting(&input.goal_id, &input.run_id).unwrap();
    store.stop_waiting(&input.goal_id, &input.run_id).unwrap();
    let result = store.return_state(&input.goal_id).unwrap();
    let ordered = result.attempts[0]
        .events
        .iter()
        .map(|e| e.kind.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        ordered,
        [
            "authorized",
            "dispatch_claimed",
            "connector_entered",
            "outcome_saved",
            "stopped_waiting"
        ]
    );
}

#[test]
fn each_early_interruption_and_confirmed_failure_require_separate_reviewed_retry() {
    for phase in [
        "authorized",
        "dispatch_claimed",
        "connector_entered",
        "failed",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = SearchStore::new(dir.path());
        let input = request();
        let owner = store.admit(&input, None).unwrap();
        if phase != "authorized" {
            assert!(store.claim(&input).unwrap());
        }
        if phase == "connector_entered" || phase == "failed" {
            assert!(store.enter(&input).unwrap());
        }
        let (original, witness) = store.find_bound(&input.goal_id, None).unwrap().unwrap();
        if phase == "failed" {
            let failed = SearchOutcome {
                kind: "failed".into(),
                completed_at: now().unwrap(),
                result_count: None,
                observation: None,
            };
            store
                .finish(
                    &input,
                    &original,
                    &failed,
                    witness,
                    Some(owner.generation()),
                )
                .unwrap();
        }
        drop(owner);
        wait_for_worker_release(&store, &input.run_id);
        store.reconcile(&original).unwrap();
        let state = store.return_state(&input.goal_id).unwrap();
        assert!(state.attempts[0].retry_eligible);
        let parent = Some(input.run_id.as_str());
        let declined = store
            .change_decision(&saved_goal(&input.goal_id), None, &open(), parent)
            .unwrap();
        store.discard(&input.goal_id, &declined.version).unwrap();
        assert_eq!(
            state.attempts[0].events.len(),
            store.return_state(&input.goal_id).unwrap().attempts[0]
                .events
                .len()
        );
        let approved = store
            .change_decision(&saved_goal(&input.goal_id), None, &open(), parent)
            .unwrap();
        let child = new_attempt(&input);
        let owner = store.admit(&child, Some(&approved)).unwrap();
        assert!(store.admit(&new_attempt(&input), Some(&approved)).is_err());
        assert!(
            store
                .change_decision(&saved_goal(&input.goal_id), None, &open(), parent)
                .is_err()
        );
        assert!(store.claim(&child).unwrap());
        assert!(store.enter(&child).unwrap());
        assert!(!store.enter(&child).unwrap());
        let (run, witness) = store.find_bound(&child.goal_id, None).unwrap().unwrap();
        store
            .finish(
                &child,
                &run,
                &matched(&child),
                witness,
                Some(owner.generation()),
            )
            .unwrap();
        let latest = store.return_state(&input.goal_id).unwrap();
        assert_eq!(latest.attempts.len(), 2);
        assert_eq!(latest.attempts[1].search_id, latest.attempts[0].search_id);
        assert_eq!(latest.attempts[1].parent_run.as_deref(), parent);
        assert!(!latest.attempts[0].retry_eligible);
        assert_eq!(
            latest.attempts[0].events.len(),
            state.attempts[0].events.len()
        );
    }
}

#[test]
fn earlier_saved_opportunity_is_still_selectable_after_new_history_is_added() {
    let temp = tempfile::tempdir().unwrap();
    let store = SearchStore::new(temp.path());
    let first = request();
    store.authorize(&first).unwrap();
    assert!(store.claim(&first).unwrap());
    assert!(store.enter(&first).unwrap());
    let (observed, witness) = store.find_bound(&first.goal_id, None).unwrap().unwrap();
    let result = matched(&first);
    store.save(&first, &observed, &result, witness).unwrap();
    let mut later = new_attempt(&first);
    later.fixture_input.title = "Environmental outreach".to_owned();
    later.fixture_input.aim = None;
    later.fixture_input.location = Some("Lugano".to_owned());
    let _owner = store.admit(&later, None).unwrap();
    let source = store.return_state(&first.goal_id).unwrap();
    assert_eq!(source.attempts.len(), 2);
    assert_eq!(source.attempts[0].run_id, first.run_id);
    assert_eq!(source.attempts[0].fixture_input, first.fixture_input);
    assert_eq!(source.attempts[1].fixture_input, later.fixture_input);
    assert!(source.attempts[0].legacy);
    assert_eq!(source.attempts[0].last_step, "outcome_saved");
    assert!(source.attempts[0].events.is_empty());
    assert!(!source.attempts[0].retry_eligible);
    assert_eq!(
        store
            .find(&first.goal_id, Some(&first.run_id))
            .unwrap()
            .unwrap()
            .outcome,
        Some(result)
    );
}

#[test]
fn legacy_run_has_no_reconciliation_authority_and_unknown_owner_remains_unresolved() {
    let tmp = tempfile::tempdir().unwrap();
    let store = SearchStore::new(tmp.path());
    let input = request();
    store.authorize(&input).unwrap();
    let file = tmp.path().join("goal-search.sqlite3");
    let bytes = std::fs::read(&file).unwrap();
    let run = store.find(&input.goal_id, None).unwrap().unwrap();
    store.reconcile(&run).unwrap();
    let history = store.return_state(&input.goal_id).unwrap();
    assert_eq!(history.attempts.len(), 1);
    assert!(history.attempts[0].legacy);
    assert!(!history.attempts[0].retry_eligible);
    assert_eq!(history.attempts[0].last_step, "authorized");
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    let second = StartInput {
        goal_id: Uuid::new_v4().to_string(),
        ..new_attempt(&input)
    };
    let owner = store.admit(&second, None).unwrap();
    drop(owner);
    wait_for_worker_release(&store, &second.run_id);
    let lock = tmp.path().join(store.owner_path(&second.run_id).unwrap());
    std::fs::write(&lock, b"unknown generation").unwrap();
    let run = store.find(&second.goal_id, None).unwrap().unwrap();
    assert!(store.reconcile(&run).is_err());
    let state = store.return_state(&second.goal_id).unwrap();
    assert!(!state.attempts[0].retry_eligible);
    assert!(!state.attempts[0].fenced);
    assert_eq!(
        store.find(&input.goal_id, None).unwrap().unwrap().phase,
        "authorized"
    );
}

#[test]
#[ignore = "launched only by the owned worker test"]
fn held_fixture_worker() {
    // The parent supplies its fresh capability and absolute temp directory on stdin.
    let mut reader = std::io::stdin().lock();
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap() == 0 {
        return;
    }
    let (root, nonce): (std::path::PathBuf, String) = serde_json::from_str(line.trim()).unwrap();
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    assert!(
        root.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("goal-worker-")
    );
    crate::goals::validate_id(&nonce).unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("challenge")).unwrap(),
        nonce
    );
    let input = request();
    let store = SearchStore::new(&root);
    let owner = store.admit(&input, None).unwrap();
    assert!(store.claim(&input).unwrap());
    let (_, identity) = store
        .find_bound(&input.goal_id, Some(&input.run_id))
        .unwrap()
        .unwrap();
    let _job = crate::listing_fixture::enter(&store, &input, &root, identity).unwrap();
    std::fs::write(root.join("ready"), owner.generation()).unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), nonce);
    drop(owner);
}
#[test]
fn independent_worker_blocks_reconciliation_then_a_durable_fence_rejects_its_late_save() {
    let dir = tempfile::Builder::new()
        .prefix("goal-worker-")
        .tempdir()
        .unwrap();
    let nonce = Uuid::new_v4().to_string();
    std::fs::write(dir.path().join("challenge"), &nonce).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "goal_search_store::returning::tests::held_fixture_worker",
            "--ignored",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(
        stdin,
        "{}",
        serde_json::to_string(&(dir.path(), &nonce)).unwrap()
    )
    .unwrap();
    stdin.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(12);
    while !dir.path().join("ready").exists() {
        if Instant::now() > deadline || child.try_wait().unwrap().is_some() {
            let _ = child.kill();
            let _ = child.wait();
            panic!("Owned fixture worker did not report entry");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let store = SearchStore::new(dir.path());
    let input = request();
    let (run, witness) = store.find_bound(&input.goal_id, None).unwrap().unwrap();
    store.reconcile(&run).unwrap();
    store.stop_waiting(&input.goal_id, &input.run_id).unwrap();
    assert!(!store.return_state(&input.goal_id).unwrap().attempts[0].retry_eligible);
    assert!(
        store
            .change_decision(
                &saved_goal(&input.goal_id),
                None,
                &open(),
                Some(&input.run_id)
            )
            .is_err()
    );
    writeln!(stdin, "{nonce}").unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
    let generation = std::fs::read_to_string(dir.path().join("ready")).unwrap();
    store.reconcile(&run).unwrap();
    let reopened = SearchStore::new(dir.path());
    let before = history(&reopened, &input.goal_id);
    assert_eq!(before["attempts"][0]["fenced"], true);
    assert_eq!(before["attempts"][0]["retryEligible"], true);
    assert!(
        reopened
            .finish(&input, &run, &matched(&input), witness, Some(&generation))
            .is_err()
    );
    assert_eq!(history(&store, &input.goal_id), before);
    assert!(
        store
            .find(&input.goal_id, None)
            .unwrap()
            .unwrap()
            .outcome
            .is_none()
    );
}

/// Change only the device numbers an attempt recorded, as though it had started
/// while the disk had other ones.
fn record_other_numbers(root: &std::path::Path, run: &str) -> String {
    let db = Connection::open(root.join("goal-search.sqlite3")).unwrap();
    let recorded: String = db
        .query_row(
            "SELECT owner_identity FROM attempt_owners WHERE run_id=?1",
            [run],
            |r| r.get(0),
        )
        .unwrap();
    let mut witness: super::super::StoreIdentity = serde_json::from_str(&recorded).unwrap();
    witness.0.0 += 1 << 20;
    witness.1.0 += 1 << 20;
    let changed = serde_json::to_string(&witness).unwrap();
    db.execute(
        "UPDATE attempt_owners SET owner_identity=?1 WHERE run_id=?2",
        params![changed, run],
    )
    .unwrap();
    changed
}

fn recorded_identity(store: &SearchStore, run: &str) -> String {
    let db = store.open(false).unwrap().unwrap();
    db.query_row(
        "SELECT owner_identity FROM attempt_owners WHERE run_id=?1",
        [run],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn a_renumbered_disk_lets_an_interrupted_search_be_retried_once_its_worker_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let store = SearchStore::new(dir.path());
    let input = request();
    let owner = store.admit(&input, None).unwrap();
    assert!(store.claim(&input).unwrap());
    assert!(store.enter(&input).unwrap());
    let recorded = record_other_numbers(dir.path(), &input.run_id);
    let run = store.find(&input.goal_id, None).unwrap().unwrap();

    // The worker is still alive: the lock keeps the attempt unresolved.
    let before = history(&store, &input.goal_id);
    store.reconcile(&run).unwrap();
    assert_eq!(history(&store, &input.goal_id), before);
    assert_eq!(before["attempts"][0]["fenced"], false);
    assert!(store.admit(&new_attempt(&input), None).is_err());

    drop(owner);
    wait_for_worker_release(&store, &input.run_id);
    store.reconcile(&run).unwrap();
    let state = store.return_state(&input.goal_id).unwrap();
    assert!(state.attempts[0].fenced);
    assert!(state.attempts[0].retry_eligible);
    assert_eq!(recorded_identity(&store, &input.run_id), recorded);
    let retry = store
        .change_decision(
            &saved_goal(&input.goal_id),
            None,
            &open(),
            Some(&input.run_id),
        )
        .unwrap();
    store.admit(&new_attempt(&input), Some(&retry)).unwrap();
}

#[test]
fn a_renumbered_disk_still_refuses_a_copied_or_foreign_lock_and_a_copied_store() {
    let dir = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir_in(dir.path()).unwrap().keep();
    let store = SearchStore::new(&root);
    let input = request();
    let owner = store.admit(&input, None).unwrap();
    record_other_numbers(&root, &input.run_id);
    let run = store.find(&input.goal_id, None).unwrap().unwrap();
    let lock = root.join(store.owner_path(&input.run_id).unwrap());
    let held = dir.path().join("held-lock");
    let unresolved = |store: &SearchStore| {
        assert!(store.reconcile(&run).is_err());
        assert!(!store.return_state(&input.goal_id).unwrap().attempts[0].fenced);
    };

    // An unlocked copy cannot stand in for the file a live worker holds. It is
    // written afresh because a locked file cannot be read on every system.
    std::fs::rename(&lock, &held).unwrap();
    std::fs::write(&lock, owner.generation()).unwrap();
    std::fs::set_permissions(&lock, std::fs::metadata(&held).unwrap().permissions()).unwrap();
    unresolved(&store);
    std::fs::rename(&held, &lock).unwrap();
    drop(owner);
    wait_for_worker_release(&store, &input.run_id);

    // Another attempt's lock file under this attempt's name.
    let other = StartInput {
        goal_id: Uuid::new_v4().to_string(),
        ..new_attempt(&input)
    };
    drop(store.admit(&other, None).unwrap());
    std::fs::rename(&lock, &held).unwrap();
    std::fs::rename(root.join(store.owner_path(&other.run_id).unwrap()), &lock).unwrap();
    unresolved(&store);
    std::fs::rename(&held, &lock).unwrap();

    // A copied store folder keeps the names and contents with other inodes.
    let original = dir.path().join("held-profile");
    std::fs::rename(&root, &original).unwrap();
    std::fs::create_dir(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::metadata(&original).unwrap().permissions()).unwrap();
    for leaf in std::fs::read_dir(&original).unwrap() {
        let leaf = leaf.unwrap();
        std::fs::copy(leaf.path(), root.join(leaf.file_name())).unwrap();
    }
    unresolved(&SearchStore::new(&root));
    std::fs::remove_dir_all(&root).unwrap();
    std::fs::rename(&original, &root).unwrap();

    store.reconcile(&run).unwrap();
    assert!(store.return_state(&input.goal_id).unwrap().attempts[0].fenced);
}

#[test]
fn a_renumbered_disk_still_refuses_the_original_files_in_another_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir_in(dir.path()).unwrap().keep();
    let store = SearchStore::new(&root);
    let input = request();
    let owner = store.admit(&input, None).unwrap();
    record_other_numbers(&root, &input.run_id);
    let run = store.find(&input.goal_id, None).unwrap().unwrap();
    let names = [
        "goal-search.sqlite3".to_owned(),
        store.owner_path(&input.run_id).unwrap(),
    ];
    drop(owner);
    wait_for_worker_release(&store, &input.run_id);

    // The database and lock file keep their inodes, so only the folder differs.
    let other = dir.path().join("another-folder");
    std::fs::create_dir(&other).unwrap();
    std::fs::set_permissions(&other, std::fs::metadata(&root).unwrap().permissions()).unwrap();
    for name in &names {
        std::fs::rename(root.join(name), other.join(name)).unwrap();
    }
    let moved = SearchStore::new(&other);
    assert!(moved.reconcile(&run).is_err());
    assert!(!moved.return_state(&input.goal_id).unwrap().attempts[0].fenced);
    for name in &names {
        std::fs::rename(other.join(name), root.join(name)).unwrap();
    }

    store.reconcile(&run).unwrap();
    assert!(store.return_state(&input.goal_id).unwrap().attempts[0].fenced);
}
