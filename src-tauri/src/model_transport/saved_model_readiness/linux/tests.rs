use super::*;
use serde_json::json;
use std::{
    fs,
    io::{ErrorKind, Read as _, Write as _},
    net::{TcpListener, TcpStream as PeerSocket},
    path::Path,
    thread,
    time::{Duration, Instant as WallTime},
};
use uuid::Uuid;

const MODEL: &str = "synthetic-fixed-local-model";

fn props() -> Value {
    json!({
        "build_info":"b12648-44d50873b", "model_alias":MODEL, "is_sleeping":false,
        "total_slots":1, "model_path":"synthetic.gguf", "chat_template":"synthetic template",
        "endpoint_props":false, "endpoint_slots":true, "cors_proxy_enabled":false,
        "modalities":{"audio":false,"video":false,"vision":false},
        "default_generation_settings":{"n_ctx":8192,"params":{"n_predict":-1,"lora":[]}}
    })
}

fn models() -> Value {
    json!({"object":"list","data":[{"id":MODEL,"object":"model","owned_by":"llamacpp",
        "meta":{"n_params":4000000000_u64}}]})
}

fn setup(root: &Path, port: u16) -> ProviderConnection {
    let selected = ProviderConnection {
        id: Uuid::new_v4(),
        generation: Uuid::new_v4(),
        route: ProviderRoute::LocalServer {
            port,
            model: MODEL.into(),
        },
    };
    ProviderStore::open(&root.join(CATALOG))
        .unwrap()
        .save(&selected, None)
        .unwrap();
    selected
}

fn input(selected: &ProviderConnection) -> Input {
    Input {
        version: 1,
        connection_id: selected.id,
        generation: selected.generation,
    }
}

fn listener() -> (TcpListener, u16) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

fn take_peer(listener: &TcpListener) -> PeerSocket {
    let deadline = WallTime::now() + Duration::from_secs(5);
    loop {
        match listener.accept() {
            Ok((socket, _)) => {
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                socket
                    .set_write_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                return socket;
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock && WallTime::now() < deadline => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("missing check connection: {error}"),
        }
    }
}

fn exact_get(socket: &mut PeerSocket, path: &str, port: u16) {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        assert!(bytes.len() < 2048);
        let mut value = [0];
        socket.read_exact(&mut value).unwrap();
        bytes.extend(value);
    }
    let lines = String::from_utf8(bytes).unwrap();
    let headers: Vec<_> = lines.lines().collect();
    assert_eq!(headers[0], format!("GET {path} HTTP/1.1"));
    assert!(
        headers
            .iter()
            .any(|line| line.to_ascii_lowercase() == format!("host: 127.0.0.1:{port}"))
    );
    assert!(headers.iter().skip(1).all(|line| {
        let line = line.to_ascii_lowercase();
        line.is_empty() || line.starts_with("host: ") || line == "content-length: 0"
    }));
}

fn respond(socket: &mut PeerSocket, status: &str, payload: &[u8], close: bool) {
    let connection = if close { "close" } else { "keep-alive" };
    write!(socket, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: {connection}\r\n\r\n",
        payload.len()).unwrap();
    socket.write_all(payload).unwrap();
}

fn assert_closed(socket: &mut PeerSocket) {
    assert_eq!(
        socket.read(&mut [0]).unwrap(),
        0,
        "an additional request escaped"
    );
}

async fn inspect_fixture(root: &Path, selection: Input) -> Result<Status> {
    inspect(root.to_owned(), selection, Instant::now() + CHECK_TIME).await
}

#[tokio::test]
async fn the_two_bodyless_gets_on_one_socket_only_report_unverified_owner() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (listener, port) = listener();
    let selected = setup(root, port);
    let initial = fs::read(root.join(CATALOG)).unwrap();
    let peer = thread::spawn(move || {
        let mut socket = take_peer(&listener);
        exact_get(&mut socket, "/props?autoload=false", port);
        respond(
            &mut socket,
            "200 OK",
            &serde_json::to_vec(&props()).unwrap(),
            false,
        );
        exact_get(&mut socket, "/v1/models?autoload=false", port);
        respond(
            &mut socket,
            "200 OK",
            &serde_json::to_vec(&models()).unwrap(),
            false,
        );
        assert_closed(&mut socket);
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    });
    let outcome = inspect_fixture(root, input(&selected)).await;
    peer.join().unwrap();
    assert_eq!(
        outcome,
        Ok(Status::EvidenceMissing {
            reason: Evidence::OwnerUnverified
        })
    );
    assert_eq!(fs::read(root.join(CATALOG)).unwrap(), initial);
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    assert_eq!(
        serde_json::to_value(Reply::new(input(&selected), outcome.unwrap())).unwrap(),
        json!({"version":1,"connectionId":selected.id,"generation":selected.generation,
            "status":"evidence_missing","reason":"owner_unverified"}),
    );
}

