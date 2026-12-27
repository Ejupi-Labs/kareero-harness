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

#[tokio::test]
async fn authorized_page_has_one_first_poll_and_one_arrival_across_concurrent_launches_and_cold_reads()
 {
    use std::sync::{Barrier, Mutex, atomic::AtomicBool};

    let dir = tempdir().unwrap();
    let goal = Uuid::new_v4();
    let stamp = RetainedEntryStamp::issue();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let destination = listener.local_addr().unwrap();
    let polls = Arc::new(AtomicUsize::new(0));
    let arrivals = Arc::new(AtomicUsize::new(0));
    let done = Arc::new(AtomicBool::new(false));
    let entry = Arc::new(Mutex::new(true));

    let receiver = {
        let polls = Arc::clone(&polls);
        let arrivals = Arc::clone(&arrivals);
        let done = Arc::clone(&done);
        let entry = Arc::clone(&entry);
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                let completed = done.load(Ordering::Acquire);
                assert!(
                    Instant::now() < deadline,
                    "receiver expired before cold reads"
                );
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        socket.set_nonblocking(false).unwrap();
                        socket
                            .set_read_timeout(Some(Duration::from_secs(3)))
                            .unwrap();
                        let mut parser = BufReader::new(&socket);
                        let mut line = String::new();
                        parser.read_line(&mut line).unwrap();
                        assert_eq!(
                            line,
                            "GET /api/v1/jobs?q=synthetic+engineer&limit=5 HTTP/1.1\r\n"
                        );
                        loop {
                            line.clear();
                            assert!(parser.read_line(&mut line).unwrap() > 0);
                            if line == "\r\n" {
                                break;
                            }
                        }
                        assert_eq!(arrivals.fetch_add(1, Ordering::SeqCst), 0);
                        // Actual departure wins after native send and before the reply.
                        *entry.lock().unwrap() = false;
                        assert_eq!(polls.load(Ordering::Acquire), 1);
                        let body = br#"{"count":null,"page_count":1,"limit":5,"offset":0,"has_more":true,"next_offset":18,"snapshot_at":"2026-12-01T00:00:00Z","query":"synthetic engineer","interpreted_terms":["synthetic","engineer"],"query_truncated":false,"jobs":[{"id":"native-original","title":"Synthetic role","source_enabled":true,"location_class":"physical_ch"}]}"#;
                        write!(&mut socket,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Request-ID: first-observed\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()).unwrap();
                        socket.write_all(body).unwrap();
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        if completed {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(error) => panic!("controlled receiver: {error}"),
                }
            }
        })
    };

    let mut searches = RetainedSearches::new(dir.path());
    let charged = searches
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                let dismissed = current
                    .review_start_for_entry(synthetic_brief(), true, clock(), &stamp)?
                    .unwrap();
                assert!(current.dismiss(dismissed.consent));
                assert!(matches!(
                    current.reserve_start_for_entry(dismissed.consent, clock(), &stamp),
                    Err(AccessError::NoCurrentReview)
                ));
                assert_eq!(polls.load(Ordering::Acquire), 0);
                assert_eq!(arrivals.load(Ordering::Acquire), 0);
                let review = current
                    .review_start_for_entry(synthetic_brief(), true, clock(), &stamp)?
                    .unwrap();
                current.reserve_start_for_entry(review.consent, clock(), &stamp)
            },
        )
        .unwrap();
    let mut stale = charged.clone();
    stale.consent = Uuid::new_v4();
    assert!(matches!(
        stale.launch_first_observed_fixture(destination, Arc::clone(&polls), |_| panic!(
            "crossed public ID spent original charge"
        )),
        Err(AccessError::LocalStateUnavailable)
    ));

    let runtime = tokio::runtime::Handle::current();
    let start = Barrier::new(2);
    let path = dir.path().to_owned();
    let launch = || {
        let _runtime = runtime.enter();
        start.wait();
        let entry = Arc::clone(&entry);
        let path = path.clone();
        let stamp = stamp.clone();
        charged.launch_first_observed_fixture(destination, Arc::clone(&polls), move |send| {
            let active = entry.lock().unwrap();
            assert!(*active);
            RetainedSearches::new(&path)
                .with_current_goal(
                    goal,
                    |_, _| Ok(()),
                    |current| send.poll_current(current, &stamp, true),
                )
                .unwrap();
            HandoffDecision::Authorized
        })
    };
    let (a, b) = std::thread::scope(|scope| {
        let competitor = scope.spawn(launch);
        let other = launch();
        (competitor.join().unwrap(), other)
    });
    let owner = match (a, b) {
        (Ok(owner), Err(AccessError::AlreadyAttempted))
        | (Err(AccessError::AlreadyAttempted), Ok(owner)) => owner,
        _ => panic!("exactly one native claim must win"),
    };
    assert_eq!(owner.wait().await, RetainedDispatchStatus::Settled);
    assert!(!*entry.lock().unwrap());

    for _ in 0..2 {
        let mut cold = RetainedSearches::new(dir.path());
        let result = cold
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
        let RetainedFirstResult::Settled {
            outcome: RetainedFirstOutcome::Page { page, request_id },
            ..
        } = result
        else {
            panic!("original first page required")
        };
        assert_eq!(request_id.as_deref(), Some("first-observed"));
        assert_eq!(page.loaded, 1);
        assert_eq!(page.echoed_query, "synthetic engineer");
        assert_eq!(page.leads[0].id(), "native-original");
        assert!(
            page.next_page_url()
                .unwrap()
                .query_pairs()
                .any(|(key, value)| key == "offset" && value == "18")
        );
    }
    done.store(true, Ordering::Release);
    receiver.join().unwrap();
    assert_eq!(polls.load(Ordering::Acquire), 1);
    assert_eq!(arrivals.load(Ordering::Acquire), 1);
}

