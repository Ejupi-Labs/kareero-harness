use super::*;
use crate::{
    campaign_materials::local_letter_disclosure::{ApplicantBinding, tests::input},
    model_proposal_tests::metadata,
};
use std::{
    fs,
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Barrier, mpsc},
    thread,
};

const RESPONSE: &[u8] = b"opaque controlled Swiss French response";
const CHILD: &str = "model_transport::reviewed_letter::attempts::tests::letter_attempt_child";
const MODE: &str = "KAREERO_TEST_LETTER_ATTEMPT_MODE";
const IDENTITY: &str = "KAREERO_TEST_LETTER_ATTEMPT_IDENTITY";
const OPERATION: &str = "KAREERO_TEST_LETTER_ATTEMPT_OPERATION";
const PORT: &str = "KAREERO_TEST_LETTER_ATTEMPT_PORT";
const MARKER: &str = "KAREERO_TEST_LETTER_ATTEMPT_MARKER";
const EXPECTED: &str = "KAREERO_TEST_LETTER_ATTEMPT_EXPECTED";
static SCENARIOS: Mutex<()> = Mutex::new(());

struct Receipt {
    bytes: Vec<u8>,
    complete: bool,
}

struct Receiver {
    listener: TcpListener,
    receipts: mpsc::Receiver<Receipt>,
    release: mpsc::Sender<()>,
    thread: thread::JoinHandle<()>,
}

fn receive_header(socket: &mut BufReader<TcpStream>) -> Option<(String, usize)> {
    let mut line = String::new();
    match socket.read_line(&mut line) {
        Ok(0) => return None,
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
            ) =>
        {
            return None;
        }
        result => {
            result.unwrap();
        }
    }
    let first = line.trim_end().to_owned();
    let mut length = 0;
    loop {
        line.clear();
        assert!(socket.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        assert!(!name.eq_ignore_ascii_case("transfer-encoding"));
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap();
        }
    }
    Some((first, length))
}

fn respond(socket: &mut BufReader<TcpStream>, body: &[u8]) {
    write!(
        socket.get_mut(),
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n",
        body.len()
    )
    .unwrap();
    socket.get_mut().write_all(body).unwrap();
}

impl Receiver {
    fn new(partial: bool) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let serving = listener.try_clone().unwrap();
        let (sent, receipts) = mpsc::channel();
        let (release, stalled) = mpsc::channel();
        let thread = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(12);
            let socket = loop {
                match serving.accept() {
                    Ok((socket, _)) => break socket,
                    Err(error)
                        if error.kind() == ErrorKind::WouldBlock && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    result => panic!("receiver accept failed: {result:?}"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(12)))
                .unwrap();
            let mut socket = BufReader::with_capacity(if partial { 1 } else { 8192 }, socket);
            for (path, body) in metadata("fixture-model") {
                assert_eq!(
                    receive_header(&mut socket),
                    Some((format!("GET {path} HTTP/1.1"), 0))
                );
                respond(&mut socket, body.to_string().as_bytes());
            }
            if let Some((header, length)) = receive_header(&mut socket) {
                assert_eq!(header, "POST /v1/chat/completions HTTP/1.1");
                assert!(length > 17);
                let mut bytes = vec![0; if partial { 17 } else { length }];
                socket.read_exact(&mut bytes).unwrap();
                sent.send(Receipt {
                    bytes,
                    complete: !partial,
                })
                .unwrap();
                if partial {
                    stalled.recv_timeout(Duration::from_secs(12)).unwrap();
                    return;
                }
                respond(&mut socket, RESPONSE);
                assert!(
                    receive_header(&mut socket).is_none(),
                    "a duplicate request arrived"
                );
            }
        });
        Self {
            listener,
            receipts,
            release,
            thread,
        }
    }

    fn port(&self) -> u16 {
        self.listener.local_addr().unwrap().port()
    }

    fn finish(self) -> Vec<Receipt> {
        let _ = self.release.send(());
        self.thread.join().unwrap();
        assert_eq!(
            self.listener.accept().unwrap_err().kind(),
            ErrorKind::WouldBlock
        );
        self.receipts.try_iter().collect()
    }
}

