//! New connections against a fake password store, a fake web browser and
//! loopback addresses which answer in Google's place. All values are invented.
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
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
pub(super) struct FakeVault {
    kept: Arc<Mutex<Kept>>,
    /// What the check before asking finds.
    problem: Option<StoreProblem>,
    /// Which save, counted from one, writes its value and then reports failure.
    failing_put: Option<usize>,
    /// A locked Linux store: it does not unlock, and answers a removal as if it
    /// had no such entry.
    locked: Arc<AtomicBool>,
    /// The store locks right after the first save.
    locks_after_save: bool,
    read_fails: bool,
    remove_fails: bool,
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
        if self.locks_after_save {
            self.locked.store(true, Ordering::SeqCst);
        }
        if self.failing_put == Some(kept.puts) {
            return Err(Failure::VaultUnavailable);
        }
        Ok(())
    }

    fn get(&self, id: &SecretRef) -> crate::Result<Zeroizing<Vec<u8>>> {
        if self.read_fails {
            return Err(Failure::VaultUnavailable);
        }
        let kept = self.kept.lock().unwrap();
        let value = kept.values.get(&id.id()).ok_or(Failure::NotConfigured)?;
        Ok(Zeroizing::new(value.clone()))
    }

    fn remove(&self, id: &SecretRef) -> crate::Result<()> {
        if self.remove_fails {
            return Err(Failure::VaultUnavailable);
        }
        if !self.locked.load(Ordering::SeqCst) {
            self.kept.lock().unwrap().values.remove(&id.id());
        }
        Ok(())
    }

    fn unlock(&self) -> Result<(), StoreProblem> {
        if self.locked.load(Ordering::SeqCst) {
            Err(StoreProblem::Locked)
        } else {
            Ok(())
        }
    }

    fn check_store(&self) -> Result<(), StoreProblem> {
        self.problem.map_or(Ok(()), Err)
    }
}

pub(super) fn typed(value: &'static str) -> impl FnOnce(SecretPurpose) -> EnteredSecret + Send {
    move |_| Ok(Zeroizing::new(value.to_owned()))
}

fn never(_: SecretPurpose) -> EnteredSecret {
    panic!("must not ask")
}

pub(super) struct Profile {
    pub(super) _folder: tempfile::TempDir,
    pub(super) path: PathBuf,
}

pub(super) fn profile() -> Profile {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("provider-connections.sqlite3");
    Profile {
        _folder: folder,
        path,
    }
}

pub(super) async fn key(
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
    configure_with(profile.path.clone(), input, vault.clone(), ask, || ())
        .await
        .unwrap()
}

fn read(profile: &Profile, request_id: Option<&str>) -> ActionStatus {
    let input = ReadInput {
        request_id: request_id.map(str::to_owned),
    };
    read_action(&profile.path, input).unwrap()
}

pub(super) fn acknowledge(profile: &Profile, request_id: &str) -> &'static str {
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
        || (),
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
pub(super) enum Answer {
    Permission,
    Denial,
    /// A connection which sends nothing arrives before the real answer.
    SilentThenPermission,
    /// More connections which send nothing than the requests Kareero reads.
    ManyEmptyThenPermission,
    Nothing,
    NoBrowser,
}

