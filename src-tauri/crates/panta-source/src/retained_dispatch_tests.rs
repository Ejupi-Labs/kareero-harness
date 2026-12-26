use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tempfile::tempdir;
use time::OffsetDateTime;

fn clock() -> i64 {
    i64::try_from(OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000).unwrap()
}

fn synthetic_brief() -> ReviewedBrief {
    ReviewedBrief::new(
        "synthetic engineer",
        None,
        Some(SwissLocation::Physical),
        false,
    )
    .unwrap()
}

#[derive(Clone, Copy)]
enum ReplyKind {
    Wait,
    Oversize,
    Malformed,
}

#[tokio::test]
async fn detached_original_send_reaches_only_one_receiver_and_settles_without_entry_reply() {
    real_send_and_local_check(false, ReplyKind::Wait).await;
    real_send_and_local_check(true, ReplyKind::Wait).await;
}

#[tokio::test]
async fn native_dispatch_records_oversized_and_malformed_replies_as_observed_failures() {
    real_send_and_local_check(false, ReplyKind::Oversize).await;
    real_send_and_local_check(false, ReplyKind::Malformed).await;
}

async fn real_send_and_local_check(drop_waiter: bool, reply: ReplyKind) {
    let dir = tempdir().unwrap();
    let goal = Uuid::new_v4();
    let stamp = RetainedEntryStamp::issue();
    let mut searches = RetainedSearches::new(dir.path());
    let charged = searches
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                let review = current
                    .review_start_for_entry(synthetic_brief(), true, clock(), &stamp)?
                    .unwrap();
                current.reserve_start_for_entry(review.consent, clock(), &stamp)
            },
        )
        .unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let destination = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let arrivals = Arc::new(AtomicUsize::new(0));
    let receiver_arrivals = Arc::clone(&arrivals);
    let entry_guard = Arc::new(std::sync::Mutex::new(()));
    let receiver_guard = Arc::clone(&entry_guard);
    let receiver = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("controlled receiver did not get a request: {error}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(&socket);
        let mut request = String::new();
        reader.read_line(&mut request).unwrap();
        assert_eq!(
            request,
            "GET /api/v1/jobs?q=synthetic+engineer&limit=5 HTTP/1.1\r\n"
        );
        loop {
            let mut line = String::new();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" {
                break;
            }
        }
        receiver_arrivals.fetch_add(1, Ordering::SeqCst);
        let _entry = receiver_guard.lock().unwrap();
        let response: &[u8] = match reply {
            ReplyKind::Wait => b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 10\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            ReplyKind::Oversize => b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 524289\r\nConnection: close\r\n\r\n",
            ReplyKind::Malformed => b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 1\r\nConnection: close\r\n\r\n{",
        };
        socket.write_all(response).unwrap();
        assert!(listener.accept().is_err());
    });

    let path = dir.path().to_owned();
    let view_stamp = stamp.clone();
    let duplicate = charged.clone();
    let wait = charged
        .launch_first_fixture(destination, move |send| {
            let _entry = entry_guard.lock().unwrap();
            RetainedSearches::new(&path)
                .with_current_goal(
                    goal,
                    |_, _| Ok(()),
                    |current| send.poll_current(current, &view_stamp, true),
                )
                .unwrap();
            HandoffDecision::Unknown
        })
        .unwrap();
    assert!(matches!(
        duplicate.launch_first_fixture(destination, |_| panic!("duplicate callback")),
        Err(AccessError::AlreadyAttempted)
    ));
    if drop_waiter {
        drop(wait);
    } else {
        assert_eq!(wait.wait().await, RetainedDispatchStatus::Uncertain);
    }

    let read = |searches: &mut RetainedSearches| {
        searches.with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                let origin = current.pin_shelf()?;
                current.with_original_first_result(&origin, charged.collection, charged.consent, Ok)
            },
        )
    };
    let until = Instant::now() + Duration::from_secs(5);
    let result = loop {
        if let Ok(result @ RetainedFirstResult::Settled { .. }) = read(&mut searches) {
            break result;
        }
        assert!(
            Instant::now() < until,
            "detached original settlement did not become readable"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    receiver.join().unwrap();
    assert_eq!(arrivals.load(Ordering::SeqCst), 1);
    let RetainedFirstResult::Settled {
        outcome:
            RetainedFirstOutcome::Failure {
                failure: RetainedFirstFailure::Response { failure, retry_at },
                ..
            },
        ..
    } = result
    else {
        panic!("original observed response failure required")
    };
    match reply {
        ReplyKind::Wait => {
            assert_eq!(
                failure,
                crate::ProviderFailure::RateLimited(crate::RetryDelay::Seconds(10))
            );
            let deadline = retry_at.unwrap();
            let (root, _) = ReviewRoot::pin_protected_review(dir.path()).unwrap();
            let ordinary = ProtectedBudget::open(dir.path(), Arc::new(root), true).unwrap();
            let consent = Uuid::new_v4();
            let brief = Uuid::new_v4();
            assert_eq!(
                ordinary.reserve(consent, brief, &[4; 32], AttemptKind::Initial, deadline - 1),
                Err(AccessError::WaitUntil(deadline))
            );
            ordinary
                .reserve(consent, brief, &[4; 32], AttemptKind::Initial, deadline)
                .unwrap();
        }
        ReplyKind::Oversize | ReplyKind::Malformed => {
            assert_eq!(failure, crate::ProviderFailure::InvalidResponse);
            assert_eq!(retry_at, None);
        }
    }
}

#[tokio::test]
async fn withdrawal_and_failed_preflight_cannot_call_the_receiver() {
    for contradictory in [false, true] {
        let dir = tempdir().unwrap();
        let goal = Uuid::new_v4();
        let stamp = RetainedEntryStamp::issue();
        let mut searches = RetainedSearches::new(dir.path());
        let charged = searches
            .with_current_goal(
                goal,
                |_, _| Ok(()),
                |current| {
                    let review = current
                        .review_start_for_entry(synthetic_brief(), true, clock(), &stamp)?
                        .unwrap();
                    current.reserve_start_for_entry(review.consent, clock(), &stamp)
                },
            )
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let path = dir.path().to_owned();
        let wait = charged
            .launch_first_fixture(listener.local_addr().unwrap(), move |send| {
                if contradictory {
                    RetainedSearches::new(&path)
                        .with_current_goal(
                            goal,
                            |_, _| Ok(()),
                            |current| {
                                assert!(
                                    send.poll_current(current, &RetainedEntryStamp::issue(), true)
                                        .is_err()
                                );
                                Ok(())
                            },
                        )
                        .unwrap();
                }
                HandoffDecision::Withdrawn
            })
            .unwrap();
        let result = wait.wait().await;
        assert_eq!(
            result,
            if contradictory {
                RetainedDispatchStatus::Uncertain
            } else {
                RetainedDispatchStatus::Settled
            }
        );
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        let state = searches
            .with_current_goal(
                goal,
                |_, _| Ok(()),
                |current| {
                    let origin = current.pin_shelf()?;
                    current.with_original_first_result(
                        &origin,
                        charged.collection,
                        charged.consent,
                        Ok,
                    )
                },
            )
            .unwrap();
        if contradictory {
            assert!(matches!(state, RetainedFirstResult::InFlight));
        } else {
            assert!(matches!(
                state,
                RetainedFirstResult::Settled {
                    outcome: RetainedFirstOutcome::Failure {
                        failure: RetainedFirstFailure::Withdrawn,
                        ..
                    },
                    ..
                }
            ));
        }
    }
}

#[test]
fn unavailable_runtime_latches_original_claim_and_unbound_charge_cannot_launch() {
    let dir = tempdir().unwrap();
    let goal = Uuid::new_v4();
    let mut searches = RetainedSearches::new(dir.path());
    let stamp = RetainedEntryStamp::issue();
    let charge = searches
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                let review = current
                    .review_start_for_entry(synthetic_brief(), true, clock(), &stamp)?
                    .unwrap();
                current.reserve_start_for_entry(review.consent, clock(), &stamp)
            },
        )
        .unwrap();
    assert!(matches!(
        charge.launch_first(|_| panic!("no runtime")),
        Err(AccessError::UnsettledAttempt)
    ));
    assert!(matches!(
        charge.launch_first(|_| panic!("spent")),
        Err(AccessError::AlreadyAttempted)
    ));

    let dir = tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let unbound = searches
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                let review = current
                    .review_start(synthetic_brief(), true, clock())?
                    .unwrap();
                current.reserve_start(review.consent, clock())
            },
        )
        .unwrap();
    assert!(matches!(
        unbound.launch_first(|_| panic!("unbound")),
        Err(AccessError::NoCurrentReview)
    ));
}

