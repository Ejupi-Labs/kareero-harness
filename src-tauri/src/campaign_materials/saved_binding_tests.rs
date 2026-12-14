use super::*;
use crate::{campaign_materials::FILE, career_documents::StoredDocument};
use serde_json::Value;
use std::collections::BTreeMap;

fn files(root: &Path) -> BTreeMap<std::ffi::OsString, Vec<u8>> {
    fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_type().unwrap().is_file())
        .map(|entry| (entry.file_name(), fs::read(entry.path()).unwrap()))
        .collect()
}

fn reply(window: &str, root: &Path, input: &Value) -> Value {
    let output = match saved_binding::Lookup::parse(window, input) {
        Ok(lookup) => lookup.read(root),
        Err(reason) => saved_binding::Readback::Unconfirmed { reason },
    };
    serde_json::to_value(output).unwrap()
}

fn unconfirmed(result: Value) {
    let reason = result["reason"].as_str().unwrap();
    assert!(matches!(
        reason,
        "reference_unavailable" | "workspace_unavailable" | "evidence_unavailable"
    ));
    assert_eq!(result, json!({"state": "unconfirmed", "reason": reason}));
}

fn material_and_history(
    goal: &str,
    operation: &Operation,
    document: &StoredDocument,
) -> [Value; 2] {
    ["material_receipt", "history"].map(
        |kind| json!({"kind": kind, "goalId": goal, "operation": operation, "document": document}),
    )
}

fn references(receipt: &ExportReceipt) -> [Value; 3] {
    let goal = &receipt.binding.scope.context.selection.goal_id;
    let [material, history] = material_and_history(goal, &receipt.revision, &receipt.document);
    [
        json!({"kind": "draft_receipt", "goalId": goal, "receipt": receipt}),
        material,
        history,
    ]
}

fn save_and_check(root: &Path, view: &DraftView) -> ExportReceipt {
    let reviews = Reviews::default();
    let input = export(view);
    present_file(&reviews, root, input.clone()).unwrap();
    let saved = save_file(&reviews, root, input.clone()).unwrap();
    let checked = check_file(root, input).unwrap();
    assert_eq!(json!(saved), json!(checked));
    saved
}

fn confirmed(root: &Path, receipt: &ExportReceipt) {
    let before = files(root);
    let native = read_historical_saved_cv(root, SavedCvEntry::Receipt(receipt)).unwrap();
    let expected = json!({"state": "confirmed", "binding": native.version.binding()});
    for input in references(receipt) {
        assert_eq!(reply("main", root, &input), expected);
    }
    assert_eq!(before, files(root));
}

#[test]
fn original_and_superseded_files_agree_on_all_routes_after_an_independent_restart() {
    // A child reopens retained files without the parent's reviews or an inspection profile.
    const CHILD: &str = "KAREERO_SAVED_CV_COLD_READ";
    if let Some(path) = std::env::var_os(CHILD) {
        let root = Path::new(&path);
        for name in ["original.json", "omitted.json", "restored.json"] {
            let receipt: ExportReceipt = load_fixture(root, name);
            confirmed(root, &receipt);
        }
        println!("Verified all three saved CVs from the retained profile.");
        return;
    }
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let view = section_revisions::reviewed_sections(root, panta).await;
            let original = save_and_check(root, &view);
            confirmed(root, &original);
            let target = &view.head.order[1];
            let hidden = membership_save(root, &view, omit(&view, target));
            let omitted = save_and_check(root, &hidden);
            confirmed(root, &omitted);
            let visible = membership_save(
                root,
                &hidden,
                restore(&hidden, target, view.head.order.clone()),
            );
            let restored = save_and_check(root, &visible);
            assert_eq!(
                original.document.content_digest,
                restored.document.content_digest
            );
            assert_ne!(
                original.document.file_version_id,
                restored.document.file_version_id
            );
            assert_ne!(original.revision, restored.revision);
            confirmed(root, &restored);
            save_fixture(root, "original.json", &original);
            save_fixture(root, "omitted.json", &omitted);
            save_fixture(root, "restored.json", &restored);
            let before = files(root);
            for mut crossed in references(&restored) {
                let owner = if crossed["kind"] == "draft_receipt" {
                    &mut crossed["receipt"]
                } else {
                    &mut crossed
                };
                owner["document"] = json!(original.document);
                unconfirmed(reply("main", root, &crossed));
            }
            let module = module_path!().split_once("::").unwrap().1;
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &format!("{module}::original_and_superseded_files_agree_on_all_routes_after_an_independent_restart"), "--show-output"])
                .env(CHILD, root)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert!(
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .any(|line| line == "Verified all three saved CVs from the retained profile.")
            );
            assert_eq!(before, files(root));
        }
    });
}

