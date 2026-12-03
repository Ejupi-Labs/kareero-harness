use super::*;
use crate::{
    goals::CreateGoalInput, schedule_commands::worker, vacancies::Lead, vacancy_store::VacancyStore,
};
use serde_json::json;
use std::{
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

const FIRST: &str = "5be14fe5-1bd0-40dd-a06c-a9e1edd31c8e";
const SECOND: &str = "8be14fe5-1bd0-40dd-a06c-a9e1edd31c8e";
fn id() -> String {
    Uuid::new_v4().to_string()
}
fn profile() -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("local-search-restart-")
        .tempdir()
        .unwrap();
    for goal in [FIRST, SECOND] {
        GoalStore::new(dir.path())
            .create_goal(CreateGoalInput {
                id: goal.into(),
                title: "Research".into(),
                aim: None,
            })
            .unwrap();
    }
    dir
}
fn config(cap: i64) -> GrantInput {
    GrantInput {
        goal_id: FIRST.into(),
        grant_id: id(),
        scope: SCOPE.into(),
        terms: "research".into(),
        interval_minutes: 1,
        attempt_cap: cap,
    }
}
fn selection(dir: &Path) -> Selection {
    let g = view(dir, FIRST).unwrap().grant.unwrap();
    Selection {
        goal_id: g.goal_id,
        grant_id: g.id,
        revision: g.revision,
    }
}
fn keep(dir: &Path, goal: &str, listing: &str, title: &str, when: i64) {
    let lead: Lead = serde_json::from_value(
        json!({"listingId":listing,"title":title,"locationClass":"physical_ch",
        "jobUrl":"https://example.test/roles/field","sources":[]}),
    )
    .unwrap();
    VacancyStore::new(dir)
        .observe(
            goal,
            &lead,
            OffsetDateTime::from_unix_timestamp(when).unwrap(),
            true,
        )
        .unwrap();
}
fn browser(dir: &Path, goal: Option<&str>, title: &str, stamp: &str) {
    use listing_inbox::{Inbox, Listing, Outcome, Request};
    let inbox = Inbox::new(dir);
    let payload:Listing=serde_json::from_value(json!({"schemaVersion":1,"title":title,"employer":null,"excerpt":"Research field work.",
        "observedAt":stamp,"source":{"kind":"odoo-recruitment","origin":"http://127.0.0.1:18669","listingId":"1",
        "originalUrl":"http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1"}})).unwrap();
    let digest = payload.digest().unwrap();
    let op = id();
    let send = json!({"kind":"SUBMIT","version":1,"exchangeId":id(),"operationId":op,"payloadSha256":digest,"payload":payload});
    let receipt = inbox.exchange(
        "chrome-extension://abcdefghijklmnopabcdefghijklmnop/",
        &Request::decode(send.to_string().as_bytes()).unwrap(),
    );
    assert_eq!(receipt.outcome, Outcome::Committed);
    if let Some(goal) = goal {
        inbox
            .assign(
                receipt.commit_receipt_id.as_ref().unwrap(),
                &op,
                &digest,
                goal,
            )
            .unwrap();
    }
}
fn cold_process(
    dir: &Path,
    status: &str,
    expected_used: i64,
    catch_up_time: i64,
) -> std::process::Output {
    let nonce = id();
    let proof = dir.join("owned-local-search-test");
    std::fs::write(&proof, &nonce).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "search_schedule::tests::check_on_cold_restart",
            "--ignored",
            "--nocapture",
        ])
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(
        child.stdin.take().unwrap(),
        &(nonce, status, expected_used, catch_up_time),
    )
    .unwrap();
    child.wait_with_output().unwrap()
}
fn cold(dir: &Path, status: &str, expected_used: i64, catch_up_time: i64) {
    let result = cold_process(dir, status, expected_used, catch_up_time);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed;"));
}
#[test]
#[ignore = "test-owned cold restart process"]
fn check_on_cold_restart() {
    let (nonce, status, used, t): (String, String, i64, i64) =
        serde_json::from_reader(std::io::stdin().lock()).unwrap();
    let dir = std::env::current_dir().unwrap().canonicalize().unwrap();
    assert_eq!(
        dir.parent().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    assert!(
        dir.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("local-search-restart-")
    );
    validate_id(&nonce).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("owned-local-search-test")).unwrap(),
        nonce
    );
    if status == "exit_after_reservation" {
        assert!(
            reserve(&dir, &selection(&dir), Trigger::Scheduled, t)
                .unwrap()
                .is_some()
        );
        std::process::exit(73);
    }
    tick(&dir, t).unwrap();
    tick(&dir, t).unwrap();
    let state = view(&dir, FIRST).unwrap();
    let g = state.grant.unwrap();
    assert_eq!((g.status, g.used), (status, used));
    assert!(view(&dir, SECOND).unwrap().grant.is_none());
}
#[test]
fn timer_finds_a_new_saved_listing_and_cold_missed_intervals_coalesce_without_duplicates() {
    let d = profile();
    let dir = d.path();
    let t = now();
    grant(dir, config(5), t).unwrap();
    manual(dir, selection(dir), &id()).unwrap();
    assert_eq!(view(dir, FIRST).unwrap().attempts[0].new_count, 0);
    keep(dir, SECOND, "private", "Research at another goal", t);
    keep(dir, FIRST, "tracked", "Field research internship", t);
    browser(
        dir,
        None,
        "Research on an unassigned page",
        "2026-11-30T12:00:00Z",
    );
    change(dir, selection(dir), Change::Enable, t - 58).unwrap();
    let (event, rx) = mpsc::channel();
    let sender = worker(dir.to_owned(), Duration::from_millis(100), move |goals| {
        let _ = event.send(goals);
    });
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(8)).unwrap(),
        vec![FIRST]
    );
    sender.send(()).unwrap();
    let state = view(dir, FIRST).unwrap();
    assert_eq!(state.grant.unwrap().used, 2);
    assert_eq!(state.findings.len(), 1);
    let found = &state.findings[0].listing;
    assert_eq!(
        (found.title.as_str(), found.source.as_str()),
        ("Field research internship", "Panta")
    );
    assert_eq!(
        found.original_url.as_deref(),
        Some("https://example.test/roles/field")
    );
    assert!(found.observed_at.contains('T'));
    assert_eq!(state.attempts[0].trigger, "scheduled");
    cold(dir, "enabled", 3, t + 3600);
    let state = view(dir, FIRST).unwrap();
    assert_eq!(state.attempts[0].new_count, 0);
    assert_eq!(state.findings.len(), 1);
    keep(dir, FIRST, "tracked", "Updated research position", t + 2);
    manual(dir, selection(dir), &id()).unwrap();
    assert_eq!(view(dir, FIRST).unwrap().findings.len(), 2);
    change(dir, selection(dir), Change::Pause, t + 4).unwrap();
    cold(dir, "paused", 4, t + 7200);
    change(dir, selection(dir), Change::Enable, t + 5).unwrap();
    cold(dir, "enabled", 5, t + 7200);
    assert!(manual(dir, selection(dir), &id()).is_err());
    cold(dir, "enabled", 5, t + 14400);
    change(dir, selection(dir), Change::Revoke, t + 14401).unwrap();
    cold(dir, "revoked", 5, t + 28800);
    assert!(change(dir, selection(dir), Change::Enable, t + 28800).is_err());
    assert!(listing_inbox::Inbox::new(dir).pending().unwrap().is_some());
    assert!(!dir.join("swiss-listing-access").exists());
}
#[test]
fn repeated_browser_observation_time_is_deduplicated_and_an_exact_changed_observation_is_attributed()
 {
    let d = profile();
    let dir = d.path();
    grant(dir, config(5), now()).unwrap();
    for (title, date) in [
        ("Research lead", "2026-11-30T12:00:00Z"),
        ("Research lead", "2026-12-01T12:00:00Z"),
        ("Research scientist", "2026-12-01T14:00:00Z"),
    ] {
        browser(dir, Some(FIRST), title, date);
        manual(dir, selection(dir), &id()).unwrap();
    }
    let state = view(dir, FIRST).unwrap();
    assert_eq!(state.findings.len(), 2);
    assert_eq!(
        state.findings[0].listing.observed_at,
        "2026-12-01T14:00:00Z"
    );
    assert_eq!(state.attempts.iter().map(|a| a.new_count).sum::<i64>(), 2);
}
#[test]
fn a_reserved_or_replayed_attempt_cannot_spend_twice_and_revocation_fences_a_late_result() {
    let d = profile();
    let dir = d.path();
    let conf = config(1);
    grant(dir, conf.clone(), now()).unwrap();
    grant(dir, conf, now()).unwrap();
    let selection = selection(dir);
    let intent = id();
    let work = reserve(dir, &selection, Trigger::Manual(&intent), now())
        .unwrap()
        .unwrap();
    manual(dir, selection.clone(), &intent).unwrap();
    assert!(manual(dir, selection.clone(), &id()).is_err());
    assert_eq!(view(dir, FIRST).unwrap().attempts[0].status, "reserved");
    change(dir, selection, Change::Revoke, now()).unwrap();
    keep(dir, FIRST, "x", "Research outcome", now());
    finish(
        dir,
        &work,
        local_search_sources::matching(dir, FIRST, "research"),
        now(),
    )
    .unwrap();
    cold(dir, "revoked", 1, now() + 86400);
    let state = view(dir, FIRST).unwrap();
    assert!(state.findings.is_empty());
    assert_eq!(state.attempts[0].status, "stopped");
}
#[test]
fn concurrent_manual_requests_share_one_budget_and_unsupported_scopes_cannot_be_granted() {
    let d = profile();
    let dir = d.path();
    let mut bad = config(1);
    bad.scope = "assert_personal_fact".into();
    assert_eq!(
        grant(dir, bad.clone(), now()),
        Err("person_review_required")
    );
    bad.scope = "change_credentials".into();
    assert_eq!(grant(dir, bad, now()), Err("separate_authority_required"));
    assert!(!dir.join("local-search-schedules.sqlite3").exists());
    grant(dir, config(1), now()).unwrap();
    let s = selection(dir);
    std::thread::scope(|scope| {
        let a = scope.spawn(|| manual(dir, s.clone(), &id()));
        let b = scope.spawn(|| manual(dir, s.clone(), &id()));
        assert_ne!(a.join().unwrap().is_ok(), b.join().unwrap().is_ok());
    });
    let state = view(dir, FIRST).unwrap();
    assert_eq!(state.attempts.len(), 1);
    assert_eq!(state.grant.unwrap().used, 1);
}

