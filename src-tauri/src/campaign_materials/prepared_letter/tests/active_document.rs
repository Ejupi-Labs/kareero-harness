//! The real application commands receive only the fields available to the
//! renderer. A mock WebView supplies transport, never an applicant or permit.
use super::*;
use crate::campaign_materials_commands;
use std::sync::Arc;
use tauri::{
    Manager, WebviewUrl, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

const VIEW: &str = "read_campaign_letter_file_view";
const REVIEW: &str = "review_campaign_letter_file";
const SAVE: &str = "save_campaign_letter_file";
const CHECK: &str = "check_campaign_letter_file_save";
const FINISH: &str = "finish_campaign_letter_file_save";
const COLD: &str = "KAREERO_CHECK_SAVED_PERSONAL_FILE";

fn main_document<T>(
    root: &Path,
    config: &Path,
    visit: impl FnOnce(&Reviews, &dyn Fn(&str, Value) -> Value) -> T,
) -> T {
    let reviews = Arc::new(Reviews::default());
    let app = mock_builder()
        .manage(reviews.clone())
        .invoke_handler(tauri::generate_handler![
            campaign_materials_commands::review_campaign_material,
            campaign_materials_commands::list_campaign_materials,
            campaign_materials_commands::read_campaign_letter_file_view,
            campaign_materials_commands::retire_campaign_letter_file_review,
            campaign_materials_commands::review_campaign_letter_file,
            campaign_materials_commands::save_campaign_letter_file,
            campaign_materials_commands::check_campaign_letter_file_save,
            campaign_materials_commands::finish_campaign_letter_file_save,
        ])
        .build(tauri::generate_context!())
        .unwrap();
    assert_eq!(app.path().app_local_data_dir().unwrap(), root);
    assert_eq!(app.path().app_config_dir().unwrap(), config);
    let main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .data_directory(root.parent().unwrap().join("synthetic-webview-data"))
        .build()
        .unwrap();
    visit(&reviews, &|cmd, body| {
        get_ipc_response(
            &main,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .unwrap_or_else(|_| panic!("rejected personal letter command {cmd}"))
        .deserialize::<Value>()
        .unwrap()
    })
}

pub(super) fn check_choice(root: &Path, config: &Path, request: &Request, expected: &Expected) {
    main_document(root, config, |_, invoke| {
        assert_eq!(
            invoke(
                "review_campaign_material",
                json!({"input":{
                    "action":"check_local_letter","request":request
                }})
            ),
            json!(expected)
        );
    });
}

pub(super) fn look_for_preparation(
    root: &Path,
    config: &Path,
    request: &Request,
    intent: &Intent,
    expected: Option<&Value>,
) {
    main_document(root, config, |_, invoke| {
        let reply = invoke(
            "review_campaign_material",
            json!({"input":{
                "action":"recover_local_letter","request":request,"intent":intent
            }}),
        );
        let expected = match expected {
            Some(review) => json!({"status":"found", "review": review}),
            None => json!({"status":"absent"}),
        };
        assert_eq!(reply, expected);
    });
}

pub(super) fn recover_original(
    root: &Path,
    config: &Path,
    request: &Request,
    intent: &Intent,
    snapshot: &Value,
) {
    main_document(root, config, |_, invoke| {
        assert_eq!(
            invoke(
                "review_campaign_material",
                json!({"input":{
                    "action":"prepare_local_letter","request":request,"intent":intent
                }})
            ),
            *snapshot
        );
        let exact = invoke(
            "list_campaign_materials",
            json!({"input":{
                "goalId":request.selection.goal_id,"operationId":request.operation_id,"before":null
            }}),
        );
        assert_eq!(exact["reviews"][0]["localLetter"], snapshot["localLetter"]);
        assert_eq!(exact["reviews"][0]["operation"], snapshot["operation"]);
        assert!(!exact.to_string().contains("directionEvidence"));
    });
}

pub(super) fn claim_once(
    applicant: &owner::Fixture,
    selected: &file::ReviewInput,
    reviewed: &Value,
    request: Uuid,
    retained: &Value,
) -> Value {
    let root = &applicant.root;
    let input =
        json!({"review":selected,"requestId":request,"reviewDigest":reviewed["reviewDigest"]});
    let prior = material_and_document_bytes(root);
    let saved = main_document(root, &applicant.config, |reviews, invoke| {
        let show = |generation: &Value, review: Uuid| {
            invoke(
                REVIEW,
                json!({
                    "input":selected,"viewGeneration":generation,"reviewId":review
                }),
            )
        };
        let view = invoke(VIEW, json!({}));
        assert!(view.is_string());
        let shown = show(&view, Uuid::new_v4());
        assert_eq!(shown["canSave"], true);
        assert_eq!(shown["file"], *reviewed);
        let stale = shown["presentation"].clone();
        assert!(stale.is_string());
        reviews.letter_files.page_replaced();
        let held = invoke(SAVE, json!({"input":input,"presentation":stale}));
        assert_eq!(held["status"], "held");
        let next = invoke(VIEW, json!({}));
        assert_ne!(view, next);
        assert_eq!(show(&view, Uuid::new_v4())["canSave"], false);
        let retired = Uuid::new_v4();
        invoke(
            "retire_campaign_letter_file_review",
            json!({"reviewId":retired}),
        );
        assert_eq!(show(&next, retired)["canSave"], false);
        let fresh = show(&next, Uuid::new_v4());
        assert_eq!(fresh["file"], *reviewed);
        assert_eq!(fresh["canSave"], true);
        assert_ne!(fresh["presentation"], stale);
        assert!(material_and_document_bytes(root) == prior);
        let saved = invoke(
            SAVE,
            json!({"input":input,"presentation":fresh["presentation"]}),
        );
        assert_eq!(saved["status"], "saved");
        reviews.letter_files.page_replaced();
        assert_eq!(invoke(CHECK, json!({"input":input})), saved);
        assert_eq!(invoke(FINISH, json!({"input":input})), saved);
        saved
    });
    cold_check(&input, &saved, retained);
    saved
}

fn cold_check(input: &Value, saved: &Value, retained: &Value) {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            COLD_TEST,
            "--nocapture",
            "--test-threads=1",
        ])
        .env(COLD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    let payload =
        serde_json::to_vec(&json!({"input":input,"saved":saved,"retained":retained})).unwrap();
    pipe.write_all(&payload).unwrap();
    drop(pipe);
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed; 0 failed"));
    assert_eq!(
        String::from_utf8_lossy(&result.stderr)
            .lines()
            .filter(|line| *line == "PERSONAL_FILE_COLD_CHECKED")
            .count(),
        1
    );
}

const COLD_TEST: &str = "campaign_materials::prepared_letter::tests::active_document::a_fresh_document_checks_only_the_existing_personal_file";

#[test]
#[ignore = "launched with the current isolated owner and an exact file request"]
fn a_fresh_document_checks_only_the_existing_personal_file() {
    use std::io::Read;
    assert_eq!(std::env::var(COLD).as_deref(), Ok("1"));
    let (root, config) = owner::isolated_location().expect("isolated applicant");
    let payload: Value =
        serde_json::from_reader(std::io::stdin().lock().take(2 * 1024 * 1024)).unwrap();
    let before = material_and_document_bytes(&root);
    main_document(&root, &config, |_, invoke| {
        let retained = &payload["retained"];
        let original = invoke(
            "review_campaign_material",
            json!({"input": retained["input"]}),
        );
        assert_eq!(original, retained["expected"]);
        let result = invoke(CHECK, json!({"input":payload["input"]}));
        assert_eq!(result, payload["saved"]);
        assert_eq!(result["status"], "saved");
    });
    assert!(material_and_document_bytes(&root) == before);
    eprintln!("PERSONAL_FILE_COLD_CHECKED");
}
