use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use provider_connections::{campaign_fixture::Receiver, config::ProviderStore};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BoundaryComparison {
    Acknowledged,
    CutoffFirst,
    StopFirst,
    MessageBeforeStop,
    DisconnectionFirst,
    MessageBeforeDisconnection,
    CatalogueReplacedDuringPreflight,
}

impl BoundaryComparison {
    fn sends(self) -> bool {
        matches!(
            self,
            Self::Acknowledged | Self::MessageBeforeStop | Self::MessageBeforeDisconnection
        )
    }
}

fn stop_original_batch(root: &Path) {
    let original = Store::new(root).read(FIRST).unwrap();
    assert_eq!(original.applications[0].status, DeliveryStatus::Uncertain);
    assert!(original.applications[0].attempt_id.is_some());
    assert_eq!(original.batches[0].status, BatchStatus::Running);
    let stopped = delivery::stop_batch(
        root,
        StopBatchInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: original.revision,
            batch_id: original.batches[0].id.clone(),
        },
    )
    .unwrap();
    assert_eq!(stopped.batches[0].status, BatchStatus::Stopped);
    assert_eq!(
        stopped.applications[0].attempt_id,
        original.applications[0].attempt_id
    );
}

fn disconnect_original_account(root: &Path, receiver: &Receiver) {
    let path = root.join(crate::provider_connection_commands::CATALOG);
    let mut store = ProviderStore::open(&path).unwrap();
    let account = &receiver.account;
    assert!(store.resolve_gmail(account.id, account.generation).unwrap() == *account);
    store.disable_gmail(account.id, account.generation).unwrap();
    assert!(matches!(
        store.resolve_gmail(account.id, account.generation),
        Err(provider_connections::Failure::Disconnected)
    ));
}

fn request(stream: &mut TcpStream) -> (String, Vec<u8>) {
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let path = line.split_whitespace().nth(1).unwrap().to_owned();
    let mut length = 0;
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().unwrap();
            assert!(length < 200_000);
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    (path, body)
}

fn receive(
    listener: TcpListener,
    root: &Path,
    receiver: &Receiver,
    cutoff: OffsetDateTime,
    comparison: BoundaryComparison,
) -> Vec<String> {
    let mut observed = Vec::new();
    let maximum = Instant::now() + Duration::from_secs(8);
    listener.set_nonblocking(true).unwrap();
    loop {
        let mut stream = match listener.accept() {
            Ok((connection, _)) => connection,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < maximum, "only reached {observed:?}");
                thread::sleep(Duration::from_millis(2));
                continue;
            }
            Err(error) => panic!("loopback accept failed: {error}"),
        };
        let (path, bytes) = request(&mut stream);
        let reply = match path.as_str() {
            "/token" => r#"{"access_token":"synthetic-access"}"#,
            "/userinfo" => {
                if observed.len() == 1
                    && comparison == BoundaryComparison::CatalogueReplacedDuringPreflight
                {
                    use std::os::unix::fs::MetadataExt;
                    let catalog = root.join(crate::provider_connection_commands::CATALOG);
                    let original = root.join("original-provider-catalogue");
                    std::fs::rename(&catalog, &original).unwrap();
                    std::fs::copy(&original, &catalog).unwrap();
                    assert_eq!(
                        std::fs::read(&catalog).unwrap(),
                        std::fs::read(&original).unwrap()
                    );
                    assert_ne!(
                        std::fs::metadata(&catalog).unwrap().ino(),
                        std::fs::metadata(&original).unwrap().ino()
                    );
                }
                if observed.len() == 3 {
                    assert!(
                        OffsetDateTime::now_utc() < cutoff,
                        "final identity must have actually entered"
                    );
                    match comparison {
                        BoundaryComparison::CutoffFirst => {
                            while OffsetDateTime::now_utc()
                                <= cutoff + time::Duration::milliseconds(50)
                            {
                                thread::sleep(Duration::from_millis(2));
                            }
                        }
                        BoundaryComparison::StopFirst => stop_original_batch(root),
                        BoundaryComparison::DisconnectionFirst => {
                            disconnect_original_account(root, receiver)
                        }
                        _ => (),
                    }
                    if comparison != BoundaryComparison::CutoffFirst {
                        assert!(
                            OffsetDateTime::now_utc() < cutoff,
                            "the competing control must win before expiry"
                        );
                    }
                }
                r#"{"sub":"synthetic-subject","email":"sender@example.invalid","email_verified":true}"#
            }
            "/gmail/v1/users/me/messages/send" => {
                assert!(comparison.sends(), "a refused send reached the receiver");
                let session = Store::new(root).read(FIRST).unwrap();
                let app = &session.applications[0];
                assert_eq!(app.status, DeliveryStatus::Uncertain);
                let attempt = app.attempt_id.as_deref().unwrap();
                let pending = Store::new(root).read_history(|db| {
                    Ok(db.query_row(
                        "SELECT COUNT(*) FROM submission_sources WHERE attempt=?1 AND goal=?2 AND channel='mail' AND settled=0",
                        [attempt, FIRST], |row| row.get::<_, i64>(0),
                    )?)
                }).unwrap();
                assert_eq!(pending, Some(1));
                let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                let mime = URL_SAFE_NO_PAD
                    .decode(value["raw"].as_str().unwrap())
                    .unwrap();
                let mime = std::str::from_utf8(&mime).unwrap();
                assert!(mime.contains(&format!(
                    "Message-ID: <{attempt}@application.kareero.local>"
                )));
                assert!(mime.contains("hiring@example.invalid"));
                assert!(mime.contains("CV.docx") && mime.contains("Cover letter.docx"));
                match comparison {
                    BoundaryComparison::MessageBeforeStop => stop_original_batch(root),
                    BoundaryComparison::MessageBeforeDisconnection => {
                        disconnect_original_account(root, receiver)
                    }
                    _ => (),
                }
                r#"{"id":"controlled-native-acknowledgement"}"#
            }
            _ => panic!("unexpected path: {path}"),
        };
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
        observed.push(path);
        let expected = match comparison {
            BoundaryComparison::CatalogueReplacedDuringPreflight => 2,
            comparison if comparison.sends() => 5,
            _ => 4,
        };
        if observed.len() == expected {
            // Hold the listener briefly so a stray final Send cannot look like
            // zero requests simply because the receiver has already exited.
            thread::sleep(Duration::from_millis(150));
            assert!(
                matches!(listener.accept(), Err(error) if error.kind()==std::io::ErrorKind::WouldBlock)
            );
            return observed;
        }
    }
}

