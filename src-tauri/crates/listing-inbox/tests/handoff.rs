#[path = "handoff/first_save.rs"]
mod first_save;
#[path = "handoff/retry_recovery.rs"]
mod retry_recovery;

use listing_inbox::{
    Inbox, InboxError, Listing, Outcome, Request, Response, SlotState,
    host::{serve_one, valid_origin},
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::io::Cursor;
use tempfile::tempdir;
use uuid::Uuid;
const CHROME: &str = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/";
const OTHER: &str = "chrome-extension://bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/";
const DIGEST: &str = "77c8c396f7c2bdffacaaa768f783eb828466be43522b6c434c34debd6f0be55e";

fn id() -> String {
    Uuid::new_v4().to_string()
}
fn listing() -> Value {
    json!({
        "schemaVersion":1,"source":{"kind":"odoo-recruitment","origin":"http://127.0.0.1:18669","listingId":"1",
        "originalUrl":"http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1"},
        "title":"Kareero Fixture — Synthetic Research Associate","employer":null,
        "excerpt":"Synthetic vacancy for the local Kareero recruitment fixture.","observedAt":"2026-11-30T12:00:00Z"
    })
}
fn submit(op: &str, exchange: &str, payload: Value) -> Value {
    let digest = serde_json::from_value::<Listing>(payload.clone())
        .unwrap()
        .digest()
        .unwrap();
    json!({"version":1,"kind":"SUBMIT","operationId":op,"exchangeId":exchange,"payloadSha256":digest,"payload":payload})
}
fn status(op: &str, digest: &str) -> Value {
    json!({"version":1,"kind":"STATUS","operationId":op,"exchangeId":id(),"payloadSha256":digest})
}
fn request(v: &Value) -> Request {
    Request::decode(&serde_json::to_vec(v).unwrap()).unwrap()
}
fn run(inbox: &Inbox, v: &Value) -> Response {
    inbox.exchange(CHROME, &request(v))
}
fn frame(bytes: &[u8]) -> Vec<u8> {
    [(bytes.len() as u32).to_ne_bytes().as_slice(), bytes].concat()
}
/// A check which answers that the send was not saved. Returns its retry number.
fn not_saved(reply: &Response, at: &str) -> String {
    assert_eq!(reply.outcome, Outcome::VerifiedEmptyNotCommitted, "{at}");
    assert!(reply.commit_receipt_id.is_none(), "{at}");
    assert!(reply.committed_exchange_id.is_none(), "{at}");
    let slot = reply.current_slot.as_ref().unwrap().state;
    assert_eq!(slot, SlotState::Empty, "{at}");
    reply.retry_exchange_id.clone().unwrap()
}
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}
/// Date the record of `operation` to `first_seen`.
fn date_record(directory: &std::path::Path, operation: &str, first_seen: i64) {
    let changed = Connection::open(directory.join("browser-listings.sqlite3"))
        .unwrap()
        .execute(
            "UPDATE operations SET first_seen=?1 WHERE operation=?2",
            rusqlite::params![first_seen, operation],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

#[test]
fn canonical_fixture_matches_the_independent_browser_digest_and_keeps_nulls() {
    let payload: Listing = serde_json::from_value(listing()).unwrap();
    assert_eq!(payload.digest().unwrap(), DIGEST);
    let mut v = listing();
    v["observedAt"] = "2026-11-30T12:00:00.001Z".into();
    assert_ne!(
        serde_json::from_value::<Listing>(v)
            .unwrap()
            .digest()
            .unwrap(),
        DIGEST
    );
    for key in ["employer", "excerpt"] {
        let mut v = listing();
        v.as_object_mut().unwrap().remove(key);
        assert!(serde_json::from_value::<Listing>(v).is_err());
    }
}
#[test]
fn rejects_duplicate_keys_unknown_fields_mismatched_hash_and_unsupported_source() {
    let v = submit(&id(), &id(), listing());
    let bytes = serde_json::to_string(&v).unwrap().replace(
        "\"schemaVersion\":1",
        "\"schemaVersion\":1,\"schemaVersion\":1",
    );
    assert!(Request::decode(bytes.as_bytes()).is_err());
    for (key, value) in [
        ("goalId", json!(id())),
        ("version", json!(2)),
        ("payloadSha256", json!("0".repeat(64))),
    ] {
        let mut invalid = v.clone();
        invalid[key] = value;
        assert!(Request::decode(invalid.to_string().as_bytes()).is_err());
    }
    let mut invalid = v;
    invalid["payload"]["source"]["originalUrl"] = "https://example.org/account".into();
    assert!(Request::decode(invalid.to_string().as_bytes()).is_err());
    let mut invalid = status(&id(), DIGEST);
    invalid["payload"] = listing();
    assert!(Request::decode(invalid.to_string().as_bytes()).is_err());
}
#[test]
fn confirmed_receipt_survives_restart_assignment_and_exact_replay_without_repopulating() {
    let dir = tempdir().unwrap();
    let inbox = Inbox::new(dir.path());
    let op = id();
    let exchange = id();
    let send = submit(&op, &exchange, listing());
    let saved = run(&inbox, &send);
    assert_eq!(saved.outcome, Outcome::Committed);
    let recovered = run(&Inbox::new(dir.path()), &status(&op, DIGEST));
    assert_eq!(recovered.outcome, Outcome::RecordedForThisSend);
    assert_eq!(
        recovered.current_slot.unwrap().state,
        SlotState::MatchingCurrent
    );
    assert_eq!(recovered.committed_exchange_id.as_ref(), Some(&exchange));
    assert_eq!(recovered.commit_receipt_id, saved.commit_receipt_id);
    let pending = inbox.pending().unwrap().unwrap();
    assert_eq!(serde_json::to_value(&pending.payload).unwrap(), listing());
    let goal = id();
    assert_eq!(
        inbox.assign(&id(), &op, DIGEST, &goal),
        Err(InboxError::StaleItem)
    );
    inbox
        .assign(&pending.commit_receipt_id, &op, DIGEST, &goal)
        .unwrap();
    inbox
        .assign(&pending.commit_receipt_id, &op, DIGEST, &goal)
        .unwrap();
    assert!(inbox.pending().unwrap().is_none());
    assert_eq!(inbox.for_goal(&goal).unwrap().len(), 1);
    assert_eq!(run(&inbox, &send).outcome, Outcome::RecordedForThisSend);
    assert!(inbox.pending().unwrap().is_none());
    let checked = run(&inbox, &status(&op, DIGEST));
    assert_eq!(checked.outcome, Outcome::RecordedForThisSend);
    assert_eq!(checked.current_slot.unwrap().state, SlotState::Empty);
}
#[test]
fn separate_observations_and_unrelated_owners_do_not_claim_another_operation() {
    let dir = tempdir().unwrap();
    let inbox = Inbox::new(dir.path());
    let first = id();
    run(&inbox, &submit(&first, &id(), listing()));
    let identical = id();
    assert_eq!(
        run(&inbox, &submit(&identical, &id(), listing())).outcome,
        Outcome::IdenticalAlreadyWaiting
    );
    let checked = run(&inbox, &status(&identical, DIGEST));
    assert_eq!(checked.outcome, Outcome::IdenticalAlreadyWaiting);
    assert_eq!(checked.current_slot.unwrap().state, SlotState::Other);
    let mut later = listing();
    later["observedAt"] = "2026-11-30T12:00:01.000Z".into();
    assert_eq!(
        run(&inbox, &submit(&id(), &id(), later)).outcome,
        Outcome::OccupiedDifferent
    );
    let foreign = inbox.exchange(OTHER, &request(&submit(&first, &id(), listing())));
    assert_eq!(foreign.outcome, Outcome::OccupiedDifferent);
    assert!(foreign.commit_receipt_id.is_none());
}
#[test]
fn a_firefox_receipt_survives_assignment_without_becoming_a_chromium_receipt() {
    let dir = tempdir().unwrap();
    let inbox = Inbox::new(dir.path());
    let firefox = "firefox-addon:listing-inbox@kareero.org";
    let operation = id();
    let send = submit(&operation, &id(), listing());
    let saved = inbox.exchange(firefox, &request(&send));
    assert_eq!(saved.outcome, Outcome::Committed);
    let receipt = saved.commit_receipt_id.unwrap();

    let check = || inbox.exchange(firefox, &request(&status(&operation, DIGEST)));
    let waiting = check();
    assert_eq!(waiting.outcome, Outcome::RecordedForThisSend);
    assert_eq!(
        waiting.current_slot.unwrap().state,
        SlotState::MatchingCurrent
    );
    let foreign = run(&inbox, &status(&operation, DIGEST));
    assert!(foreign.commit_receipt_id.is_none());
    assert!(foreign.retry_exchange_id.is_none());
    assert_ne!(foreign.outcome, Outcome::RecordedForThisSend);

    let goal = id();
    inbox.assign(&receipt, &operation, DIGEST, &goal).unwrap();
    let cleared = check();
    assert_eq!(cleared.commit_receipt_id.as_deref(), Some(receipt.as_str()));
    assert_eq!(cleared.current_slot.unwrap().state, SlotState::Empty);
    let replay = inbox.exchange(firefox, &request(&submit(&operation, &id(), listing())));
    assert_eq!(replay.outcome, Outcome::RecordedForThisSend);
    assert!(inbox.pending().unwrap().is_none());
    assert_eq!(inbox.for_goal(&goal).unwrap().len(), 1);
}
#[test]
fn a_check_records_an_unseen_or_old_unsaved_attempt_and_refuses_its_late_send() {
    let dir = tempdir().unwrap();
    let inbox = Inbox::new(dir.path());
    let unseen = id();
    not_saved(&run(&inbox, &status(&unseen, DIGEST)), "unseen");
    assert_eq!(
        run(&inbox, &submit(&unseen, &id(), listing())).outcome,
        Outcome::Unavailable
    );
    assert!(inbox.pending().unwrap().is_none());
    let first = id();
    let second = id();
    let saved = run(&inbox, &submit(&first, &id(), listing()));
    run(&inbox, &submit(&second, &id(), listing()));
    let db = Connection::open(dir.path().join("browser-listings.sqlite3")).unwrap();
    db.execute("UPDATE operations SET first_seen=0", [])
        .unwrap();
    assert_eq!(
        run(&inbox, &status(&first, DIGEST)).outcome,
        Outcome::RecordedForThisSend
    );
    inbox
        .assign(
            saved.commit_receipt_id.as_ref().unwrap(),
            &first,
            DIGEST,
            &id(),
        )
        .unwrap();
    let linked = run(&inbox, &status(&first, DIGEST));
    assert_eq!(linked.outcome, Outcome::RecordedForThisSend);
    assert_eq!(linked.commit_receipt_id, saved.commit_receipt_id);
    assert_eq!(linked.committed_exchange_id, saved.committed_exchange_id);
    assert_eq!(linked.current_slot.unwrap().state, SlotState::Empty);
    assert!(linked.retry_exchange_id.is_none());
    let grant = not_saved(&run(&inbox, &status(&second, DIGEST)), "old and unsaved");
    assert_eq!(
        run(&inbox, &submit(&second, &grant, listing())).outcome,
        Outcome::Committed
    );
}
#[test]
fn a_checked_send_which_arrives_late_is_refused_whatever_the_inbox_held() {
    for held in [
        "no folder",
        "empty file",
        "empty inbox",
        "another listing",
        "the same listing",
    ] {
        let home = tempdir().unwrap();
        let path = home.path().join("data");
        let inbox = Inbox::new(&path);
        let file = path.join("browser-listings.sqlite3");
        let waiting = id();
        let mut receipt = None;
        if held != "no folder" {
            std::fs::create_dir(&path).unwrap();
        }
        if held == "empty file" {
            std::fs::write(&file, b"").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
            }
        }
        if ["empty inbox", "another listing", "the same listing"].contains(&held) {
            let mut other = listing();
            if held != "the same listing" {
                other["title"] = "Synthetic other listing".into();
            }
            let digest = serde_json::from_value::<Listing>(other.clone())
                .unwrap()
                .digest()
                .unwrap();
            let saved = run(&inbox, &submit(&waiting, &id(), other));
            assert_eq!(saved.outcome, Outcome::Committed, "{held}");
            receipt = Some((saved.commit_receipt_id.unwrap(), digest));
        }
        if held == "empty inbox" {
            let (receipt, digest) = receipt.take().unwrap();
            inbox.assign(&receipt, &waiting, &digest, &id()).unwrap();
        }

        let operation = id();
        let late = submit(&operation, &id(), listing());
        let checked = run(&inbox, &status(&operation, DIGEST));
        if let Some((receipt, digest)) = receipt {
            let expected = if held == "the same listing" {
                Outcome::IdenticalAlreadyWaiting
            } else {
                Outcome::OccupiedDifferent
            };
            assert_eq!(checked.outcome, expected, "{held}");
            assert!(checked.commit_receipt_id.is_none(), "{held}");
            assert!(checked.retry_exchange_id.is_none(), "{held}");
            let slot = checked.current_slot.unwrap().state;
            assert_eq!(slot, SlotState::Other, "{held}");
            inbox.assign(&receipt, &waiting, &digest, &id()).unwrap();
        } else {
            not_saved(&checked, held);
        }
        for _ in 0..2 {
            assert_eq!(run(&inbox, &late).outcome, Outcome::Unavailable, "{held}");
        }
        assert!(inbox.pending().unwrap().is_none(), "{held}");
        let grant = not_saved(&run(&inbox, &status(&operation, DIGEST)), held);
        assert_eq!(
            run(&inbox, &submit(&operation, &grant, listing())).outcome,
            Outcome::Committed,
            "{held}"
        );
    }
}
#[test]
fn a_check_settles_an_unsaved_attempt_again_after_a_day_or_a_clock_change() {
    // Checked 25 hours ago, and with a clock which has since been set back.
    for age in [25 * 3600, -3600] {
        let dir = tempdir().unwrap();
        let inbox = Inbox::new(dir.path());
        let operation = id();
        let grant = not_saved(&run(&inbox, &status(&operation, DIGEST)), "first check");
        date_record(dir.path(), &operation, now() - age);
        let before = now();
        let again = not_saved(&run(&inbox, &status(&operation, DIGEST)), "later check");
        assert_ne!(again, grant, "{age}");
        let dated: i64 = Connection::open(dir.path().join("browser-listings.sqlite3"))
            .unwrap()
            .query_row("SELECT first_seen FROM operations", [], |row| row.get(0))
            .unwrap();
        assert!((before..=now()).contains(&dated), "{age}");
        assert_eq!(
            run(&inbox, &submit(&operation, &grant, listing())).outcome,
            Outcome::Unavailable,
            "{age}"
        );
        assert_eq!(
            run(&inbox, &submit(&operation, &again, listing())).outcome,
            Outcome::Committed,
            "{age}"
        );
    }
}
#[test]
fn a_clock_set_back_between_check_and_retry_needs_one_more_check_and_saves_once() {
    let dir = tempdir().unwrap();
    let inbox = Inbox::new(dir.path());
    let operation = id();
    let grant = not_saved(&run(&inbox, &status(&operation, DIGEST)), "first check");
    date_record(dir.path(), &operation, now() + 3600);
    assert_eq!(
        run(&inbox, &submit(&operation, &grant, listing())).outcome,
        Outcome::Unavailable
    );
    let grant = not_saved(&run(&inbox, &status(&operation, DIGEST)), "second check");
    let retry = submit(&operation, &grant, listing());
    assert_eq!(run(&inbox, &retry).outcome, Outcome::Committed);
    assert_eq!(run(&inbox, &retry).outcome, Outcome::RecordedForThisSend);
    let saved = inbox.pending().unwrap().unwrap();
    let goal = id();
    inbox
        .assign(&saved.commit_receipt_id, &operation, DIGEST, &goal)
        .unwrap();
    assert_eq!(inbox.for_goal(&goal).unwrap().len(), 1);
    // The clock now stands before the save of a linked listing.
    date_record(dir.path(), &operation, now() + 3600);
    let checked = run(&inbox, &status(&operation, DIGEST));
    assert_eq!(checked.outcome, Outcome::RecordedForThisSend);
    assert_eq!(
        checked.commit_receipt_id.as_deref(),
        Some(saved.commit_receipt_id.as_str())
    );
}
#[test]
fn a_retry_refused_for_its_age_writes_nothing_and_leaves_the_inbox_usable() {
    // A record made 25 hours ago, and one dated an hour after the present time.
    for age in [25 * 3600, -3600] {
        let dir = tempdir().unwrap();
        let inbox = Inbox::new(dir.path());
        let first = id();
        let goal = id();
        let op = id();
        let committed = run(&inbox, &submit(&first, &id(), listing()));
        assert_eq!(
            run(&inbox, &submit(&op, &id(), listing())).outcome,
            Outcome::IdenticalAlreadyWaiting
        );
        let receipt = committed.commit_receipt_id.unwrap();
        inbox.assign(&receipt, &first, DIGEST, &goal).unwrap();
        let grant = run(&inbox, &status(&op, DIGEST)).retry_exchange_id.unwrap();
        let db = Connection::open(dir.path().join("browser-listings.sqlite3")).unwrap();
        let first_seen = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
            - age;
        db.execute(
            "UPDATE operations SET first_seen=?1 WHERE operation=?2",
            rusqlite::params![first_seen, op],
        )
        .unwrap();
        let recorded = || -> (String, String, i64) {
            db.query_row(
                "SELECT o.retry_exchange,e.kind,(SELECT count(*) FROM exchanges)
                 FROM operations o JOIN exchanges e ON e.exchange=o.retry_exchange
                 WHERE o.operation=?1",
                [&op],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap()
        };
        let before = recorded();
        assert_eq!((&before.0, before.1.as_str()), (&grant, "GRANT"));
        assert_eq!(
            run(&inbox, &submit(&op, &grant, listing())).outcome,
            Outcome::Unavailable
        );
        assert_eq!(recorded(), before);
        assert!(inbox.pending().unwrap().is_none());
        assert_eq!(inbox.for_goal(&goal).unwrap().len(), 1);
        inbox.assign(&receipt, &first, DIGEST, &goal).unwrap();
        let next = id();
        assert_eq!(
            run(&inbox, &submit(&next, &id(), listing())).outcome,
            Outcome::Committed
        );
        assert!(inbox.pending().unwrap().is_some());
    }
}
#[test]
fn retry_grant_fences_delayed_submits_rotates_and_cannot_cross_operation_or_origin() {
    let dir = tempdir().unwrap();
    let inbox = Inbox::new(dir.path());
    let first = id();
    let op = id();
    let original = id();
    let committed = run(&inbox, &submit(&first, &id(), listing()));
    assert_eq!(
        run(&inbox, &submit(&op, &original, listing())).outcome,
        Outcome::IdenticalAlreadyWaiting
    );
    inbox
        .assign(
            committed.commit_receipt_id.as_ref().unwrap(),
            &first,
            DIGEST,
            &id(),
        )
        .unwrap();
    let checked = run(&inbox, &status(&op, DIGEST));
    assert_eq!(checked.outcome, Outcome::VerifiedEmptyNotCommitted);
    assert_eq!(checked.current_slot.unwrap().state, SlotState::Empty);
    let old = checked.retry_exchange_id.unwrap();
    let status_req = status(&op, DIGEST);
    let grant = run(&inbox, &status_req).retry_exchange_id.unwrap();
    assert!(run(&inbox, &status_req).retry_exchange_id.is_none());
    for stale in [&original, &old, &id()] {
        assert_eq!(
            run(&inbox, &submit(&op, stale, listing())).outcome,
            Outcome::Unavailable
        );
    }
    assert_eq!(
        run(&inbox, &submit(&id(), &grant, listing())).outcome,
        Outcome::Unavailable
    );
    assert_eq!(
        inbox
            .exchange(OTHER, &request(&submit(&op, &grant, listing())))
            .outcome,
        Outcome::Unavailable
    );
    assert!(inbox.pending().unwrap().is_none());
    let confirmed = run(&Inbox::new(dir.path()), &submit(&op, &grant, listing()));
    assert_eq!(confirmed.outcome, Outcome::Committed);
    assert_eq!(confirmed.committed_exchange_id.unwrap(), grant);
    assert_eq!(
        run(&inbox, &submit(&op, &grant, listing())).outcome,
        Outcome::RecordedForThisSend
    );
}
#[test]
fn concurrent_native_process_connections_admit_only_one_waiting_observation() {
    let dir = tempdir().unwrap();
    let inbox = Inbox::new(dir.path());
    assert!(inbox.pending().unwrap().is_none());
    let gate = std::sync::Barrier::new(4);
    let outcomes = std::thread::scope(|s| {
        (0..4)
            .map(|_| {
                s.spawn(|| {
                    let send = submit(&id(), &id(), listing());
                    gate.wait();
                    run(&inbox, &send).outcome
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        outcomes
            .iter()
            .filter(|o| **o == Outcome::Committed)
            .count(),
        1
    );
    assert!(outcomes.iter().all(|o| matches!(
        o,
        Outcome::Committed
            | Outcome::IdenticalAlreadyWaiting
            | Outcome::BusyRefused
            | Outcome::Unavailable
    )));
    assert!(inbox.pending().unwrap().is_some());
}
#[test]
fn unavailable_current_read_can_preserve_historical_confirmation() {
    let dir = tempdir().unwrap();
    let inbox = Inbox::new(dir.path());
    let op = id();
    let saved = run(&inbox, &submit(&op, &id(), listing()));
    let db = Connection::open(dir.path().join("browser-listings.sqlite3")).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    let receipt = run(&inbox, &status(&op, DIGEST));
    assert_eq!(receipt.outcome, Outcome::RecordedForThisSend);
    assert_eq!(receipt.commit_receipt_id, saved.commit_receipt_id);
    let current = receipt.current_slot.unwrap();
    assert_eq!(current.state, SlotState::Unknown);
    assert!(current.checked_at.is_none());
    assert_eq!(
        run(&inbox, &submit(&id(), &id(), listing())).outcome,
        Outcome::BusyRefused
    );
}
#[test]
fn native_frames_are_bounded_and_only_the_paired_extension_can_write() {
    let dir = tempdir().unwrap();
    let inbox = Inbox::new(dir.path());
    let send = submit(&id(), &id(), listing());
    let bytes = frame(send.to_string().as_bytes());
    for origin in [OTHER, "https://127.0.0.1", "chrome-extension://*/"] {
        assert!(serve_one(origin, CHROME, &inbox, Cursor::new(&bytes), Vec::new()).is_err());
    }
    assert!(!valid_origin(
        "chrome-extension://abcdefghijklmnopabcdefghijklmnop/path"
    ));
    for bad in [
        vec![1, 0],
        u32::MAX.to_ne_bytes().to_vec(),
        vec![2, 0, 0, 0, b'{'],
    ] {
        assert!(serve_one(CHROME, CHROME, &inbox, Cursor::new(bad), Vec::new()).is_err());
    }
    assert!(inbox.pending().unwrap().is_none());
    let mut result = Vec::new();
    serve_one(CHROME, CHROME, &inbox, Cursor::new(bytes), &mut result).unwrap();
    let len = u32::from_ne_bytes(result[0..4].try_into().unwrap()) as usize;
    assert_eq!(len, result.len() - 4);
    let reply: Value = serde_json::from_slice(&result[4..]).unwrap();
    assert_eq!(reply["outcome"], "COMMITTED");
    assert!(reply.get("currentSlot").is_none());
}

#[test]
fn desktop_reads_leave_an_absent_store_absent_and_reject_orphaned_or_invalid_data() {
    let profile = tempdir().unwrap();
    let directory = profile.path().join("unopened");
    let inbox = Inbox::new(&directory);
    assert!(inbox.pending().unwrap().is_none());
    assert!(inbox.for_goal(&id()).unwrap().is_empty());
    assert!(!directory.exists());
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("browser-listings.sqlite3");
    let sidecar = directory.join("browser-listings.sqlite3-journal");
    std::fs::write(&sidecar, b"preserve").unwrap();
    assert!(matches!(inbox.pending(), Err(InboxError::Unavailable)));
    assert!(inbox.for_goal(&id()).is_err());
    assert_eq!(
        run(&inbox, &submit(&id(), &id(), listing())).outcome,
        Outcome::Unavailable
    );
    assert!(!path.exists());
    assert_eq!(std::fs::read(&sidecar).unwrap(), b"preserve");
    std::fs::remove_file(sidecar).unwrap();
    std::fs::write(&path, b"foreign bytes").unwrap();
    assert!(inbox.pending().is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"foreign bytes");
}

#[test]
fn missing_unique_index_and_multiple_pending_items_preserve_data_and_withhold_receipts() {
    let directory = tempdir().unwrap();
    let inbox = Inbox::new(directory.path());
    let first = id();
    let receipt = run(&inbox, &submit(&first, &id(), listing()))
        .commit_receipt_id
        .unwrap();
    inbox.assign(&receipt, &first, DIGEST, &id()).unwrap();
    assert_eq!(
        run(&inbox, &submit(&id(), &id(), listing())).outcome,
        Outcome::Committed
    );
    let db = Connection::open(directory.path().join("browser-listings.sqlite3")).unwrap();
    db.execute_batch("DROP INDEX one_pending; UPDATE listings SET goal_id=NULL")
        .unwrap();
    assert!(inbox.pending().is_err());
    assert!(inbox.for_goal(&id()).is_err());
    let checked = run(&inbox, &status(&first, DIGEST));
    assert_eq!(checked.outcome, Outcome::Unavailable);
    assert_eq!(checked.current_slot.unwrap().state, SlotState::Unknown);
    assert!(inbox.assign(&receipt, &first, DIGEST, &id()).is_err());
    assert_eq!(
        run(&inbox, &submit(&id(), &id(), listing())).outcome,
        Outcome::Unavailable
    );
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM listings WHERE goal_id IS NULL",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
}

#[test]
fn incoherent_single_pending_content_withholds_status_and_assignment() {
    let directory = tempdir().unwrap();
    let inbox = Inbox::new(directory.path());
    let op = id();
    let saved = run(&inbox, &submit(&op, &id(), listing()));
    let db = Connection::open(directory.path().join("browser-listings.sqlite3")).unwrap();
    db.execute("UPDATE listings SET payload=?1", [b"incoherent".as_slice()])
        .unwrap();
    assert!(inbox.pending().is_err());
    assert!(inbox.for_goal(&id()).is_err());
    assert_eq!(
        run(&inbox, &status(&op, DIGEST)).outcome,
        Outcome::Unavailable
    );
    assert!(
        inbox
            .assign(&saved.commit_receipt_id.unwrap(), &op, DIGEST, &id())
            .is_err()
    );
}

#[test]
fn read_status_and_assignment_leave_a_sidecar_free_wal_store_untouched() {
    let profile = tempdir().unwrap();
    let inbox = Inbox::new(profile.path());
    let op = id();
    let saved = run(&inbox, &submit(&op, &id(), listing()))
        .commit_receipt_id
        .unwrap();
    let file = profile.path().join("browser-listings.sqlite3");
    let db = Connection::open(&file).unwrap();
    let mode: String = db
        .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    drop(db);
    let bytes = std::fs::read(&file).unwrap();
    let assert_untouched = || {
        assert_eq!(std::fs::read_dir(profile.path()).unwrap().count(), 1);
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    };
    assert_untouched();
    assert!(inbox.pending().is_err());
    assert_untouched();
    assert!(inbox.for_goal(&id()).is_err());
    assert_untouched();
    assert_eq!(
        run(&inbox, &status(&op, DIGEST)).outcome,
        Outcome::Unavailable
    );
    assert_untouched();
    assert!(inbox.assign(&saved, &op, DIGEST, &id()).is_err());
    assert_untouched();
}

#[test]
fn assigning_leaves_an_empty_file_and_a_check_fills_it_but_not_a_foreign_one() {
    let profile = tempdir().unwrap();
    let file = profile.path().join("browser-listings.sqlite3");
    std::fs::write(&file, b"").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let inbox = Inbox::new(profile.path());
    assert!(inbox.assign(&id(), &id(), DIGEST, &id()).is_err());
    assert!(std::fs::read(&file).unwrap().is_empty());
    not_saved(&run(&inbox, &status(&id(), DIGEST)), "empty file");
    assert!(!std::fs::read(&file).unwrap().is_empty());
    assert!(inbox.pending().unwrap().is_none());
    std::fs::write(&file, b"x").unwrap();
    assert!(inbox.pending().is_err());
    assert!(inbox.assign(&id(), &id(), DIGEST, &id()).is_err());
    assert_eq!(
        run(&inbox, &submit(&id(), &id(), listing())).outcome,
        Outcome::Unavailable
    );
    assert_eq!(
        run(&inbox, &status(&id(), DIGEST)).outcome,
        Outcome::Unavailable
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"x");
    assert_eq!(std::fs::read_dir(profile.path()).unwrap().count(), 1);
}

#[cfg(unix)]
mod writer_lock {
    use super::{DIGEST, id, listing, run, submit};
    use listing_inbox::{Inbox, Outcome};
    use rusqlite::{Connection, Error, ErrorCode, OpenFlags};
    use serde_json::json;
    use std::{
        io::Write,
        path::Path,
        process::{Command, Stdio},
        time::Duration,
    };

    const PROBE: &str = "writer_lock::independent_writer_probe";
    fn probe(path: &Path, blocked: bool) {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", PROBE, "--nocapture"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        writeln!(input, "{}", json!({"path":path,"expectBusy":blocked})).unwrap();
        drop(input);
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("writer observation complete"));
    }

    #[test]
    #[ignore = "runs in an independently spawned process with one private database path on stdin"]
    fn independent_writer_probe() {
        let input: serde_json::Value = serde_json::from_reader(std::io::stdin().lock()).unwrap();
        let path = Path::new(input["path"].as_str().unwrap());
        assert_eq!(path.file_name().unwrap(), "browser-listings.sqlite3");
        let directory = path.parent().unwrap();
        assert_eq!(directory.parent(), Some(std::env::temp_dir().as_path()));
        assert!(
            directory
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("inbox-lock-")
        );
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .unwrap();
        db.busy_timeout(Duration::ZERO).unwrap();
        let blocked = match db.execute_batch("BEGIN IMMEDIATE") {
            Ok(()) => {
                db.execute_batch("ROLLBACK").unwrap();
                false
            }
            Err(Error::SqliteFailure(e, _)) if e.code == ErrorCode::DatabaseBusy => true,
            other => panic!("unexpected writer disposition: {other:?}"),
        };
        assert_eq!(blocked, input["expectBusy"].as_bool().unwrap());
        println!("writer observation complete");
    }

    #[test]
    fn desktop_inbox_read_and_assignment_preserve_an_active_writer_lock() {
        let profile = tempfile::Builder::new()
            .prefix("inbox-lock-")
            .tempdir()
            .unwrap();
        let dbpath = profile.path().join("browser-listings.sqlite3");
        let inbox = Inbox::new(profile.path());
        let operation = id();
        let result = run(&inbox, &submit(&operation, &id(), listing()));
        assert_eq!(result.outcome, Outcome::Committed);
        let saved = inbox.pending().unwrap().unwrap();
        probe(&dbpath, false);
        let holder =
            Connection::open_with_flags(&dbpath, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
        holder.execute_batch("BEGIN IMMEDIATE").unwrap();
        probe(&dbpath, true);
        assert_eq!(
            inbox.pending().unwrap().unwrap().commit_receipt_id,
            saved.commit_receipt_id
        );
        probe(&dbpath, true);
        assert!(
            inbox
                .assign(&saved.commit_receipt_id, &operation, DIGEST, &id())
                .is_err()
        );
        probe(&dbpath, true);
        holder.execute_batch("ROLLBACK").unwrap();
        probe(&dbpath, false);
    }
}
