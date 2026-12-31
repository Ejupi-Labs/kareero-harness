//! New connections against a fake password store, a fake web browser and
//! loopback addresses which answer in Google's place. All values are invented.
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use url::Url;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{tests::TEST_GATE, *};
use crate::vault::{SecretRef, StoreProblem};

const CLIENT: &str = "synthetic.apps.googleusercontent.com";
const TOKEN_BODY: &str = r#"{"scope":"openid email https://www.googleapis.com/auth/gmail.send","access_token":"synthetic-access","refresh_token":"synthetic-refresh"}"#;
const IDENTITY_BODY: &str =
    r#"{"sub":"synthetic-subject","email":"person@example.invalid","email_verified":true}"#;

#[derive(Default)]
struct Kept {
    values: HashMap<String, Vec<u8>>,
    puts: usize,
}

#[derive(Clone, Default)]
struct FakeVault {
    kept: Arc<Mutex<Kept>>,
    /// What the check before asking finds.
    problem: Option<StoreProblem>,
    /// Which save, counted from one, writes its value and then reports failure.
    failing_put: Option<usize>,
}

impl FakeVault {
    fn values(&self) -> Vec<String> {
        let mut values: Vec<_> = self
            .kept
            .lock()
            .unwrap()
            .values
            .values()
            .map(|value| String::from_utf8(value.clone()).unwrap())
            .collect();
        values.sort();
        values
    }
}

impl Vault for FakeVault {
    fn put(&self, id: &SecretRef, value: &[u8]) -> crate::Result<()> {
        let mut kept = self.kept.lock().unwrap();
        kept.puts += 1;
        kept.values.insert(id.id(), value.to_vec());
        if self.failing_put == Some(kept.puts) {
            return Err(Failure::VaultUnavailable);
        }
        Ok(())
    }

    fn get(&self, id: &SecretRef) -> crate::Result<Zeroizing<Vec<u8>>> {
        let kept = self.kept.lock().unwrap();
        let value = kept.values.get(&id.id()).ok_or(Failure::NotConfigured)?;
        Ok(Zeroizing::new(value.clone()))
    }

    fn remove(&self, id: &SecretRef) -> crate::Result<()> {
        self.kept.lock().unwrap().values.remove(&id.id());
        Ok(())
    }

    fn check_store(&self) -> Result<(), StoreProblem> {
        self.problem.map_or(Ok(()), Err)
    }
}

fn typed(value: &'static str) -> impl FnOnce(SecretPurpose) -> EnteredSecret + Send {
    move |_| Ok(Zeroizing::new(value.to_owned()))
}

fn never(_: SecretPurpose) -> EnteredSecret {
    panic!("must not ask")
}

struct Profile {
    _folder: tempfile::TempDir,
    path: PathBuf,
}

fn profile() -> Profile {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("provider-connections.sqlite3");
    Profile {
        _folder: folder,
        path,
    }
}

async fn key(
    profile: &Profile,
    vault: &FakeVault,
    ask: impl FnOnce(SecretPurpose) -> EnteredSecret + Send + 'static,
) -> ConnectionAction {
    let input = ConfigureInput {
        request_id: Uuid::new_v4().to_string(),
        route: ConfigureRoute::ApiKey {
            model: "synthetic-model".into(),
        },
    };
    configure_with(profile.path.clone(), input, vault.clone(), ask)
        .await
        .unwrap()
}

fn read(profile: &Profile, request_id: Option<&str>) -> ActionStatus {
    let input = ReadInput {
        request_id: request_id.map(str::to_owned),
    };
    read_action(&profile.path, input).unwrap()
}

fn acknowledge(profile: &Profile, request_id: &str) -> &'static str {
    let input = ReadInput {
        request_id: Some(request_id.to_owned()),
    };
    acknowledge_action(&profile.path, input).unwrap().state
}

/// A request which ended before it was recorded leaves nothing to review.
fn left_nothing(profile: &Profile, result: &ConnectionAction) {
    assert!(marker_read(&profile.path).unwrap().is_none());
    assert_eq!(read(profile, None).state, "none");
    assert_eq!(read(profile, Some(&result.request_id)).state, "settled");
    assert_eq!(acknowledge(profile, &result.request_id), "none");
}