#[derive(Clone, Copy)]
pub(super) struct Reply {
    token: (u16, &'static str),
    identity: (u16, &'static str),
    revoke: (u16, &'static str),
}

impl Default for Reply {
    fn default() -> Self {
        Self {
            token: (200, TOKEN_BODY),
            identity: (200, IDENTITY_BODY),
            revoke: (200, "{}"),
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
            } else if head.starts_with("POST /revoke") {
                reply.revoke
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

pub(super) fn google(answer: Answer, reply: Reply) -> (oauth::Google, Arc<AtomicUsize>) {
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
                if answer == Answer::ManyEmptyThenPermission {
                    for _ in 0..12 {
                        drop(TcpStream::connect(&address).unwrap());
                    }
                }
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

pub(super) fn gmail_input(client_secret: bool) -> ConnectGmailInput {
    ConnectGmailInput {
        request_id: Uuid::new_v4().to_string(),
        client_id: CLIENT.into(),
        use_native_client_secret: client_secret,
    }
}

pub(super) async fn gmail(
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
    let unreadable = r#"{"sub":"synthetic-subject","email":"person","email_verified":true}"#;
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
        (Answer::Permission, identity(200, unreadable), "unavailable"),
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
        // Neither is saved before Google has been opened.
        assert_eq!(opened.load(Ordering::SeqCst), 1);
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

#[tokio::test]
async fn empty_connections_do_not_use_up_the_limit() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (google, _) = google(Answer::ManyEmptyThenPermission, Reply::default());
    let result = gmail(&profile, &vault, google, false, never).await;
    assert_eq!(result.outcome, "connected");
}

#[tokio::test]
async fn nothing_is_saved_while_the_person_is_at_google() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (mut waiting, _) = google(Answer::Nothing, Reply::default());
    let (kept, at_google) = (vault.clone(), Arc::new(Mutex::new(None)));
    let seen = at_google.clone();
    let open = waiting.open;
    waiting.open = Box::new(move |url| {
        *seen.lock().unwrap() = Some(kept.values());
        open(url)
    });
    waiting.consent = Duration::from_millis(100);
    let result = gmail(&profile, &vault, waiting, true, typed("synthetic-secret")).await;
    assert_eq!(result.outcome, "expired");
    assert_eq!(*at_google.lock().unwrap(), Some(Vec::new()));
}

#[tokio::test]
async fn a_store_which_locks_during_the_sign_in_is_left_with_nothing() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (mut locking, opened) = google(Answer::Permission, Reply::default());
    let (locked, open) = (vault.locked.clone(), locking.open);
    locking.open = Box::new(move |url| {
        locked.store(true, Ordering::SeqCst);
        open(url)
    });
    let result = gmail(&profile, &vault, locking, true, typed("synthetic-secret")).await;
    assert_eq!(result.outcome, "not_stored");
    assert_eq!(opened.load(Ordering::SeqCst), 1);
    assert!(vault.values().is_empty());
}

#[tokio::test]
async fn a_catalog_which_refuses_the_account_keeps_no_secret_or_reports_it() {
    let _gate = TEST_GATE.lock().await;
    for (remove_fails, outcome) in [(false, "unavailable"), (true, "left_in_store")] {
        let profile = profile();
        let vault = FakeVault {
            remove_fails,
            ..Default::default()
        };
        let (mut broken, _) = google(Answer::Permission, Reply::default());
        let (path, open) = (profile.path.clone(), broken.open);
        broken.open = Box::new(move |url| {
            rusqlite::Connection::open(&path)
                .unwrap()
                .execute_batch("DROP TABLE gmail_connections")
                .unwrap();
            open(url)
        });
        let result = gmail(&profile, &vault, broken, true, typed("synthetic-secret")).await;
        assert_eq!(result.outcome, outcome);
        assert_eq!(vault.values().len(), if remove_fails { 2 } else { 0 });
    }
}

#[tokio::test]
async fn a_removal_which_fails_after_a_failed_save_says_what_remains() {
    let _gate = TEST_GATE.lock().await;
    for failing_put in [1, 2] {
        let profile = profile();
        let vault = FakeVault {
            failing_put: Some(failing_put),
            remove_fails: true,
            ..Default::default()
        };
        let (google, _) = google(Answer::Permission, Reply::default());
        let result = gmail(&profile, &vault, google, true, typed("synthetic-secret")).await;
        assert_eq!(result.outcome, "left_in_store");
        assert_eq!(vault.values().len(), failing_put);
    }
    let vault = FakeVault {
        failing_put: Some(1),
        remove_fails: true,
        ..Default::default()
    };
    let result = key(&profile(), &vault, typed("synthetic-key")).await;
    assert_eq!(result.outcome, "left_in_store");
}

async fn disconnect_row(
    profile: &Profile,
    vault: &FakeVault,
    row: &ConnectionStatus,
    kind: ConnectionKind,
) -> &'static str {
    let input = DisconnectInput {
        request_id: Uuid::new_v4().to_string(),
        id: row.id.to_string(),
        generation: row.generation.to_string(),
        kind,
    };
    let result = disconnect_with(profile.path.clone(), input, vault.clone())
        .await
        .unwrap();
    assert_eq!(acknowledge(profile, &result.request_id), "none");
    result.outcome
}

#[tokio::test]
async fn a_locked_store_disconnects_and_revokes_nothing() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (google, _) = google(Answer::Permission, Reply::default());
    let account = gmail(&profile, &vault, google, true, typed("synthetic-secret")).await;
    assert_eq!(acknowledge(&profile, &account.request_id), "none");
    let account = account.connection.unwrap();
    let saved = key(&profile, &vault, typed("synthetic-key")).await;
    assert_eq!(acknowledge(&profile, &saved.request_id), "none");
    let saved = saved.connection.unwrap();
    let values = vault.values();

    vault.locked.store(true, Ordering::SeqCst);
    for (row, kind) in [
        (&account, ConnectionKind::Gmail),
        (&saved, ConnectionKind::Provider),
    ] {
        assert_eq!(
            disconnect_row(&profile, &vault, row, kind).await,
            "store_locked"
        );
    }
    let mut store = ProviderStore::open(&profile.path).unwrap();
    let revoked =
        gmail::revoke_google_grant(&mut store, account.id, account.generation, &vault).await;
    assert_eq!(revoked.err(), Some(ConnectFailure::StoreLocked));
    drop(store);
    assert_eq!(
        ProviderStore::read_snapshot(&profile.path).unwrap().len(),
        2
    );
    assert_eq!(vault.values(), values);

    vault.locked.store(false, Ordering::SeqCst);
    for (row, kind) in [
        (&account, ConnectionKind::Gmail),
        (&saved, ConnectionKind::Provider),
    ] {
        assert_eq!(
            disconnect_row(&profile, &vault, row, kind).await,
            "disconnected"
        );
    }
    assert!(vault.values().is_empty());
}

fn listed(profile: &Profile) -> usize {
    ProviderStore::read_snapshot(&profile.path).unwrap().len()
}

#[tokio::test]
async fn a_secret_which_cannot_be_removed_keeps_the_connection_for_another_try() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (google, _) = google(Answer::Permission, Reply::default());
    let account = gmail(&profile, &vault, google, true, typed("synthetic-secret")).await;
    assert_eq!(acknowledge(&profile, &account.request_id), "none");
    let saved = key(&profile, &vault, typed("synthetic-key")).await;
    assert_eq!(acknowledge(&profile, &saved.request_id), "none");
    let rows = [
        (account.connection.unwrap(), ConnectionKind::Gmail),
        (saved.connection.unwrap(), ConnectionKind::Provider),
    ];
    let stuck = FakeVault {
        remove_fails: true,
        ..vault.clone()
    };
    for (row, kind) in &rows {
        assert_eq!(
            disconnect_row(&profile, &stuck, row, *kind).await,
            "left_in_store"
        );
    }
    assert_eq!(listed(&profile), 2);
    assert_eq!(vault.values().len(), 3);
    for (row, kind) in &rows {
        assert_eq!(
            disconnect_row(&profile, &vault, row, *kind).await,
            "disconnected"
        );
    }
    assert_eq!(listed(&profile), 0);
    assert!(vault.values().is_empty());
}

/// What a disconnection leaves when the program ends at the removal.
#[tokio::test]
async fn a_disconnection_removes_the_secret_before_it_disables_the_connection() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let saved = key(&profile, &vault, typed("synthetic-key")).await;
    assert_eq!(acknowledge(&profile, &saved.request_id), "none");
    let row = saved.connection.unwrap();
    let mut store = ProviderStore::open(&profile.path).unwrap();
    // The catalog refuses the change which would disable the connection.
    rusqlite::Connection::open(&profile.path)
        .unwrap()
        .execute_batch("CREATE TRIGGER refuse BEFORE UPDATE ON provider_connections BEGIN SELECT RAISE(ABORT,'synthetic'); END")
        .unwrap();
    assert!(
        store
            .disconnect_provider(row.id, row.generation, &vault)
            .is_err()
    );
    assert!(vault.values().is_empty());
    assert_eq!(listed(&profile), 1);
}

async fn revoke_row(
    profile: &Profile,
    vault: &FakeVault,
    row: &ConnectionStatus,
    status: u16,
) -> &'static str {
    let input = RevokeInput {
        request_id: Uuid::new_v4().to_string(),
        id: row.id.to_string(),
        generation: row.generation.to_string(),
    };
    let server = serve(Reply {
        revoke: (status, "{}"),
        ..Default::default()
    });
    let result = revoke_google_with(
        profile.path.clone(),
        input,
        vault.clone(),
        format!("{server}/revoke"),
    )
    .await
    .unwrap();
    assert_eq!(acknowledge(profile, &result.request_id), "none");
    result.outcome
}