#[test]
fn lookup_rejects_mixed_incomplete_or_changed_receipts_and_foreign_scope() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let view = section_revisions::reviewed_sections(root, true).await;
        let pending = check_file(root, export(&view)).unwrap();
        assert!(pending.document.is_none());
        let receipt = save_and_check(root, &view);
        let other_goal = goal(root);
        let before = files(root);
        let [draft, material, history] = references(&receipt);
        let mut bad = vec![
            Value::Null,
            json!([]),
            json!({"kind": "draft_receipt", "goalId": draft["goalId"], "receipt": pending}),
        ];
        for input in [&draft, &material, &history] {
            assert_eq!(reply("main", root, input)["state"], "confirmed");
            for window in ["", "secondary", "main-copy", "Main"] {
                unconfirmed(reply(window, root, input));
            }
            for key in [
                "path",
                "bytes",
                "scope",
                "verified",
                "generation",
                "authority",
            ] {
                let mut extra = input.clone();
                extra[key] = json!("untrusted");
                bad.push(extra);
            }
            for (key, value) in [
                ("kind", json!("check")),
                ("goalId", json!(other_goal)),
                (
                    "goalId",
                    json!(input["goalId"].as_str().unwrap().replace('-', "")),
                ),
            ] {
                let mut changed = input.clone();
                changed[key] = value;
                bad.push(changed);
            }
            for key in input.as_object().unwrap().keys() {
                let mut partial = input.clone();
                partial.as_object_mut().unwrap().remove(key);
                bad.push(partial);
            }
            let path = if input == &draft {
                "/receipt/document"
            } else {
                "/document"
            };
            for key in input.pointer(path).unwrap().as_object().unwrap().keys() {
                let mut partial = input.clone();
                partial
                    .pointer_mut(path)
                    .unwrap()
                    .as_object_mut()
                    .unwrap()
                    .remove(key);
                bad.push(partial);
                let mut changed = input.clone();
                let field = &mut changed.pointer_mut(path).unwrap()[key];
                *field = match key.as_str() {
                    "byteLength" => json!(1),
                    "contentDigest" => json!("a".repeat(64)),
                    "filename" => json!("Another.docx"),
                    "format" => json!("pdf"),
                    "interpretation" => json!("text"),
                    _ => json!(Uuid::new_v4()),
                };
                bad.push(changed);
            }
        }
        for (input, path, value) in [
            (&draft, "/operation", history["operation"].clone()),
            (&history, "/receipt", draft["receipt"].clone()),
            (&material, "/operation/operationId", json!(Uuid::new_v4())),
            (&history, "/operation/reviewDigest", json!("b".repeat(64))),
            (
                &draft,
                "/receipt/revision/reviewDigest",
                json!("b".repeat(64)),
            ),
            (
                &draft,
                "/receipt/origin/review/operationId",
                json!(Uuid::new_v4()),
            ),
            (&draft, "/receipt/binding/draftId", json!(Uuid::new_v4())),
            (
                &draft,
                "/receipt/binding/scope/context/assessmentId",
                json!(Uuid::new_v4()),
            ),
            (
                &draft,
                "/receipt/binding/scope/context/selection/goalId",
                json!(other_goal),
            ),
            (
                &draft,
                "/receipt/document/filename",
                json!("x".repeat(65537)),
            ),
        ] {
            let mut altered = input.clone();
            if let Some(key) = path.strip_prefix('/').filter(|key| !key.contains('/')) {
                altered[key] = value;
            } else {
                *altered.pointer_mut(path).unwrap() = value;
            }
            bad.push(altered);
        }
        for input in bad {
            unconfirmed(reply("main", root, &input));
        }
        assert_eq!(before, files(root));
    });
}