#[tokio::test]
async fn a_typed_key_is_trimmed_and_saved() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let result = key(&profile, &vault, typed("  synthetic-key  ")).await;
    assert_eq!(result.outcome, "configured");
    assert_eq!(vault.values(), ["synthetic-key"]);
    assert_eq!(acknowledge(&profile, &result.request_id), "none");
}

#[tokio::test]
async fn a_refusal_before_the_work_stores_and_records_nothing() {
    let _gate = TEST_GATE.lock().await;
    for (ask_result, outcome) in [
        (Ok(""), "secret_unusable"),
        (Ok("synthetic key"), "secret_unusable"),
        (Err(ConnectFailure::Cancelled), "cancelled"),
        (Err(ConnectFailure::EntryUnavailable), "entry_unavailable"),
    ] {
        let (profile, vault) = (profile(), FakeVault::default());
        let result = key(&profile, &vault, move |_| {
            ask_result.map(|value: &str| Zeroizing::new(value.to_owned()))
        })
        .await;
        assert_eq!(result.outcome, outcome);
        assert!(vault.values().is_empty());
        assert!(
            ProviderStore::read_snapshot(&profile.path)
                .unwrap()
                .is_empty()
        );
        left_nothing(&profile, &result);
    }
}

#[tokio::test]
async fn a_store_which_cannot_save_is_found_before_anything_is_asked() {
    let _gate = TEST_GATE.lock().await;
    for (problem, outcome) in [
        (StoreProblem::Missing, "store_missing"),
        (StoreProblem::Locked, "store_locked"),
        (StoreProblem::TimedOut, "store_timeout"),
    ] {
        let vault = FakeVault {
            problem: Some(problem),
            ..Default::default()
        };
        let first = profile();
        let result = key(&first, &vault, never).await;
        assert_eq!(result.outcome, outcome);
        left_nothing(&first, &result);

        let second = profile();
        let (google, opened) = google(Answer::Permission, Reply::default());
        let result = gmail(&second, &vault, google, true, never).await;
        assert_eq!(result.outcome, outcome);
        assert_eq!(opened.load(Ordering::SeqCst), 0);
        left_nothing(&second, &result);
    }
}

#[tokio::test]
async fn a_save_which_cannot_be_confirmed_is_undone() {
    let _gate = TEST_GATE.lock().await;
    let profile = profile();
    let vault = FakeVault {
        failing_put: Some(1),
        ..Default::default()
    };
    let result = key(&profile, &vault, typed("synthetic-key")).await;
    assert_eq!(result.outcome, "not_stored");
    assert!(vault.values().is_empty());
    assert!(
        ProviderStore::read_snapshot(&profile.path)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn while_kareero_asks_the_request_is_pending_and_unrecorded() {
    let _gate = TEST_GATE.lock().await;
    let profile = profile();
    let (asking, asked) = tokio::sync::oneshot::channel();
    let (answer, answered) = std::sync::mpsc::channel::<EnteredSecret>();
    let input = ConfigureInput {
        request_id: Uuid::new_v4().to_string(),
        route: ConfigureRoute::ApiKey {
            model: "synthetic-model".into(),
        },
    };
    let request = tokio::spawn(configure_with(
        profile.path.clone(),
        input.clone(),
        FakeVault::default(),
        move |_| {
            asking.send(()).unwrap();
            answered.recv().unwrap()
        },
    ));
    asked.await.unwrap();
    assert!(marker_read(&profile.path).unwrap().is_none());
    let latest = read(&profile, None);
    assert_eq!(latest.state, "pending");
    assert_eq!(
        latest.request_id.as_deref(),
        Some(input.request_id.as_str())
    );
    assert_eq!(acknowledge(&profile, &input.request_id), "pending");
    assert_eq!(
        key(&profile, &FakeVault::default(), never).await.outcome,
        "busy"
    );
    let stopped = stop_gmail_sign_in(StopInput {
        request_id: input.request_id,
    })
    .unwrap()
    .stopped;
    assert!(!stopped);
    answer.send(Err(ConnectFailure::Cancelled)).unwrap();
    assert_eq!(request.await.unwrap().unwrap().outcome, "cancelled");
}

#[tokio::test]
async fn a_worker_which_panics_still_ends_the_request() {
    let _gate = TEST_GATE.lock().await;
    let profile = profile();
    let vault = FakeVault::default();
    let result = key(&profile, &vault, |_| panic!("synthetic")).await;
    assert_eq!(result.outcome, "unavailable");
    let next = key(&profile, &vault, typed("synthetic-key")).await;
    assert_eq!(next.outcome, "configured");
}

/// What the stand-in browser does with the consent page.
#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Permission,
    Denial,
    /// A connection which sends nothing arrives before the real answer.
    SilentThenPermission,
    Nothing,
    NoBrowser,
}

#[derive(Clone, Copy)]
struct Reply {
    token: (u16, &'static str),
    identity: (u16, &'static str),
}

impl Default for Reply {
    fn default() -> Self {
        Self {
            token: (200, TOKEN_BODY),
            identity: (200, IDENTITY_BODY),
        }
    }
}

/// A loopback server which answers the token and identity requests.
fn serve(reply: Reply) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = Vec::new();
            let mut part = [0u8; 4096];
            let head = loop {
                let count = stream.read(&mut part).unwrap();
                request.extend_from_slice(&part[..count]);
                let text = String::from_utf8_lossy(&request).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length: usize = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse().unwrap())
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break head.to_owned();
                    }
                }
                if count == 0 {
                    break text;
                }
            };
            let (status, body) = if head.starts_with("POST /token") {
                reply.token
            } else {
                reply.identity
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status} Synthetic\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
        }
    });
    address
}