#[tokio::test]
async fn missing_catalog_stale_generation_and_other_provider_send_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (listener, port) = listener();
    let unknown = Input {
        version: 1,
        connection_id: Uuid::new_v4(),
        generation: Uuid::new_v4(),
    };
    assert_eq!(
        inspect_fixture(root, unknown).await,
        Err(Status::Unavailable)
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    let selected = setup(root, port);
    let stale = Input {
        generation: Uuid::new_v4(),
        ..input(&selected)
    };
    assert_eq!(inspect_fixture(root, stale).await, Err(Status::Stale));
    let other = ProviderConnection {
        id: Uuid::new_v4(),
        generation: Uuid::new_v4(),
        route: ProviderRoute::CopilotSubscription {
            executable: PathBuf::from("/usr/bin/copilot"),
            model: "synthetic".into(),
        },
    };
    ProviderStore::open(&root.join(CATALOG))
        .unwrap()
        .save(&other, None)
        .unwrap();
    assert_eq!(
        inspect_fixture(root, input(&other)).await,
        Err(Status::Incompatible)
    );
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}

#[tokio::test]
async fn catalog_change_before_second_read_and_physical_replacement_at_return_refuse() {
    for replace in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (listener, port) = listener();
        let selected = setup(root, port);
        let original = selected.clone();
        let path = root.join(CATALOG);
        let peer = thread::spawn(move || {
            let mut socket = take_peer(&listener);
            exact_get(&mut socket, "/props?autoload=false", port);
            if !replace {
                let renewed = ProviderConnection {
                    generation: Uuid::new_v4(),
                    ..original.clone()
                };
                ProviderStore::open(&path)
                    .unwrap()
                    .save(&renewed, Some(original.generation))
                    .unwrap();
            }
            respond(
                &mut socket,
                "200 OK",
                &serde_json::to_vec(&props()).unwrap(),
                false,
            );
            if replace {
                exact_get(&mut socket, "/v1/models?autoload=false", port);
                let new_file = path.with_extension("replaced");
                fs::copy(&path, &new_file).unwrap();
                fs::rename(new_file, path).unwrap();
                respond(
                    &mut socket,
                    "200 OK",
                    &serde_json::to_vec(&models()).unwrap(),
                    false,
                );
            }
            assert_closed(&mut socket);
        });
        let result = inspect_fixture(root, input(&selected)).await;
        peer.join().unwrap();
        assert_eq!(
            result,
            Err(if replace {
                Status::Unavailable
            } else {
                Status::Stale
            })
        );
    }
}

#[tokio::test]
async fn first_response_hold_bad_framing_redirect_or_lost_socket_never_uses_another_connection() {
    let incomplete = Status::EvidenceMissing {
        reason: Evidence::ProfileIncomplete,
    };
    let mut sleeping = props();
    sleeping["is_sleeping"] = json!(true);
    let mut missing = props();
    missing.as_object_mut().unwrap().remove("chat_template");
    let cases = [
        (
            "200 OK",
            serde_json::to_vec(&sleeping).unwrap(),
            false,
            Status::NeedsModel,
        ),
        (
            "200 OK",
            serde_json::to_vec(&missing).unwrap(),
            false,
            incomplete,
        ),
        (
            "200 OK",
            br#"{"build_info":"b12648-44d50873b","duplicate":{"x":1,"x":2}}"#.to_vec(),
            false,
            Status::Unavailable,
        ),
        (
            "200 OK",
            vec![b'x'; 512 * 1024 + 1],
            false,
            Status::Unavailable,
        ),
        ("302 Found", Vec::new(), false, Status::Unavailable),
        (
            "200 OK",
            serde_json::to_vec(&props()).unwrap(),
            true,
            Status::Unavailable,
        ),
    ];
    for (status, body, close, expected) in cases {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (listener, port) = listener();
        let selected = setup(root, port);
        let peer = thread::spawn(move || {
            let mut socket = take_peer(&listener);
            exact_get(&mut socket, "/props?autoload=false", port);
            if body.len() > 512 * 1024 {
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                )
                .unwrap();
                // The reader can close once the final chunk passes the exact cap.
                if let Err(error) = socket.write_all(&body) {
                    assert!(matches!(
                        error.kind(),
                        ErrorKind::BrokenPipe | ErrorKind::ConnectionReset
                    ));
                }
            } else {
                respond(&mut socket, status, &body, close);
                if !close {
                    assert_closed(&mut socket);
                }
            }
            assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
        });
        let result = inspect_fixture(root, input(&selected)).await;
        peer.join().unwrap();
        assert_eq!(result, Err(expected));
    }
}

