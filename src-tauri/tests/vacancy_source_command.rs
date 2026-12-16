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
const EMPTY: &str = include_str!("../../specs/try-a-vacancy-source/examples/empty-complete.json");

#[test]
fn bundled_vacancy_source_command_accepts_only_the_local_main_caller() {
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