#[tokio::test]
async fn unpolled_authorization_and_rolled_back_clock_have_zero_send_edges() {
    for rollback in [false, true] {
        let dir = tempdir().unwrap();
        let goal = Uuid::new_v4();
        let stamp = RetainedEntryStamp::issue();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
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
        if rollback {
            let db = rusqlite::Connection::open(
                dir.path()
                    .join("swiss-listing-access/request-budget-v3.sqlite3"),
            )
            .unwrap();
            let mode: String = db
                .query_row("PRAGMA journal_mode=PERSIST", [], |row| row.get(0))
                .unwrap();
            assert_eq!(mode, "persist");
            assert_eq!(
                db.execute(
                    "UPDATE provider SET last_clock=?1 WHERE singleton=1",
                    [clock() + 60_000]
                )
                .unwrap(),
                1
            );
        }
        let ledger = dir
            .path()
            .join("swiss-listing-access/request-budget-v3.sqlite3");
        let before = std::fs::read(&ledger).unwrap();
        let polls = Arc::new(AtomicUsize::new(0));
        let path = dir.path().to_owned();
        let wait = charged
            .launch_first_observed_fixture(
                listener.local_addr().unwrap(),
                Arc::clone(&polls),
                move |send| {
                    if rollback {
                        RetainedSearches::new(&path)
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
                    } else {
                        HandoffDecision::Authorized
                    }
                },
            )
            .unwrap();
        assert_eq!(wait.wait().await, RetainedDispatchStatus::Uncertain);
        assert_eq!(polls.load(Ordering::Acquire), 0);
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert_eq!(std::fs::read(ledger).unwrap(), before);
    }
}

fn open_competing_writer(path: &std::path::Path) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(path).unwrap();
    db.busy_timeout(Duration::ZERO).unwrap();
    let mode: String = db
        .query_row("PRAGMA journal_mode=PERSIST", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "persist");
    db
}