#[tokio::test]
async fn legacy_catalog_requires_reconnection_without_opening_a_socket() {
    let directory = tempfile::tempdir().unwrap();
    let (listener, port) = listener();
    let selected = setup(directory.path(), port);
    let path = directory.path().join(CATALOG);
    Connection::open(&path)
        .unwrap()
        .execute_batch("DROP TABLE used_generations; PRAGMA user_version=1;")
        .unwrap();
    let before = fs::read(&path).unwrap();
    assert_eq!(
        inspect_fixture(directory.path(), input(&selected)).await,
        Err(Status::Unavailable)
    );
    assert_eq!(fs::read(path).unwrap(), before);
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}

#[tokio::test]
async fn truncated_properties_and_oversized_inventory_are_never_model_evidence() {
    for truncated in [true, false] {
        let directory = tempfile::tempdir().unwrap();
        let (listener, port) = listener();
        let selected = setup(directory.path(), port);
        let peer = thread::spawn(move || {
            let mut socket = take_peer(&listener);
            exact_get(&mut socket, "/props?autoload=false", port);
            let properties = serde_json::to_vec(&props()).unwrap();
            if truncated {
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                    properties.len() + 1
                )
                .unwrap();
                socket.write_all(&properties).unwrap();
                socket.shutdown(std::net::Shutdown::Write).unwrap();
            } else {
                respond(&mut socket, "200 OK", &properties, false);
                exact_get(&mut socket, "/v1/models?autoload=false", port);
                // Everything except the length is a valid response.
                let mut inventory = serde_json::to_vec(&models()).unwrap();
                inventory.resize(64 * 1024 + 1, b' ');
                respond(&mut socket, "200 OK", &inventory, false);
            }
            assert_closed(&mut socket);
            assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
        });
        let result = inspect_fixture(directory.path(), input(&selected)).await;
        peer.join().unwrap();
        assert_eq!(result, Err(Status::Unavailable));
    }
}

#[tokio::test(flavor = "current_thread")]
async fn dropping_a_pending_check_closes_its_only_socket_without_another_executor_turn() {
    let directory = tempfile::tempdir().unwrap();
    let (listener, port) = listener();
    let selected = setup(directory.path(), port);
    let (sent, received) = tokio::sync::oneshot::channel();
    let peer = thread::spawn(move || {
        let mut socket = take_peer(&listener);
        exact_get(&mut socket, "/props?autoload=false", port);
        sent.send(()).unwrap();
        assert_closed(&mut socket);
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    });
    let mut pending = Box::pin(inspect_fixture(directory.path(), input(&selected)));
    tokio::select! {
        result = &mut pending => panic!("the silent peer cannot complete the check: {result:?}"),
        signal = tokio::time::timeout(CHECK_TIME, received) => signal.unwrap().unwrap(),
    }
    drop(pending);
    // Deliberately block this thread. An abort that only schedules the HTTP
    // driver for later disposal cannot satisfy the peer.
    peer.join().unwrap();
}

#[tokio::test]
async fn a_silent_properties_peer_is_released_at_the_first_read_deadline() {
    let directory = tempfile::tempdir().unwrap();
    let (listener, port) = listener();
    let selected = setup(directory.path(), port);
    let peer = thread::spawn(move || {
        let mut socket = take_peer(&listener);
        exact_get(&mut socket, "/props?autoload=false", port);
        socket
            .set_read_timeout(Some(READ_TIME + Duration::from_secs(3)))
            .unwrap();
        assert_closed(&mut socket);
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    });
    let result = inspect_fixture(directory.path(), input(&selected)).await;
    peer.join().unwrap();
    assert_eq!(result, Err(Status::Unavailable));
}

