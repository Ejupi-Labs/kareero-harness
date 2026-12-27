#[cfg(unix)]
#[path = "../src/sqlite_header.rs"]
mod sqlite_header;
#[cfg_attr(unix, path = "../src/store_file_unix.rs")]
#[cfg_attr(not(unix), path = "../src/store_file.rs")]
mod store_file;

#[path = "../src/vacancy_source_trial.rs"]
mod vacancy_source_trial;

use serde_json::{Value, json};
use tauri::{
    WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

const DEFINITION: &str =
    include_str!("../../specs/try-a-vacancy-source/examples/maintenance-definition.json");
static COMMAND_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());
const EMPTY: &str = include_str!("../../specs/try-a-vacancy-source/examples/empty-complete.json");

#[test]
fn bundled_vacancy_source_command_accepts_only_the_local_main_caller() {
    let _test = COMMAND_TEST.lock().unwrap();
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![
            vacancy_source_trial::preview_vacancy_source
        ])
        .build(tauri::generate_context!())
        .unwrap();
    let window = |label| {
        WebviewWindowBuilder::new(&app, label, WebviewUrl::App("index.html".into()))
            .build()
            .unwrap()
    };
    let main = window("main");
    let other = window("other");
    let invoke = |window: &WebviewWindow<MockRuntime>, url: &str, body| {
        get_ipc_response(
            window,
            InvokeRequest {
                cmd: "preview_vacancy_source".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: url.parse().unwrap(),
                body,
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    let local = if cfg!(target_os = "windows") {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    let definition = serde_json::from_str::<Value>(DEFINITION).unwrap();
    let request = json!({"input": {"mode": "supplied", "definition": DEFINITION, "pages": EMPTY}});
    let expected =
        vacancy_source_trial::dispatch("main", &InvokeBody::Json(request.clone())).unwrap();
    assert_eq!(
        invoke(&main, local, InvokeBody::Json(request.clone())).unwrap(),
        expected
    );
    assert_eq!(
        invoke(&main, local, InvokeBody::Json(request.clone())).unwrap(),
        json!({
            "mode": "supplied",
            "state": "preview",
            "definition": definition,
            "coverage": "complete",
            "counts": {"checkedPages":1,"openings":0,"repeats":0,"conflicts":0,"closed":0},
            "openings": []
        })
    );
    assert_eq!(
        invoke(
            &main,
            local,
            InvokeBody::Json(
                json!({"input":{"mode":"create","name":"Synthetic source","pages":EMPTY},"extra":true})
            )
        ),
        Err(json!("invalid_source_trial_request"))
    );
    assert!(invoke(&main, local, InvokeBody::Raw(vec![1, 2, 3])).is_err());
    assert!(invoke(&other, local, InvokeBody::Json(request.clone())).is_err());
    assert!(invoke(&main, "https://example.test/", InvokeBody::Json(request)).is_err());
}

#[test]
fn saved_source_library_command_has_a_closed_local_main_envelope() {
    let _test = COMMAND_TEST.lock().unwrap();
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![
            vacancy_source_trial::library::visit_saved_vacancy_sources
        ])
        .build(tauri::generate_context!())
        .unwrap();
    let window = |label| {
        WebviewWindowBuilder::new(&app, label, WebviewUrl::App("index.html".into()))
            .build()
            .unwrap()
    };
    let main = window("main");
    let other = window("other");
    let invoke = |window: &WebviewWindow<MockRuntime>, url: &str, body| {
        get_ipc_response(
            window,
            InvokeRequest {
                cmd: "visit_saved_vacancy_sources".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: url.parse().unwrap(),
                body,
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    let local = if cfg!(target_os = "windows") {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    let list = || InvokeBody::Json(json!({"input":{"operation":"list"}}));
    assert!(invoke(&other, local, list()).is_err());
    assert!(invoke(&main, "https://example.test/", list()).is_err());
    for body in [
        InvokeBody::Json(json!({"input":{"operation":"list","extra":null}})),
        InvokeBody::Json(json!({"input":{"operation":"list"},"extra":null})),
        InvokeBody::Json(json!({"input":[{"operation":"list"}]})),
        InvokeBody::Raw(vec![1, 2, 3]),
    ] {
        assert_eq!(
            invoke(&main, local, body).unwrap(),
            json!({"state":"invalid"})
        );
    }
}

#[test]
fn admitted_trial_keeps_the_main_event_loop_running_until_worker_release() {
    use std::{
        sync::mpsc::{SyncSender, sync_channel},
        thread,
        time::Duration,
    };

    struct CloseTrial {
        window: WebviewWindow<MockRuntime>,
        release: SyncSender<()>,
    }

    impl Drop for CloseTrial {
        fn drop(&mut self) {
            // Every exit, including a failed observation, unblocks the worker
            // and terminates the mock event loop before the test asserts.
            let _ = self.release.try_send(());
            let _ = self.window.close();
        }
    }

    let _test = COMMAND_TEST.lock().unwrap();
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![
            vacancy_source_trial::preview_vacancy_source
        ])
        .build(tauri::generate_context!())
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .build()
        .unwrap();
    let main_thread = thread::current().id();
    let (started_tx, started_rx) = sync_channel(1);
    let (release_tx, release_rx) = sync_channel(1);
    let (turn_tx, turn_rx) = sync_channel(1);
    let (reply_tx, reply_rx) = sync_channel(1);
    *vacancy_source_trial::TRIAL_WORK_BARRIER.lock().unwrap() = Some(Box::new(move || {
        started_tx.try_send(thread::current().id()).unwrap();
        release_rx.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    let cleanup = CloseTrial {
        window: window.clone(),
        release: release_tx,
    };
    let supervisor = thread::spawn(move || {
        let worker_thread = started_rx
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| "worker did not enter interpretation")?;
        // Request the turn only after the actual interpretation barrier has
        // been reached. A turn queued earlier could predate pending work.
        cleanup
            .window
            .run_on_main_thread(move || {
                let _ = turn_tx.try_send(thread::current().id());
            })
            .map_err(|_| "could not schedule a main event-loop turn")?;
        let turn = turn_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "main event loop did not turn during held interpretation")?;
        let local = if cfg!(target_os = "windows") {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        let check = |body| {
            let (reply_tx, reply_rx) = sync_channel(1);
            cleanup.window.as_ref().clone().on_message(
                InvokeRequest {
                    cmd: "preview_vacancy_source".into(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    url: local.parse().unwrap(),
                    body: InvokeBody::Json(body),
                    headers: Default::default(),
                    invoke_key: INVOKE_KEY.into(),
                },
                Box::new(move |_, _, reply, _, _| {
                    let _ = reply_tx.send(reply);
                }),
            );
            reply_rx.recv_timeout(Duration::from_secs(5))
        };
        let busy =
            check(json!({"input":{"mode":"supplied","definition":DEFINITION,"pages":EMPTY}}));
        let oversize = check(
            json!({"input":{"mode":"supplied","definition":DEFINITION,"pages":"x".repeat(65_537)}}),
        );
        cleanup
            .release
            .try_send(())
            .map_err(|_| "could not release interpretation")?;
        let reply = reply_rx
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| "released worker did not answer")?;
        Ok::<_, &'static str>((worker_thread, turn, reply, busy, oversize))
    });
    let local = if cfg!(target_os = "windows") {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    app.run(move |_app, event| {
        if let tauri::RunEvent::Ready = event {
            let reply_tx = reply_tx.clone();
            window.as_ref().clone().on_message(InvokeRequest {
                cmd: "preview_vacancy_source".into(), callback: CallbackFn(0), error: CallbackFn(1),
                url: local.parse().unwrap(), body: InvokeBody::Json(json!({"input":{"mode":"create","name":"Worker responsiveness probe","pages":EMPTY}})),
                headers: Default::default(), invoke_key: INVOKE_KEY.into(),
            }, Box::new(move |_, _, reply, _, _| { let _ = reply_tx.send(reply); }));
        }
    });
    let (worker_thread, turn, reply, busy, oversize) = supervisor.join().unwrap().unwrap();
    assert_ne!(worker_thread, main_thread);
    assert_eq!(turn, main_thread);
    assert!(matches!(reply, tauri::ipc::InvokeResponse::Ok(_)));
    assert!(matches!(busy.unwrap(), tauri::ipc::InvokeResponse::Err(_)));
    let tauri::ipc::InvokeResponse::Ok(oversize) = oversize.unwrap() else {
        panic!("expected bounded diagnostic");
    };
    assert_eq!(
        oversize.deserialize::<Value>().unwrap()["diagnostic"]["reason"],
        "pages_too_large"
    );
}

#[test]
fn interrupted_worker_releases_the_single_trial_slot() {
    let _test = COMMAND_TEST.lock().unwrap();
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![
            vacancy_source_trial::preview_vacancy_source
        ])
        .build(tauri::generate_context!())
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .build()
        .unwrap();
    let local = if cfg!(target_os = "windows") {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    let check = |body| {
        get_ipc_response(
            &window,
            InvokeRequest {
                cmd: "preview_vacancy_source".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: local.parse().unwrap(),
                body: InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
    };
    *vacancy_source_trial::TRIAL_WORK_BARRIER.lock().unwrap() =
        Some(Box::new(|| panic!("interrupted source trial worker")));
    assert!(
        check(
            json!({"input":{"mode":"create","name":"Worker responsiveness probe","pages":EMPTY}})
        )
        .is_err()
    );
    let recovered =
        check(json!({"input":{"mode":"supplied","definition":DEFINITION,"pages":EMPTY}}))
            .unwrap()
            .deserialize::<Value>()
            .unwrap();
    assert_eq!(recovered["coverage"], "complete");
}