fn commit_hold(db: &rusqlite::Connection) -> rusqlite::Result<()> {
    db.execute_batch("BEGIN EXCLUSIVE")?;
    assert_eq!(
        db.execute(
            "UPDATE provider SET hold_until=?1 WHERE singleton=1",
            [clock() + 60_000],
        )?,
        1
    );
    db.execute_batch("COMMIT")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn final_protected_read_excludes_writer_but_releases_before_reply_and_failed_guard_drains() {
    use super::retained_dispatch::with_handoff_test_hooks;
    use std::sync::mpsc::sync_channel;
    let dir = tempdir().unwrap();
    let goal = Uuid::new_v4();
    let stamp = RetainedEntryStamp::issue();
    let charged = RetainedSearches::new(dir.path())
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
    let ledger = dir
        .path()
        .join("swiss-listing-access/request-budget-v3.sqlite3");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (arrived, first_arrival) = sync_channel(0);
    let (reply, reply_allowed) = sync_channel(0);
    listener.set_nonblocking(true).unwrap();
    let receiver = std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(4);
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < until =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("controlled receiver failed: {error}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::new(&socket);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(
            line,
            "GET /api/v1/jobs?q=synthetic+engineer&limit=5 HTTP/1.1\r\n"
        );
        loop {
            line.clear();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" {
                break;
            }
        }
        arrived.send(()).unwrap();
        reply_allowed.recv_timeout(Duration::from_secs(2)).unwrap();
        socket.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 80\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    });
    let profile = dir.path().to_owned();
    let writer = open_competing_writer(&ledger);
    let polls = Arc::new(AtomicUsize::new(0));
    let wait = charged
        .launch_first_observed_fixture(address, Arc::clone(&polls), move |send| {
            with_handoff_test_hooks(
                move || {
                    let error = std::thread::spawn(move || commit_hold(&writer))
                        .join()
                        .unwrap()
                        .unwrap_err();
                    assert_eq!(
                        error.sqlite_error_code(),
                        Some(rusqlite::ErrorCode::DatabaseBusy)
                    );
                },
                true,
                || {
                    let result = RetainedSearches::new(&profile).with_current_goal(
                        goal,
                        |_, _| Ok(()),
                        |current| send.poll_current(current, &stamp, true),
                    );
                    assert!(result.is_err());
                    // A positive owner response cannot restore the disputed guard.
                    HandoffDecision::Authorized
                },
            )
        })
        .unwrap();
    first_arrival.recv_timeout(Duration::from_secs(5)).unwrap();
    std::thread::spawn(move || commit_hold(&open_competing_writer(&ledger)))
        .join()
        .unwrap()
        .unwrap();
    reply.send(()).unwrap();
    assert_eq!(wait.wait().await, RetainedDispatchStatus::Uncertain);
    receiver.join().unwrap();
    assert_eq!(polls.load(Ordering::Acquire), 1);
    let outcome = RetainedSearches::new(dir.path())
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                let origin = current.pin_shelf()?;
                current.with_original_first_result(&origin, charged.collection, charged.consent, Ok)
            },
        )
        .unwrap();
    assert!(matches!(
        outcome,
        RetainedFirstResult::Settled {
            outcome: RetainedFirstOutcome::Failure {
                failure: RetainedFirstFailure::Response {
                    failure: crate::ProviderFailure::RateLimited(_),
                    ..
                },
                ..
            },
            ..
        }
    ));
}

#[tokio::test]
async fn earlier_committed_hold_and_expired_prepared_deadline_refuse_without_a_poll() {
    use crate::transport::RETAINED_TEST_TIME_ADVANCE;
    for prior_hold in [true, false] {
        let dir = tempdir().unwrap();
        let goal = Uuid::new_v4();
        let stamp = RetainedEntryStamp::issue();
        let charged = RetainedSearches::new(dir.path())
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
        let ledger = dir
            .path()
            .join("swiss-listing-access/request-budget-v3.sqlite3");
        if prior_hold {
            commit_hold(&open_competing_writer(&ledger)).unwrap();
        }
        let bytes = std::fs::read(&ledger).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let destination = listener.local_addr().unwrap();
        let profile = dir.path().to_owned();
        let polls = Arc::new(AtomicUsize::new(0));
        let wait = charged
            .launch_first_observed_fixture(destination, Arc::clone(&polls), move |send| {
                if !prior_hold {
                    RETAINED_TEST_TIME_ADVANCE.set(Duration::from_secs(8));
                }
                let result = RetainedSearches::new(&profile).with_current_goal(
                    goal,
                    |_, _| Ok(()),
                    |current| send.poll_current(current, &stamp, true),
                );
                RETAINED_TEST_TIME_ADVANCE.set(Duration::ZERO);
                assert!(result.is_err());
                HandoffDecision::Authorized
            })
            .unwrap();
        assert_eq!(wait.wait().await, RetainedDispatchStatus::Uncertain);
        assert!(matches!(
            charged.launch_first_fixture(destination, |_| panic!("second claim")),
            Err(AccessError::AlreadyAttempted)
        ));
        assert_eq!(polls.load(Ordering::Acquire), 0);
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert_eq!(std::fs::read(ledger).unwrap(), bytes);
    }
}

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    process::{Command, Stdio},
    sync::{Mutex, OnceLock, mpsc},
};

struct RemovalObservation {
    observed: mpsc::Sender<i64>,
    contention: Option<mpsc::Sender<()>>,
}

fn removal_observations() -> &'static Mutex<HashMap<Uuid, RemovalObservation>> {
    static OBSERVATIONS: OnceLock<Mutex<HashMap<Uuid, RemovalObservation>>> = OnceLock::new();
    OBSERVATIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

thread_local! {
    static FORGET_BARRIER: Cell<bool> = const { Cell::new(false) };
    static EXPECT_ORDER_CONTENTION: RefCell<Option<mpsc::Sender<()>>> = const { RefCell::new(None) };
}

