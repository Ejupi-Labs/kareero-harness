use super::*;
use crate::{campaign_materials::Reviews, campaign_materials_commands};
use file::presentation::ActiveView;
use serde_json::Value;
use std::{env, process::Command, sync::Arc};
use tauri::{
    Manager, WebviewUrl, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

const CASE: &str = "KAREERO_PRESENTED_LETTER_CASE";
const ROUTE: &str = "KAREERO_PRESENTED_LETTER_ROUTE";
const CUT: &str = "KAREERO_TEST_EXIT_AFTER_PRESENTED_FILE_CLAIM";
const REVIEW: &str = "review_campaign_letter_file";
const SAVE: &str = "save_campaign_letter_file";
const CONTINUE: &str = "continue_campaign_letter_file_save";
const CHECK: &str = "check_campaign_letter_file_save";
const FINISH: &str = "finish_campaign_letter_file_save";

// Observe the transaction from another process after the actual guarded check.
// The comparison files sit outside the product stores.
pub(in crate::campaign_materials::letter_draft) fn observe_first_claim_reservation(root: &Path) {
    if matches!(env::var(CASE).as_deref(), Ok("original" | "interrupted")) {
        observe_writer(root, true);
    }
}

fn observe_writer(root: &Path, expect_busy: bool) {
    use std::io::Write;
    let name = concat!(
        module_path!(),
        "::separate_file_commands_require_the_same_live_review_until_the_first_claim_then_recover_only_its_original"
    );
    let (_, name) = name.split_once("::").unwrap();
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--exact", name, "--nocapture"])
        .env(CASE, "observe-writer")
        .env(
            "KAREERO_FILE_RESERVATION_PATH",
            root.join(crate::campaign_materials::FILE),
        )
        .env(
            "KAREERO_FILE_RESERVATION_EXPECTED",
            if expect_busy { "busy" } else { "available" },
        );
    let out = command.output().unwrap();
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
        "independent original writer reservation check: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(root.parent().unwrap().join("writer-order.txt"))
        .unwrap()
        .write_all(if expect_busy {
            b"busy\n"
        } else {
            b"available\n"
        })
        .unwrap();
}

fn replace_same_bytes(path: &Path, original: &Path, restore: bool) {
    fs::rename(path, original).unwrap();
    if original.is_dir() {
        fs::create_dir(path).unwrap();
        for entry in fs::read_dir(original).unwrap() {
            let entry = entry.unwrap();
            fs::copy(entry.path(), path.join(entry.file_name())).unwrap();
        }
    } else {
        fs::copy(original, path).unwrap();
    }
    if restore {
        fs::rename(path, original.with_extension("second")).unwrap();
        fs::rename(original, path).unwrap();
    }
}

/// What a stopped first save leaves under the name of the document store, made by
/// hand: an empty file, alone or with its journal, or a file whose pages were
/// written beside a synced journal which records none.
fn leave_unfinished_documents(path: &Path, case: &str) {
    use crate::career_documents::{APP, SCHEMA};
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let create = |path: &Path, bytes: &[u8]| {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .unwrap()
            .write_all(bytes)
            .unwrap();
    };
    let journal = path.with_extension("sqlite3-journal");
    create(path, b"");
    match case {
        "unfinished-journal" => create(&journal, b""),
        "unfinished-pages" => {
            rusqlite::Connection::open(path)
                .unwrap()
                .execute_batch(&format!(
                    "BEGIN;{SCHEMA};PRAGMA application_id={APP};PRAGMA user_version=1;COMMIT"
                ))
                .unwrap();
            // The magic, then no records, no earlier pages and the two sizes.
            let mut header = vec![0; 512];
            header[..8].copy_from_slice(&[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]);
            header[20..24].copy_from_slice(&512_u32.to_be_bytes());
            header[24..28].copy_from_slice(&4096_u32.to_be_bytes());
            create(&journal, &header);
        }
        _ => (),
    }
}

#[test]
fn separate_file_commands_require_the_same_live_review_until_the_first_claim_then_recover_only_its_original()
 {
    let Ok(case) = env::var(CASE) else {
        let name = concat!(
            module_path!(),
            "::separate_file_commands_require_the_same_live_review_until_the_first_claim_then_recover_only_its_original"
        );
        let (_, name) = name.split_once("::").unwrap();
        for route in ["campaign", "panta"] {
            for case in [
                "original",
                "materials",
                "materials-restored",
                "documents",
                "documents-restored",
                "profile",
                "profile-restored",
                "absent-then-created",
                "absent-restored",
                "absent-sidecar",
                "unfinished-empty",
                "unfinished-journal",
                "unfinished-pages",
                "unfinished-filled",
                "expired",
                "closed",
                "changed-view",
                "changed-applicant",
                "earlier",
                "interrupted",
            ] {
                let profile = tempfile::tempdir().unwrap();
                let run = |stage: &str| {
                    let mut command = Command::new(env::current_exe().unwrap());
                    command
                        .args(["--exact", name, "--nocapture"])
                        .env("XDG_DATA_HOME", profile.path())
                        .env(CASE, stage)
                        .env(ROUTE, route);
                    if stage == "interrupted" {
                        command.env(CUT, "1");
                    }
                    let out = command.output().unwrap();
                    assert_eq!(
                        out.status.code(),
                        Some(if stage == "interrupted" { 42 } else { 0 }),
                        "{route}/{stage}: {} {}",
                        String::from_utf8_lossy(&out.stdout),
                        String::from_utf8_lossy(&out.stderr)
                    );
                    println!("{route}/{stage}: {}", String::from_utf8_lossy(&out.stdout));
                };
                run(case);
                if case == "interrupted" {
                    run("cold-pending");
                    run("cold-saved");
                }
            }
        }
        return;
    };
    if case == "observe-writer" {
        let path = env::var_os("KAREERO_FILE_RESERVATION_PATH").unwrap();
        let db = rusqlite::Connection::open(Path::new(&path)).unwrap();
        db.busy_timeout(Duration::ZERO).unwrap();
        let attempted = db.execute_batch("BEGIN IMMEDIATE");
        if env::var("KAREERO_FILE_RESERVATION_EXPECTED").unwrap() == "busy" {
            assert_eq!(
                attempted.unwrap_err().sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseBusy)
            );
        } else {
            attempted.unwrap();
            db.execute_batch("ROLLBACK").unwrap();
        }
        return;
    }
    let panta = env::var(ROUTE).unwrap() == "panta";
    let reviews = Arc::new(Reviews::default());
    let app = mock_builder()
        .manage(reviews.clone())
        .invoke_handler(tauri::generate_handler![
            campaign_materials_commands::read_campaign_letter_file_view,
            campaign_materials_commands::retire_campaign_letter_file_review,
            campaign_materials_commands::review_campaign_letter_file,
            campaign_materials_commands::save_campaign_letter_file,
            campaign_materials_commands::continue_campaign_letter_file_save,
            campaign_materials_commands::check_campaign_letter_file_save,
            campaign_materials_commands::finish_campaign_letter_file_save,
        ])
        .build(tauri::generate_context!())
        .unwrap();
    let root = app.path().app_local_data_dir().unwrap();
    let main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .data_directory(root.parent().unwrap().join("synthetic-webview-data"))
        .build()
        .unwrap();
    let invoke = |cmd: &str, body: Value| {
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
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    let record = root.parent().unwrap().join("original-file-request.json");
    if case.starts_with("cold-") {
        let input: Value = serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
        let initial = store_bytes(&root);
        let checked = invoke(CHECK, json!({"input":input})).unwrap();
        let earlier = invoke(CONTINUE, json!({"input":input})).unwrap();
        assert_eq!(checked["requestId"], input["requestId"]);
        assert_eq!(
            checked["status"],
            if case == "cold-pending" {
                "pending"
            } else {
                "saved"
            }
        );
        assert_eq!(earlier["status"], checked["status"]);
        assert!(initial == store_bytes(&root));
        if case == "cold-pending" {
            assert_eq!(
                fs::read_to_string(root.parent().unwrap().join("writer-order.txt")).unwrap(),
                "busy\nbusy\n"
            );
            let settled = invoke(FINISH, json!({"input":input})).unwrap();
            assert_eq!(settled["status"], "saved");
            fs::write(
                record.with_extension("receipt"),
                serde_json::to_vec(&settled).unwrap(),
            )
            .unwrap();
        } else {
            let receipt = fs::read(record.with_extension("receipt")).unwrap();
            assert!(
                checked == serde_json::from_slice::<Value>(&receipt).unwrap(),
                "{case}: {}",
                checked["status"]
            );
        }
        return;
    }
    let fixture = tauri::async_runtime::block_on(letter_fixture(&root, panta));
    let unfinished = case.starts_with("unfinished-");
    let absent = case.starts_with("absent-") || unfinished;
    let original = if absent {
        let mut original = fixture.request.clone();
        original.operation_id = Some(Uuid::new_v4());
        original.narrative = None;
        reviews.review(&root, original).unwrap().operation
    } else {
        fixture.originals[0].0.clone()
    };
    let anchor = anchor(&fixture, original);
    let revision = saved(
        save(
            &root,
            request(anchor.clone(), None, wording("My reviewed opening", "", "")),
        )
        .unwrap(),
    );
    let prior = root.parent().unwrap().join("before-presentation");
    let doc_path = root.join(crate::career_documents::FILE);
    if absent {
        fs::rename(&doc_path, &prior).unwrap();
    }
    if unfinished {
        leave_unfinished_documents(&doc_path, &case);
    }
    let props = |applicant, generation| ActiveView {
        applicant,
        generation,
        window: "main".into(),
        root: root.clone(),
        profile: crate::store_file::StoreFile::bind(&root, crate::campaign_materials::FILE, true)
            .unwrap()
            .witness()
            .unwrap()
            .0,
    };
    let applicant = Uuid::new_v4();
    reviews
        .letter_files
        .set_active(Some(props(applicant, Uuid::new_v4())))
        .unwrap();
    reviews.letter_files.allow_controlled_presentation();
    let review_id = Uuid::new_v4();
    let selected = json!({"anchor":anchor,"revisionId":revision.id});
    let review = |id| {
        let generation = invoke("read_campaign_letter_file_view", json!({})).unwrap();
        invoke(
            REVIEW,
            json!({"input":selected,"viewGeneration":generation,"reviewId":id}),
        )
        .unwrap()
    };
    let original_bytes = store_bytes(&root);
    let shown = review(review_id);
    assert_eq!(shown["canSave"], true, "{case}: {}", shown["status"]);
    assert!(original_bytes == store_bytes(&root));
    let input = json!({"review":selected,"requestId":Uuid::new_v4(),"reviewDigest":shown["file"]["reviewDigest"]});
    let submit = |cmd: &str, input: &Value, response: &Value| {
        invoke(
            cmd,
            json!({"input":input,"presentation":response["presentation"]}),
        )
        .unwrap()
    };
    let held = root.parent().unwrap().join("first-physical-object");
    match case.as_str() {
        "original" | "interrupted" => (),
        "unfinished-empty" | "unfinished-journal" | "unfinished-pages" => (),
        // Another writer fills the file which the review was shown over.
        "unfinished-filled" => {
            let next = b"%PDF-1.7\nSynthetic other".to_vec();
            let next = crate::career_documents::inspect("other.pdf", next).unwrap();
            crate::career_documents::DocumentStore::new(&root)
                .import(
                    &next,
                    &next.metadata().token,
                    &next.metadata().content_digest,
                    "document",
                    None,
                    &Uuid::new_v4().to_string(),
                )
                .unwrap();
        }
        "materials" | "materials-restored" => replace_same_bytes(
            &root.join(crate::campaign_materials::FILE),
            &held,
            case.ends_with("restored"),
        ),
        "documents" | "documents-restored" => {
            replace_same_bytes(&doc_path, &held, case.ends_with("restored"))
        }
        "profile" | "profile-restored" => {
            replace_same_bytes(&root, &held, case.ends_with("restored"))
        }
        "absent-then-created" => {
            fs::copy(&prior, &doc_path).unwrap();
        }
        "absent-restored" => {
            fs::copy(&prior, &doc_path).unwrap();
            fs::remove_file(&doc_path).unwrap();
        }
        "absent-sidecar" => {
            let side = root.join("career-documents.sqlite3-wal");
            fs::write(&side, b"control").unwrap();
            fs::remove_file(side).unwrap();
        }
        "expired" => reviews.letter_files.expire_current(),
        "closed" => {
            invoke(
                "retire_campaign_letter_file_review",
                json!({"reviewId":review_id}),
            )
            .unwrap();
        }
        "changed-view" => {
            reviews
                .letter_files
                .set_active(Some(props(applicant, Uuid::new_v4())))
                .unwrap();
        }
        "changed-applicant" => {
            reviews
                .letter_files
                .set_active(Some(props(Uuid::new_v4(), Uuid::new_v4())))
                .unwrap();
        }
        "earlier" => {
            saved(
                save(
                    &root,
                    request(
                        anchor.clone(),
                        Some(revision.id),
                        wording("My new head", "", ""),
                    ),
                )
                .unwrap(),
            );
        }
        _ => panic!("unknown presentation comparison"),
    }
    let before = store_bytes(&root);
    fs::write(&record, serde_json::to_vec(&input).unwrap()).unwrap();
    let result = submit(SAVE, &input, &shown);
    if unfinished {
        assert_eq!(result["status"], "saved", "{case}: {}", result["status"]);
        // The letter, and beside it what the other writer saved.
        let listed = crate::career_documents::DocumentStore::new(&root)
            .list_documents(None)
            .unwrap();
        assert_eq!(
            listed.documents.len(),
            if case == "unfinished-filled" { 2 } else { 1 },
            "{case}"
        );
        return;
    }
    if case == "original" {
        assert_eq!(result["status"], "saved");
        observe_writer(&root, false);
        assert_eq!(
            fs::read_to_string(root.parent().unwrap().join("writer-order.txt")).unwrap(),
            "busy\nbusy\navailable\n"
        );
        let after = store_bytes(&root);
        assert_eq!(review(review_id)["canSave"], false);
        let again = submit(SAVE, &input, &shown);
        assert!(again == result, "{case}: {}", again["status"]);
        let mut other = input.clone();
        other["requestId"] = json!(Uuid::new_v4());
        assert_eq!(submit(SAVE, &other, &shown)["status"], "held");
        assert!(after == store_bytes(&root));
        return;
    }
    assert_eq!(
        result["status"],
        if case == "earlier" { "earlier" } else { "held" },
        "{case}: {}",
        result["status"]
    );
    assert_eq!(
        invoke(CHECK, json!({"input":input})).unwrap()["status"],
        "not_observed"
    );
    assert!(
        before == store_bytes(&root),
        "{case} changed a store before admission"
    );
    if case == "closed" {
        assert_eq!(review(review_id)["canSave"], false);
    }
    if case == "earlier" {
        assert_eq!(review(Uuid::new_v4())["status"], "earlier");
        return;
    }
    if case == "profile" {
        reviews
            .letter_files
            .set_active(Some(props(applicant, Uuid::new_v4())))
            .unwrap();
    }
    let fresh = review(Uuid::new_v4());
    assert_eq!(fresh["canSave"], true, "fresh {case}: {}", fresh["status"]);
    assert_ne!(fresh["presentation"], shown["presentation"]);
    let mut crossed = input.clone();
    crossed["requestId"] = json!(Uuid::new_v4());
    assert_eq!(submit(CONTINUE, &crossed, &fresh)["status"], "held");
    assert!(before == store_bytes(&root));
    // When the previous view was already retired before the old Save reached
    // admission, there is no native preclaim intent for Continue to resume.
    let can_continue = !matches!(
        case.as_str(),
        "closed" | "changed-applicant" | "changed-view" | "profile"
    );
    if can_continue {
        assert_eq!(
            submit(CONTINUE, &input, &fresh)["status"],
            "saved",
            "original preclaim {case}"
        );
    } else {
        assert_eq!(submit(CONTINUE, &input, &fresh)["status"], "held");
        assert_eq!(
            submit(SAVE, &crossed, &fresh)["status"],
            "saved",
            "new deliberate review {case}"
        );
    }
}
