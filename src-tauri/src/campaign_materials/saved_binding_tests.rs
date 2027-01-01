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

fn comparison(window: &str, root: &Path, input: &Value) -> Value {
    let output = match saved_binding::Lookup::parse(window, input) {
        Ok(lookup) => lookup.compare(root),
        Err(reason) => saved_binding::Comparison::unavailable(reason),
    };
    serde_json::to_value(output).unwrap()
}

fn comparison_unavailable(result: Value) {
    let reason = result["reason"].as_str().unwrap();
    assert!(matches!(
        reason,
        "reference_unavailable" | "workspace_unavailable" | "evidence_unavailable"
    ));
    assert_eq!(result, json!({"state": "unavailable", "reason": reason}));
}

fn expected_paragraphs(view: &DraftView) -> Vec<Value> {
    view.review.draft.paragraphs.iter().map(|row| json!({
        "style": if matches!(row.provenance, Provenance::Opportunity) { "title" } else { "body" },
        "text": row.text,
        "source": row.provenance,
        "equivalent": false
    })).collect()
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
fn saved_text_comparison_keeps_all_three_references_on_their_own_version() {
    const CHILD: &str = "KAREERO_SYNTHETIC_SAVED_TEXT_COLD_READ";
    const DONE: &str = "Verified the exact saved words and source of all three original versions.";
    if let Some(directory) = std::env::var_os(CHILD) {
        let root = Path::new(&directory);
        let before = files(root);
        for name in ["original.json", "omitted.json", "restored.json"] {
            let (file, expected): (ExportReceipt, Value) = load_fixture(root, name);
            for input in references(&file) {
                assert_eq!(comparison("main", root, &input), expected);
            }
        }
        assert_eq!(before, files(root));
        println!("{DONE}");
        return;
    }
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let original = section_revisions::reviewed_sections(root, panta).await;
            let original_file = save_and_check(root, &original);
            let section = &original.head.order[1];
            let omitted = membership_save(root, &original, omit(&original, section));
            let omitted_file = save_and_check(root, &omitted);
            let restored = membership_save(
                root,
                &omitted,
                restore(&omitted, section, original.head.order.clone()),
            );
            let restored_file = save_and_check(root, &restored);
            assert_eq!(
                original_file.document.content_digest,
                restored_file.document.content_digest
            );
            for (name, file, view) in [
                ("original.json", &original_file, &original),
                ("omitted.json", &omitted_file, &omitted),
                ("restored.json", &restored_file, &restored),
            ] {
                let paragraphs = expected_paragraphs(view);
                let [draft, _, _] = references(file);
                let checked = reply("main", root, &draft);
                assert_eq!(checked["state"], "confirmed");
                let expected = json!({
                    "state": "matches",
                    "binding": checked["binding"],
                    "paragraphs": paragraphs
                });
                save_fixture(root, name, &(file, expected));
            }
            let before = files(root);
            for mut crossed in references(&restored_file) {
                let owner = if crossed["kind"] == "draft_receipt" {
                    &mut crossed["receipt"]
                } else {
                    &mut crossed
                };
                owner["document"] = json!(original_file.document);
                comparison_unavailable(comparison("main", root, &crossed));
            }
            let name = concat!(
                module_path!(),
                "::saved_text_comparison_keeps_all_three_references_on_their_own_version"
            );
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name.split_once("::").unwrap().1, "--show-output"])
                .env(CHILD, root)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert!(
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .any(|line| line == DONE)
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
                    comparison_unavailable(comparison("main", root, &input));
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
                comparison_unavailable(comparison("main", root, &input));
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

#[test]
fn saved_text_comparison_rechecks_the_original_claim_at_release() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let view = section_revisions::reviewed_sections(root, true).await;
        let receipt = save_and_check(root, &view);
        let input = &references(&receipt)[2];
        assert_eq!(comparison("main", root, input)["state"], "matches");
        let observation = saved_binding::Lookup::parse("main", input)
            .unwrap()
            .observe_content(root)
            .unwrap();
        let store = root.join(FILE);
        let original = fs::read(&store).unwrap();
        assert_eq!(
            Connection::open(&store)
                .unwrap()
                .execute("DELETE FROM cv_draft_file_claims", [])
                .unwrap(),
            1
        );
        let changed = files(root);
        assert_eq!(
            serde_json::to_value(observation.finish_comparison()).unwrap(),
            json!({"state": "unavailable", "reason": "evidence_unavailable"})
        );
        assert_eq!(changed, files(root));
        fs::write(store, original).unwrap();
        assert_eq!(comparison("main", root, input)["state"], "matches");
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
    const DONE: &str =
        "Local main binding and text comparison checked with both foreign callers denied.";
    const BINDING: &str = "read_saved_campaign_cv_binding";
    const COMPARE: &str = "compare_saved_campaign_cv_text";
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
    use campaign_materials_commands::inspection;
    use std::sync::Arc;
    let app = mock_builder()
        .manage(Arc::new(crate::saved_goal_entries::Entries::default()))
        .manage(Arc::new(inspection::Offers::default()))
        .invoke_handler(tauri::generate_handler![
            inspection::check_saved_campaign_cv_inspection,
            inspection::setup_saved_campaign_cv_inspection,
            inspection::saved_campaign_cv_passages,
            inspection::read_saved_campaign_cv_pages,
            campaign_materials_commands::read_saved_campaign_cv_binding,
            campaign_materials_commands::compare_saved_campaign_cv_text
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
    let invoke = |command: &str, window: &WebviewWindow<MockRuntime>, url: &str, body| {
        get_ipc_response(
            window,
            InvokeRequest {
                cmd: command.into(),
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
            invoke(BINDING, &main, LOCAL, json!({"input":input})).unwrap(),
            json!({"state":"unconfirmed","reason":"workspace_unavailable"})
        );
        assert_eq!(
            invoke(COMPARE, &main, LOCAL, json!({"input":input})).unwrap(),
            json!({"state":"unavailable","reason":"workspace_unavailable"})
        );
    }
    let mut oversized = entries[1].clone();
    oversized["document"]["filename"] = json!("x".repeat(2 * METADATA_LIMIT as usize));
    assert_eq!(
        invoke(BINDING, &main, LOCAL, json!({"input":oversized})).unwrap(),
        json!({"state":"unconfirmed","reason":"reference_unavailable"})
    );
    assert_eq!(
        invoke(COMPARE, &main, LOCAL, json!({"input":oversized})).unwrap(),
        json!({"state":"unavailable","reason":"reference_unavailable"})
    );
    assert!(!root.exists());
    fs::rename(&profile, &root).unwrap();
    let before = files(&root);
    let exact = read_historical_saved_cv(&root, SavedCvEntry::Receipt(&receipt)).unwrap();
    let expected = json!({"state":"confirmed","binding":exact.version.binding()});
    let matched = json!({
        "state":"matches",
        "binding":exact.version.binding(),
        "paragraphs":expected_paragraphs(&view)
    });
    let pages = "read_saved_campaign_cv_pages";
    let view_id = "3cb300c2-1c2a-4241-b9ef-d81a87cfbe76";
    for input in entries {
        let payload = json!({"input":input});
        for request in [
            json!({"input": {"action":"retire", "requestId":view_id}}),
            json!({"input":{"viewId":view_id, "query":{
                "kind":"metadata", "reference": input, "binding":exact.version.binding()
            }}}),
        ] {
            assert!(invoke(pages, &other, LOCAL, request.clone()).is_err());
            assert!(invoke(pages, &main, "https://example.invalid", request.clone()).is_err());
            assert_eq!(
                invoke(pages, &main, LOCAL, request.clone()).unwrap(),
                json!(null)
            );
            let mut forged = request;
            forged["directory"] = json!("elsewhere");
            assert_eq!(invoke(pages, &main, LOCAL, forged).unwrap(), json!(null));
        }
        for (command, request) in [
            ("check_saved_campaign_cv_inspection", payload.clone()),
            (
                "setup_saved_campaign_cv_inspection",
                json!({"input": {"action":"prepare","reference":input}}),
            ),
            (
                "saved_campaign_cv_passages",
                json!({"input": {"action":"prepare","reference":input}}),
            ),
            (
                "saved_campaign_cv_passages",
                json!({"input": {"action":"read","reference":input}}),
            ),
        ] {
            assert!(invoke(command, &other, LOCAL, request.clone()).is_err());
            assert!(invoke(command, &main, "https://example.invalid", request.clone()).is_err());
            assert_eq!(
                invoke(command, &main, LOCAL, request.clone()).unwrap(),
                json!({"state":"unconfirmed","reason":"workspace_unavailable"})
            );
            let mut forged = request;
            forged["directory"] = json!("elsewhere");
            assert_eq!(
                invoke(command, &main, LOCAL, forged).unwrap(),
                json!({"state":"unconfirmed","reason":"reference_unavailable"})
            );
        }
        for command in [BINDING, COMPARE] {
            assert!(invoke(command, &other, LOCAL, payload.clone()).is_err());
            assert!(invoke(command, &main, "https://example.invalid", payload.clone()).is_err());
        }
        assert_eq!(
            invoke(BINDING, &main, LOCAL, payload.clone()).unwrap(),
            expected
        );
        assert_eq!(invoke(COMPARE, &main, LOCAL, payload).unwrap(), matched);
        for bad in [
            json!({"input":input, "document":receipt.document}),
            json!({"input":{"kind":input["kind"],"goalId":input["goalId"]}}),
        ] {
            assert_eq!(
                invoke(BINDING, &main, LOCAL, bad.clone()).unwrap(),
                json!({"state":"unconfirmed","reason":"reference_unavailable"})
            );
            assert_eq!(
                invoke(COMPARE, &main, LOCAL, bad).unwrap(),
                json!({"state":"unavailable","reason":"reference_unavailable"})
            );
        }
    }
    assert_eq!(before, files(&root));
    println!("{DONE}");
}

#[path = "saved_binding_identity_tests.rs"]
mod identity;

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
mod controlled_page_evidence {
    use super::*;
    use crate::{
        contract::{
            AdmissionCheck, AdmissionIntent, AdmissionReadback, AdmissionRequest, AdmissionResult,
            AttemptStatus, EndReason, Stage,
        },
        ordered_content::{ApprovedSpan, Role, RoleAuthority, RoleEvidence, RoleMapping},
        saved_cv_inspection::controlled_render::{Artifacts, Rendering},
        state::{ArtifactAccess, InspectionStore},
    };
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use std::sync::{Arc, atomic::AtomicBool};

    const DISPLAY_EXPORT: &str = "KAREERO_RECORD_CONTROLLED_CV_DISPLAY";

    pub(super) async fn specimen(root: &Path, long: bool) -> ExportReceipt {
        specimen_for_source(root, long, false).await
    }

    async fn specimen_for_source(root: &Path, long: bool, panta: bool) -> ExportReceipt {
        let goal = goal(root);
        let adoption = if panta {
            draft_order_fixture::retained_panta(root, goal).await
        } else {
            draft_order_fixture::current_campaign(root, goal, "42").await
        };
        let mut facts = vec![
            fact(root, "Ivana Testović"),
            fact(root, "ivana.testovic@example.invalid"),
            fact(
                root,
                "Café inventory\nI checked trays, marked boxes and welcomed new colleagues.",
            ),
        ];
        if long {
            for group in 0..6 {
                let body = (0..5).map(|row| format!(
                    "I sorted café supplies for team {group} and wrote clear notes about deliveries in section {row}. I handed the verified totals to the supervisor and returned to the bench to prepare the next day's materials.",
                )).collect::<Vec<_>>().join("\n");
                facts.push(fact(root, &body));
            }
        }
        facts.push(fact(root, "I checked trays, marked boxes and welcomed new colleagues.\nI archived the final inventory tally."));
        let material = material(&adoption, Kind::Cv, facts);
        let review = Reviews::default().review(root, material).unwrap();
        save_and_check(root, &selected(root, &review))
    }

    pub(super) fn lookup<'a>(root: &'a Path, entry: &Value) -> saved_binding::Observation<'a> {
        saved_binding::Lookup::parse("main", entry)
            .unwrap()
            .inspection_observation(root)
            .unwrap()
    }

    fn roles(source: &crate::saved_cv_inspection::controlled_render::Input<'_>) -> RoleEvidence {
        RoleEvidence {
            review: source.review.key.clone(),
            authority: RoleAuthority::IdentifiedSource,
            roles: vec![
                RoleMapping {
                    role: Role::ApprovedName,
                    span: ApprovedSpan::Occurrences(1..2),
                },
                RoleMapping {
                    role: Role::ApprovedContact,
                    span: ApprovedSpan::Occurrences(2..3),
                },
                RoleMapping {
                    role: Role::EssentialSection("Café inventory".into()),
                    span: ApprovedSpan::Occurrences(3..5),
                },
            ],
        }
    }

    fn current_from_history(root: &Path, receipt: &ExportReceipt) -> Option<DraftView> {
        read_draft(
            root,
            ReadInput {
                context: receipt.binding.scope.context.clone(),
                draft_id: Some(receipt.binding.draft_id),
                review: Some(receipt.revision.clone()),
            },
        )
        .ok()
        .flatten()
    }

    fn advance_editable_draft(root: &Path, receipt: &ExportReceipt) {
        let original = current_from_history(root, receipt).unwrap();
        assert_eq!(original.binding, receipt.binding);
        assert_eq!(original.head.operation, receipt.revision);
        let order = original.head.order.iter().rev().cloned().collect();
        let admitted = stage(root, super::request(&original, order)).unwrap();
        let committed = settle(root, &admitted).unwrap();
        let later = current_from_history(root, receipt).unwrap();
        assert!(
            matches!(committed.outcome, SaveOutcome::Committed { revision } if revision == later.head)
        );
        assert_eq!(later.binding, receipt.binding);
        assert_eq!(later.head.parent.as_ref(), Some(&receipt.revision));
        assert_ne!(later.head.operation, receipt.revision);
        assert!(later.review.document.is_none());
    }

    fn current_source_matches(root: &Path, current: &DraftView) -> bool {
        let context = &current.binding.scope.context;
        let Some(scope) = Scope::from_ids(
            context.campaign_id,
            context.panta_context_id,
            &context.selection,
        ) else {
            return false;
        };
        crate::campaign_document_packet::with_draft_source(
            root,
            scope,
            context.assessment_id,
            &context.selection,
            &current.binding.scope.publication,
            |eligibility, _, _, _| {
                Ok(serde_json::to_value(eligibility)
                    .is_ok_and(|value| value == current.review.draft.eligibility))
            },
        )
        .unwrap_or(false)
    }

    // Export only what a fresh, read-only History lookup and the native
    // artifact reader can still establish together. The original pages and
    // the newer, unsaved draft are separate native observations.
    fn display_projection(
        root: &Path,
        receipt: &ExportReceipt,
        store: &InspectionStore,
        artifacts: &Artifacts<'_>,
    ) -> Option<Value> {
        let [_, _, reference] = references(receipt);
        let history = saved_binding::Lookup::parse("main", &reference)
            .ok()?
            .inspection_observation(root)
            .ok()?;
        let original = history.inspection_input();
        let binding = original.original.binding();
        if crate::contract::sha256(original.bytes) != binding.content_digest {
            return None;
        }
        let verification = AdmissionCheck::SavedBinding {
            binding: binding.clone(),
        };
        let readback = store.check(original.original, &verification, artifacts);
        let AdmissionReadback::Confirmed { attempt } = &readback else {
            return None;
        };
        let pages = attempt.pages.as_ref()?;
        let evidence = attempt.text_evidence.as_ref()?;
        if &attempt.request.binding != binding
            || attempt.stage != Stage::PagesReady
            || attempt.status != (AttemptStatus::Finished {})
            || !attempt.configuration_current
            || !attempt.evidence_current
            || !attempt.text_evidence_current
            || !attempt.checks.is_empty()
            || !attempt.findings.is_empty()
            || attempt.decision.is_some()
            || attempt.pending_decision.is_some()
            || attempt.decision_recovery.is_some()
            || !pages.valid()
            || !pages.text_matches
            || !pages.coverage_complete
            || !evidence.matches
            || !evidence.valid_for(&attempt.attempt_id, &binding.content_digest)
            || pages.key.attempt_id != attempt.attempt_id
            || pages.key.output_digest != evidence.output_digest
            || pages.key.comparison_digest != evidence.comparison_digest
            || pages.render.configuration_digest != attempt.requested_configuration
            || evidence.artifact_manifest_digest.is_none()
            || evidence.artifact_manifest_digest != pages.render.artifact_manifest_digest
            || !artifacts.confirms(binding, pages)
            || !artifacts.confirms_text(binding, evidence)
        {
            return None;
        }
        let goal = Uuid::parse_str(&binding.opportunity.goal_id).ok()?;
        let earlier =
            crate::campaign_materials::recorded_review(root, goal, receipt.revision.operation_id)
                .ok()??;
        let current = current_from_history(root, receipt)?;
        if earlier.operation != receipt.revision
            || !matches!(earlier.state, crate::campaign_materials::State::Saved)
            || earlier.document.as_ref() != Some(&receipt.document)
            || current.binding != receipt.binding
            || current.head.parent.as_ref() != Some(&receipt.revision)
            || current.head.operation == receipt.revision
            || current.review.operation != current.head.operation
            || current.review.document.is_some()
            || current.review.draft.paragraphs == earlier.draft.paragraphs
            || !current_source_matches(root, &current)
        {
            return None;
        }
        let mut texts = Vec::new();
        let mut display_pages = Vec::new();
        for item in &pages.pages {
            let (image, text) = artifacts.page(binding, pages, item.key.ordinal)?;
            // Artifacts::page revalidates the sealed, previously decoded PNG.
            // Check its actual header against the retained raster dimensions.
            if !image.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
                || u32::from_be_bytes(image.get(16..20)?.try_into().ok()?) != item.width
                || u32::from_be_bytes(image.get(20..24)?.try_into().ok()?) != item.height
                || crate::contract::sha256(&image) != item.key.image_digest
                || crate::contract::sha256(text.as_bytes()) != item.key.text_digest
            {
                return None;
            }
            texts.push(text.clone());
            display_pages.push(json!({
                "evidence": pages.key, "key": item.key, "width": item.width, "height": item.height,
                "imageData": format!("data:image/png;base64,{}", STANDARD.encode(image)),
                "text": text,
            }));
        }
        if crate::contract::sha256(&serde_json::to_vec(&texts).ok()?)
            != evidence.ordered_text_digest
        {
            return None;
        }
        let fresh = history.recheck_inspection_source().ok()?;
        if fresh.version.binding() != binding
            || store.check(&fresh.version, &verification, artifacts) != readback
            || !current_source_matches(root, &current)
            || json!(current_from_history(root, receipt)?) != json!(current)
        {
            return None;
        }
        Some(json!({
            "schema": "controlled-saved-cv-display-v1",
            "historyReference": reference,
            "verification": verification,
            "readback": readback,
            "text": {"evidence": evidence, "orderedText": texts.join("\n")},
            "pages": display_pages,
            "earlierReview": earlier,
            "currentDraft": current,
        }))
    }

    fn snapshot_for_visual_review(
        case: &str,
        root: &Path,
        receipt: &ExportReceipt,
        source: crate::saved_cv_inspection::controlled_render::Input<'_>,
        attempt: &crate::contract::AttemptReadback,
        roles: &RoleEvidence,
        cold_readback: &str,
    ) {
        // This review export is available only through the explicit controlled test. Its
        // destination is the precreated private verifier mount, never a renderer argument.
        if std::env::var_os("KAREERO_RECORD_CONTROLLED_CV_CORRECTION").is_none() {
            return;
        }
        let output = Path::new("/build/inspection-correction-evidence").join(case);
        assert!(output.parent().unwrap().is_dir());
        fs::create_dir(&output).unwrap();
        let pages = attempt.pages.as_ref().unwrap();
        let source_root = root.join(format!("saved-cv-render-{}", attempt.attempt_id));
        assert_eq!(
            fs::read(source_root.join("saved.docx")).unwrap(),
            source.bytes
        );
        assert_eq!(
            crate::contract::sha256(source.bytes),
            source.original.binding().content_digest
        );
        fs::write(output.join("original.docx"), source.bytes).unwrap();
        fs::copy(
            source_root.join("render/saved.pdf"),
            output.join("produced.pdf"),
        )
        .unwrap();
        fs::copy(
            source_root.join("artifacts.json"),
            output.join("artifact-manifest.json"),
        )
        .unwrap();
        assert_eq!(
            crate::contract::sha256(&fs::read(output.join("produced.pdf")).unwrap()),
            pages.key.output_digest
        );
        let extracted = output.join("decode");
        fs::create_dir(&extracted).unwrap();
        for entry in source_root.join("decode").read_dir().unwrap() {
            let entry = entry.unwrap();
            assert!(entry.file_type().unwrap().is_file());
            fs::copy(entry.path(), extracted.join(entry.file_name())).unwrap();
        }
        let ledger = output.join("native-stores");
        fs::create_dir(&ledger).unwrap();
        for (leaf, bytes) in files(root) {
            fs::write(ledger.join(leaf), bytes).unwrap();
        }
        let groups: Vec<_> = source.review.groups.iter().map(|group| {
            let provenance = match &group.provenance {
                crate::ordered_content::Provenance::Opportunity => json!({"kind": "opportunity"}),
                crate::ordered_content::Provenance::ContactDetails => json!({"kind": "contact_details"}),
                crate::ordered_content::Provenance::Fact { id, revision } => {
                    json!({"kind": "fact", "id": id, "revision": revision})
                }
                crate::ordered_content::Provenance::Narrative { file_version_id, content_digest } => {
                    json!({"kind": "narrative", "fileVersionId": file_version_id, "digest": content_digest})
                }
            };
            let paragraphs: Vec<_> = group.paragraphs.iter().map(|paragraph| {
                json!({"style": format!("{:?}", paragraph.style), "text": paragraph.text})
            }).collect();
            json!({"provenance": provenance, "paragraphs": paragraphs})
        }).collect();
        save_fixture(&output, "native-save-receipt.json", receipt);
        save_fixture(
            &output,
            "verified-saved-binding.json",
            source.original.binding(),
        );
        save_fixture(
            &output,
            "retained-ordered-review.json",
            &json!({"review": source.review.key, "groups": groups}),
        );
        save_fixture(&output, "synthetic-role-mapping.json", roles);
        save_fixture(&output, "cold-attempt.json", attempt);
        fs::write(output.join("cold-process.txt"), cold_readback).unwrap();
    }

    #[test]
    #[ignore = "requires pinned offline Linux ARM64 Writer, Poppler and font mounts"]
    fn saved_cv_writer_and_poppler_publish_exact_pages_and_recover_them_from_history() {
        const CHILD: &str = "KAREERO_CONTROLLED_SAVED_CV_COLD_ROOT";
        let export_display = std::env::var_os(DISPLAY_EXPORT).is_some();
        if export_display {
            assert!(std::env::var_os("KAREERO_RECORD_CONTROLLED_CV_CORRECTION").is_some());
            assert!(Path::new("/build/inspection-correction-evidence").is_dir());
        }
        if let Some(directory) = std::env::var_os(CHILD) {
            let directory = Path::new(&directory);
            let root = &directory.join("synthetic-profile");
            let receipt: ExportReceipt = load_fixture(directory, "saved-file.json");
            let generation: Uuid = load_fixture(directory, "expected-profile-generation.json");
            let expected: crate::contract::PageSet =
                load_fixture(directory, "expected-page-set.json");
            let position: crate::contract::ResumePosition =
                load_fixture(directory, "expected-page-position.json");
            let [_, _, reference] = references(&receipt);
            let history = lookup(root, &reference);
            let file = history.inspection_input();
            let profile = InspectionProfile::open_provisioned(root, generation).unwrap();
            let anchor = HistoryAnchor {
                goal_id: Uuid::parse_str(&file.original.binding().opportunity.goal_id).unwrap(),
                review: receipt.revision.clone(),
            };
            let (_, custody) = profile
                .prepare_saved_draft(SavedCvEntry::History {
                    anchor: &anchor,
                    document: &receipt.document,
                })
                .unwrap();
            let store = InspectionStore::new(root, Some(Arc::new(custody)));
            let artifacts = Artifacts { root };
            let before = files(root);
            let AdmissionReadback::Confirmed { attempt } = store.check(
                file.original,
                &AdmissionCheck::SavedBinding {
                    binding: file.original.binding().clone(),
                },
                &artifacts,
            ) else {
                panic!("cold History must recover the admitted evidence");
            };
            assert!(attempt.evidence_current && attempt.text_evidence_current);
            assert_eq!(attempt.pages.as_ref(), Some(&expected));
            assert_eq!(attempt.position.as_ref(), Some(&position));
            assert!(attempt.checks.is_empty() && attempt.decision.is_none());
            for page in &expected.pages {
                let (image, text) = artifacts
                    .page(file.original.binding(), &expected, page.key.ordinal)
                    .unwrap();
                assert_eq!(crate::contract::sha256(&image), page.key.image_digest);
                assert_eq!(
                    crate::contract::sha256(text.as_bytes()),
                    page.key.text_digest
                );
            }
            if export_display {
                let display = display_projection(root, &receipt, &store, &artifacts)
                    .expect("cold History must establish the exact saved display and later draft");
                assert!(!directory.join("display-source.json").exists());
                save_fixture(directory, "display-source.json", &display);
            }
            assert_eq!(files(root), before);
            println!(
                "Cold History recovered and rehashed all {} page images and texts.",
                expected.pages.len()
            );
            return;
        }
        tauri::async_runtime::block_on(async {
            for long in [false, true] {
                let directory = tempfile::tempdir().unwrap();
                let root = &directory.path().join("synthetic-profile");
                let profile = InspectionProfile::provision_new(root).unwrap();
                let receipt = if export_display {
                    specimen_for_source(root, long, long).await
                } else {
                    specimen(root, long).await
                };
                let [immediate, _, history] = references(&receipt);
                let before = files(root);
                let observation = lookup(root, &immediate);
                let source = observation.inspection_input();
                let original = source.original.clone();
                let role_evidence = roles(&source);
                let (_, custody) = profile
                    .prepare_saved_draft(SavedCvEntry::Receipt(&receipt))
                    .unwrap();
                let store = InspectionStore::new(root, Some(Arc::new(custody)));
                let request = AdmissionRequest {
                    operation_id: Uuid::new_v4().to_string(),
                    binding: original.binding().clone(),
                    intent: AdmissionIntent::Start {},
                };
                let artifacts = Artifacts { root };
                let config = artifacts.configuration().unwrap();
                let AdmissionResult::Admitted { attempt } =
                    store.admit(&original, &request, &config, &artifacts)
                else {
                    panic!("controlled attempt must be admitted");
                };
                let cancel = AtomicBool::new(false);
                let renderer = Rendering {
                    store: &store,
                    artifacts: &artifacts,
                    request: &request,
                    attempt: &attempt,
                    interrupted: &cancel,
                };
                let pages = renderer.render(source, Some(&role_evidence), || {
                    observation
                        .recheck_inspection_source()
                        .ok()
                        .map(|saved| saved.version)
                });
                if pages.is_err() {
                    let root = root.join(format!("saved-cv-render-{}", attempt.attempt_id));
                    for leaf in [
                        "decode/writer.stdout",
                        "decode/writer.stderr",
                        "decode/boxes.stdout",
                        "decode/embedded-fonts.stdout",
                        "decode/run-fonts.stdout",
                        "decode/ordered-comparison",
                    ] {
                        if let Ok(bytes) = fs::read(root.join(leaf)) {
                            let tail = &bytes[bytes.len().saturating_sub(1700)..];
                            eprintln!("{leaf}: {}", String::from_utf8_lossy(tail));
                        }
                    }
                }
                let pages = pages.unwrap();
                assert!(pages.text_matches);
                assert!(pages.coverage_complete);
                assert_eq!(pages.pages.len() > 1, long);
                let history = lookup(root, &history);
                let file = history.inspection_input();
                let reopened =
                    InspectionProfile::open_provisioned(root, profile.generation()).unwrap();
                let (_, custody) = reopened
                    .prepare_saved_draft(SavedCvEntry::Receipt(&receipt))
                    .unwrap();
                let cold = InspectionStore::new(root, Some(Arc::new(custody)));
                let read = |file: &crate::contract::VerifiedSavedVersion| {
                    cold.check(
                        file,
                        &AdmissionCheck::SavedBinding {
                            binding: file.binding().clone(),
                        },
                        &artifacts,
                    )
                };
                let AdmissionReadback::Confirmed { attempt } = read(file.original) else {
                    panic!("must recover the exact retained pages through History");
                };
                assert_eq!(attempt.stage, Stage::PagesReady);
                assert_eq!(attempt.status, AttemptStatus::Finished {});
                assert_eq!(attempt.request, request);
                assert_eq!(attempt.pages.as_ref(), Some(&pages));
                assert!(attempt.evidence_current && attempt.text_evidence_current);
                assert!(attempt.checks.is_empty() && attempt.decision.is_none());
                for page in &pages.pages {
                    let (pixels, text) = artifacts
                        .page(file.original.binding(), &pages, page.key.ordinal)
                        .unwrap();
                    assert_eq!(crate::contract::sha256(&pixels), page.key.image_digest);
                    assert_eq!(
                        crate::contract::sha256(text.as_bytes()),
                        page.key.text_digest
                    );
                }
                let unchanged = files(root);
                assert!(matches!(
                    read(file.original),
                    AdmissionReadback::Confirmed { .. }
                ));
                assert_eq!(unchanged, files(root));
                for (leaf, value) in before {
                    if leaf != "saved-cv-inspection-custody.sqlite3" {
                        assert_eq!(fs::read(root.join(leaf)).unwrap(), value);
                    }
                }
                let result =
                    renderer.render(observation.inspection_input(), Some(&role_evidence), || {
                        panic!("duplicate conversion")
                    });
                assert_eq!(result.unwrap_err().reason, EndReason::CustodyUnconfirmed);
                save_fixture(directory.path(), "saved-file.json", &receipt);
                save_fixture(
                    directory.path(),
                    "expected-profile-generation.json",
                    &profile.generation(),
                );
                save_fixture(directory.path(), "expected-page-set.json", &pages);
                let position = crate::contract::ResumePosition {
                    evidence: pages.key.clone(),
                    page: pages.pages.last().unwrap().key.clone(),
                };
                let crate::contract::PositionReservation::Reserved { order, .. } = store
                    .reserve_position(
                        &original,
                        position.clone(),
                        &request.operation_id,
                        0,
                        crate::contract::PositionVisit {
                            id: Uuid::new_v4().to_string(),
                            predecessor_id: None,
                        },
                    )
                else {
                    panic!("explicit visit must reserve only this page position");
                };
                assert!(matches!(
                    store.view_page(&original, position.clone(), order, &artifacts),
                    crate::contract::PositionWrite::Saved { .. }
                ));
                save_fixture(directory.path(), "expected-page-position.json", &position);
                if export_display {
                    // This is a separate ordinary draft edit, after the original
                    // native page set was entirely read and its position settled.
                    advance_editable_draft(root, &receipt);
                }
                let test = concat!(
                    module_path!(),
                    "::saved_cv_writer_and_poppler_publish_exact_pages_and_recover_them_from_history"
                );
                let check = std::process::Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        test.split_once("::").unwrap().1,
                        "--ignored",
                        "--nocapture",
                    ])
                    .env(CHILD, directory.path())
                    .output()
                    .unwrap();
                assert!(
                    check.status.success(),
                    "{}",
                    String::from_utf8_lossy(&check.stderr)
                );
                let output = String::from_utf8(check.stdout).unwrap();
                assert!(
                    output.contains("Cold History recovered and rehashed all"),
                    "{output}"
                );
                println!("{output}");
                let AdmissionReadback::Confirmed { attempt } = read(file.original) else {
                    panic!("snapshot requires a fresh exact attempt and position readback");
                };
                assert_eq!(attempt.position.as_ref(), Some(&position));
                assert!(observation.recheck_inspection_source().is_ok());
                snapshot_for_visual_review(
                    if long { "flowing-cv" } else { "short-cv" },
                    root,
                    &receipt,
                    observation.inspection_input(),
                    &attempt,
                    &role_evidence,
                    &output,
                );
                if export_display {
                    let case = if long { "flowing-cv" } else { "short-cv" };
                    let destination = Path::new("/build/inspection-correction-evidence").join(case);
                    let before_projection = files(root);
                    let child_display: Value =
                        load_fixture(directory.path(), "display-source.json");
                    assert_eq!(
                        display_projection(root, &receipt, &cold, &artifacts).as_ref(),
                        Some(&child_display)
                    );
                    assert_eq!(files(root), before_projection);
                    let display = child_display;
                    assert_eq!(display["schema"], "controlled-saved-cv-display-v1");
                    assert_eq!(display["historyReference"], references(&receipt)[2]);
                    assert_eq!(
                        display["verification"],
                        json!(AdmissionCheck::SavedBinding {
                            binding: file.original.binding().clone(),
                        })
                    );
                    assert_eq!(
                        display["readback"],
                        json!({"outcome":"confirmed", "attempt":attempt})
                    );
                    assert_eq!(display["text"]["evidence"], json!(attempt.text_evidence));
                    let exported_pages = display["pages"].as_array().unwrap();
                    assert_eq!(exported_pages.len(), pages.pages.len());
                    let mut raw_texts = Vec::new();
                    for (exported, expected) in exported_pages.iter().zip(&pages.pages) {
                        assert_eq!(exported["evidence"], json!(pages.key));
                        assert_eq!(exported["key"], json!(expected.key));
                        assert_eq!(exported["width"], expected.width);
                        assert_eq!(exported["height"], expected.height);
                        let image = STANDARD
                            .decode(
                                exported["imageData"]
                                    .as_str()
                                    .unwrap()
                                    .strip_prefix("data:image/png;base64,")
                                    .unwrap(),
                            )
                            .unwrap();
                        let text = exported["text"].as_str().unwrap();
                        assert_eq!(
                            artifacts.page(file.original.binding(), &pages, expected.key.ordinal),
                            Some((image, text.to_owned()))
                        );
                        raw_texts.push(text);
                    }
                    let text_digest =
                        crate::contract::sha256(&serde_json::to_vec(&raw_texts).unwrap());
                    assert_eq!(
                        text_digest,
                        attempt.text_evidence.as_ref().unwrap().ordered_text_digest
                    );
                    assert_eq!(display["text"]["orderedText"], raw_texts.join("\n"));
                    assert_eq!(
                        display["earlierReview"]["operation"],
                        json!(receipt.revision)
                    );
                    assert_eq!(
                        display["earlierReview"]["document"],
                        json!(receipt.document)
                    );
                    assert_eq!(display["currentDraft"]["binding"], json!(receipt.binding));
                    assert_eq!(
                        display["currentDraft"]["head"]["parent"],
                        json!(receipt.revision)
                    );
                    assert_ne!(
                        display["currentDraft"]["head"]["operation"],
                        json!(receipt.revision)
                    );
                    assert_ne!(
                        display["currentDraft"]["review"]["draft"]["paragraphs"],
                        display["earlierReview"]["draft"]["paragraphs"]
                    );
                    assert!(display["currentDraft"]["review"]["document"].is_null());
                    assert_eq!(
                        display["verification"]["binding"]["opportunity"]["context"]["kind"],
                        if long { "panta" } else { "campaign" }
                    );
                    let mut crossed: ExportReceipt =
                        serde_json::from_value(json!(receipt)).unwrap();
                    crossed.document.file_version_id = Uuid::new_v4().to_string();
                    assert!(display_projection(root, &crossed, &cold, &artifacts).is_none());
                    assert_eq!(files(root), before_projection);
                    assert!(!destination.join("display-source.json").exists());
                    fs::copy(
                        directory.path().join("display-source.json"),
                        destination.join("display-source.json"),
                    )
                    .unwrap();
                }
                let leaf = root.join(format!(
                    "saved-cv-render-{}/decode/text-1.txt",
                    attempt.attempt_id
                ));
                fs::write(leaf, b"unbound substitute text").unwrap();
                assert!(artifacts.page(file.original.binding(), &pages, 1).is_none());
                let AdmissionReadback::Confirmed { attempt } = read(file.original) else {
                    panic!("artifact damage must preserve exact operation readback");
                };
                assert!(!attempt.evidence_current && !attempt.text_evidence_current);
                assert!(attempt.decision.is_none());
                if export_display {
                    assert!(display_projection(root, &receipt, &cold, &artifacts).is_none());
                }
            }
        });
    }

    #[derive(Clone, Copy, Debug)]
    enum Fault {
        UnsupportedInput,
        OriginalReplaced,
        StagedChanged,
        RasterChanged,
        Interrupted,
        WriterDeadline,
        DecoderDeadline,
        EndedBeforeRelease,
    }

    #[test]
    #[ignore = "requires pinned offline Linux ARM64 Writer, Poppler and font mounts"]
    fn saved_cv_writer_and_poppler_hold_changed_interrupted_expired_and_late_results() {
        use std::{sync::atomic::Ordering, time::Duration};
        tauri::async_runtime::block_on(async {
            let limits = [Duration::from_secs(60); 2];
            for fault in [
                Fault::UnsupportedInput,
                Fault::OriginalReplaced,
                Fault::StagedChanged,
                Fault::RasterChanged,
                Fault::Interrupted,
                Fault::WriterDeadline,
                Fault::DecoderDeadline,
                Fault::EndedBeforeRelease,
            ] {
                let directory = tempfile::tempdir().unwrap();
                let root = &directory.path().join("synthetic-profile");
                let profile = InspectionProfile::provision_new(root).unwrap();
                let receipt = specimen(root, false).await;
                let [immediate, _, _] = references(&receipt);
                let witness = lookup(root, &immediate);
                let mut source = witness.inspection_input();
                let original = source.original.clone();
                if matches!(fault, Fault::UnsupportedInput) {
                    source.bytes = b"Unsupported non-DOCX contents";
                }
                let (_, custody) = profile
                    .prepare_saved_draft(SavedCvEntry::Receipt(&receipt))
                    .unwrap();
                let store = InspectionStore::new(root, Some(Arc::new(custody)));
                let artifacts = Artifacts { root };
                let request = AdmissionRequest {
                    operation_id: Uuid::new_v4().to_string(),
                    binding: original.binding().clone(),
                    intent: AdmissionIntent::Start {},
                };
                let config = artifacts.configuration().unwrap();
                let AdmissionResult::Admitted { attempt } =
                    store.admit(&original, &request, &config, &artifacts)
                else {
                    panic!("controlled attempt must be admitted");
                };
                let path = root.join(format!("saved-cv-render-{}", attempt.attempt_id));
                let cancel = AtomicBool::new(false);
                let mut stage_limits = limits;
                match fault {
                    Fault::Interrupted => cancel.store(true, Ordering::Release),
                    Fault::WriterDeadline => stage_limits[0] = Duration::from_millis(50),
                    Fault::DecoderDeadline => stage_limits[1] = Duration::from_millis(5),
                    _ => {}
                }
                let rendering = Rendering {
                    store: &store,
                    artifacts: &artifacts,
                    request: &request,
                    attempt: &attempt,
                    interrupted: &cancel,
                };
                let result = rendering.render_with_stage_limits(
                    source,
                    None,
                    || {
                        match fault {
                            Fault::OriginalReplaced => {
                                let file = root.join(crate::career_documents::FILE);
                                let retained = root.join("original-documents.sqlite3");
                                fs::rename(&file, &retained).unwrap();
                                fs::copy(&retained, &file).unwrap();
                            }
                            Fault::StagedChanged => {
                                fs::write(path.join("saved.docx"), b"changed only staging")
                                    .unwrap();
                            }
                            Fault::RasterChanged => {
                                fs::write(path.join("decode/page-1.png"), b"partial raster")
                                    .unwrap();
                            }
                            Fault::EndedBeforeRelease => {
                                store
                                    .end_attempt(
                                        &original,
                                        &attempt.attempt_id,
                                        EndReason::Interrupted,
                                        crate::contract::Cleanup::Exited,
                                    )
                                    .unwrap();
                            }
                            _ => panic!("a stopped stage reached release"),
                        }
                        witness
                            .recheck_inspection_source()
                            .ok()
                            .map(|saved| saved.version)
                    },
                    stage_limits,
                );
                let expected = match fault {
                    Fault::UnsupportedInput | Fault::OriginalReplaced | Fault::StagedChanged => {
                        EndReason::CustodyUnconfirmed
                    }
                    Fault::Interrupted => EndReason::Interrupted,
                    Fault::WriterDeadline | Fault::DecoderDeadline => EndReason::TimedOut,
                    Fault::RasterChanged | Fault::EndedBeforeRelease => {
                        EndReason::EvidenceUnavailable
                    }
                };
                assert_eq!(result.unwrap_err().reason, expected, "{fault:?}");
                let AdmissionReadback::Confirmed { attempt } = store.check(
                    &original,
                    &AdmissionCheck::SavedBinding {
                        binding: original.binding().clone(),
                    },
                    &artifacts,
                ) else {
                    panic!("must retain the original admitted operation");
                };
                assert_ne!(attempt.stage, Stage::PagesReady, "{fault:?}");
                if matches!(fault, Fault::UnsupportedInput) {
                    assert_eq!(attempt.stage, Stage::Admitted);
                    assert!(!path.exists());
                }
                assert!(
                    attempt.pages.is_none()
                        && attempt.checks.is_empty()
                        && attempt.decision.is_none()
                );
                assert!(matches!(attempt.status, AttemptStatus::Ended { .. }));
                if matches!(fault, Fault::RasterChanged) {
                    assert_eq!(attempt.stage, Stage::TextCompared);
                    assert!(
                        attempt.text_evidence_current && attempt.text_evidence.unwrap().matches
                    );
                }
                assert_eq!(attempt.request, request);
                let before = files(root);
                let _ = store.check(
                    &original,
                    &AdmissionCheck::OriginalOperation { request },
                    &artifacts,
                );
                assert_eq!(files(root), before);
            }
        });
    }

    #[test]
    #[ignore = "run in an isolated verifier with one pinned component removed or substituted"]
    fn changed_controlled_render_configuration_keeps_the_native_saved_file_readable() {
        tauri::async_runtime::block_on(async {
            let directory = tempfile::tempdir().unwrap();
            let root = &directory.path().join("synthetic-profile");
            let profile = InspectionProfile::provision_new(root).unwrap();
            let receipt = specimen(root, false).await;
            let [immediate, _, history] = references(&receipt);
            let current = lookup(root, &immediate);
            let original = current.inspection_input().original;
            let (_, custody) = profile
                .prepare_saved_draft(SavedCvEntry::Receipt(&receipt))
                .unwrap();
            let store = InspectionStore::new(root, Some(Arc::new(custody)));
            let artifacts = Artifacts { root };
            let before = files(root);
            let held = artifacts.configuration().unwrap_err();
            assert_eq!(held.reason, EndReason::EvidenceUnavailable);
            assert!(matches!(
                store.check(
                    original,
                    &AdmissionCheck::SavedBinding {
                        binding: original.binding().clone()
                    },
                    &artifacts
                ),
                AdmissionReadback::Uninspected
            ));
            assert_eq!(
                lookup(root, &history).inspection_input().original.binding(),
                original.binding()
            );
            assert_eq!(before, files(root));
            assert!(root.read_dir().unwrap().all(|entry| {
                !entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with("saved-cv-render-")
            }));
            println!(
                "Configuration held before launch. The exact ordinary saved file remained readable and no attempt appeared."
            );
        });
    }
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
#[path = "controlled_render_correction_tests.rs"]
mod corrections;