#[tokio::test]
async fn a_revocation_says_what_google_confirmed_and_what_stayed_in_the_store() {
    let _gate = TEST_GATE.lock().await;
    for (status, remove_fails, outcome, rows) in [
        (200, false, "revoked", 0),
        (400, false, "revocation_unconfirmed", 1),
        (200, true, "revoked_left_in_store", 0),
        (400, true, "revocation_unconfirmed_left_in_store", 1),
    ] {
        let (profile, vault) = (profile(), FakeVault::default());
        let (google, _) = google(Answer::Permission, Reply::default());
        let account = gmail(&profile, &vault, google, true, typed("synthetic-secret")).await;
        assert_eq!(acknowledge(&profile, &account.request_id), "none");
        let row = account.connection.unwrap();
        let during = FakeVault {
            remove_fails,
            ..vault.clone()
        };
        assert_eq!(revoke_row(&profile, &during, &row, status).await, outcome);
        assert_eq!(listed(&profile), rows, "{outcome}");
        assert_eq!(vault.values().len(), if remove_fails { 2 } else { 0 });
        if rows == 0 {
            continue;
        }
        // It stays listed, and can be disconnected to remove what is left.
        if remove_fails {
            assert_eq!(
                disconnect_row(&profile, &during, &row, ConnectionKind::Gmail).await,
                "left_in_store"
            );
            assert_eq!(listed(&profile), 1);
        }
        assert_eq!(
            disconnect_row(&profile, &vault, &row, ConnectionKind::Gmail).await,
            "disconnected"
        );
        assert_eq!(listed(&profile), 0);
        assert!(vault.values().is_empty());
    }
}