#[test]
fn typed_reports_do_not_infer_readiness_from_similarity() {
    assert_eq!(profile::properties(&props(), MODEL), Ok(()));
    for (key, value, status) in [
        ("role", json!("router"), Status::Incompatible),
        ("build_info", json!("another build"), Status::Incompatible),
        ("model_alias", json!("different"), Status::NeedsModel),
        ("endpoint_props", json!(true), Status::Incompatible),
        ("total_slots", json!(2), Status::Incompatible),
        ("is_sleeping", json!("false"), Status::Unavailable),
        (
            "default_generation_settings",
            json!({"n_ctx":2048,"params":{}}),
            Status::Incompatible,
        ),
    ] {
        let mut value_set = props();
        value_set[key] = value;
        assert_eq!(profile::properties(&value_set, MODEL), Err(status));
    }
    for value in [
        json!({"object":"list","data":[]}),
        json!({"object":"list","data":[models()["data"][0], models()["data"][0]]}),
        json!({"object":"list","data":[{"id":"other","object":"model","owned_by":"llamacpp"}]}),
    ] {
        assert_eq!(profile::inventory(&value, MODEL), Err(Status::Incompatible));
    }
    assert!(unique_json::decode(br#"{"a":[true,null,0,1.0,{"b":"value"}]}"#).is_ok());
    assert_eq!(
        unique_json::decode(br#"{"a":[{"a":1,"\u0061":2}]}"#),
        Err(Status::Unavailable),
    );
}

const COMMAND_FIXTURE: &str = "KAREERO_TEST_SAVED_MODEL_COMMAND";

#[test]
fn ordinary_command_accepts_only_the_bundled_main_row() {
    use std::process::{Command, Stdio};
    let directory = tempfile::tempdir().unwrap();
    let isolated = directory.path();
    let test =
        module_path!().split_once("::").unwrap().1.to_owned() + "::saved_model_command_fixture";
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", &test])
        .env(COMMAND_FIXTURE, isolated)
        .env("HOME", isolated)
        .env("XDG_CONFIG_HOME", isolated.join("config"))
        .env("XDG_DATA_HOME", isolated.join("data"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let limit = WallTime::now() + Duration::from_secs(20);
    while child.try_wait().unwrap().is_none() {
        if WallTime::now() >= limit {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("saved model command fixture did not retire");
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(child.wait().unwrap().success());
    assert_eq!(
        fs::read(isolated.join("checked-command")).unwrap(),
        b"complete\n"
    );
}

#[test]
#[ignore = "spawned only in the isolated saved model command control"]
fn saved_model_command_fixture() {
    use tauri::{
        Manager, WebviewUrl, WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };
    let isolated = PathBuf::from(std::env::var_os(COMMAND_FIXTURE).expect("isolated command root"));
    let root = isolated.join("data/com.ejupilabs.kareero");
    fs::create_dir_all(&root).unwrap();
    let (listener, port) = listener();
    let selected = setup(&root, port);
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![
            crate::provider_connection_actions::check_saved_local_model,
        ])
        .build(tauri::generate_context!())
        .unwrap();
    assert_eq!(app.path().app_local_data_dir().unwrap(), root);
    let main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .data_directory(isolated.join("main-webview"))
        .build()
        .unwrap();
    let other = WebviewWindowBuilder::new(&app, "other", WebviewUrl::App("index.html".into()))
        .data_directory(isolated.join("other-webview"))
        .build()
        .unwrap();
    let request = |body| InvokeRequest {
        cmd: "check_saved_local_model".into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "tauri://localhost".parse().unwrap(),
        body: InvokeBody::Json(body),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.into(),
    };
    let body =
        json!({"input": {"version":1,"connectionId":selected.id,"generation":selected.generation}});
    assert!(get_ipc_response(&other, request(body.clone())).is_err());
    let positional = json!({"input": [1, selected.id, selected.generation]});
    assert!(get_ipc_response(&main, request(positional)).is_err());
    let mut malformed = body.clone();
    malformed["input"]["port"] = json!(port);
    assert!(get_ipc_response(&main, request(malformed)).is_err());
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    let peer = thread::spawn(move || {
        let mut socket = take_peer(&listener);
        exact_get(&mut socket, "/props?autoload=false", port);
        respond(
            &mut socket,
            "200 OK",
            &serde_json::to_vec(&props()).unwrap(),
            false,
        );
        exact_get(&mut socket, "/v1/models?autoload=false", port);
        respond(
            &mut socket,
            "200 OK",
            &serde_json::to_vec(&models()).unwrap(),
            false,
        );
        assert_closed(&mut socket);
    });
    let answer = get_ipc_response(&main, request(body))
        .unwrap()
        .deserialize::<Value>()
        .unwrap();
    peer.join().unwrap();
    assert_eq!(
        answer,
        json!({"version":1,"connectionId":selected.id,"generation":selected.generation,
        "status":"evidence_missing","reason":"owner_unverified"})
    );
    fs::write(isolated.join("checked-command"), b"complete\n").unwrap();
}
