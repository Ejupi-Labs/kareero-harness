//! One lost reply or one offline moment does not end a recurring search.
use super::*;

const FIRST: i64 = 10;
const INTERVAL: i64 = 15 * 60;
const RECENT: i64 = 10 * 60;

fn planned(root: &Path, max_runs: u8) -> Uuid {
    let mut input = review_input(
        Uuid::new_v4(),
        Uuid::new_v4(),
        "night baker",
        "jobs.example.com",
        FIRST,
    );
    input.max_runs = max_runs;
    input.expires_at = FIRST + 100 * INTERVAL;
    authorize_plan(root, input, FIRST)
}

/// The n-th occurrence, counted from zero, when each is claimed as it falls due.
fn due(n: i64) -> i64 {
    FIRST + n * INTERVAL
}

fn search(root: &Path, at: i64, result: DiscoveryResult) -> Value {
    tauri::async_runtime::block_on(run_due(
        root,
        RunDue { version: 1 },
        worker::Mode::Manual,
        move || at,
        accept,
        |_| std::future::ready(result),
    ))
    .unwrap()
}

fn saved(root: &Path, campaign: Uuid, at: i64) -> Value {
    let input = Status {
        version: 1,
        campaign_id: Some(campaign),
        ..Status::default()
    };
    status(root, input, at).unwrap()["campaigns"][0].clone()
}

fn outcomes(campaign: &Value) -> Vec<&str> {
    campaign["attempts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|attempt| attempt["status"].as_str().unwrap())
        .collect()
}

/// The only campaign of a store.
fn saved_campaign(root: &Path) -> Uuid {
    let input = Status {
        version: 1,
        ..Status::default()
    };
    status(root, input, FIRST).unwrap()["campaigns"][0]["campaignId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn the_next_due_search_runs_after_a_lost_reply_and_both_stay_counted() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let campaign = planned(root, 2);
    let lost = search(root, due(0), DiscoveryResult::Uncertain);
    let next = search(root, due(1), completed(Vec::new()));
    assert_eq!(next["status"], "completed");
    assert_ne!(next["operationId"], lost["operationId"]);
    let campaign = saved(root, campaign, due(1));
    assert_eq!(campaign["used"], 2);
    assert_eq!(campaign["status"], "budget_exhausted");
    assert_eq!(outcomes(&campaign), ["completed", "uncertain"]);
    assert_eq!(campaign["attempts"][1]["operationId"], lost["operationId"]);
    assert_eq!(campaign["attempts"][1]["startedAt"], due(0));
    // The approved number of runs still holds.
    assert_eq!(
        search(root, due(2), DiscoveryResult::Uncertain)["status"],
        "idle"
    );
}

#[test]
fn the_next_due_search_runs_after_a_process_stopped_between_claim_and_result() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let campaign = planned(root, 3);
    // The process stops between the claim and the result.
    let work = claim(root, due(1), worker::Mode::Manual).unwrap().unwrap();
    let lost = work.id.to_string();
    drop(work);
    assert_eq!(saved(root, campaign, due(1) + 1)["status"], "uncertain");
    let next = search(root, due(2), completed(Vec::new()));
    assert_eq!(next["status"], "completed");
    let campaign = saved(root, campaign, due(2));
    assert_eq!(campaign["used"], 2);
    assert_eq!(outcomes(&campaign), ["completed", "uncertain"]);
    assert_eq!(campaign["attempts"][1]["operationId"], lost);
}

#[test]
fn a_recent_claim_holds_back_an_occurrence_which_is_already_due() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut input = review_input(
        Uuid::new_v4(),
        Uuid::new_v4(),
        "night baker",
        "jobs.example.com",
        FIRST,
    );
    input.interval_minutes = 1;
    authorize_plan(root, input, FIRST);
    claim(root, FIRST, worker::Mode::Manual).unwrap().unwrap();
    // A clock moved back keeps the claim recent too.
    let campaign = saved_campaign(root);
    assert_eq!(saved(root, campaign, FIRST - 60)["status"], "uncertain");
    // A second worker, at the due time and just inside the window.
    for at in [FIRST + 60, FIRST + RECENT - 1] {
        assert!(claim(root, at, worker::Mode::Manual).unwrap().is_none());
    }
    assert!(
        claim(root, FIRST + RECENT, worker::Mode::Manual)
            .unwrap()
            .is_some()
    );
}

#[test]
fn three_lost_replies_in_a_row_pause_the_plan_and_resume_starts_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let campaign = planned(root, 8);
    for n in 0..3 {
        assert_eq!(
            search(root, due(n), DiscoveryResult::Uncertain)["status"],
            "uncertain"
        );
    }
    let paused = saved(root, campaign, due(2));
    assert_eq!(paused["status"], "paused");
    assert_eq!(paused["pausedAfterLostReplies"], true);
    assert_eq!(paused["revision"], 1);
    assert_eq!(paused["used"], 3);
    assert_eq!(
        search(root, due(3), completed(Vec::new()))["status"],
        "idle"
    );

    let control = paused["control"]["controlRevision"].as_i64().unwrap();
    change_control(root, campaign, 1, control, "resume").unwrap();
    assert_eq!(
        saved(root, campaign, due(3))["pausedAfterLostReplies"],
        false
    );
    // The count starts again: two more losses do not pause, a third does.
    search(root, due(3), DiscoveryResult::Uncertain);
    search(root, due(4), DiscoveryResult::Uncertain);
    assert_eq!(saved(root, campaign, due(4))["status"], "active");
    search(root, due(5), DiscoveryResult::Uncertain);
    assert_eq!(saved(root, campaign, due(5))["status"], "paused");
}