#[tokio::test]
async fn a_token_which_the_store_does_not_give_out_revokes_nothing() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (google, _) = google(Answer::Permission, Reply::default());
    let account = gmail(&profile, &vault, google, true, typed("synthetic-secret")).await;
    assert_eq!(acknowledge(&profile, &account.request_id), "none");
    let row = account.connection.unwrap();
    let refusing = FakeVault {
        read_fails: true,
        ..vault.clone()
    };
    assert_eq!(
        revoke_row(&profile, &refusing, &row, 200).await,
        "store_locked"
    );
    assert_eq!(vault.values().len(), 2);
    // Still saved and active under the same revision.
    let store = ProviderStore::open(&profile.path).unwrap();
    assert!(store.resolve_gmail(row.id, row.generation).is_ok());
    drop(store);
    // A token which is truly gone does not hold the connection.
    vault.kept.lock().unwrap().values.clear();
    assert_eq!(
        revoke_row(&profile, &vault, &row, 200).await,
        "revocation_unconfirmed"
    );
}

#[tokio::test]
async fn a_first_save_which_a_locked_store_keeps_is_reported() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (
        profile(),
        FakeVault {
            locks_after_save: true,
            ..Default::default()
        },
    );
    let (google, _) = google(Answer::Permission, Reply::default());
    let result = gmail(&profile, &vault, google, true, typed("synthetic-secret")).await;
    assert_eq!(result.outcome, "left_in_store");
    assert_eq!(vault.values(), ["synthetic-secret"]);
}

#[tokio::test]
async fn a_key_which_a_refusing_catalog_leaves_behind_is_reported() {
    let _gate = TEST_GATE.lock().await;
    for (remove_fails, outcome) in [(false, "unavailable"), (true, "left_in_store")] {
        let profile = profile();
        let vault = FakeVault {
            remove_fails,
            ..Default::default()
        };
        drop(ProviderStore::open(&profile.path).unwrap());
        rusqlite::Connection::open(&profile.path)
            .unwrap()
            .execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON provider_connections BEGIN SELECT RAISE(ABORT,'synthetic'); END")
            .unwrap();
        let result = key(&profile, &vault, typed("synthetic-key")).await;
        assert_eq!(result.outcome, outcome);
        assert_eq!(vault.values().len(), usize::from(remove_fails));
    }
}

#[tokio::test]
async fn the_read_of_a_sign_in_says_when_it_waits_for_google() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let (waiting, _) = google(Answer::Nothing, Reply::default());
    let input = gmail_input(false);
    let request_id = input.request_id.clone();
    let request = tokio::spawn(connect_gmail_with(
        profile.path.clone(),
        input,
        vault,
        waiting,
        never,
    ));
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            // Before the request is admitted the read answers that it is unknown.
            if read(&profile, Some(&request_id)).state == "waiting" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert!(
        stop_gmail_sign_in(StopInput {
            request_id: request_id.clone()
        })
        .unwrap()
        .stopped
    );
    assert_eq!(request.await.unwrap().unwrap().outcome, "cancelled");
}

