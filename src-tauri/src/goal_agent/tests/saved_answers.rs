//! The answer of Gmail is saved although another save runs, and a claim whose
//! own save is in doubt never reaches Gmail.
use super::super::delivery::save_until_limit;
use super::super::store::NEXT_SAVE_UNKNOWN;
use super::*;
use rusqlite::{Connection, TransactionBehavior};
use std::{
    cell::Cell,
    sync::mpsc,
    thread,
    time::{Duration as Wait, Instant},
};

/// Another connection starts a save and ends it after two seconds, which is
/// longer than one attempt to save waits.
pub(crate) fn save_elsewhere(root: &Path) {
    let path = root.join("goal-agent.sqlite3");
    let journal = root.join("goal-agent.sqlite3-journal");
    let (started, start) = mpsc::channel();
    thread::spawn(move || {
        let mut db = Connection::open(path).unwrap();
        db.busy_timeout(Wait::from_secs(5)).unwrap();
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        let version: i64 = tx
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        tx.pragma_update(None, "user_version", version).unwrap();
        started.send(()).unwrap();
        thread::sleep(Wait::from_secs(2));
        tx.commit().unwrap();
    });
    start.recv().unwrap();
    assert!(journal.is_file());
}

fn prepared() -> (Fixture, Application) {
    let fixture = Fixture::new();
    fixture.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let app = fixture.review(FIRST, "example/coast");
    (fixture, app)
}