fn google(answer: Answer, reply: Reply) -> (oauth::Google, Arc<AtomicUsize>) {
    let server = serve(reply);
    let opened = Arc::new(AtomicUsize::new(0));
    let count = opened.clone();
    let google = oauth::Google {
        token: format!("{server}/token"),
        userinfo: format!("{server}/userinfo"),
        consent: Duration::from_secs(30),
        open: Box::new(move |url: &Url| {
            count.fetch_add(1, Ordering::SeqCst);
            if answer == Answer::NoBrowser {
                return false;
            }
            let field = |name: &str| {
                url.query_pairs()
                    .find(|(key, _)| key == name)
                    .unwrap()
                    .1
                    .into_owned()
            };
            let redirect = Url::parse(&field("redirect_uri")).unwrap();
            let state = field("state");
            let address = format!("127.0.0.1:{}", redirect.port().unwrap());
            std::thread::spawn(move || {
                let silent = (answer == Answer::SilentThenPermission)
                    .then(|| TcpStream::connect(&address).unwrap());
                if answer != Answer::Nothing {
                    let result = if answer == Answer::Denial {
                        "error=access_denied"
                    } else {
                        "code=synthetic-code"
                    };
                    let mut stream = TcpStream::connect(&address).unwrap();
                    let _ = write!(
                        stream,
                        "GET /oauth/callback?state={state}&{result} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
                    );
                    let _ = stream.read_to_end(&mut Vec::new());
                }
                drop(silent);
            });
            true
        }),
    };
    (google, opened)
}

fn gmail_input(client_secret: bool) -> ConnectGmailInput {
    ConnectGmailInput {
        request_id: Uuid::new_v4().to_string(),
        client_id: CLIENT.into(),
        use_native_client_secret: client_secret,
    }
}

async fn gmail(
    profile: &Profile,
    vault: &FakeVault,
    google: oauth::Google,
    client_secret: bool,
    ask: impl FnOnce(SecretPurpose) -> EnteredSecret + Send + 'static,
) -> ConnectionAction {
    connect_gmail_with(
        profile.path.clone(),
        gmail_input(client_secret),
        vault.clone(),
        google,
        ask,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn a_sign_in_saves_the_account_its_secret_and_its_token() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (google, _) = google(Answer::Permission, Reply::default());
    // A wait which only works outside the asynchronous runtime.
    let (answer, answered) = tokio::sync::oneshot::channel();
    answer.send("synthetic-secret").unwrap();
    let result = gmail(&profile, &vault, google, true, move |purpose| {
        assert_eq!(purpose, SecretPurpose::GoogleClientSecret);
        Ok(Zeroizing::new(answered.blocking_recv().unwrap().to_owned()))
    })
    .await;
    assert_eq!(result.outcome, "connected");
    assert_eq!(vault.values(), ["synthetic-refresh", "synthetic-secret"]);
    assert_eq!(
        ProviderStore::read_snapshot(&profile.path).unwrap().len(),
        1
    );
}

#[tokio::test]
async fn a_client_id_is_not_a_client_secret() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (google, opened) = google(Answer::Permission, Reply::default());
    let result = gmail(&profile, &vault, google, true, typed(CLIENT)).await;
    assert_eq!(result.outcome, "secret_unusable");
    assert_eq!(opened.load(Ordering::SeqCst), 0);
    assert!(vault.values().is_empty());
    left_nothing(&profile, &result);
}