#[tokio::test]
async fn an_interrupt_is_held_from_the_answer_to_the_end_of_a_key_setup() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let listened = Arc::new(AtomicUsize::new(0));
    let (listening, during) = (listened.clone(), listened.clone());
    let input = ConfigureInput {
        request_id: Uuid::new_v4().to_string(),
        route: ConfigureRoute::ApiKey {
            model: "synthetic-model".into(),
        },
    };
    let result = configure_interruptible(
        profile.path.clone(),
        input,
        vault.clone(),
        move |_| {
            std::thread::sleep(Duration::from_millis(50));
            assert_eq!(during.load(Ordering::SeqCst), 0);
            Ok(Zeroizing::new("synthetic-key".to_owned()))
        },
        async move {
            listening.fetch_add(1, Ordering::SeqCst);
        },
    )
    .await
    .unwrap();
    // The save finished, and the interrupt was listened to before it.
    assert_eq!(result.outcome, "configured");
    assert_eq!(listened.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_marker_is_replaced_whole_and_an_empty_one_records_nothing() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    let marker = marker_path(&profile.path).unwrap();
    std::fs::write(&marker, b"").unwrap();
    assert_eq!(read(&profile, None).state, "none");
    // A new file which an interruption left half written is not looked at.
    std::fs::write(marker.with_extension("sqlite3.new"), b"SQLite for").unwrap();
    let first = key(&profile, &vault, typed("synthetic-key")).await;
    assert_eq!(first.outcome, "configured");
    let before = std::fs::read(&marker).unwrap();
    // A second name for the same file shows that it is not written in place.
    let kept = marker.with_extension("kept");
    std::fs::hard_link(&marker, &kept).unwrap();
    assert_eq!(acknowledge(&profile, &first.request_id), "none");
    assert_eq!(std::fs::read(&kept).unwrap(), before);
    assert_ne!(std::fs::read(&marker).unwrap(), before);
    let second_before = std::fs::read(&marker).unwrap();
    let again = marker.with_extension("again");
    std::fs::hard_link(&marker, &again).unwrap();
    key(&profile, &vault, typed("synthetic-key")).await;
    assert_eq!(std::fs::read(&again).unwrap(), second_before);
    assert_ne!(std::fs::read(&marker).unwrap(), second_before);
}

/// The empty list and marker which a first save left when it stopped, made as
/// earlier versions opened both files.
fn stopped_first_saves() -> Profile {
    let profile = profile();
    for path in [&profile.path, &marker_path(&profile.path).unwrap()] {
        drop(rusqlite::Connection::open(path).unwrap());
        assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
    }
    profile
}

#[tokio::test]
async fn openai_is_set_up_after_a_stopped_first_save() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (stopped_first_saves(), FakeVault::default());
    // Settings reads no connection and no earlier change, and writes nothing.
    assert_eq!(listed(&profile), 0);
    assert_eq!(
        ProviderStore::read_catalog_state(&profile.path),
        Ok(crate::config::CatalogState::CurrentOrAbsent)
    );
    assert_eq!(read(&profile, None).state, "none");
    assert_eq!(std::fs::metadata(&profile.path).unwrap().len(), 0);

    let result = key(&profile, &vault, typed("synthetic-key")).await;
    assert_eq!(result.outcome, "configured");
    assert_eq!(listed(&profile), 1);
    let shown = read(&profile, Some(&result.request_id));
    assert_eq!(shown.state, "settled");
    assert_eq!(acknowledge(&profile, &result.request_id), "none");
}

#[tokio::test]
async fn gmail_is_connected_after_a_stopped_first_save() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (stopped_first_saves(), FakeVault::default());
    let (google, _) = google(Answer::Permission, Reply::default());
    let result = gmail(&profile, &vault, google, false, never).await;
    assert_eq!(result.outcome, "connected");
    assert_eq!(listed(&profile), 1);
    assert_eq!(acknowledge(&profile, &result.request_id), "none");
}