#[tokio::test]
async fn replaced_profile_does_not_send_or_settle_withdrawal() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    std::fs::create_dir(&profile).unwrap();
    let goal = Uuid::new_v4();
    let stamp = RetainedEntryStamp::issue();
    let mut searches = RetainedSearches::new(&profile);
    let charged = searches
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                let review = current
                    .review_start_for_entry(synthetic_brief(), true, clock(), &stamp)?
                    .unwrap();
                current.reserve_start_for_entry(review.consent, clock(), &stamp)
            },
        )
        .unwrap();
    let old = dir.path().join("original");
    std::fs::rename(&profile, &old).unwrap();
    std::fs::create_dir(&profile).unwrap();
    let original_ledger = old.join("swiss-listing-access/request-budget-v3.sqlite3");
    let before = std::fs::read(&original_ledger).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let replacement = profile.clone();
    let wait = charged
        .launch_first_fixture(listener.local_addr().unwrap(), move |send| {
            RetainedSearches::new(&replacement)
                .with_current_goal(
                    goal,
                    |_, _| Ok(()),
                    |current| {
                        assert!(send.poll_current(current, &stamp, true).is_err());
                        Ok(())
                    },
                )
                .unwrap();
            HandoffDecision::Withdrawn
        })
        .unwrap();
    assert_eq!(wait.wait().await, RetainedDispatchStatus::Uncertain);
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(std::fs::read_dir(profile).unwrap().count(), 0);
    assert_eq!(std::fs::read(original_ledger).unwrap(), before);
}