#[test]
fn a_new_grant_keeps_prior_matches_and_failed_source_reads_never_look_empty() {
    let d = profile();
    let dir = d.path();
    grant(dir, config(2), now()).unwrap();
    keep(dir, FIRST, "unique", "Marine research", now());
    manual(dir, selection(dir), &id()).unwrap();
    change(dir, selection(dir), Change::Revoke, now()).unwrap();
    grant(dir, config(2), now()).unwrap();
    manual(dir, selection(dir), &id()).unwrap();
    assert_eq!(view(dir, FIRST).unwrap().attempts[0].new_count, 0);
    std::fs::write(
        dir.join("goal-vacancies.sqlite3"),
        b"damaged synthetic shelf",
    )
    .unwrap();
    manual(dir, selection(dir), &id()).unwrap();
    let v = view(dir, FIRST).unwrap();
    assert_eq!(v.attempts[0].status, "source_unavailable");
    assert_eq!(v.findings.len(), 1);
    assert_eq!(v.grant.unwrap().used, 2);
}

#[test]
fn grant_requires_the_exact_native_preview_and_consumes_it_only_once() {
    let d = profile();
    let dir = d.path();
    let reviews = GrantReviews::default();
    let original = config(2);
    let first = reviews.prepare(dir, original.clone()).unwrap();
    let token = |r: &GrantReview| ReviewedGrant {
        goal_id: r.input.goal_id.clone(),
        grant_id: r.input.grant_id.clone(),
        review_id: r.review_id.clone(),
    };
    let mut wrong = token(&first);
    wrong.goal_id = SECOND.into();
    assert_eq!(reviews.confirm(dir, &wrong, now()), Err("stale_grant"));
    let mut new = config(3);
    new.terms = "  water  research  ".into();
    new.interval_minutes = 15;
    let revised = reviews.prepare(dir, new).unwrap();
    assert_eq!(revised.input.terms, "water research");
    assert_eq!(
        reviews.confirm(dir, &token(&first), now()),
        Err("stale_grant")
    );
    let mut mismatch = token(&revised);
    mismatch.grant_id = original.grant_id;
    assert_eq!(reviews.confirm(dir, &mismatch, now()), Err("stale_grant"));
    assert!(view(dir, FIRST).unwrap().grant.is_none());
    assert!(view(dir, SECOND).unwrap().grant.is_none());
    reviews.confirm(dir, &token(&revised), now()).unwrap();
    assert_eq!(
        reviews.confirm(dir, &token(&revised), now()),
        Err("stale_grant")
    );
    let g = view(dir, FIRST).unwrap().grant.unwrap();
    assert_eq!(
        (
            g.goal_id,
            g.terms,
            g.interval_minutes,
            g.attempt_cap,
            g.status,
            g.used
        ),
        (
            FIRST.into(),
            "water research".into(),
            15,
            3,
            "granted".into(),
            0
        )
    );
}