#[tokio::test]
async fn the_marker_is_saved_durably_and_only_its_owner_reads_it() {
    let _gate = TEST_GATE.lock().await;
    let profile = profile();
    // The first change creates the marker, the second replaces it.
    for _ in 0..2 {
        replace_marker(&profile.path, |tx| {
            let read = |pragma| {
                tx.pragma_query_value::<i64, _>(None, pragma, |row| row.get(0))
                    .unwrap()
            };
            assert_eq!((read("synchronous"), read("fullfsync")), (3, 1));
            Ok(())
        })
        .unwrap();
        let marker = marker_path(&profile.path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&marker).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
            // An earlier version left it readable by others.
            std::fs::set_permissions(&marker, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        #[cfg(not(unix))]
        assert!(marker.is_file());
    }
}

/// A save of the list whose last step, the sync of the folder, reports an error,
/// after `then` has run. The change itself is made.
fn fail_the_save(
    profile: &Profile,
    then: impl FnOnce() + Send + 'static,
) -> impl FnOnce() + Send + 'static {
    let mut journal = profile.path.clone().into_os_string();
    journal.push("-journal");
    move || ordinary_store::pause::fail_the_folder_sync_after_removing(Path::new(&journal), then)
}

/// As [`fail_the_save`], for the save which lists a new connection with a
/// secret. The one before it, the trace of the change, succeeds.
fn fail_the_listing(
    profile: &Profile,
    then: impl FnOnce() + Send + 'static,
) -> impl FnOnce() + Send + 'static {
    let mut journal = profile.path.clone().into_os_string();
    journal.push("-journal");
    move || {
        ordinary_store::pause::fail_a_later_folder_sync_after_removing(1, Path::new(&journal), then)
    }
}

/// A list which cannot be read any more.
fn spoil(profile: &Profile) -> impl FnOnce() + Send + 'static {
    let path = profile.path.clone();
    move || std::fs::write(path, [b'x'; 8192]).unwrap()
}

/// Set up OpenAI or sign in to Gmail while the save of the list reports an error.
async fn connect_while_the_save_fails(
    profile: &Profile,
    vault: &FakeVault,
    service: &str,
    then: impl FnOnce() + Send + 'static,
) -> ConnectionAction {
    let fail = fail_the_listing(profile, then);
    if service == "openai" {
        let input = ConfigureInput {
            request_id: Uuid::new_v4().to_string(),
            route: ConfigureRoute::ApiKey {
                model: "synthetic-model".into(),
            },
        };
        let ask = typed("synthetic-key");
        configure_with(profile.path.clone(), input, vault.clone(), ask, fail)
            .await
            .unwrap()
    } else {
        let (google, _) = google(Answer::Permission, Reply::default());
        let ask = typed("synthetic-secret");
        let input = gmail_input(true);
        sign_in(
            profile.path.clone(),
            input,
            vault.clone(),
            google,
            false,
            fail,
            ask,
        )
        .await
        .unwrap()
    }
}

const SERVICES: [(&str, &str, &[&str]); 2] = [
    ("openai", "configured", &["synthetic-key"]),
    (
        "gmail",
        "connected",
        &["synthetic-refresh", "synthetic-secret"],
    ),
];

#[tokio::test]
async fn a_connection_which_is_saved_despite_an_error_keeps_its_secrets() {
    let _gate = TEST_GATE.lock().await;
    for (service, done, kept) in SERVICES {
        let (profile, vault) = (profile(), FakeVault::default());
        let result = connect_while_the_save_fails(&profile, &vault, service, || ()).await;
        assert_eq!(result.outcome, done, "{service}");
        assert!(result.connection.is_some(), "{service}");
        assert_eq!(vault.values(), kept, "{service}");
        assert_eq!(listed(&profile), 1, "{service}");
        assert_eq!(acknowledge(&profile, &result.request_id), "none");
    }
}

#[tokio::test]
async fn a_list_which_cannot_be_read_after_an_error_keeps_the_secrets() {
    let _gate = TEST_GATE.lock().await;
    for (service, _, kept) in SERVICES {
        let (profile, vault) = (profile(), FakeVault::default());
        let then = spoil(&profile);
        let result = connect_while_the_save_fails(&profile, &vault, service, then).await;
        assert_eq!(result.outcome, "left_in_store", "{service}");
        assert_eq!(vault.values(), kept, "{service}");
        assert_eq!(acknowledge(&profile, &result.request_id), "none");
    }
}

/// The marker has its new name, and the sync of its folder reports an error.
fn fail_the_marker(profile: &Profile) -> impl FnOnce() + Send + 'static {
    let marker = marker_path(&profile.path).unwrap();
    move || ordinary_store::pause::fail_the_folder_sync_after_renaming(&marker)
}