async fn session(
    port: u16,
    applicant: ApplicantBinding,
    expires_soon: bool,
) -> (
    ReviewedLetterSession,
    Arc<LetterHandoffOwner>,
    LetterOwnerSnapshot,
) {
    let connection = LetterConnection::inspect(port).await.unwrap();
    let request = super::super::tests::request();
    let mut snapshot = super::super::tests::snapshot(&connection, &request);
    snapshot.revisions.expected_applicant = applicant;
    if expires_soon {
        snapshot.expires_at = Instant::now() + Duration::from_secs(2);
    }
    let owner = Arc::new(LetterHandoffOwner::new(snapshot.clone()));
    let session =
        super::super::tests::review(connection, owner.clone(), &snapshot, request, 42).unwrap();
    (session, owner, snapshot)
}

fn current(identity: &LedgerIdentity) -> ApplicantBinding {
    let mut current = input(&identity.root).expected_applicant;
    current.principal = identity.principal.clone();
    current.enrollment_generation = identity.enrollment;
    current
}

fn admitted(result: Result<Admission>) -> Executor {
    match result.unwrap() {
        Admission::First(executor) => *executor,
        Admission::Existing(_) => panic!("expected one new executor"),
    }
}

fn counts(ledger: &Ledger) -> (i64, i64) {
    let db = rusqlite::Connection::open_with_flags(
        ledger.identity.root.join(LEAF),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .unwrap();
    db.query_row(
        "SELECT count(*),count(claim) FROM letter_attempts",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap()
}

fn status(ledger: &Ledger, operation: Uuid) -> AttemptStatus {
    ledger
        .check(&current(&ledger.identity), operation)
        .unwrap()
        .unwrap()
}

#[test]
fn one_confirmation_races_across_operations_and_exact_repeat_only_reads() {
    let _scenario = SCENARIOS.lock().unwrap();
    tauri::async_runtime::block_on(async {
        let root = tempfile::tempdir().unwrap();
        let applicant = input(root.path()).expected_applicant;
        let ledger = Ledger::provision(&applicant).unwrap();
        let receiver = Receiver::new(false);
        let (session, owner, _) = session(receiver.port(), applicant, false).await;
        let approval = session.approval().unwrap();
        let operation = Uuid::new_v4();
        let competing = Uuid::new_v4();
        let barrier = Barrier::new(4);
        let results = thread::scope(|scope| {
            let jobs: Vec<_> = [operation, operation, competing]
                .into_iter()
                .map(|id| {
                    let ledger = &ledger;
                    let approval = &approval;
                    let barrier = &barrier;
                    scope.spawn(move || {
                        barrier.wait();
                        ledger.admit(id, approval)
                    })
                })
                .collect();
            barrier.wait();
            jobs.into_iter()
                .map(|job| job.join().unwrap())
                .collect::<Vec<_>>()
        });
        let mut executor = None;
        for result in results {
            match result {
                Ok(Admission::First(candidate)) => assert!(executor.replace(candidate).is_none()),
                Ok(Admission::Existing(AttemptStatus::Unclaimed)) | Err(AttemptError::Conflict) => {
                }
                _ => panic!("unexpected competing admission"),
            }
        }
        let executor = executor.expect("one original executor");
        let winner = executor.operation();
        assert_eq!(counts(&ledger), (1, 0));
        assert!(matches!(
            ledger.admit(winner, &approval),
            Ok(Admission::Existing(AttemptStatus::Unclaimed))
        ));
        let loser = if winner == operation {
            competing
        } else {
            operation
        };
        assert!(matches!(
            ledger.admit(loser, &approval),
            Err(AttemptError::Conflict)
        ));
        let mut altered = approval.clone();
        let mut altered_intent: Value = serde_json::from_slice(&altered.intent).unwrap();
        altered_intent["facts"][0]["revision"] = json!("same wording from a different version");
        altered_intent.sort_all_objects();
        altered.intent = encode(&altered_intent).unwrap();
        assert!(matches!(
            ledger.admit(winner, &altered),
            Err(AttemptError::Conflict)
        ));
        let dispatch = executor.claim(session).unwrap();
        assert_eq!(counts(&ledger), (1, 1));
        assert_eq!(status(&ledger, winner), AttemptStatus::Unconfirmed);
        assert!(executor.retire().is_err());
        let result = dispatch
            .run(std::future::ready(()), || {
                assert_eq!(counts(&ledger), (1, 1));
            })
            .await;
        let claim = result.binding.clone();
        let barrier = Barrier::new(3);
        let (original, competing) = thread::scope(|scope| {
            let original = scope.spawn(|| {
                barrier.wait();
                result.settle()
            });
            // Competing delivery of the same captured bytes is a controlled
            // duplicate observation, never a second sender or live permit.
            let competing = scope.spawn(|| {
                barrier.wait();
                ledger.record_result(&claim, &LetterHandoffOutcome::Received(RESPONSE.to_vec()))
            });
            barrier.wait();
            (original.join().unwrap(), competing.join().unwrap())
        });
        let expected = AttemptStatus::Received {
            bytes: RESPONSE.to_vec(),
            digest: hash(RESPONSE),
        };
        assert!(
            matches!((&original,&competing), (Ok(status),Err(AttemptError::Conflict)) | (Err(AttemptError::Conflict),Ok(status)) if status == &expected)
        );
        assert!(
            ledger
                .record_result(
                    &claim,
                    &LetterHandoffOutcome::Received(b"substitute".to_vec())
                )
                .is_err()
        );
        assert_eq!(
            status(&ledger, winner),
            AttemptStatus::Received {
                bytes: RESPONSE.to_vec(),
                digest: hash(RESPONSE)
            }
        );
        assert_eq!(owner.first_handoffs(), 1);
        assert_eq!(receiver.finish().len(), 1);
        assert_eq!(counts(&ledger), (1, 1));
        assert!(
            ledger
                .check(&current(&ledger.identity), loser)
                .unwrap()
                .is_none()
        );
    });
}

#[test]
fn retirement_claim_and_native_mutation_orders_cannot_replay() {
    let _scenario = SCENARIOS.lock().unwrap();
    tauri::async_runtime::block_on(async {
        for mode in [
            "retire",
            "race",
            "disputed",
            "restored",
            "handoff",
            "expiry",
            "store-swap",
        ] {
            let root = tempfile::tempdir().unwrap();
            let applicant = input(root.path()).expected_applicant;
            let ledger = Ledger::provision(&applicant).unwrap();
            let receiver = Receiver::new(false);
            let (session, owner, snapshot) =
                session(receiver.port(), applicant, mode == "expiry").await;
            let approval = session.approval().unwrap();
            let operation = Uuid::new_v4();
            let executor = admitted(ledger.admit(operation, &approval));
            if mode == "retire" {
                assert_eq!(executor.retire().unwrap(), AttemptStatus::Unused);
                assert!(executor.claim(session).is_err());
            } else if mode == "race" {
                let barrier = Barrier::new(3);
                let (claim, closed) = thread::scope(|scope| {
                    let claim = scope.spawn(|| {
                        barrier.wait();
                        executor.claim(session)
                    });
                    let closed = scope.spawn(|| {
                        barrier.wait();
                        executor.retire()
                    });
                    barrier.wait();
                    (claim.join().unwrap(), closed.join().unwrap())
                });
                if let Ok(dispatch) = claim {
                    assert!(closed.is_err());
                    drop(dispatch);
                    assert_eq!(status(&ledger, operation), AttemptStatus::Unconfirmed);
                } else {
                    assert_eq!(closed.unwrap(), AttemptStatus::Unused);
                }
            } else if mode == "disputed" {
                assert!(matches!(
                    executor.claim_observed(session, || false),
                    Err(AttemptError::Disputed)
                ));
                assert_eq!(status(&ledger, operation), AttemptStatus::Unconfirmed);
            } else {
                let dispatch = executor.claim(session).unwrap();
                let before_owner = owner.clone();
                let after_owner = owner.clone();
                let before = snapshot.clone();
                let after = snapshot.clone();
                let live_path = root.path().join(LEAF);
                let retained_path = root.path().join("retained-original.sqlite3");
                let before_live = live_path.clone();
                let before_retained = retained_path.clone();
                let result = dispatch
                    .run(
                        async move {
                            if mode == "restored" {
                                let mut changed = before.clone();
                                changed.revisions.facts[0].revision = "changed".into();
                                before_owner.replace(changed);
                                before_owner.replace(before);
                            } else if mode == "expiry" {
                                // Hold before the final synchronous guard, not after enqueue.
                                tokio::time::sleep_until(before.expires_at.into()).await;
                            } else if mode == "store-swap" {
                                fs::rename(&before_live, &before_retained).unwrap();
                                fs::copy(&before_retained, &before_live).unwrap();
                            }
                        },
                        move || {
                            if mode == "handoff" {
                                let mut changed = after;
                                changed.worker.settings_sha256 = [9; 32];
                                after_owner.replace(changed);
                            }
                        },
                    )
                    .await;
                let expected = if mode == "handoff" {
                    AttemptStatus::Received {
                        bytes: RESPONSE.to_vec(),
                        digest: hash(RESPONSE),
                    }
                } else {
                    AttemptStatus::Unused
                };
                if mode == "store-swap" {
                    assert!(result.settle().is_err());
                    assert!(ledger.check(&current(&ledger.identity), operation).is_err());
                    fs::remove_file(&live_path).unwrap();
                    fs::rename(retained_path, live_path).unwrap();
                    assert_eq!(status(&ledger, operation), AttemptStatus::Unconfirmed);
                } else {
                    assert_eq!(result.settle().unwrap(), expected);
                }
            }
            let observed = receiver.finish();
            assert_eq!(observed.len(), usize::from(mode == "handoff"));
            assert_eq!(owner.first_handoffs(), usize::from(mode == "handoff"));
            assert_eq!(counts(&ledger).0, 1);
            let bytes = fs::read(root.path().join(LEAF)).unwrap();
            let _ = status(&ledger, operation);
            assert_eq!(fs::read(root.path().join(LEAF)).unwrap(), bytes);
        }
    });
}

#[test]
fn history_rejects_changed_intent_foreign_owner_and_substituted_store_without_repair() {
    let _scenario = SCENARIOS.lock().unwrap();
    tauri::async_runtime::block_on(async {
        let root = tempfile::tempdir().unwrap();
        let applicant = input(root.path()).expected_applicant;
        let ledger = Ledger::provision(&applicant).unwrap();
        let receiver = Receiver::new(false);
        let (first, _, _) = session(receiver.port(), applicant.clone(), false).await;
        let operation = Uuid::new_v4();
        let executor = admitted(ledger.admit(operation, &first.approval().unwrap()));
        assert_eq!(executor.retire().unwrap(), AttemptStatus::Unused);
        drop(first);
        receiver.finish();
        let receiver = Receiver::new(false);
        let (second, _, _) = session(receiver.port(), applicant.clone(), false).await;
        assert!(matches!(
            ledger.admit(operation, &second.approval().unwrap()),
            Err(AttemptError::Conflict)
        ));
        drop(second);
        receiver.finish();
        let mut foreign = applicant.clone();
        foreign.principal = "Another synthetic applicant".into();
        assert!(ledger.check(&foreign, operation).is_err());
        let mut changed = applicant.clone();
        changed.enrollment_generation = Uuid::new_v4();
        assert!(ledger.check(&changed, operation).is_err());
        changed = applicant.clone();
        changed.selection_generation = Uuid::new_v4();
        assert_eq!(
            ledger.check(&changed, operation).unwrap(),
            Some(AttemptStatus::Unused)
        );
        let path = root.path().join(LEAF);
        let bytes = fs::read(&path).unwrap();
        let sidecar = root.path().join(format!("{LEAF}-journal"));
        fs::write(&sidecar, b"disputed journal").unwrap();
        assert!(ledger.check(&applicant, operation).is_err());
        assert_eq!(fs::read(&sidecar).unwrap(), b"disputed journal");
        fs::remove_file(sidecar).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let original = root.path().join("retained-original.sqlite3");
        fs::rename(&path, &original).unwrap();
        assert!(ledger.check(&applicant, operation).is_err());
        assert!(!path.exists());
        fs::copy(&original, &path).unwrap();
        assert!(ledger.check(&applicant, operation).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::remove_file(&path).unwrap();
        fs::rename(original, &path).unwrap();
        assert_eq!(status(&ledger, operation), AttemptStatus::Unused);
        assert_eq!(counts(&ledger), (1, 0));
    });
}

fn child(ledger: &Ledger, operation: Uuid, mode: &str) -> Command {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args(["--exact", CHILD, "--test-threads=1", "--nocapture"])
        .env(MODE, mode)
        .env(IDENTITY, serde_json::to_string(&ledger.identity).unwrap())
        .env(OPERATION, operation.to_string());
    child
}

/// An interrupted writer is always terminated and reaped, including when a
/// parent assertion or marker timeout unwinds the test.
struct WriterChild {
    child: Child,
    reaped: bool,
}

impl WriterChild {
    fn spawn(command: &mut Command) -> Self {
        Self {
            child: command.spawn().unwrap(),
            reaped: false,
        }
    }

    fn wait_marker(&mut self, marker: &Path) {
        let deadline = Instant::now() + Duration::from_secs(12);
        while !marker.exists() {
            assert!(
                self.child.try_wait().unwrap().is_none(),
                "writer exited before the intended cut"
            );
            assert!(
                Instant::now() < deadline,
                "writer did not reach the intended cut"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn terminate(&mut self) -> ExitStatus {
        self.child.kill().unwrap();
        let status = self.child.wait().unwrap();
        self.reaped = true;
        status
    }
}

impl Drop for WriterChild {
    fn drop(&mut self) {
        if !self.reaped {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn stop_at(marker: &Path) -> ! {
    fs::write(marker, b"reached").unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "writer was not retired by its supervisor"
        );
        thread::park_timeout(remaining);
    }
}

fn assert_cold_status(ledger: &Ledger, operation: Uuid, expected: &AttemptStatus) {
    let report = child(ledger, operation, "read")
        .env(EXPECTED, serde_json::to_string(expected).unwrap())
        .output()
        .unwrap();
    assert!(
        report.status.success(),
        "cold reader failed: {}{}",
        String::from_utf8_lossy(&report.stdout),
        String::from_utf8_lossy(&report.stderr)
    );
    assert!(String::from_utf8_lossy(&report.stdout).contains("fresh letter history read"));
}

#[test]
fn crashed_writer_is_read_in_a_fresh_process_at_each_real_cut_without_replay() {
    let _scenario = SCENARIOS.lock().unwrap();
    for cut in ["admission", "claim", "partial", "response", "committed"] {
        let artifacts = tempfile::tempdir().unwrap();
        let root = artifacts.path().join("profile");
        fs::create_dir(&root).unwrap();
        let applicant = input(&root).expected_applicant;
        let ledger = Ledger::provision(&applicant).unwrap();
        let receiver = Receiver::new(cut == "partial");
        let operation = Uuid::new_v4();
        let marker = artifacts.path().join("cut");
        let handoff = marker.with_extension("handoff");
        let mut writer = WriterChild::spawn(
            child(&ledger, operation, cut)
                .env(PORT, receiver.port().to_string())
                .env(MARKER, &marker)
                .stdout(Stdio::null()),
        );
        let partial_receipt = if cut == "partial" {
            writer.wait_marker(&handoff);
            let receipt = receiver
                .receipts
                .recv_timeout(Duration::from_secs(12))
                .unwrap();
            assert!(!receipt.complete);
            assert_eq!(receipt.bytes, super::super::tests::request().body()[..17]);
            Some(receipt)
        } else {
            writer.wait_marker(&marker);
            None
        };
        assert_eq!(counts(&ledger), (1, i64::from(cut != "admission")));
        assert_eq!(
            handoff.exists(),
            matches!(cut, "partial" | "response" | "committed")
        );
        let retirement_bytes = fs::read(marker.with_extension("retirement")).unwrap();
        let premature = serde_json::from_slice(&retirement_bytes).unwrap();
        assert!(matches!(
            RetiredExecutor::after_child_exit(&mut writer.child, premature),
            Err(AttemptError::Authority)
        ));
        assert!(!writer.terminate().success());
        let target = serde_json::from_slice(&retirement_bytes).unwrap();
        let retired = RetiredExecutor::after_child_exit(&mut writer.child, target).unwrap();
        let mut arrivals = receiver.finish();
        if let Some(receipt) = partial_receipt {
            arrivals.push(receipt);
        }
        assert_eq!(
            arrivals.len(),
            usize::from(matches!(cut, "partial" | "response" | "committed"))
        );
        if matches!(cut, "response" | "committed") {
            assert!(arrivals[0].complete);
            assert_eq!(arrivals[0].bytes, super::super::tests::request().body());
        }
        let expected = match cut {
            "admission" => AttemptStatus::Unclaimed,
            "committed" => AttemptStatus::Received {
                bytes: RESPONSE.to_vec(),
                digest: hash(RESPONSE),
            },
            _ => AttemptStatus::Unconfirmed,
        };
        let bytes = fs::read(root.join(LEAF)).unwrap();
        for _ in 0..2 {
            assert_eq!(status(&ledger, operation), expected);
            assert_cold_status(&ledger, operation, &expected);
        }
        assert_eq!(fs::read(root.join(LEAF)).unwrap(), bytes);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        assert_eq!(counts(&ledger), (1, i64::from(cut != "admission")));
        // Joining the original writer, plus independent applicant custody, is
        // a distinct explicit transition. A committed claim is never closed by it.
        if cut == "admission" {
            let foreign_target = serde_json::from_slice(&retirement_bytes).unwrap();
            let foreign_proof =
                RetiredExecutor::after_child_exit(&mut writer.child, foreign_target).unwrap();
            let mut foreign = current(&ledger.identity);
            foreign.principal = "Another synthetic applicant".into();
            assert!(matches!(
                ledger.close_retired(&foreign, foreign_proof),
                Err(AttemptError::Authority)
            ));
            assert_eq!(fs::read(root.join(LEAF)).unwrap(), bytes);
            assert_eq!(
                ledger
                    .close_retired(&current(&ledger.identity), retired)
                    .unwrap(),
                AttemptStatus::Unused
            );
            assert_eq!(status(&ledger, operation), AttemptStatus::Unused);
            let closed = fs::read(root.join(LEAF)).unwrap();
            assert_ne!(closed, bytes);
            assert_cold_status(&ledger, operation, &AttemptStatus::Unused);
            assert_eq!(fs::read(root.join(LEAF)).unwrap(), closed);
            assert_eq!(counts(&ledger), (1, 0));
        } else {
            assert!(matches!(
                ledger.close_retired(&current(&ledger.identity), retired),
                Err(AttemptError::Conflict)
            ));
            assert_eq!(status(&ledger, operation), expected);
            assert_eq!(fs::read(root.join(LEAF)).unwrap(), bytes);
        }
    }
}

#[test]
fn letter_attempt_child() {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    let identity: LedgerIdentity = serde_json::from_str(&std::env::var(IDENTITY).unwrap()).unwrap();
    let operation = Uuid::parse_str(&std::env::var(OPERATION).unwrap()).unwrap();
    let applicant = current(&identity);
    let ledger = Ledger::from_identity(identity);
    if mode == "read" {
        let expected: AttemptStatus =
            serde_json::from_str(&std::env::var(EXPECTED).unwrap()).unwrap();
        assert_eq!(ledger.check(&applicant, operation).unwrap(), Some(expected));
        println!("fresh letter history read");
        return;
    }
    let marker = PathBuf::from(std::env::var_os(MARKER).unwrap());
    let port = std::env::var(PORT).unwrap().parse().unwrap();
    tauri::async_runtime::block_on(async {
        let (session, _, _) = session(port, applicant, false).await;
        let approval = session.approval().unwrap();
        let executor = admitted(ledger.admit(operation, &approval));
        fs::write(
            marker.with_extension("retirement"),
            encode(&executor.retirement_target()).unwrap(),
        )
        .unwrap();
        if mode == "admission" {
            stop_at(&marker);
        }
        let dispatch = executor.claim(session).unwrap();
        if mode == "claim" {
            stop_at(&marker);
        }
        let result = dispatch
            .run(std::future::ready(()), || {
                fs::write(marker.with_extension("handoff"), b"enqueued").unwrap()
            })
            .await;
        if mode == "response" {
            stop_at(&marker);
        }
        assert_eq!(
            result.settle().unwrap(),
            AttemptStatus::Received {
                bytes: RESPONSE.to_vec(),
                digest: hash(RESPONSE)
            }
        );
        assert_eq!(mode, "committed");
        stop_at(&marker);
    });
}
