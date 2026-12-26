//! Removed first charges have a separate, positive pre-poll decision.
use super::{retained_dispatch::with_handoff_test_hooks, *};
use crate::transport::RETAINED_TEST_TIME_ADVANCE;
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tempfile::tempdir;
use time::OffsetDateTime;

fn clock() -> i64 {
    i64::try_from(
        OffsetDateTime::now_utc()
            .unix_timestamp_nanos()
            .div_euclid(1_000_000),
    )
    .unwrap()
}

fn remove_before_send(
    profile: &Path,
    goal: Uuid,
    stamp: &RetainedEntryStamp,
) -> (ChargedSearchStart, Uuid) {
    RetainedSearches::new(profile)
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                let brief = ReviewedBrief::new("synthetic original", None, None, false).unwrap();
                let review = current
                    .review_start_for_entry(brief, true, clock(), stamp)?
                    .unwrap();
                let charge = current.reserve_start_for_entry(review.consent, clock(), stamp)?;
                let shelf = current.pin_shelf()?;
                let witness = current.with_original_first_selection(
                    &shelf,
                    charge.collection,
                    charge.consent,
                    |_, _, witness| Ok(witness),
                )?;
                let removal = current.review_forget(&shelf, &witness)?;
                let operation = removal.operation();
                assert_eq!(
                    current.confirm_forget(&shelf, removal)?,
                    RetainedForgetStatus::Confirmed
                );
                Ok((charge, operation))
            },
        )
        .unwrap()
}

#[tokio::test]
async fn exact_removed_first_charge_with_current_authority_records_zero_poll_withdrawal() {
    let dir = tempdir().unwrap();
    let goal = Uuid::new_v4();
    let stamp = RetainedEntryStamp::issue();
    let (charge, operation) = remove_before_send(dir.path(), goal, &stamp);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let polls = Arc::new(AtomicUsize::new(0));
    let profile = dir.path().to_owned();
    let result = charge
        .launch_first_observed_fixture(address, Arc::clone(&polls), move |send| {
            RetainedSearches::new(&profile)
                .with_current_goal(
                    goal,
                    |_, _| Ok(()),
                    |current| send.poll_current(current, &stamp, true),
                )
                .unwrap();
            HandoffDecision::Authorized
        })
        .unwrap()
        .wait()
        .await;
    assert_eq!(result, RetainedDispatchStatus::Settled);
    assert_eq!(polls.load(Ordering::Acquire), 0);
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert!(matches!(
        charge.launch_first_fixture(address, |_| panic!("removed charge launched twice")),
        Err(AccessError::AlreadyAttempted)
    ));
    let (state, attempts, hold, outcomes): (String, i64, i64, i64) = charge.history.read(|rows| {
        Ok(rows.query_row(
            "SELECT state,(SELECT count(*) FROM attempts),hold_until,(SELECT count(*) FROM retained_outcomes)
             FROM attempts,provider WHERE consent=?1", [charge.consent.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?)
    }).unwrap();
    assert_eq!(
        (state.as_str(), attempts, hold, outcomes),
        ("finished", 1, 0, 0)
    );
    RetainedSearches::new(dir.path())
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                let shelf = current.pin_shelf()?;
                assert!(current.list()?.is_empty());
                assert_eq!(
                    current.check_forget(&shelf, charge.collection, charge.consent, operation)?,
                    RetainedForgetStatus::Confirmed
                );
                assert!(
                    current
                        .with_original_first_result(&shelf, charge.collection, charge.consent, Ok)
                        .is_err()
                );
                Ok(())
            },
        )
        .unwrap();
}

#[tokio::test]
async fn generic_or_disputed_removed_decisions_are_not_withdrawal() {
    for fault in [
        "generic",
        "stamp",
        "opt-out",
        "clock",
        "hold",
        "cutoff",
        "close",
        "contradiction",
        "owner",
    ] {
        let dir = tempdir().unwrap();
        let goal = Uuid::new_v4();
        let original_stamp = RetainedEntryStamp::issue();
        let (charge, _) = remove_before_send(dir.path(), goal, &original_stamp);
        let ledger = dir
            .path()
            .join("swiss-listing-access/request-budget-v3.sqlite3");
        if fault == "clock" || fault == "hold" {
            let db = rusqlite::Connection::open(&ledger).unwrap();
            db.execute_batch("PRAGMA journal_mode=PERSIST; BEGIN EXCLUSIVE")
                .unwrap();
            let statement = if fault == "clock" {
                "UPDATE provider SET last_clock=?1 WHERE singleton=1"
            } else {
                "UPDATE provider SET hold_until=?1 WHERE singleton=1"
            };
            assert_eq!(db.execute(statement, [clock() + 60_000]).unwrap(), 1);
            db.execute_batch("COMMIT").unwrap();
        }
        let bytes = std::fs::read(&ledger).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let polls = Arc::new(AtomicUsize::new(0));
        let profile = dir.path().to_owned();
        let result = charge
            .launch_first_observed_fixture(
                listener.local_addr().unwrap(),
                Arc::clone(&polls),
                move |send| {
                    if fault == "generic" {
                        return HandoffDecision::Withdrawn;
                    }
                    if fault == "cutoff" {
                        RETAINED_TEST_TIME_ADVANCE.set(Duration::from_secs(8));
                    }
                    let stamp = if fault == "stamp" {
                        RetainedEntryStamp::issue()
                    } else {
                        original_stamp
                    };
                    let decision = with_handoff_test_hooks(
                        || {},
                        fault == "close",
                        || {
                            RetainedSearches::new(&profile).with_current_goal(
                                goal,
                                |_, _| Ok(()),
                                |current| {
                                    send.poll_current(current, &stamp, fault != "opt-out")?;
                                    if fault == "contradiction" {
                                        assert_eq!(
                                            send.poll_current(current, &stamp, true),
                                            Err(AccessError::AlreadyAttempted)
                                        );
                                    }
                                    Ok(())
                                },
                            )
                        },
                    );
                    RETAINED_TEST_TIME_ADVANCE.set(Duration::ZERO);
                    if fault == "owner" {
                        assert!(decision.is_ok());
                        HandoffDecision::Withdrawn
                    } else {
                        HandoffDecision::Authorized
                    }
                },
            )
            .unwrap()
            .wait()
            .await;
        assert_eq!(result, RetainedDispatchStatus::Uncertain, "{fault}");
        assert_eq!(polls.load(Ordering::Acquire), 0, "{fault}");
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock,
            "{fault}"
        );
        assert_eq!(std::fs::read(&ledger).unwrap(), bytes, "{fault}");
    }
}
