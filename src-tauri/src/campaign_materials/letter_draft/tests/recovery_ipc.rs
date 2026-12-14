use super::*;
use crate::campaign_materials_commands;
use serde_json::Value;
use std::{env, process::Command};
use tauri::{
    Manager, WebviewUrl, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

const STAGE: &str = "KAREERO_LETTER_RECOVERY_TEST_STAGE";
const PAGE: &str = "read_campaign_letter_draft_saves";
const CHECK: &str = "check_campaign_letter_draft_save";
const CONTINUE: &str = "continue_campaign_letter_draft_save";
const SAVE: &str = "save_campaign_letter_draft";

#[test]
fn cold_draft_check_pages_to_the_exact_interrupted_request_and_continues_only_under_current_proof()
{
    let Ok(stage) = env::var(STAGE) else {
        let name = concat!(
            module_path!(),
            "::cold_draft_check_pages_to_the_exact_interrupted_request_and_continues_only_under_current_proof"
        );
        let (_, name) = name.split_once("::").unwrap();
        for route in ["campaign", "panta"] {
            let profile = tempfile::tempdir().unwrap();
            for (stage, expected) in [
                ("interrupt", 42),
                ("later", 0),
                ("recover", 0),
                ("reopen", 0),
            ] {
                let output = Command::new(env::current_exe().unwrap())
                    .args(["--exact", name, "--nocapture"])
                    .env(STAGE, stage)
                    .env("KAREERO_LETTER_RECOVERY_TEST_ROUTE", route)
                    .env("XDG_DATA_HOME", profile.path())
                    .output()
                    .unwrap();
                println!(
                    "{route} {stage}: {}",
                    String::from_utf8_lossy(&output.stdout)
                );
                assert_eq!(
                    output.status.code(),
                    Some(expected),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                if expected == 0 {
                    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
                }
            }
        }
        return;
    };
    let panta = env::var("KAREERO_LETTER_RECOVERY_TEST_ROUTE").unwrap() == "panta";
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![
            campaign_materials_commands::save_campaign_letter_draft,
            campaign_materials_commands::read_campaign_letter_draft_saves,
            campaign_materials_commands::check_campaign_letter_draft_save,
            campaign_materials_commands::continue_campaign_letter_draft_save,
        ])
        .build(tauri::generate_context!())
        .unwrap();
    let root = app.path().app_local_data_dir().unwrap();
    let record = root.parent().unwrap().join("interrupted-request.json");
    if stage == "interrupt" {
        let fixture = tauri::async_runtime::block_on(letter_fixture(&root, panta));
        let input = request(
            anchor(&fixture, fixture.originals[0].0.clone()),
            None,
            wording("Exact opening.", "My reason.", ""),
        );
        fs::write(&record, serde_json::to_vec(&input).unwrap()).unwrap();
        let request_id = input.request_id;
        let _ = save_with_admission(&root, input, || {
            println!(
                "draft recovery interrupted after admission request={request_id} pid={}",
                std::process::id()
            );
            std::process::exit(42);
        });
        panic!("request did not reach committed admission");
    }
    let input: SaveInput = serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
    let exact = json!({ "goal": input.anchor.selection.goal_id, "original": input.anchor.original,
        "requestId": input.request_id, "expectedParent": input.expected_parent, "wording": input.wording });
    let webview_data = root.parent().unwrap().join("webview-data");
    let main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .data_directory(webview_data.clone())
        .build()
        .unwrap();
    let other = WebviewWindowBuilder::new(&app, "other", WebviewUrl::App("index.html".into()))
        .data_directory(webview_data)
        .build()
        .unwrap();
    let invoke = |window: &tauri::WebviewWindow<tauri::test::MockRuntime>,
                  url: &str,
                  cmd: &str,
                  body: Value| {
        get_ipc_response(
            window,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: url.parse().unwrap(),
                body: InvokeBody::Json(json!({ "input": body })),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    let call = |cmd: &str, body| invoke(&main, "tauri://localhost", cmd, body);
    println!(
        "draft recovery {stage} request={} pid={}",
        input.request_id,
        std::process::id()
    );
    let check = || call(CHECK, exact.clone()).unwrap();
    let resume = || call(CONTINUE, exact.clone()).unwrap();
    if stage == "later" {
        for _ in 0..10 {
            let later = request(input.anchor.clone(), None, Wording::default());
            assert_eq!(
                call(SAVE, serde_json::to_value(later).unwrap()).unwrap()["outcome"]["status"],
                "retired"
            );
        }
        assert_eq!(counts(&root), (11, 0));
        return;
    }
    if stage == "reopen" {
        let frozen = store_bytes(&root);
        let observed = check();
        assert_eq!(resume(), observed);
        assert_eq!(
            observed["result"]["save"]["outcome"]["status"],
            if panta { "pending" } else { "saved" }
        );
        assert_eq!(observed["result"]["canContinue"], false);
        assert_eq!(counts(&root), (if panta { 12 } else { 11 }, 1));
        assert_eq!(store_bytes(&root), frozen);
        return;
    }
    assert_eq!(stage, "recover");
    let page = |before: Value| {
        call(PAGE, json!({ "goal": input.anchor.selection.goal_id, "original": input.anchor.original, "before": before })).unwrap()
    };
    let frozen = store_bytes(&root);
    for (command, payload) in [
        (
            PAGE,
            json!({ "goal": input.anchor.selection.goal_id, "original": input.anchor.original, "before": null }),
        ),
        (CHECK, exact.clone()),
        (CONTINUE, exact.clone()),
    ] {
        assert!(invoke(&other, "tauri://localhost", command, payload.clone()).is_err());
        assert!(invoke(&main, "https://example.invalid", command, payload).is_err());
    }
    let first = page(Value::Null);
    assert_eq!(first["saves"].as_array().unwrap().len(), 10);
    assert!(
        first["saves"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["outcome"]["status"] == "retired")
    );
    let earlier = page(first["nextBefore"].clone());
    assert_eq!(earlier["saves"].as_array().unwrap().len(), 1);
    let original = &earlier["saves"][0];
    assert_eq!(original["outcome"]["status"], "pending");
    assert_eq!(original["requestId"], exact["requestId"]);
    assert_eq!(original["intended"], exact["wording"]);
    assert!(earlier["nextBefore"].is_null());
    let mut crossed = exact.clone();
    crossed["goal"] = json!(Uuid::new_v4());
    assert!(call(CHECK, crossed).is_err());
    let mut changed = exact.clone();
    changed["wording"]["opening"] = json!("Another intent.");
    assert!(call(CONTINUE, changed).is_err());
    let mut absent = exact.clone();
    absent["requestId"] = json!(Uuid::new_v4());
    assert_eq!(
        call(CHECK, absent).unwrap()["result"]["status"],
        "unobserved"
    );
    assert_eq!(check()["result"]["canContinue"], true);
    assert_eq!(store_bytes(&root), frozen);
    // Loss at Check and loss between a positive Check and deliberate append.
    let source = root.join("goal-vacancies.sqlite3");
    let held = root.join("held-vacancies.sqlite3");
    fs::rename(&source, &held).unwrap();
    let lost = store_bytes(&root);
    assert_eq!(resume()["result"]["canContinue"], false);
    assert_eq!(check()["result"]["save"], *original);
    assert_eq!(check()["result"]["canContinue"], false);
    assert_eq!(counts(&root), (11, 0));
    assert_eq!(store_bytes(&root), lost);
    fs::rename(&held, &source).unwrap();
    assert_eq!(check()["result"]["canContinue"], true);
    if panta {
        let later = request(
            input.anchor.clone(),
            None,
            wording("A competing revision.", "", ""),
        );
        assert_eq!(
            call(SAVE, serde_json::to_value(later).unwrap()).unwrap()["outcome"]["status"],
            "saved"
        );
        let advanced = store_bytes(&root);
        assert_eq!(resume()["result"]["save"], *original);
        assert_eq!(check()["result"]["canContinue"], false);
        assert_eq!(counts(&root), (12, 1));
        assert_eq!(store_bytes(&root), advanced);
    } else {
        let completed = resume();
        assert_eq!(completed["result"]["save"]["requestId"], exact["requestId"]);
        assert_eq!(
            completed["result"]["save"]["outcome"]["revision"]["ordinal"],
            1
        );
        assert_eq!(
            completed["result"]["save"]["outcome"]["revision"]["wording"],
            exact["wording"]
        );
        let saved = store_bytes(&root);
        assert_eq!(resume(), completed);
        assert_eq!(check(), completed);
        assert_eq!(counts(&root), (11, 1));
        assert_eq!(store_bytes(&root), saved);
    }
}

#[test]
fn competing_deliberate_continuations_and_the_original_save_preserve_one_successor() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let input = request(
        anchor(&fixture, fixture.originals[0].0.clone()),
        None,
        wording("Same requested wording.", "", ""),
    );
    let query = || {
        serde_json::from_value(json!({
        "goal": input.anchor.selection.goal_id, "original": input.anchor.original,
        "requestId": input.request_id, "expectedParent": input.expected_parent, "wording": input.wording,
    })).unwrap()
    };
    let gate = std::sync::Barrier::new(4);
    thread::scope(|scope| {
        let (ready, admitted) = mpsc::sync_channel(0);
        let original_input = input.clone();
        let gate = &gate;
        let original = scope.spawn(move || {
            save_with_admission(root, original_input, || {
                ready.send(()).unwrap();
                gate.wait();
            })
            .unwrap()
        });
        admitted.recv_timeout(Duration::from_secs(8)).unwrap();
        let resume = move || {
            gate.wait();
            recovery::continue_save(root, query()).unwrap()
        };
        let first = scope.spawn(resume);
        let second = scope.spawn(resume);
        gate.wait();
        first.join().unwrap();
        second.join().unwrap();
        let winner = saved(original.join().unwrap());
        let again = serde_json::to_value(recovery::continue_save(root, query()).unwrap()).unwrap();
        assert_eq!(
            again["result"]["save"]["outcome"]["revision"]["id"],
            json!(winner.id)
        );
    });
    assert_eq!(counts(root), (1, 1));
}