#[test]
fn legacy_and_generic_receipts_do_not_gain_a_draft_claim_at_takeover() {
    tauri::async_runtime::block_on(async {
        use storage_schema::Catalogue;
        for generic_v2 in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let reviews = Reviews::default();
            if generic_v2 {
                let other = draft_order_fixture::current_campaign(root, goal(root), "42").await;
                selected(root, &reviewed_synthetic_cv(root, &other, &reviews));
            }
            let goal_id = goal(root);
            let adoption = draft_order_fixture::retained_panta(root, goal_id).await;
            let review = reviewed_synthetic_cv(root, &adoption, &reviews);
            let document = reviews.save(root, &review.operation).unwrap();
            for taken_over in [false, true] {
                if taken_over {
                    let view = selected(root, &review);
                    assert!(check_file(root, export(&view)).unwrap().document.is_none());
                }
                let catalogue =
                    storage_schema::recognize(&Connection::open(root.join(FILE)).unwrap()).unwrap();
                assert_eq!(
                    catalogue,
                    if generic_v2 || taken_over {
                        Catalogue::CvDraft
                    } else {
                        Catalogue::Legacy
                    }
                );
                let before = files(root);
                for input in
                    material_and_history(&goal_id.to_string(), &review.operation, &document)
                {
                    unconfirmed(reply("main", root, &input));
                }
                assert_eq!(before, files(root));
                assert_eq!(
                    reviews.check(root, &review.operation).unwrap(),
                    Some(document.clone())
                );
            }
        }
    });
}

const STORES: [&str; 4] = [
    "goals.sqlite3",
    FILE,
    crate::career_documents::FILE,
    "campaigns.sqlite3",
];

#[test]
fn absent_or_unsettled_sources_stay_unchanged() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let view = section_revisions::reviewed_sections(root, false).await;
        let receipt = save_and_check(root, &view);
        let missing = root.join("missing");
        let inputs = references(&receipt);
        for input in &inputs {
            unconfirmed(reply("main", &missing, input));
        }
        assert!(!missing.exists());
        for leaf in STORES {
            let path = root.join(leaf);
            let parked = root.join("absent");
            fs::rename(&path, &parked).unwrap();
            let before = files(root);
            for input in &inputs {
                unconfirmed(reply("main", root, input));
            }
            assert_eq!(before, files(root));
            fs::rename(parked, &path).unwrap();
            for suffix in ["-wal", "-shm", "-journal"] {
                let sidecar = root.join(format!("{leaf}{suffix}"));
                fs::write(&sidecar, b"incomplete").unwrap();
                let before = files(root);
                for input in &inputs {
                    unconfirmed(reply("main", root, input));
                }
                assert_eq!(before, files(root));
                fs::remove_file(sidecar).unwrap();
            }
        }
        confirmed(root, &receipt);
    });
}

#[test]
fn unobserved_claim_or_damaged_document_leaves_no_positive_route() {
    tauri::async_runtime::block_on(async {
        for (store, damage) in [
            (FILE, "DELETE FROM cv_draft_file_claims"),
            (
                FILE,
                "UPDATE cv_draft_file_claims SET review_digest = lower(hex(zeroblob(32)))",
            ),
            (
                crate::career_documents::FILE,
                "UPDATE document_versions SET bytes = zeroblob(byte_length)",
            ),
            (
                crate::career_documents::FILE,
                "UPDATE document_versions SET token = 'different'",
            ),
            (
                crate::career_documents::FILE,
                "UPDATE document_origins SET review_digest = lower(hex(zeroblob(32)))",
            ),
            ("goals.sqlite3", "DELETE FROM goals"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let view = section_revisions::reviewed_sections(root, true).await;
            let receipt = save_and_check(root, &view);
            confirmed(root, &receipt);
            assert_eq!(
                Connection::open(root.join(store))
                    .unwrap()
                    .execute(damage, [])
                    .unwrap(),
                1
            );
            let before = files(root);
            for input in references(&receipt) {
                unconfirmed(reply("main", root, &input));
            }
            assert_eq!(before, files(root));
        }
    });
}

#[test]
fn release_rechecks_each_physical_store_and_the_original_evidence() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let view = section_revisions::reviewed_sections(root, true).await;
        let receipt = save_and_check(root, &view);
        for leaf in STORES {
            for input in references(&receipt) {
                let path = root.join(leaf);
                let original = root.join("original");
                let pending = saved_binding::Lookup::parse("main", &input)
                    .unwrap()
                    .observe(root)
                    .unwrap();
                fs::rename(&path, &original).unwrap();
                fs::copy(&original, &path).unwrap();
                let changed = files(root);
                unconfirmed(serde_json::to_value(pending.finish()).unwrap());
                assert_eq!(changed, files(root));
                fs::remove_file(&path).unwrap();
                fs::rename(original, &path).unwrap();
            }
        }
        confirmed(root, &receipt);
        let inputs = references(&receipt);
        let pending = inputs.each_ref().map(|input| {
            saved_binding::Lookup::parse("main", input)
                .unwrap()
                .observe(root)
                .unwrap()
        });
        assert_eq!(
            Connection::open(root.join(FILE))
                .unwrap()
                .execute("DELETE FROM cv_draft_file_claims", [])
                .unwrap(),
            1
        );
        let changed = files(root);
        for lookup in pending {
            unconfirmed(serde_json::to_value(lookup.finish()).unwrap());
        }
        assert_eq!(changed, files(root));
    });
}