fn run_batch_comparison(
    parent: &Path,
    comparison: BoundaryComparison,
) -> (Fixture, Session, Vec<String>, OffsetDateTime) {
    let fixture = Fixture::with_root(private_fixture_dir(parent));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let receiver = Receiver::configure(
        &fixture
            .root()
            .join(crate::provider_connection_commands::CATALOG),
        listener.local_addr().unwrap().port(),
    )
    .unwrap();
    let mail = providers::Connections::legacy_transport_fixture(fixture.root(), FIRST, &receiver);
    fixture.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let app = fixture.review_with(
        FIRST,
        "example/coast",
        &mail,
        &receiver.account.id.to_string(),
        &receiver.account.generation.to_string(),
    );
    let cutoff = OffsetDateTime::now_utc()
        + time::Duration::seconds(if comparison == BoundaryComparison::CutoffFirst {
            2
        } else {
            20
        });
    let input = BatchInput {
        goal_id: FIRST.into(),
        request_id: new_id(),
        expected_revision: fixture.session(FIRST).revision,
        applications: vec![BatchItem {
            application_id: app.id,
            review_digest: app.review_digest,
        }],
        expires_at: cutoff.format(&Rfc3339).unwrap(),
    };
    let (state, observed) = thread::scope(|scope| {
        let root = fixture.root();
        let remote = &receiver;
        let requests = scope.spawn(move || receive(listener, root, remote, cutoff, comparison));
        let state = tauri::async_runtime::block_on(delivery::batch(
            root,
            &LiveOperations::default(),
            &mail,
            input,
        ))
        .unwrap();
        (state, requests.join().unwrap())
    });
    assert_eq!(
        &observed[..4],
        ["/token", "/userinfo", "/token", "/userinfo"]
    );
    assert!(state.applications[0].attempt_id.is_some());
    let attempts = serde_json::to_value(receiver.mail_handoff_observations()).unwrap();
    let [wire] = attempts.as_array().unwrap().as_slice() else {
        panic!("expected one native handoff observation")
    };
    assert_eq!(
        wire["attemptId"].as_str(),
        state.applications[0].attempt_id.as_deref()
    );
    assert!(wire["identityAcceptedUnixNs"].is_u64());
    assert_eq!(wire["messageAcceptedUnixNs"].is_u64(), comparison.sends());
    (fixture, state, observed, cutoff)
}

fn private_fixture_dir(parent: impl AsRef<Path>) -> tempfile::TempDir {
    use std::{fs::Permissions, os::unix::fs::PermissionsExt};

    tempfile::Builder::new()
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in(parent)
        .unwrap()
}