#[test]
fn a_crash_after_scheduled_reservation_keeps_its_cursor_and_budget_across_a_rolled_back_clock() {
    let d = profile();
    let dir = d.path();
    let start = now() - 300;
    grant(dir, config(2), start).unwrap();
    change(dir, selection(dir), Change::Enable, start).unwrap();
    let due = start + 60;
    let interrupted = cold_process(dir, "exit_after_reservation", 1, due);
    assert_eq!(interrupted.status.code(), Some(73));
    let before = view(dir, FIRST).unwrap();
    assert_eq!(before.attempts[0].status, "reserved");
    assert_eq!(before.grant.unwrap().next_due, Some(due + 60));
    cold(dir, "enabled", 1, start - 3600);
    cold(dir, "enabled", 1, due);
    let interim = view(dir, FIRST).unwrap();
    assert_eq!(interim.attempts.len(), 1);
    assert_eq!(interim.attempts[0].status, "reserved");
    assert_eq!(interim.grant.unwrap().next_due, Some(due + 60));
    cold(dir, "enabled", 2, due + 6000);
    let after = view(dir, FIRST).unwrap();
    assert_eq!(after.attempts.len(), 2);
    assert_eq!(after.attempts[0].status, "completed");
    assert_eq!(after.attempts[1].status, "reserved");
}