/// Delivery claims and reservations which the profile holds.
fn held(fixture: &Fixture) -> (i64, i64) {
    Store::new(fixture.root())
        .read_history(|db| {
            Ok(db.query_row(
                "SELECT (SELECT count(*) FROM delivery_claims),
                        (SELECT count(*) FROM submission_sources)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .unwrap()
        .unwrap()
}

fn send(fixture: &Fixture, mail: &FakeMail, input: SendInput) -> Result<Session> {
    tauri::async_runtime::block_on(delivery::send(
        fixture.root(),
        &LiveOperations::default(),
        mail,
        input,
    ))
}

#[test]
fn a_reviewed_send_saves_the_answer_although_another_save_runs() {
    for refused in [false, true] {
        let (fixture, app) = prepared();
        let input = fixture.approve(FIRST, app);
        let mail = FakeMail {
            saved_elsewhere_at_answer: Some(fixture.root().into()),
            ..FakeMail::default()
        };
        if refused {
            *mail.response.lock().unwrap() = Some(MailResult::NotSent);
        }
        let session = send(&fixture, &mail, input).unwrap();
        assert_eq!(
            session.applications[0].status,
            if refused {
                DeliveryStatus::NotSent
            } else {
                DeliveryStatus::Sent
            }
        );
        assert_eq!(mail.sends.load(Ordering::SeqCst), 1);
        // A refused job is free again. A sent one stays held.
        assert_eq!(held(&fixture), if refused { (0, 0) } else { (1, 1) });
    }
}

#[test]
fn a_reviewed_list_saves_the_answer_although_another_save_runs() {
    for refused in [false, true] {
        let (fixture, app) = prepared();
        let input = BatchInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: fixture.session(FIRST).revision,
            applications: vec![BatchItem {
                application_id: app.id,
                review_digest: app.review_digest,
            }],
            expires_at: (OffsetDateTime::now_utc() + time::Duration::minutes(5))
                .format(&Rfc3339)
                .unwrap(),
        };
        let mail = FakeMail {
            saved_elsewhere_at_answer: Some(fixture.root().into()),
            ..FakeMail::default()
        };
        if refused {
            *mail.response.lock().unwrap() = Some(MailResult::NotSent);
        }
        let session = tauri::async_runtime::block_on(delivery::batch(
            fixture.root(),
            &LiveOperations::default(),
            &mail,
            input,
        ))
        .unwrap();
        assert_eq!(
            session.applications[0].status,
            if refused {
                DeliveryStatus::NotSent
            } else {
                DeliveryStatus::Sent
            }
        );
        assert_eq!(session.batches[0].status, BatchStatus::Completed);
        assert_eq!(mail.sends.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn a_claim_saved_but_reported_unknown_is_closed_as_not_sent() {
    let (fixture, app) = prepared();
    let input = fixture.approve(FIRST, app);
    let again = serde_json::from_value(serde_json::to_value(&input).unwrap()).unwrap();
    let mail = FakeMail::default();
    NEXT_SAVE_UNKNOWN.set(Some(true));
    let session = send(&fixture, &mail, input).unwrap();
    assert_eq!(session.applications[0].status, DeliveryStatus::NotSent);
    assert_eq!(held(&fixture), (0, 0));
    // The same request again reports what was saved and sends nothing.
    let replayed = send(&fixture, &mail, again).unwrap();
    assert_eq!(replayed.applications[0].status, DeliveryStatus::NotSent);
    assert_eq!(mail.sends.load(Ordering::SeqCst), 0);
}

#[test]
fn a_claim_which_was_not_saved_keeps_the_approval_and_reaches_nobody() {
    let (fixture, app) = prepared();
    let input = fixture.approve(FIRST, app);
    let mail = FakeMail::default();
    NEXT_SAVE_UNKNOWN.set(Some(false));
    let refusal = send(&fixture, &mail, input).unwrap_err();
    assert_eq!(refusal.code, "write_outcome_unknown");
    let session = fixture.session(FIRST);
    assert_eq!(session.applications[0].status, DeliveryStatus::Approved);
    assert!(session.applications[0].attempt_id.is_none());
    assert_eq!(mail.sends.load(Ordering::SeqCst), 0);
}

#[test]
fn only_the_save_repeats_and_it_ends_a_minute_after_the_claim() {
    // A profile without a history, so that the repair has nothing to end.
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    tauri::async_runtime::block_on(async {
        let claimed_ago = |seconds| {
            Instant::now()
                .checked_sub(Wait::from_secs(seconds))
                .unwrap()
        };
        for code in ["store_unavailable", "write_outcome_unknown"] {
            let tries = Cell::new(0);
            let saved = save_until_limit(root, claimed_ago(0), || {
                tries.set(tries.get() + 1);
                if tries.get() < 3 {
                    Err(AgentError::new(code))
                } else {
                    Ok(())
                }
            })
            .await;
            assert!(saved.is_ok());
            assert_eq!(tries.get(), 3);
        }
        // Past the limit the save is tried once and the answer stays unsaved.
        for (age, most) in [(59, 4), (60, 1), (61, 1)] {
            let tries = Cell::new(0);
            let saved: Result<()> = save_until_limit(root, claimed_ago(age), || {
                tries.set(tries.get() + 1);
                Err(AgentError::new("store_unavailable"))
            })
            .await;
            assert_eq!(saved.unwrap_err().code, "store_unavailable");
            assert!((1..=most).contains(&tries.get()), "{}", tries.get());
        }
        // Any other refusal is final.
        let tries = Cell::new(0);
        let saved: Result<()> = save_until_limit(root, claimed_ago(0), || {
            tries.set(tries.get() + 1);
            Err(AgentError::new("request_conflict"))
        })
        .await;
        assert_eq!(saved.unwrap_err().code, "request_conflict");
        assert_eq!(tries.get(), 1);
    });
}

#[test]
fn an_unreached_gmail_frees_the_job_and_says_so() {
    let (fixture, app) = prepared();
    let input = fixture.approve(FIRST, app);
    let mail = FakeMail::default();
    *mail.response.lock().unwrap() = Some(MailResult::NotConnected);
    let session = send(&fixture, &mail, input).unwrap();
    assert_eq!(session.applications[0].status, DeliveryStatus::NotSent);
    assert_eq!(held(&fixture), (0, 0));
    assert_eq!(
        session.events.last().unwrap().detail,
        "Nothing was sent. Kareero could not reach Gmail. Check your network, then review the application again."
    );
}