#[test]
fn a_recorded_reply_ends_the_row_of_losses() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let campaign = planned(root, 8);
    search(root, due(0), DiscoveryResult::Uncertain);
    search(root, due(1), DiscoveryResult::Uncertain);
    search(root, due(2), completed(Vec::new()));
    search(root, due(3), DiscoveryResult::Uncertain);
    search(root, due(4), DiscoveryResult::Uncertain);
    assert_eq!(saved(root, campaign, due(4))["status"], "active");
}

#[test]
fn claims_left_without_results_count_toward_the_pause() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let campaign = planned(root, 8);
    for n in 0..3 {
        claim(root, due(n), worker::Mode::Manual).unwrap().unwrap();
    }
    assert!(claim(root, due(3), worker::Mode::Manual).unwrap().is_none());
    let paused = saved(root, campaign, due(3));
    assert_eq!(paused["status"], "paused");
    assert_eq!(paused["pausedAfterLostReplies"], true);
    assert_eq!(paused["used"], 3);
}

#[test]
fn a_plan_with_a_lost_reply_can_be_renewed_once_the_claim_is_old() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let campaign = planned(root, 2);
    // The process stops between the claim and the result.
    drop(claim(root, due(0), worker::Mode::Manual).unwrap().unwrap());
    let goal = goal_of(root, campaign);
    assert_eq!(
        renew(root, goal, campaign, due(0) + RECENT - 1),
        Err(Error::UncertainAttempt)
    );
    assert_eq!(
        renew(root, goal, campaign, due(0) + RECENT).unwrap()["revision"],
        2
    );
}

fn goal_of(root: &Path, campaign: Uuid) -> Uuid {
    saved(root, campaign, FIRST)["plan"]["goalId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

fn renew(root: &Path, goal: Uuid, campaign: Uuid, at: i64) -> Result<Value> {
    let mut input = review_input(goal, campaign, "day baker", "jobs.example.com", at);
    input.expected_revision = 1;
    let pending = review(root, input, at, accept)?;
    authorize(
        root,
        Authorize {
            version: 1,
            request_id: Uuid::new_v4(),
            campaign_id: campaign,
            expected_revision: 1,
            review_digest: pending["reviewDigest"].as_str().unwrap().into(),
        },
        at,
        accept,
    )
}

#[test]
fn a_late_unsent_result_of_an_old_plan_gives_no_run_to_the_renewed_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let campaign = planned(root, 2);
    let old = claim(root, due(0), worker::Mode::Manual).unwrap().unwrap();
    let goal = goal_of(root, campaign);
    renew(root, goal, campaign, due(0) + RECENT).unwrap();
    search(root, due(1), completed(Vec::new()));
    finish(root, old, DiscoveryResult::NotConnected).unwrap();
    assert_eq!(saved(root, campaign, due(1))["used"], 1);
}

#[test]
fn a_connection_which_never_opened_uses_no_run_and_never_pauses() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let campaign = planned(root, 2);
    for n in 0..3 {
        let receipt = search(root, due(n), DiscoveryResult::NotConnected);
        assert_eq!(receipt["status"], "not_sent");
    }
    let offline = saved(root, campaign, due(2));
    assert_eq!(offline["used"], 0);
    assert_eq!(offline["status"], "active");
    assert_eq!(offline["pausedAfterLostReplies"], false);
    // One record stands for the whole stretch.
    assert_eq!(outcomes(&offline), ["not_sent"]);
    assert_eq!(
        search(root, due(3), completed(Vec::new()))["status"],
        "completed"
    );
    assert_eq!(
        search(root, due(4), completed(Vec::new()))["status"],
        "completed"
    );
    let online = saved(root, campaign, due(4));
    assert_eq!(online["used"], 2);
    assert_eq!(outcomes(&online), ["completed", "completed", "not_sent"]);
}

#[test]
fn an_offline_moment_neither_counts_nor_breaks_a_row_of_losses() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let campaign = planned(root, 8);
    search(root, due(0), DiscoveryResult::Uncertain);
    search(root, due(1), DiscoveryResult::Uncertain);
    search(root, due(2), DiscoveryResult::NotConnected);
    assert_eq!(saved(root, campaign, due(2))["status"], "active");
    search(root, due(3), DiscoveryResult::Uncertain);
    let paused = saved(root, campaign, due(3));
    assert_eq!(paused["status"], "paused");
    assert_eq!(paused["used"], 3);
}

#[test]
fn activity_reads_a_plan_whose_searches_were_lost_or_never_sent() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let goal = Uuid::new_v4();
    GoalStore::new(root)
        .create_goal(crate::goals::CreateGoalInput {
            id: goal.to_string(),
            title: "Night work".into(),
            aim: None,
        })
        .unwrap();
    let campaign = Uuid::new_v4();
    let mut input = review_input(goal, campaign, "night baker", "jobs.example.com", FIRST);
    input.max_runs = 8;
    input.expires_at = FIRST + 100 * INTERVAL;
    authorize_plan(root, input, FIRST);
    let row = |at| {
        let request = json!({"input":{"version":1,"action":"first"}});
        let reply = json!(activity::read_fixture(root, "main", &request, at, || {}));
        assert_eq!(reply["status"], "page", "{reply}");
        reply["rows"][0].clone()
    };
    search(root, due(0), DiscoveryResult::NotConnected);
    let offline = row(due(0));
    assert_eq!(offline["used"], 0);
    assert_eq!(offline["last"]["outcome"], "not_sent");
    assert!(offline.get("pausedAfterLostReplies").is_none());
    for n in 1..4 {
        search(root, due(n), DiscoveryResult::Uncertain);
    }
    let paused = row(due(3));
    assert_eq!(paused["used"], 3);
    assert_eq!(paused["paused"], true);
    assert_eq!(paused["pausedAfterLostReplies"], true);
    assert_eq!(paused["unresolvedCurrent"], true);
}