#[cfg(target_os = "linux")]
#[test]
fn bundled_binding_command_only_serves_the_local_main_window() {
    use crate::campaign_materials_commands;
    use tauri::{
        Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };
    const CHILD: &str = "KAREERO_SYNTHETIC_BINDING_PROFILE";
    const LOCAL: &str = "tauri://localhost";
    const DONE: &str = "Local main binding checked with both foreign callers denied.";
    let Some(directory) = std::env::var_os(CHILD) else {
        let temp = tempfile::tempdir().unwrap();
        let name = concat!(
            module_path!(),
            "::bundled_binding_command_only_serves_the_local_main_window"
        );
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--show-output"])
            .env(CHILD, temp.path())
            .env("XDG_DATA_HOME", temp.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .any(|line| line == DONE)
        );
        return;
    };
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![
            campaign_materials_commands::read_saved_campaign_cv_binding
        ])
        .build(tauri::generate_context!())
        .unwrap();
    let root = app.path().app_local_data_dir().unwrap();
    assert_eq!(root, Path::new(&directory).join(&app.config().identifier));
    let window = |label| {
        WebviewWindowBuilder::new(&app, label, WebviewUrl::App("index.html".into()))
            .data_directory(Path::new(&directory).join("synthetic-webview-data"))
            .build()
            .unwrap()
    };
    let main = window("main");
    let other = window("other");
    let invoke = |window: &WebviewWindow<MockRuntime>, url: &str, body| {
        get_ipc_response(
            window,
            InvokeRequest {
                cmd: "read_saved_campaign_cv_binding".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: url.parse().unwrap(),
                body: InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    let prepared = tempfile::tempdir_in(&directory).unwrap();
    let profile = prepared.path().join("prepared");
    let reviews = Reviews::default();
    let adoption = tauri::async_runtime::block_on(draft_order_fixture::current_campaign(
        &profile,
        goal(&profile),
        "42",
    ));
    let review = reviewed_synthetic_cv(&profile, &adoption, &reviews);
    let view = selected(&profile, &review);
    let receipt = save_and_check(&profile, &view);
    let entries = references(&receipt);
    assert!(!root.exists());
    for input in &entries {
        assert_eq!(
            invoke(&main, LOCAL, json!({"input":input})).unwrap(),
            json!({"state":"unconfirmed","reason":"workspace_unavailable"})
        );
    }
    let mut oversized = entries[1].clone();
    oversized["document"]["filename"] = json!("x".repeat(2 * METADATA_LIMIT as usize));
    assert_eq!(
        invoke(&main, LOCAL, json!({"input":oversized})).unwrap(),
        json!({"state":"unconfirmed","reason":"reference_unavailable"})
    );
    assert!(!root.exists());
    fs::rename(&profile, &root).unwrap();
    let before = files(&root);
    let exact = read_historical_saved_cv(&root, SavedCvEntry::Receipt(&receipt)).unwrap();
    let expected = json!({"state":"confirmed","binding":exact.version.binding()});
    for input in entries {
        let payload = json!({"input":input});
        assert!(invoke(&other, LOCAL, payload.clone()).is_err());
        assert!(invoke(&main, "https://example.invalid", payload.clone()).is_err());
        assert_eq!(invoke(&main, LOCAL, payload).unwrap(), expected);
        for bad in [
            json!({"input":input, "document":receipt.document}),
            json!({"input":{"kind":input["kind"],"goalId":input["goalId"]}}),
        ] {
            assert_eq!(
                invoke(&main, LOCAL, bad).unwrap(),
                json!({"state":"unconfirmed","reason":"reference_unavailable"})
            );
        }
    }
    assert_eq!(before, files(&root));
    println!("{DONE}");
}

#[path = "saved_binding_identity_tests.rs"]
mod identity;