#[test]
fn manual_and_timer_share_the_last_attempt_and_pause_resume_fences_a_former_result() {
    let d = profile();
    let dir = d.path();
    let start = now() - 120;
    grant(dir, config(3), start).unwrap();
    keep(dir, FIRST, "prior", "Prior research role", start);
    manual(dir, selection(dir), &id()).unwrap();
    change(dir, selection(dir), Change::Enable, start).unwrap();
    let old = reserve(dir, &selection(dir), Trigger::Manual(&id()), start + 1)
        .unwrap()
        .unwrap();
    keep(dir, FIRST, "later", "Later research role", start + 2);
    let stale = local_search_sources::matching(dir, FIRST, "research");
    change(dir, selection(dir), Change::Pause, start + 3).unwrap();
    change(dir, selection(dir), Change::Enable, start + 4).unwrap();
    finish(dir, &old, stale, start + 5).unwrap();
    let prior = view(dir, FIRST).unwrap();
    assert_eq!(prior.findings.len(), 1);
    assert_eq!(prior.findings[0].listing.title, "Prior research role");
    assert_eq!(
        prior
            .attempts
            .iter()
            .filter(|a| a.status == "stopped")
            .count(),
        1
    );
    let ready = std::sync::Barrier::new(2);
    let selected = selection(dir);
    std::thread::scope(|s| {
        let timer = s.spawn(|| {
            ready.wait();
            tick(dir, start + 70).unwrap();
        });
        let person = s.spawn(|| {
            ready.wait();
            let _ = manual(dir, selected, &id());
        });
        timer.join().unwrap();
        person.join().unwrap();
    });
    let after = view(dir, FIRST).unwrap();
    assert_eq!(after.grant.unwrap().used, 3);
    assert_eq!(after.attempts.len(), 3);
    assert_eq!(after.findings.len(), 2);
}