#[tokio::test]
async fn a_marker_which_is_replaced_despite_an_error_can_be_cleared() {
    let _gate = TEST_GATE.lock().await;
    let (profile, vault) = (profile(), FakeVault::default());
    // From an empty folder, and then from a filled one.
    for round in 0..2 {
        for (route, ask) in [(true, "synthetic-key"), (false, "synthetic-secret")] {
            let fail = fail_the_marker(&profile);
            let result = if route {
                let input = ConfigureInput {
                    request_id: Uuid::new_v4().to_string(),
                    route: ConfigureRoute::ApiKey {
                        model: "synthetic-model".into(),
                    },
                };
                let ask = typed(ask);
                configure_with(profile.path.clone(), input, vault.clone(), ask, fail)
                    .await
                    .unwrap()
            } else {
                let (google, _) = google(Answer::Permission, Reply::default());
                let ask = typed(ask);
                let input = gmail_input(true);
                sign_in(
                    profile.path.clone(),
                    input,
                    vault.clone(),
                    google,
                    false,
                    fail,
                    ask,
                )
                .await
                .unwrap()
            };
            assert_eq!(result.outcome, "unavailable", "round {round}");
            assert!(vault.values().is_empty());
            assert!(marker_read(&profile.path).unwrap().is_some());
            assert_eq!(acknowledge(&profile, &result.request_id), "none");
            assert!(
                marker_read(&profile.path).unwrap().is_none(),
                "round {round}"
            );
        }
    }
    // The clearing of a marker can fail in the same way.
    let result = key(&profile, &vault, typed("synthetic-key")).await;
    assert_eq!(result.outcome, "configured");
    fail_the_marker(&profile)();
    assert_eq!(acknowledge(&profile, &result.request_id), "none");
    assert!(marker_read(&profile.path).unwrap().is_none());
    let next = key(&profile, &vault, typed("another-synthetic-key")).await;
    assert_eq!(next.outcome, "configured");
}

/// Every change which records its marker before any work.
const RECORDED_FIRST: [&str; 5] = ["local", "copilot", "disconnect", "revoke", "legacy"];

/// A catalog with what `change` works on, and a run of it under a new request.
struct Change {
    profile: Profile,
    vault: FakeVault,
    change: &'static str,
    row: Option<ConnectionStatus>,
}

impl Change {
    async fn prepared(change: &'static str) -> Self {
        let (profile, vault) = (profile(), FakeVault::default());
        let saved = match change {
            "disconnect" => Some(key(&profile, &vault, typed("synthetic-key")).await),
            "revoke" => {
                let (google, _) = google(Answer::Permission, Reply::default());
                Some(gmail(&profile, &vault, google, true, typed("synthetic-secret")).await)
            }
            "legacy" => {
                drop(ProviderStore::open(&profile.path).unwrap());
                rusqlite::Connection::open(&profile.path)
                    .unwrap()
                    .execute_batch("DROP TABLE used_generations; PRAGMA user_version=1;")
                    .unwrap();
                None
            }
            _ => None,
        };
        let row = saved.map(|saved| {
            assert_eq!(acknowledge(&profile, &saved.request_id), "none");
            saved.connection.unwrap()
        });
        Self {
            profile,
            vault,
            change,
            row,
        }
    }

    async fn run(&self) -> ConnectionAction {
        let path = self.profile.path.clone();
        let request_id = Uuid::new_v4().to_string();
        let vault = self.vault.clone();
        let configure = |route| {
            let input = ConfigureInput {
                request_id: request_id.clone(),
                route,
            };
            configure_with(path.clone(), input, vault.clone(), never, || ())
        };
        let row = || self.row.as_ref().unwrap();
        match self.change {
            "local" => {
                configure(ConfigureRoute::LocalServer {
                    port: 4321,
                    model: "synthetic-model".into(),
                })
                .await
            }
            "copilot" => {
                configure(ConfigureRoute::CopilotSubscription {
                    model: "synthetic-model".into(),
                })
                .await
            }
            "disconnect" => {
                let input = DisconnectInput {
                    request_id,
                    id: row().id.to_string(),
                    generation: row().generation.to_string(),
                    kind: ConnectionKind::Provider,
                };
                disconnect_with(path, input, vault).await
            }
            "revoke" => {
                let input = RevokeInput {
                    request_id,
                    id: row().id.to_string(),
                    generation: row().generation.to_string(),
                };
                let server = serve(Reply::default());
                revoke_google_with(path, input, vault, format!("{server}/revoke")).await
            }
            _ => prepare_legacy_reconnection(path, LegacyRecoveryInput { request_id }).await,
        }
        .unwrap()
    }