pub(crate) fn forget_transaction_barrier() {
    if FORGET_BARRIER.replace(false) {
        child_barrier("forget-transaction-held");
    }
}

pub(crate) fn ordered_settlement_waiting() {
    if let Some(waiting) = EXPECT_ORDER_CONTENTION.take() {
        let _ = waiting.send(());
    }
}

pub(super) fn first_response_before_settlement(
    consent: Uuid,
    evidence: &FirstSettlement,
    observed: i64,
) {
    let observation = removal_observations().lock().unwrap().remove(&consent);
    if let Some(observation) = observation {
        assert!(matches!(
            evidence,
            FirstSettlement::ResponseFailure {
                failure: crate::ProviderFailure::RateLimited(crate::RetryDelay::Seconds(80)),
                ..
            }
        ));
        EXPECT_ORDER_CONTENTION.set(observation.contention);
        observation.observed.send(observed).unwrap();
    }
}

fn child_barrier(marker: &str) {
    // Libtest can print the test name without a trailing newline.
    println!("\n{marker}");
    std::io::stdout().flush().unwrap();
    let mut resume = String::new();
    std::io::stdin().read_line(&mut resume).unwrap();
    assert_eq!(resume.trim(), "resume");
}

const FORGET_CHILD_PROFILE: &str = "KAREERO_TEST_FORGET_RATE_LIMIT_PROFILE";

fn forget_rate_limit_child(profile: &Path) {
    let id = |name| Uuid::parse_str(&std::env::var(name).unwrap()).unwrap();
    let goal = id("KAREERO_TEST_FORGET_RATE_LIMIT_GOAL");
    let collection = id("KAREERO_TEST_FORGET_RATE_LIMIT_COLLECTION");
    let consent = id("KAREERO_TEST_FORGET_RATE_LIMIT_CONSENT");
    let removal_first = std::env::var("KAREERO_TEST_FORGET_RATE_LIMIT_ORDER").unwrap() == "forget";
    RetainedSearches::new(profile)
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                let origin = current.pin_shelf()?;
                let witness = current.with_original_first_selection(
                    &origin,
                    collection,
                    consent,
                    |_, result, witness| {
                        assert!(matches!(result, RetainedFirstResult::InFlight));
                        Ok(witness)
                    },
                )?;
                let review = current.review_forget(&origin, &witness)?;
                let operation = review.operation();
                if removal_first {
                    FORGET_BARRIER.set(true);
                } else {
                    child_barrier("forget-review-held");
                }
                let result = current.confirm_forget(&origin, review);
                if removal_first {
                    assert_eq!(result?, RetainedForgetStatus::Confirmed);
                } else {
                    assert!(result.is_err());
                }
                println!("forget-operation {operation}");
                Ok(())
            },
        )
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cross_process_forget_and_observed_rate_limit_preserve_one_original_debit() {
    if let Some(profile) = std::env::var_os(FORGET_CHILD_PROFILE) {
        forget_rate_limit_child(Path::new(&profile));
        return;
    }
    for removal_first in [true, false] {
        exercise_cross_process_rate_limit(removal_first).await;
    }
}

