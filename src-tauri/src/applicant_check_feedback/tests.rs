use super::*;
use serde_json::{Value, json};

const OUTCOMES: [(&str, &str); 2] = [
    (
        "current",
        "Enrollment confirmed. This applicant is still selected.",
    ),
    (
        "historical",
        "Enrollment confirmed. Your current applicant has not changed.",
    ),
];

fn body(outcome: &str) -> InvokeBody {
    InvokeBody::Json(json!({"input": {"outcome": outcome}}))
}

fn invalid_bodies() -> [InvokeBody; 14] {
    [
        InvokeBody::Raw(vec![]),
        InvokeBody::Json(Value::Null),
        InvokeBody::Json(json!({})),
        InvokeBody::Json(json!({"outcome": "current"})),
        InvokeBody::Json(json!({"input": {"outcome": "current"}, "window": "main"})),
        InvokeBody::Json(json!({"input": null})),
        InvokeBody::Json(json!({"input": {}})),
        InvokeBody::Json(json!({"input": ["current"]})),
        InvokeBody::Json(json!({"input": {"outcome": null}})),
        InvokeBody::Json(json!({"input": {"outcome": 0}})),
        InvokeBody::Json(json!({"input": {"outcome": {"current": null}}})),
        InvokeBody::Json(json!({"input": {"outcome": "current", "text": "Arbitrary message."}})),
        InvokeBody::Json(json!({"input": {"outcome": "historical", "reference": "synthetic"}})),
        body("moved"),
    ]
}

#[test]
fn the_two_fixed_outcomes_match_the_renderer_vocabulary() {
    let renderer = include_str!("../../../src/career-profile.ts");
    for (outcome, text) in OUTCOMES {
        assert_eq!(outcome_message(&body(outcome)), Ok(text));
        assert!(renderer.contains(&format!("{outcome}: '{text}'")));
    }
    for bad in invalid_bodies() {
        assert!(outcome_message(&bad).is_err());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn only_the_bundled_main_webview_can_present_the_fixed_outcomes() {
    use tauri::{
        WebviewUrl, WebviewWindowBuilder,
        ipc::CallbackFn,
        test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![announce_applicant_check_outcome])
        .build(tauri::generate_context!())
        .unwrap();
    let build = |label| {
        WebviewWindowBuilder::new(&app, label, WebviewUrl::App("index.html".into()))
            .build()
            .unwrap()
    };
    let main = build("main");
    let other = build("other");
    let call = |owner: &WebviewWindow<MockRuntime>, url: &str, body| {
        get_ipc_response(
            owner,
            InvokeRequest {
                cmd: "announce_applicant_check_outcome".into(),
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
    let local = "tauri://localhost";
    for (outcome, _) in OUTCOMES {
        // The mock has no GTK presenter. The local main command is reachable.
        assert_eq!(call(&main, local, body(outcome)).unwrap(), "unsupported");
        assert!(call(&other, local, body(outcome)).is_err());
        assert!(call(&main, "https://example.invalid", body(outcome)).is_err());
    }
    for bad in invalid_bodies() {
        assert!(call(&main, local, bad).is_err());
    }
}