#[tokio::test]
async fn each_failed_sign_in_has_its_outcome_and_removes_the_client_secret() {
    let _gate = TEST_GATE.lock().await;
    let ok = Reply::default();
    let token = |status| Reply {
        token: (status, r#"{"error":"synthetic"}"#),
        ..ok
    };
    let identity = |status, body| Reply {
        identity: (status, body),
        ..ok
    };
    let unverified =
        r#"{"sub":"synthetic-subject","email":"person@example.invalid","email_verified":false}"#;
    for (answer, reply, outcome) in [
        (Answer::NoBrowser, ok, "no_browser"),
        (Answer::Denial, ok, "refused"),
        (Answer::Permission, token(400), "client_refused"),
        (Answer::Permission, token(401), "client_refused"),
        (Answer::Permission, token(403), "client_refused"),
        (Answer::Permission, token(408), "google_unreachable"),
        (Answer::Permission, token(429), "google_unreachable"),
        (Answer::Permission, token(503), "google_unreachable"),
        (Answer::Permission, token(404), "unavailable"),
        (
            Answer::Permission,
            identity(503, "{}"),
            "google_unreachable",
        ),
        (Answer::Permission, identity(401, "{}"), "unavailable"),
        (Answer::Permission, identity(200, unverified), "unavailable"),
    ] {
        let (profile, vault) = (profile(), FakeVault::default());
        let (google, _) = google(answer, reply);
        let result = gmail(&profile, &vault, google, true, typed("synthetic-secret")).await;
        assert_eq!(result.outcome, outcome);
        assert!(vault.values().is_empty(), "{outcome}");
        assert!(
            ProviderStore::read_snapshot(&profile.path)
                .unwrap()
                .is_empty()
        );
        // It was recorded, so the person's page settles it.
        assert!(marker_read(&profile.path).unwrap().is_some());
    }
}

#[tokio::test]
async fn an_unanswered_address_and_an_unfinished_consent_are_told_apart() {
    let _gate = TEST_GATE.lock().await;
    let (profile_one, vault) = (profile(), FakeVault::default());
    let (mut closed, _) = google(Answer::Permission, Reply::default());
    closed.token = {
        let unused = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/token", unused.local_addr().unwrap())
    };
    let result = gmail(&profile_one, &vault, closed, false, never).await;
    assert_eq!(result.outcome, "google_unreachable");

    let profile_two = profile();
    let (mut slow, _) = google(Answer::Nothing, Reply::default());
    slow.consent = Duration::from_millis(100);
    let result = gmail(&profile_two, &vault, slow, true, typed("synthetic-secret")).await;
    assert_eq!(result.outcome, "expired");
    assert!(vault.values().is_empty());
}

#[tokio::test]
async fn a_failed_save_during_a_sign_in_is_not_stored() {
    let _gate = TEST_GATE.lock().await;
    // The first save is the client secret, the second Google's token.
    for failing_put in [1, 2] {
        let profile = profile();
        let vault = FakeVault {
            failing_put: Some(failing_put),
            ..Default::default()
        };
        let (google, opened) = google(Answer::Permission, Reply::default());
        let result = gmail(&profile, &vault, google, true, typed("synthetic-secret")).await;
        assert_eq!(result.outcome, "not_stored");
        assert_eq!(opened.load(Ordering::SeqCst), failing_put - 1);
        assert!(vault.values().is_empty());
    }
}

#[tokio::test]
async fn a_silent_connection_does_not_hold_back_the_answer() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (mut google, _) = google(Answer::SilentThenPermission, Reply::default());
    google.consent = Duration::from_secs(20);
    let started = Instant::now();
    let result = gmail(&profile, &vault, google, false, never).await;
    assert_eq!(result.outcome, "connected");
    assert!(started.elapsed() < Duration::from_secs(15));
}