async fn exercise_cross_process_rate_limit(removal_first: bool) {
    let timeout = Duration::from_secs(5);
    let dir = tempdir().unwrap();
    let goal = Uuid::new_v4();
    let stamp = RetainedEntryStamp::issue();
    let charge = RetainedSearches::new(dir.path())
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
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let polls = Arc::new(AtomicUsize::new(0));
    let profile = dir.path().to_owned();
    let (observed, observation) = mpsc::channel();
    let (contended, contention) = mpsc::channel();
    removal_observations().lock().unwrap().insert(
        charge.consent,
        RemovalObservation {
            observed,
            contention: removal_first.then_some(contended),
        },
    );
    let wait = charge
        .launch_first_observed_fixture(
            listener.local_addr().unwrap(),
            Arc::clone(&polls),
            move |send| {
                RetainedSearches::new(&profile)
                    .with_current_goal(
                        goal,
                        |_, _| Ok(()),
                        |current| send.poll_current(current, &stamp, true),
                    )
                    .unwrap();
                HandoffDecision::Authorized
            },
        )
        .unwrap();
    let (socket, _) = tokio::time::timeout(timeout, listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut socket = socket.into_std().unwrap();
    socket.set_nonblocking(false).unwrap();
    socket.set_read_timeout(Some(timeout)).unwrap();
    let mut reader = BufReader::new(&socket);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(
        line,
        "GET /api/v1/jobs?q=synthetic+engineer&limit=5 HTTP/1.1\r\n"
    );
    while line != "\r\n" {
        line.clear();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
    }
    assert_eq!(polls.load(Ordering::Acquire), 1);

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "retained_search::retained_dispatch_tests::cross_process_forget_and_observed_rate_limit_preserve_one_original_debit", "--nocapture"])
        .env(FORGET_CHILD_PROFILE, dir.path())
        .env("KAREERO_TEST_FORGET_RATE_LIMIT_GOAL", goal.to_string())
        .env("KAREERO_TEST_FORGET_RATE_LIMIT_COLLECTION", charge.collection.to_string())
        .env("KAREERO_TEST_FORGET_RATE_LIMIT_CONSENT", charge.consent.to_string())
        .env("KAREERO_TEST_FORGET_RATE_LIMIT_ORDER", if removal_first { "forget" } else { "settle" })
        .stdin(Stdio::piped()).stdout(Stdio::piped())
        .spawn().unwrap();
    let output = child.stdout.take().unwrap();
    let (lines_out, lines) = mpsc::channel();
    let drain = std::thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            if lines_out.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    let event = |predicate: &dyn Fn(&str) -> bool| {
        let until = Instant::now() + timeout;
        loop {
            let line = lines
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .unwrap();
            if predicate(&line) {
                break line;
            }
        }
    };
    let ready = if removal_first {
        "forget-transaction-held"
    } else {
        "forget-review-held"
    };
    event(&|line| line == ready);
    socket.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 80\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    let observed = observation.recv_timeout(timeout).unwrap();
    let resume = |child: &mut std::process::Child| {
        child.stdin.take().unwrap().write_all(b"resume\n").unwrap();
    };
    if removal_first {
        // The worker has parsed the reply and hit the exact held directory lock.
        // Release immediately, before the original bounded acquisition can expire.
        contention.recv_timeout(timeout).unwrap();
        resume(&mut child);
        assert_eq!(wait.wait().await, RetainedDispatchStatus::Settled);
    } else {
        assert_eq!(wait.wait().await, RetainedDispatchStatus::Settled);
        resume(&mut child);
    }
    let marker = event(&|line| line.starts_with("forget-operation "));
    let operation = Uuid::parse_str(marker.strip_prefix("forget-operation ").unwrap()).unwrap();
    assert!(child.wait().unwrap().success());
    drain.join().unwrap();
    assert_eq!(polls.load(Ordering::Acquire), 1);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );

    let deadline = observed + 80_001;
    RetainedSearches::new(dir.path()).with_current_goal(goal, |_, _| Ok(()), |current| {
        let shelf = current.pin_shelf()?;
        let status = current.check_forget(&shelf, charge.collection, charge.consent, operation)?;
        if removal_first {
            assert_eq!(status, RetainedForgetStatus::Confirmed);
            assert!(current.list()?.is_empty());
            assert!(current.with_original_first_result(&shelf, charge.collection, charge.consent, Ok).is_err());
        } else {
            assert_eq!(status, RetainedForgetStatus::Uncertain);
            assert_eq!(current.list()?.len(), 1);
            let result = current.with_original_first_result(&shelf, charge.collection, charge.consent, Ok)?;
            assert!(matches!(result, RetainedFirstResult::Settled {
                observed: exact_observed,
                outcome: RetainedFirstOutcome::Failure {
                    failure: RetainedFirstFailure::Response {
                        failure: crate::ProviderFailure::RateLimited(crate::RetryDelay::Seconds(80)),
                        retry_at: Some(retry_at),
                    }, ..
                },
            } if exact_observed == observed && retry_at == deadline));
        }
        Ok(())
    }).unwrap();
    let other = Uuid::new_v4();
    let blocked = RetainedSearches::new(dir.path()).with_current_goal(
        other,
        |_, _| Ok(()),
        |current| {
            current.review_start(
                ReviewedBrief::new("other synthetic work", None, None, false).unwrap(),
                true,
                deadline - 1,
            )
        },
    );
    assert!(matches!(blocked, Err(AccessError::WaitUntil(value)) if value == deadline));
    let cold = protected_reader(dir.path()).unwrap().unwrap();
    cold.read(|rows| {
        let (attempts, outcomes, retry_at, hold): (i64, i64, i64, i64) = rows.query_row(
            "SELECT (SELECT count(*) FROM attempts),(SELECT count(*) FROM retained_outcomes),retry_at,hold_until
             FROM attempts,provider WHERE consent=?1",
            [charge.consent.to_string()], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)),
        )?;
        assert_eq!((attempts, outcomes, retry_at, hold), (1, i64::from(!removal_first), deadline, deadline));
        Ok(())
    }).unwrap();
}
