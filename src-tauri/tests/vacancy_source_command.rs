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
fn admitted_trial_keeps_the_main_event_loop_running_until_worker_release() {
    use std::{sync::mpsc::sync_channel, thread, time::Duration};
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
        started_tx.send(thread::current().id()).unwrap();
        release_rx.recv().unwrap();
    }));
    let closer = window.clone();
    let supervisor = thread::spawn(move || {
        let worker_thread = started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let turn = turn_rx.recv_timeout(Duration::from_secs(3));
        let local = if cfg!(target_os = "windows") {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        let check = |body| {
            let (reply_tx, reply_rx) = sync_channel(1);
            closer.as_ref().clone().on_message(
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
            reply_rx.recv_timeout(Duration::from_secs(3))
        };
        let busy =
            check(json!({"input":{"mode":"supplied","definition":DEFINITION,"pages":EMPTY}}));
        let oversize = check(
            json!({"input":{"mode":"supplied","definition":DEFINITION,"pages":"x".repeat(65_537)}}),
        );
        release_tx.send(()).unwrap();
        let reply = reply_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        closer.close().unwrap();
        (worker_thread, turn, reply, busy, oversize)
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
            }, Box::new(move |_, _, reply, _, _| { reply_tx.send(reply).unwrap(); }));
            let turn_tx = turn_tx.clone();
            window.run_on_main_thread(move || { turn_tx.send(thread::current().id()).unwrap(); }).unwrap();
        }
    });
    let (worker_thread, turn, reply, busy, oversize) = supervisor.join().unwrap();
    assert_ne!(worker_thread, main_thread);
    assert_eq!(turn.unwrap(), main_thread);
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