    /// Nothing of the change reached the list or the password store, and it is
    /// cleared without a restart.
    async fn was_not_made(&self, how: &str, obstruct: impl FnOnce(), clear: impl FnOnce()) {
        let case = format!("{}, {how}", self.change);
        let list = std::fs::read(&self.profile.path).ok();
        let values = self.vault.values();
        obstruct();
        let result = self.run().await;
        assert_eq!(result.outcome, "not_started", "{case}");
        let shown = read(&self.profile, Some(&result.request_id));
        assert_eq!(shown.state, "settled", "{case}");
        assert!(
            std::fs::read(&self.profile.path).ok() == list,
            "the list changed: {case}"
        );
        assert!(self.vault.values() == values, "the store changed: {case}");
        assert_eq!(
            acknowledge(&self.profile, &result.request_id),
            "none",
            "{case}"
        );
        clear();
        assert!(marker_read(&self.profile.path).unwrap().is_none(), "{case}");
        assert_eq!(read(&self.profile, None).state, "none", "{case}");
    }
}

#[tokio::test]
async fn a_change_whose_marker_cannot_be_recorded_is_not_made_and_can_be_cleared() {
    let _gate = TEST_GATE.lock().await;
    for change in RECORDED_FIRST {
        let change = Change::prepared(change).await;
        let marker = marker_path(&change.profile.path).unwrap();

        // The marker has its new name, and the sync of its folder reports an error.
        change
            .was_not_made("renamed", fail_the_marker(&change.profile), || ())
            .await;

        // The marker cannot be written at all.
        let in_the_way = marker.with_extension("sqlite3.new");
        change
            .was_not_made(
                "not written",
                || std::fs::create_dir(&in_the_way).unwrap(),
                || std::fs::remove_dir(&in_the_way).unwrap(),
            )
            .await;

        // The marker cannot be read.
        let kept = std::fs::read(&marker).unwrap_or_default();
        change
            .was_not_made(
                "unreadable",
                || std::fs::write(&marker, [b'x'; 8192]).unwrap(),
                || std::fs::write(&marker, &kept).unwrap(),
            )
            .await;

        // Afterwards the change is accepted.
        let result = change.run().await;
        assert_ne!(result.outcome, "not_started", "{}", change.change);
        assert_ne!(result.outcome, "busy", "{}", change.change);
    }
}

#[tokio::test]
async fn a_local_model_or_copilot_saved_despite_an_error_is_saved() {
    let _gate = TEST_GATE.lock().await;
    let first = profile();
    fail_the_save(&first, || ())();
    let input = ConfigureInput {
        request_id: Uuid::new_v4().to_string(),
        route: ConfigureRoute::LocalServer {
            port: 4321,
            model: "synthetic-model".into(),
        },
    };
    let result = configure(first.path.clone(), input, never).await.unwrap();
    assert_eq!(result.outcome, "configured");
    assert_eq!(listed(&first), 1);

    // Copilot is saved by the same call; this computer need not have it.
    let connection = || ProviderConnection {
        id: Uuid::new_v4(),
        generation: Uuid::new_v4(),
        route: ProviderRoute::CopilotSubscription {
            executable: if cfg!(windows) {
                PathBuf::from(r"C:\copilot.exe")
            } else {
                PathBuf::from("/copilot")
            },
            model: "synthetic-model".into(),
        },
    };
    let second = profile();
    fail_the_save(&second, || ())();
    let mut store = ProviderStore::open(&second.path).unwrap();
    assert_eq!(store.save(&connection(), None), Ok(()));
    assert_eq!(listed(&second), 1);

    // A list which cannot be read afterwards leaves the save in doubt.
    let third = profile();
    fail_the_save(&third, spoil(&third))();
    let mut store = ProviderStore::open(&third.path).unwrap();
    assert_eq!(store.save(&connection(), None), Err(Failure::Unavailable));
}

#[tokio::test]
async fn a_change_which_is_still_open_is_not_taken_for_a_saved_one() {
    let profile = profile();
    let mut store = ProviderStore::open(&profile.path).unwrap();
    let connection = ProviderConnection {
        id: Uuid::new_v4(),
        generation: Uuid::new_v4(),
        route: ProviderRoute::LocalServer {
            port: 4321,
            model: "synthetic-model".into(),
        },
    };
    store.save(&connection, None).unwrap();
    let listed = |store: &ProviderStore| {
        store.lists_after_an_error("provider_connections", connection.id, connection.generation)
    };
    assert_eq!(listed(&store), Some(true));
    store.begin_unfinished_change();
    assert_eq!(listed(&store), None);
}