fn owner_only_fixture_parent() -> tempfile::TempDir {
    let ambient = std::env::var_os("KAREERO_TEST_OWNER_DIRECTORY")
        .or_else(|| std::env::var_os("HOME"))
        .expect("a supported fixture parent");
    private_fixture_dir(ambient)
}

#[test]
fn legacy_pager_expiring_batch_accepts_once_or_refuses_after_a_late_identity_reply() {
    let parent = owner_only_fixture_parent();
    for comparison in [
        BoundaryComparison::Acknowledged,
        BoundaryComparison::CutoffFirst,
    ] {
        let (fixture, state, observed, cutoff) = run_batch_comparison(parent.path(), comparison);
        let original = &state.applications[0];
        if comparison == BoundaryComparison::CutoffFirst {
            assert_eq!(observed.len(), 4);
            assert_eq!(original.status, DeliveryStatus::NotSent);
            let closure = original.expiry_before_handoff.as_ref().unwrap();
            assert_eq!(
                Some(closure.attempt_id.as_str()),
                original.attempt_id.as_deref()
            );
            assert_eq!(closure.cutoff, cutoff.format(&Rfc3339).unwrap());
            assert!(original.mandate_id.is_some() && original.receipt.is_none());
            assert!(
                state.events.iter().any(|event| event.detail
                    == "Approval expired before Kareero sent this application.")
            );
            let cold = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "goal_agent::tests::expiring_batch_transport::closed_batch_expiry_readback",
                ])
                .env("KAREERO_EXPIRING_BATCH_FIXTURE", fixture.root())
                .env(
                    "KAREERO_EXPIRING_BATCH_CLOSURE",
                    serde_json::to_string(closure).unwrap(),
                )
                .output()
                .unwrap();
            assert!(
                cold.status.success() && String::from_utf8_lossy(&cold.stdout).contains("1 passed"),
                "{cold:?}"
            );
        } else {
            assert_eq!(observed[4], "/gmail/v1/users/me/messages/send");
            assert_eq!(original.status, DeliveryStatus::Sent);
            assert_eq!(
                original.receipt.as_ref().unwrap().provider_ref,
                "controlled-native-acknowledgement"
            );
        }
    }
}

#[test]
fn legacy_pager_expiring_batch_orders_stop_and_disconnection_against_the_first_message() {
    let parent = owner_only_fixture_parent();
    for comparison in [
        BoundaryComparison::StopFirst,
        BoundaryComparison::MessageBeforeStop,
        BoundaryComparison::DisconnectionFirst,
        BoundaryComparison::MessageBeforeDisconnection,
    ] {
        let (fixture, state, observed, _) = run_batch_comparison(parent.path(), comparison);
        let application = &state.applications[0];
        let attempt = application.attempt_id.as_deref().unwrap();
        let reserved = Store::new(fixture.root())
            .read_history(|db| {
                Ok(db.query_row(
                    "SELECT channel,settled FROM submission_sources WHERE attempt=?1",
                    [attempt],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
                )?)
            })
            .unwrap();
        assert!(application.expiry_before_handoff.is_none());
        if comparison.sends() {
            assert_eq!(observed[4], "/gmail/v1/users/me/messages/send");
            assert_eq!(application.status, DeliveryStatus::Sent);
            assert_eq!(reserved, Some(("mail".to_owned(), 1)));
        } else {
            assert_eq!(observed.len(), 4);
            assert_eq!(application.status, DeliveryStatus::Uncertain);
            assert_eq!(reserved, Some(("mail".to_owned(), 0)));
            assert!(state.events.iter().any(|event| event.detail
                == "The original mail authority ended before first transport acceptance."));
        }
        if matches!(
            comparison,
            BoundaryComparison::StopFirst | BoundaryComparison::MessageBeforeStop
        ) {
            assert_eq!(state.batches[0].status, BatchStatus::Stopped);
        }
    }
}

#[test]
#[ignore = "executes as a new process after the original batch closes"]
fn closed_batch_expiry_readback() {
    let root =
        std::path::PathBuf::from(std::env::var_os("KAREERO_EXPIRING_BATCH_FIXTURE").unwrap());
    let expected: MailExpiryClosure =
        serde_json::from_str(&std::env::var("KAREERO_EXPIRING_BATCH_CLOSURE").unwrap()).unwrap();
    let cold = Store::new(&root).read(FIRST).unwrap();
    let app = &cold.applications[0];
    assert_eq!(app.status, DeliveryStatus::NotSent);
    assert_eq!(app.expiry_before_handoff.as_ref(), Some(&expected));
    assert!(app.mandate_id.is_some() && app.receipt.is_none());
    let pending = Store::new(&root).read_history(|db| {
        Ok(db.query_row(
            "SELECT (SELECT COUNT(*) FROM submission_sources WHERE attempt=?1)+(SELECT COUNT(*) FROM delivery_claims WHERE attempt_id=?1)",
            [expected.attempt_id.as_str()], |row| row.get::<_, i64>(0),
        )?)
    }).unwrap();
    assert_eq!(pending, Some(0));
}