#[tokio::test]
async fn stopping_ends_the_wait_for_google_and_removes_the_secret() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (waiting, _) = google(Answer::Nothing, Reply::default());
    let input = gmail_input(true);
    let request_id = input.request_id.clone();
    let request = tokio::spawn(connect_gmail_with(
        profile.path.clone(),
        input,
        vault.clone(),
        waiting,
        typed("synthetic-secret"),
    ));
    let stop = || {
        stop_gmail_sign_in(StopInput {
            request_id: request_id.clone(),
        })
        .unwrap()
        .stopped
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        while !stop() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(request.await.unwrap().unwrap().outcome, "cancelled");
    assert!(vault.values().is_empty());
    assert!(!stop());
    assert_eq!(acknowledge(&profile, &request_id), "none");
    let (again, _) = google(Answer::Permission, Reply::default());
    let result = gmail(&profile, &vault, again, false, never).await;
    assert_eq!(result.outcome, "connected");
    let input = StopInput {
        request_id: result.request_id,
    };
    assert!(!stop_gmail_sign_in(input).unwrap().stopped);
}

#[tokio::test]
async fn a_terminal_interrupt_stops_the_wait_and_removes_the_secret() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (waiting, _) = google(Answer::Nothing, Reply::default());
    // An interrupt which is already there when the wait has not yet begun.
    let request = connect_gmail_interruptible(
        profile.path.clone(),
        gmail_input(true),
        vault.clone(),
        waiting,
        typed("synthetic-secret"),
        async {},
    );
    let result = tokio::time::timeout(Duration::from_secs(10), request)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.outcome, "cancelled");
    assert!(vault.values().is_empty());
    assert_eq!(acknowledge(&profile, &result.request_id), "none");
    assert!(marker_read(&profile.path).unwrap().is_none());
}

#[tokio::test]
async fn an_interrupt_is_left_alone_while_the_terminal_asks() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (google, _) = google(Answer::Nothing, Reply::default());
    let listened = Arc::new(AtomicUsize::new(0));
    let listening = listened.clone();
    let during = listened.clone();
    let result = connect_gmail_interruptible(
        profile.path.clone(),
        gmail_input(true),
        vault,
        google,
        move |_| {
            std::thread::sleep(Duration::from_millis(50));
            assert_eq!(during.load(Ordering::SeqCst), 0);
            Err(ConnectFailure::Cancelled)
        },
        async move {
            listening.fetch_add(1, Ordering::SeqCst);
        },
    )
    .await
    .unwrap();
    assert_eq!(result.outcome, "cancelled");
    assert_eq!(listened.load(Ordering::SeqCst), 0);
    left_nothing(&profile, &result);
}

#[tokio::test]
async fn enter_alone_at_the_terminal_means_no_client_secret() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (google, _) = google(Answer::Permission, Reply::default());
    let result = connect_gmail_interruptible(
        profile.path.clone(),
        gmail_input(true),
        vault.clone(),
        google,
        typed(""),
        std::future::pending(),
    )
    .await
    .unwrap();
    assert_eq!(result.outcome, "connected");
    assert_eq!(vault.values(), ["synthetic-refresh"]);
}

#[tokio::test]
async fn disconnecting_gmail_removes_its_secret_and_token() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (google, _) = google(Answer::Permission, Reply::default());
    let connected = gmail(&profile, &vault, google, true, typed("synthetic-secret")).await;
    assert_eq!(acknowledge(&profile, &connected.request_id), "none");
    let row = connected.connection.unwrap();
    let input = DisconnectInput {
        request_id: Uuid::new_v4().to_string(),
        id: row.id.to_string(),
        generation: row.generation.to_string(),
        kind: ConnectionKind::Gmail,
    };
    let result = disconnect_with(profile.path.clone(), input, vault.clone())
        .await
        .unwrap();
    assert_eq!(result.outcome, "disconnected");
    assert!(vault.values().is_empty());
    assert!(
        ProviderStore::read_snapshot(&profile.path)
            .unwrap()
            .is_empty()
    );
}