#[test]
fn unproved_native_mail_custody_refuses_an_expiring_batch_before_approval_or_probe() {
    check_finite_batch_is_held(true);
}

#[test]
fn readable_legacy_history_cannot_spend_an_approval_or_probe_the_account() {
    check_finite_batch_is_held(false);
}

fn check_finite_batch_is_held(change_permissions: bool) {
    use std::{fs, os::unix::fs::PermissionsExt};

    let parent = owner_only_fixture_parent();
    let fixture = Fixture::with_root(private_fixture_dir(parent.path()));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let catalog = fixture
        .root()
        .join(crate::provider_connection_commands::CATALOG);
    let receiver = Receiver::configure(&catalog, listener.local_addr().unwrap().port()).unwrap();
    let mail = providers::Connections::with_receiver(fixture.root(), FIRST, &receiver);
    fixture.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let app = fixture.review_with(
        FIRST,
        "example/coast",
        &mail,
        &receiver.account.id.to_string(),
        &receiver.account.generation.to_string(),
    );
    let native_history = fixture.root().join("goal-agent.sqlite3");
    let before = [
        fs::read(&native_history).unwrap(),
        fs::read(&catalog).unwrap(),
    ];
    private_sqlite::with_existing_mail_snapshots(fixture.root(), |held| {
        ProviderStore::verify_current_gmail_catalog(held.catalog())
            .map_err(|_| private_sqlite::PrivateStoreUnavailable)?;
        held.verify()?;
        assert!(!held.supports_finite_admission());
        Ok::<_, private_sqlite::PrivateStoreUnavailable>(())
    })
    .expect("the original readable history and account must be valid");
    if change_permissions {
        fs::set_permissions(&catalog, fs::Permissions::from_mode(0o664)).unwrap();
    }
    let input = BatchInput {
        goal_id: FIRST.into(),
        request_id: new_id(),
        expected_revision: fixture.session(FIRST).revision,
        applications: vec![BatchItem {
            application_id: app.id,
            review_digest: app.review_digest,
        }],
        expires_at: (OffsetDateTime::now_utc() + time::Duration::minutes(1))
            .format(&Rfc3339)
            .unwrap(),
    };
    let result = tauri::async_runtime::block_on(delivery::batch(
        fixture.root(),
        &LiveOperations::default(),
        &mail,
        input,
    ));
    assert_eq!(result.unwrap_err().code, "mail_authority_unavailable");
    assert_eq!(
        [
            fs::read(&native_history).unwrap(),
            fs::read(&catalog).unwrap()
        ],
        before
    );
    assert!(
        matches!(listener.accept(), Err(error) if error.kind()==std::io::ErrorKind::WouldBlock)
    );
}

#[test]
fn legacy_pager_direct_admission_refuses_an_equal_catalogue_replaced_during_account_preflight() {
    let parent = owner_only_fixture_parent();
    let fixture = Fixture::with_root(private_fixture_dir(parent.path()));
    let root = fixture.root();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let receiver = Receiver::configure(
        &root.join(crate::provider_connection_commands::CATALOG),
        listener.local_addr().unwrap().port(),
    )
    .unwrap();
    let mail = providers::Connections::legacy_transport_fixture(root, FIRST, &receiver);
    fixture.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let application = fixture.review_with(
        FIRST,
        "example/coast",
        &mail,
        &receiver.account.id.to_string(),
        &receiver.account.generation.to_string(),
    );
    let cutoff = OffsetDateTime::now_utc() + time::Duration::minutes(1);
    let input = BatchInput {
        goal_id: FIRST.into(),
        request_id: new_id(),
        expected_revision: fixture.session(FIRST).revision,
        applications: vec![BatchItem {
            application_id: application.id,
            review_digest: application.review_digest,
        }],
        expires_at: cutoff.format(&Rfc3339).unwrap(),
    };
    thread::scope(|scope| {
        let account_receiver = &receiver;
        let requests = scope.spawn(move || {
            receive(
                listener,
                root,
                account_receiver,
                cutoff,
                BoundaryComparison::CatalogueReplacedDuringPreflight,
            )
        });
        let result = tauri::async_runtime::block_on(delivery::batch(
            root,
            &LiveOperations::default(),
            &mail,
            input,
        ));
        assert_eq!(requests.join().unwrap(), ["/token", "/userinfo"]);
        assert_eq!(result.unwrap_err().code, "write_outcome_unknown");
    });
    assert!(receiver.mail_handoff_observations().is_empty());
    let retained = Store::new(root).read(FIRST).unwrap();
    assert_eq!(retained.applications[0].status, DeliveryStatus::Approved);
    assert!(retained.applications[0].attempt_id.is_none());
    assert!(Store::new(root).read_history(|_| Ok(())).unwrap().is_none());
}

#[test]
fn legacy_pager_direct_admission_distinguishes_reversible_cutoff_from_actual_unlink() {
    use private_sqlite::MailAdmissionPhase::{AfterJournalUnlink, BeforeFinalization};
    use std::sync::atomic::{AtomicBool, Ordering};

    let parent = owner_only_fixture_parent();
    for phase in [BeforeFinalization, AfterJournalUnlink] {
        let fixture = Fixture::with_root(private_fixture_dir(parent.path()));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let receiver = Receiver::configure(
            &fixture
                .root()
                .join(crate::provider_connection_commands::CATALOG),
            listener.local_addr().unwrap().port(),
        )
        .unwrap();
        let mail =
            providers::Connections::legacy_transport_fixture(fixture.root(), FIRST, &receiver)
                .with_admission_pause(phase);
        fixture.fact(
            None,
            "Mapped coastal plants and documented the observations.",
        );
        let app = fixture.review_with(
            FIRST,
            "example/coast",
            &mail,
            &receiver.account.id.to_string(),
            &receiver.account.generation.to_string(),
        );
        let input = BatchInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: fixture.session(FIRST).revision,
            applications: vec![BatchItem {
                application_id: app.id,
                review_digest: app.review_digest,
            }],
            expires_at: (OffsetDateTime::now_utc() + time::Duration::seconds(3))
                .format(&Rfc3339)
                .unwrap(),
        };
        let complete = AtomicBool::new(false);
        let result = thread::scope(|scope| {
            let poll = &complete;
            let requests = scope.spawn(move || {
                let mut observed = Vec::new();
                let limit = Instant::now() + Duration::from_secs(8);
                loop {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let (path, _) = request(&mut stream);
                            let reply = match path.as_str() {
                                "/token" if observed.is_empty() => r#"{"access_token":"synthetic-access"}"#,
                                "/userinfo" if observed.len() == 1 => r#"{"sub":"synthetic-subject","email":"sender@example.invalid","email_verified":true}"#,
                                _ => panic!("a tentative application reached {path}"),
                            };
                            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
                            observed.push(path);
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            if poll.load(Ordering::Acquire) {
                                return observed;
                            }
                            assert!(Instant::now() < limit);
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(error) => panic!("loopback accept failed: {error}"),
                    }
                }
            });
            let result = tauri::async_runtime::block_on(delivery::batch(
                fixture.root(),
                &LiveOperations::default(),
                &mail,
                input,
            ));
            complete.store(true, Ordering::Release);
            assert_eq!(requests.join().unwrap(), ["/token", "/userinfo"]);
            result
        });
        assert!(receiver.mail_handoff_observations().is_empty());
        let recovered = Store::new(fixture.root()).read(FIRST).unwrap();
        let app = &recovered.applications[0];
        if phase == BeforeFinalization {
            assert_eq!(result.unwrap().batches[0].status, BatchStatus::Expired);
            assert_eq!(app.status, DeliveryStatus::Revoked);
            assert!(app.attempt_id.is_none());
            assert!(
                Store::new(fixture.root())
                    .read_history(|_| Ok(()))
                    .unwrap()
                    .is_none()
            );
        } else {
            assert_eq!(result.unwrap_err().code, "write_outcome_unknown");
            assert_eq!(app.status, DeliveryStatus::Uncertain);
            let attempt = app.attempt_id.as_deref().unwrap();
            let rows = Store::new(fixture.root()).read_history(|db| {
                Ok(db.query_row(
                    "SELECT (SELECT count(*) FROM delivery_claims WHERE attempt_id=?1)+(SELECT count(*) FROM submission_sources WHERE attempt=?1 AND settled=0)",
                    [attempt], |row| row.get::<_, i64>(0),
                )?)
            }).unwrap();
            assert_eq!(rows, Some(2));
        }
    }
}
