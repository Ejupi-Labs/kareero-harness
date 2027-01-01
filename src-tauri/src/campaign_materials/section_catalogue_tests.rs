use super::super::section_membership_reads::{append_fixture, omit_fixture};
use super::*;
use crate::campaign_materials_commands;
use serde_json::Value;
use std::sync::Arc;
use tauri::{
    Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

const CHILD: &str = "KAREERO_CV_CATALOGUE_TEST_DIRECTORY";
const OUTPUT: &str = "KAREERO_CV_CATALOGUE_TEST_OUTPUT";

fn invoke(window: &WebviewWindow<MockRuntime>, input: Value) -> Result<Value, Value> {
    get_ipc_response(
        window,
        InvokeRequest {
            cmd: "list_campaign_materials".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: InvokeBody::Json(json!({"input": input})),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        },
    )
    .map(|body| body.deserialize::<Value>().unwrap())
}

fn capture(name: &str, data: &Value) {
    if let Some(dir) = std::env::var_os(OUTPUT) {
        save_fixture(Path::new(&dir), &format!("{name}.json"), data);
    }
}

fn controlled_id(high: bool, ordinal: u32) -> Uuid {
    let first = if high {
        "ffffffff-ffff"
    } else {
        "00000000-0000"
    };
    Uuid::parse_str(&format!("{first}-4000-8000-{ordinal:012x}")).unwrap()
}

fn missing_item(view: &DraftView) -> Value {
    json!({"state":"section_unavailable", "goalId":view.binding.scope.context.selection.goal_id,
        "operation":view.head.operation,"contentDigest":view.review.content_digest,"root":view.root})
}

struct Catalogue {
    goal: Uuid,
    other: Operation,
    original: Operation,
    letter: Operation,
    support: Operation,
    held: DraftView,
}

async fn prepare_catalogue(root: &Path) -> Catalogue {
    let goal_id = goal(root);
    let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
    let reviews = Reviews::default();
    let mut base = material(
        &adoption,
        Kind::Cv,
        vec![
            fact(root, "Checked the deliveries.\nRecorded the total."),
            fact(root, "Printed the destination labels."),
            fact(root, "Checked package weights."),
        ],
    );
    base.operation_id = Some(controlled_id(true, 1));
    let original = selected(root, &reviews.review(root, base).unwrap());
    present_file(&reviews, root, export(&original)).unwrap();
    let first = save_file(&reviews, root, export(&original)).unwrap();
    capture("saved-first", &json!(first));
    let edited = author_occurrence(root, &original, &original.head.order[0], 2, PROJECT_WORDS);
    // Fix only the preceding supporting review's position below the two measured pages.
    // The displayed review itself is a normal staged, committed and separately saved revision.
    let mut prior = omit_fixture(&original, &edited, 1);
    prior.request.operation_id = Some(controlled_id(false, 1));
    let support = write(root, |db| append_fixture(db, &edited, prior))
        .unwrap()
        .operation;
    let omitted = reopen(root, &original);
    let held = membership_save(
        root,
        &omitted,
        request(&omitted, omitted.head.order.iter().rev().cloned().collect()),
    );
    present_file(&reviews, root, export(&held)).unwrap();
    let file = save_file(&reviews, root, export(&held)).unwrap();
    capture("saved-held", &json!(file));
    capture("draft", &json!(reopen(root, &held)));

    let mut letter = material(
        &adoption,
        Kind::Letter,
        vec![fact(root, "Prepared the manifest.")],
    );
    letter.operation_id = Some(controlled_id(true, 2));
    let letter = reviews.review(root, letter).unwrap();
    let letter_file = reviews.save(root, &letter.operation).unwrap();
    capture("saved-letter", &json!(letter_file));
    let above =
        2 + usize::from(edited.head.operation.operation_id > held.head.operation.operation_id);
    let filler = material(&adoption, Kind::Cv, vec![fact(root, "Sorted cartons.")]);
    for offset in 0..37 {
        let mut row = filler.clone();
        row.operation_id = Some(controlled_id(offset < 19 - above, offset as u32 + 3));
        reviews.review(root, row).unwrap();
    }
    let other = draft_order_fixture::current_campaign(root, goal(root), "43").await;
    let other = reviews
        .review(
            root,
            material(&other, Kind::Cv, vec![fact(root, "Another goal.")]),
        )
        .unwrap();
    Catalogue {
        goal: goal_id,
        other: other.operation,
        original: original.root,
        letter: letter.operation,
        support,
        held,
    }
}

fn remove_support(root: &Path, support: &Operation) -> Vec<rusqlite::types::Value> {
    write(root, |db| {
        let id = support.operation_id.to_string();
        let row = db
            .query_row(
                "SELECT * FROM material_reviews WHERE operation=?",
                [&id],
                |r| {
                    (0..9)
                        .map(|i| r.get(i))
                        .collect::<rusqlite::Result<Vec<_>>>()
                },
            )
            .unwrap();
        assert_eq!(
            db.execute("DELETE FROM material_reviews WHERE operation=?", [&id])
                .unwrap(),
            1
        );
        Ok(row)
    })
    .unwrap()
}

fn replace_support(root: &Path, row: Vec<rusqlite::types::Value>) {
    write(root, |db| {
        assert_eq!(
            db.execute(
                "INSERT INTO material_reviews VALUES(?,?,?,?,?,?,?,?,?)",
                rusqlite::params_from_iter(row)
            )
            .unwrap(),
            1
        );
        Ok(())
    })
    .unwrap();
}

fn registered_test(
    name: &str,
    run: impl FnOnce(std::path::PathBuf, WebviewWindow<MockRuntime>, Arc<Reviews>),
) {
    let Some(directory) = std::env::var_os(CHILD) else {
        let full = format!("{}::{name}", module_path!());
        let temp = tempfile::tempdir().unwrap();
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", full.split_once("::").unwrap().1, "--nocapture"])
            .env(CHILD, temp.path())
            .env("XDG_DATA_HOME", temp.path())
            .output()
            .unwrap();
        succeeded(result);
        return;
    };
    let reviews = Arc::new(Reviews::default());
    let app = mock_builder()
        .manage(reviews.clone())
        .invoke_handler(tauri::generate_handler![
            campaign_materials_commands::list_campaign_materials,
        ])
        .build(tauri::generate_context!())
        .unwrap();
    let root = app.path().app_local_data_dir().unwrap();
    assert_eq!(root, Path::new(&directory).join(&app.config().identifier));
    let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .data_directory(Path::new(&directory).join("synthetic-webview"))
        .build()
        .unwrap();
    run(root, window, reviews);
}

#[test]
fn a_partial_history_keeps_the_twentieth_identity_and_exact_recovery_in_the_registered_command() {
    registered_test(
        "a_partial_history_keeps_the_twentieth_identity_and_exact_recovery_in_the_registered_command",
        |root, window, reviews| {
            let catalogue = tauri::async_runtime::block_on(prepare_catalogue(&root));
            let Catalogue {
                goal,
                other,
                original,
                letter,
                support,
                held,
            } = &catalogue;
            let first = || invoke(&window, json!({"goalId":goal,"before":null}));
            let more = |before| invoke(&window, json!({"goalId":goal,"before":before}));
            let exact = |operation| {
                invoke(
                    &window,
                    json!({"goalId":goal,"before":null,"operationId":operation}),
                )
            };
            let original_letter = || {
                invoke(
                    &window,
                    json!({"goalId":goal,"before":null,"originalLetter":letter}),
                )
            };
            let stores = || {
                [crate::campaign_materials::FILE, "career-documents.sqlite3"]
                    .map(|name| fs::read(root.join(name)).unwrap())
            };
            let registered = || {
                assert!(reviews.presented.lock().unwrap().is_empty());
                assert!(reviews.draft_presented.lock().unwrap().is_empty());
            };

            let identity = held.head.operation.operation_id;
            let before = stores();
            let healthy = first().unwrap();
            let older = more(identity).unwrap();
            assert_eq!(healthy["reviews"].as_array().unwrap().len(), 20);
            assert_eq!(
                healthy["reviews"][19]["operation"],
                json!(held.head.operation)
            );
            assert_eq!(healthy["nextBefore"], json!(identity));
            assert_eq!(older["reviews"].as_array().unwrap().len(), 20);
            let selected = exact(identity).unwrap();
            assert_eq!(selected["reviews"][0], healthy["reviews"][19]);
            let saved_cv = exact(original.operation_id).unwrap();
            let saved_letter = original_letter().unwrap();
            assert_eq!(saved_cv["reviews"][0]["state"], "saved");
            assert_eq!(saved_letter["reviews"][0]["state"], "saved");
            assert!(more(other.operation_id).is_err());
            assert_eq!(exact(other.operation_id).unwrap()["reviews"], json!([]));
            for (name, data) in [
                ("healthy", &healthy),
                ("older", &older),
                ("exact-held", &selected),
                ("exact-root", &saved_cv),
                ("original-letter", &saved_letter),
            ] {
                capture(name, data);
            }
            registered();
            assert_eq!(stores(), before);

            let missing = remove_support(&root, support);
            let before = stores();
            assert!(exact(identity).is_err());
            assert_eq!(exact(original.operation_id).unwrap(), saved_cv);
            assert_eq!(original_letter().unwrap(), saved_letter);
            assert!(
                invoke(
                    &window,
                    json!({"goalId":goal,"before":null,"originalLetter":held.head.operation})
                )
                .is_err()
            );
            assert!(check_file(&root, export(held)).is_err());
            assert!(present_file(&reviews, &root, export(held)).is_err());
            assert_eq!(more(identity).unwrap(), older);
            hold_damaged_positions(&root, &window, &catalogue);
            let observed = first();
            if let Err(reason) = &observed {
                capture("discovery-error", reason);
            }
            let page = observed
                .expect("a missing supporting review must not remove the healthy catalogue");
            let mut expected = healthy.clone();
            expected["reviews"][19] = missing_item(held);
            assert_eq!(page, expected);
            capture("partial", &page);
            registered();
            assert_eq!(stores(), before);

            replace_support(&root, missing);
            let before = stores();
            assert_eq!(first().unwrap(), healthy);
            assert_eq!(exact(identity).unwrap(), selected);
            assert_eq!(more(identity).unwrap(), older);
            registered();
            assert_eq!(stores(), before);
        },
    );
}
fn hold_damaged_positions(root: &Path, window: &WebviewWindow<MockRuntime>, catalogue: &Catalogue) {
    let path = root.join(crate::campaign_materials::FILE);
    let original = fs::read(&path).unwrap();
    let held = &catalogue.held;
    let operation = held.head.operation.operation_id.to_string();
    let revision = catalogue.original.operation_id.to_string();
    let first = || invoke(window, json!({"goalId":catalogue.goal,"before":null}));
    let intact = first().unwrap();
    let altered = |label: &str| {
        let bytes = fs::read(&path).unwrap();
        let page = first().unwrap_or_else(|reason| panic!("{label} closed the page: {reason}"));
        let rows = page["reviews"].as_array().unwrap();
        assert_eq!(rows.len(), 20, "{label}");
        let held_rows: Vec<_> = rows
            .iter()
            .filter(|row| row["state"] == "unreadable_review")
            .collect();
        assert!(!held_rows.is_empty(), "{label} held nothing");
        for row in held_rows {
            assert_eq!(row.as_object().unwrap().len(), 5, "{label}");
            let newer = label == "unknown field";
            assert_eq!(
                row["reason"],
                if newer { "newer" } else { "damaged" },
                "{label}"
            );
        }
        // A renamed operation moves to another position; every other damage keeps its place.
        if label != "invalid operation" {
            assert_eq!(page["nextBefore"], intact["nextBefore"], "{label}");
            for (row, before) in rows.iter().zip(intact["reviews"].as_array().unwrap()) {
                if row["state"] == "unreadable_review" {
                    let id = before
                        .get("operation")
                        .map(|operation| &operation["operationId"]);
                    assert_eq!(Some(&row["operationId"]), id, "{label}");
                } else {
                    assert_eq!(row, before, "{label}");
                }
            }
        }
        assert_eq!(fs::read(&path).unwrap(), bytes);
        // Each injection owns this temporary directory. Restore the original closed store.
        fs::write(&path, &original).unwrap();
    };
    for (label, sql, id) in [
        (
            "missing self",
            "DELETE FROM cv_draft_revisions WHERE operation=?",
            &operation,
        ),
        (
            "missing root revision",
            "DELETE FROM cv_draft_revisions WHERE operation=?",
            &revision,
        ),
        (
            "root order",
            "UPDATE cv_draft_revisions SET record=json_set(record,'$.order',json('[]')) WHERE operation=?",
            &revision,
        ),
        (
            "root marker",
            "UPDATE cv_draft_revisions SET record=json_set(record,'$.sectionMembershipDigest',lower(hex(zeroblob(32)))) WHERE operation=?",
            &revision,
        ),
        (
            "missing immediate parent",
            "DELETE FROM cv_draft_revisions WHERE operation=?",
            &catalogue.support.operation_id.to_string(),
        ),
        (
            "foreign parent",
            "UPDATE cv_draft_revisions SET draft='00000000-0000-4000-8000-000000000001' WHERE operation=?",
            &catalogue.support.operation_id.to_string(),
        ),
        (
            "material digest",
            "UPDATE material_reviews SET draft_digest=lower(hex(zeroblob(32))) WHERE operation=?",
            &operation,
        ),
        (
            "review digest",
            "UPDATE material_reviews SET review_digest=lower(hex(zeroblob(32))) WHERE operation=?",
            &operation,
        ),
        (
            "document digest",
            "UPDATE material_reviews SET content_digest=lower(hex(zeroblob(32))) WHERE operation=?",
            &operation,
        ),
        (
            "document bytes",
            "UPDATE material_reviews SET docx=zeroblob(length(docx)) WHERE operation=?",
            &operation,
        ),
        (
            "invalid operation",
            "UPDATE material_reviews SET operation='ffffffff-ffff-4000-8000-ffffffffffff' WHERE operation=?",
            &operation,
        ),
        (
            "invalid record",
            "UPDATE material_reviews SET record='{' WHERE operation=?",
            &operation,
        ),
        (
            "unknown field",
            "UPDATE material_reviews SET record=json_set(record,'$.unknown',1) WHERE operation=?",
            &operation,
        ),
        (
            "oversized record",
            "UPDATE material_reviews SET record=hex(zeroblob(1048576)) WHERE operation=?",
            &operation,
        ),
        (
            "unbound marker",
            "DELETE FROM cv_draft_file_claims WHERE operation=?",
            &operation,
        ),
        (
            "wrong membership",
            "UPDATE cv_draft_revisions SET record=json_set(record,'$.sectionMembershipDigest',lower(hex(zeroblob(32)))) WHERE operation=?",
            &operation,
        ),
        (
            "wrong overlay",
            "UPDATE cv_draft_revisions SET record=json_remove(record,'$.authoredWordingDigest') WHERE operation=?",
            &operation,
        ),
        (
            "wrong context",
            "UPDATE cv_drafts SET context_key=lower(hex(zeroblob(32))) WHERE id=?",
            &held.binding.draft_id.to_string(),
        ),
        (
            "ordinary CV",
            "UPDATE material_reviews SET record='{}' WHERE operation=?",
            &revision,
        ),
        (
            "ordinary letter",
            "UPDATE material_reviews SET record='{}' WHERE operation=?",
            &catalogue.letter.operation_id.to_string(),
        ),
    ] {
        assert_eq!(
            Connection::open(&path).unwrap().execute(sql, [id]).unwrap(),
            1
        );
        altered(label);
    }
    // Reseal the local record and revision so a hash check alone cannot pass these controls.
    for label in [
        "request",
        "goal",
        "entry",
        "publication",
        "visible order",
        "partition",
        "capture",
        "membership root",
        "words",
        "wording draft",
        "wording occurrence",
    ] {
        let mut record = json!(held.review.draft);
        match label {
            "request" => {
                record["request"]
                    .as_object_mut()
                    .unwrap()
                    .remove("operationId");
            }
            "goal" => record["request"]["selection"]["goalId"] = json!(Uuid::new_v4()),
            "entry" => record["request"]["campaignId"] = json!(Uuid::new_v4()),
            "publication" => {
                record["eligibility"]["observationRevision"]["verificationId"] =
                    json!(Uuid::new_v4())
            }
            "visible order" => record["sectionMembership"]["included"]
                .as_array_mut()
                .unwrap()
                .reverse(),
            "partition" => {
                record["sectionMembership"]["omitted"][0]["source"] = json!(held.head.order[0])
            }
            "capture" => {
                record["sectionMembership"]["omitted"][0]["capturedFrom"] = json!(catalogue.other)
            }
            "membership root" => record["sectionMembership"]["root"] = json!(catalogue.other),
            "words" => record["paragraphs"][1]["text"] = json!("Unrecorded replacement."),
            "wording draft" => record["authoredWording"]["draftId"] = json!(Uuid::new_v4()),
            "wording occurrence" => {
                record["authoredWording"]["edits"][0]["anchor"]["emittedOrdinal"] = json!(0)
            }
            _ => unreachable!(),
        }
        reseal_material(&path, held, record, true);
        altered(label);
    }
    let mut db = Connection::open(&path).unwrap();
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Exclusive)
        .unwrap();
    assert!(first().is_err());
    tx.rollback().unwrap();
}

fn reseal_material(path: &Path, held: &DraftView, record: Value, claimed: bool) {
    let draft: Draft = serde_json::from_value(record).unwrap();
    let mut head = held.head.clone();
    let operation = head.operation.operation_id.to_string();
    head.operation.review_digest = key(&(&draft, &held.review.content_digest)).unwrap();
    head.section_membership_digest = draft.section_membership.as_ref().map(|m| key(m).unwrap());
    head.authored_wording_digest = draft.authored_wording.as_ref().map(|w| key(w).unwrap());
    let db = Connection::open(path).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE material_reviews SET record=?,draft_digest=?,review_digest=? WHERE operation=?",
            params![
                serde_json::to_string(&draft).unwrap(),
                key(&draft).unwrap(),
                head.operation.review_digest,
                operation
            ]
        )
        .unwrap(),
        1
    );
    assert_eq!(
        db.execute(
            "UPDATE cv_draft_revisions SET record=? WHERE operation=?",
            params![encode(&head).unwrap(), operation]
        )
        .unwrap(),
        1
    );
    assert_eq!(
        db.execute(
            "UPDATE cv_draft_file_claims SET review_digest=? WHERE operation=?",
            params![head.operation.review_digest, operation]
        )
        .unwrap(),
        usize::from(claimed)
    );
}

#[test]
fn a_missing_root_cannot_hide_contradictory_capture_wording_or_eligibility() {
    registered_test(
        "a_missing_root_cannot_hide_contradictory_capture_wording_or_eligibility",
        |root, window, registered| {
            let first =
                tauri::async_runtime::block_on(section_revisions::reviewed_sections(&root, true));
            let hidden = &first.head.order[1];
            let parent = author_occurrence(&root, &first, hidden, 1, "Inspected the shipment.");
            let mut candidate = omit_fixture(&first, &parent, 1);
            // Place the omission below both authored revisions and use the earlier of their IDs as a real cursor.
            candidate.request.operation_id = Some(controlled_id(false, 1));
            write(&root, |db| append_fixture(db, &parent, candidate)).unwrap();
            let held = reopen(&root, &first);
            let goal = &held.binding.scope.context.selection.goal_id;
            let before = first
                .head
                .operation
                .operation_id
                .min(parent.head.operation.operation_id);
            let page = || invoke(&window, json!({"goalId":goal,"before":before}));
            let exact = || {
                invoke(
                    &window,
                    json!({"goalId":goal,"before":null,"operationId":held.head.operation.operation_id}),
                )
            };
            let healthy = exact().unwrap();
            let original = remove_support(&root, &held.root);
            assert_eq!(
                page().unwrap(),
                json!({"reviews":[missing_item(&held)],"nextBefore":null})
            );
            let path = root.join(crate::campaign_materials::FILE);
            let baseline = fs::read(&path).unwrap();
            let mut accepted = Vec::new();
            for case in [
                "different source digests",
                "changed both digests",
                "wrong parent",
                "earlier capture",
                "duplicate fact",
                "too many facts",
                "invalid interpretation",
                "foreign interpretation",
                "unrecognized evidence",
                "wrong captured wording",
                "crossed selected revision",
            ] {
                let mut record = json!(held.review.draft);
                let edits = &mut record["authoredWording"]["edits"];
                assert_eq!(edits.as_array().unwrap().len(), 2);
                let changed = json!("a".repeat(64));
                match case {
                    "different source digests" => edits[1]["confirmedSourceDigest"] = changed,
                    "changed both digests" => {
                        edits[0]["confirmedSourceDigest"] = changed.clone();
                        edits[1]["confirmedSourceDigest"] = changed;
                    }
                    "wrong parent" => record["sectionMembership"]["omitted"][0]["capturedFrom"] = json!(held.root),
                    "earlier capture" => record["sectionMembership"]["omitted"][0]["capturedFrom"] = json!(first.head.operation),
                    "duplicate fact" => record["eligibility"]["selectedFacts"] = json!([hidden, hidden]),
                    "too many facts" => record["eligibility"]["selectedFacts"] =
                        json!((0..33).map(|n|json!({"id":controlled_id(true,n),"revision":controlled_id(false,n)})).collect::<Vec<_>>()),
                    "invalid interpretation" => record["eligibility"]["interpretationId"] = json!(false),
                    "foreign interpretation" => record["eligibility"]["interpretationId"] = json!(Uuid::new_v4()),
                    "unrecognized evidence" => record["eligibility"]["other"] = json!("extra"),
                    "wrong captured wording" => {
                        edits[0]["text"] = json!("New hidden paragraph.");
                        record["sectionMembership"]["omitted"][0]["effectiveParagraphs"][0] = json!("New hidden paragraph.");
                    }
                    "crossed selected revision" => record["eligibility"]["selectedFacts"] =
                        json!([{"id":hidden.id,"revision":Uuid::new_v4()}]),
                    _ => unreachable!(),
                }
                reseal_material(&path, &held, record, false);
                let unchanged = fs::read(&path).unwrap();
                if page().unwrap()["reviews"][0]["state"] != "unreadable_review" {
                    accepted.push(case);
                }
                assert!(exact().is_err());
                assert_eq!(fs::read(&path).unwrap(), unchanged);
                fs::write(&path, &baseline).unwrap();
            }
            replace_support(&root, original);
            assert_eq!(exact().unwrap(), healthy);
            assert!(registered.presented.lock().unwrap().is_empty());
            assert!(registered.draft_presented.lock().unwrap().is_empty());
            assert!(
                accepted.is_empty(),
                "Contradictory evidence passed: {accepted:?}"
            );
        },
    );
}

#[test]
fn a_later_wording_change_preserves_one_hidden_source_through_reorder_and_restore() {
    registered_test(
        "a_later_wording_change_preserves_one_hidden_source_through_reorder_and_restore",
        |root, window, registered| {
            let first =
                tauri::async_runtime::block_on(section_revisions::reviewed_sections(&root, false));
            let hidden = &first.head.order[1];
            let parent = author_occurrence(&root, &first, hidden, 1, "Verified the consignment.");
            let omitted = membership_save(&root, &parent, omit(&parent, hidden));
            let changed = author_occurrence(
                &root,
                &omitted,
                &first.head.order[2],
                1,
                "Counted incoming parcels.",
            );
            let page = || {
                invoke(
                    &window,
                    json!({"goalId":first.binding.scope.context.selection.goal_id,"before":null}),
                )
            };
            let earlier = [&first.root, &first.head.operation, &parent.head.operation];
            let detach = || earlier.map(|operation| remove_support(&root, operation));
            let missing = detach();
            let previous = remove_support(&root, &omitted.head.operation);
            assert_eq!(
                page().unwrap(),
                json!({"reviews":[missing_item(&changed)],"nextBefore":null})
            );
            let path = root.join(crate::campaign_materials::FILE);
            let baseline = fs::read(&path).unwrap();
            // A different visible fact now has its own legitimate edit. Compare the two
            // hidden anchors with each other, even though the overlay digest changed.
            let mut record = json!(changed.review.draft);
            let edit = record["authoredWording"]["edits"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|edit| {
                    edit["anchor"]["factId"] == hidden.id && edit["anchor"]["emittedOrdinal"] == 2
                })
                .unwrap();
            edit["confirmedSourceDigest"] = json!("0".repeat(64));
            reseal_material(&path, &changed, record, false);
            let damaged = fs::read(&path).unwrap();
            let rejected = page().unwrap()["reviews"][0]["state"] == "unreadable_review";
            assert_eq!(fs::read(&path).unwrap(), damaged);
            fs::write(&path, baseline).unwrap();
            replace_support(&root, previous);
            // When the parent material is present, even an internally consistent rewrite
            // of every hidden digest still contradicts the retained occurrence evidence.
            let baseline = fs::read(&path).unwrap();
            let mut record = json!(changed.review.draft);
            for edit in record["authoredWording"]["edits"].as_array_mut().unwrap() {
                if edit["anchor"]["factId"] == hidden.id {
                    edit["confirmedSourceDigest"] = json!("0".repeat(64));
                }
            }
            reseal_material(&path, &changed, record, false);
            let damaged = fs::read(&path).unwrap();
            let crossed_parent = page().unwrap()["reviews"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| {
                    row["state"] == "unreadable_review"
                        && row["operationId"] == json!(changed.head.operation.operation_id)
                });
            assert_eq!(fs::read(&path).unwrap(), damaged);
            fs::write(&path, baseline).unwrap();
            for row in missing {
                replace_support(&root, row);
            }
            let reversed = changed.head.order.iter().rev().cloned().collect();
            let moved = membership_save(&root, &changed, request(&changed, reversed));
            let mut order = moved.head.order.clone();
            order.push(hidden.clone());
            let restored = membership_save(&root, &moved, restore(&moved, hidden, order));
            let healthy = page().unwrap();
            let missing = detach();
            let mut held = [&omitted, &changed, &moved, &restored];
            held.sort_by_key(|view| std::cmp::Reverse(view.head.operation.operation_id));
            let unchanged = fs::read(&path).unwrap();
            assert_eq!(
                page().unwrap(),
                json!({"reviews":held.map(missing_item),"nextBefore":null})
            );
            assert_eq!(fs::read(&path).unwrap(), unchanged);
            for row in missing {
                replace_support(&root, row);
            }
            assert_eq!(page().unwrap(), healthy);
            assert!(registered.presented.lock().unwrap().is_empty());
            assert!(registered.draft_presented.lock().unwrap().is_empty());
            assert!(
                rejected,
                "two edits to one hidden source cannot name different source digests"
            );
            assert!(
                crossed_parent,
                "a visible edit cannot replace a hidden source digest"
            );
        },
    );
}

#[test]
fn a_missing_immediate_parent_does_not_erase_an_earlier_omission_capture() {
    registered_test(
        "a_missing_immediate_parent_does_not_erase_an_earlier_omission_capture",
        |root, window, registered| {
            let first =
                tauri::async_runtime::block_on(section_revisions::reviewed_sections(&root, true));
            let hidden = &first.head.order[1];
            let captured = author_occurrence(&root, &first, hidden, 1, "Verified all deliveries.");
            let omitted = membership_save(&root, &captured, omit(&captured, hidden));
            let mut edit = wording_input(&omitted, "Checked the inventory log.");
            edit.request_id = controlled_id(false, 1);
            edit.target.fact_id.clone_from(&first.head.order[2].id);
            edit.target
                .fact_revision
                .clone_from(&first.head.order[2].revision);
            let reviewed = wording::review(&root, edit).unwrap();
            wording::stage(&root, approved_wording(&reviewed)).unwrap();
            wording::commit(&root, wording_key(&reviewed)).unwrap();
            let current = reopen(&root, &omitted);
            let goal = &first.binding.scope.context.selection.goal_id;
            let before = first
                .head
                .operation
                .operation_id
                .min(captured.head.operation.operation_id);
            let page = || invoke(&window, json!({"goalId":goal,"before":before}));
            let exact = || {
                invoke(
                    &window,
                    json!({"goalId":goal,"before":null,"operationId":current.head.operation.operation_id}),
                )
            };
            let complete = exact().unwrap();
            let original = remove_support(&root, &first.root);
            let parent = remove_support(&root, &omitted.head.operation);
            let expected = json!({"reviews":[missing_item(&current)],"nextBefore":null});
            assert_eq!(page().unwrap(), expected);
            let path = root.join(crate::campaign_materials::FILE);
            let intact = fs::read(&path).unwrap();
            let mut accepted = Vec::new();
            let mut require_refusal = |case| {
                let unchanged = fs::read(&path).unwrap();
                if page().unwrap()["reviews"][0]["state"] != "unreadable_review" {
                    accepted.push(case);
                }
                assert!(exact().is_err());
                assert_eq!(fs::read(&path).unwrap(), unchanged);
                fs::write(&path, &intact).unwrap();
            };
            for case in [
                "source digest",
                "original text",
                "missing occurrence",
                "eligibility",
            ] {
                let mut record = json!(current.review.draft);
                let edits = record["authoredWording"]["edits"].as_array_mut().unwrap();
                match case {
                    "missing occurrence" => edits.retain(|edit| {
                        edit["anchor"]["factId"] != hidden.id
                            || edit["anchor"]["emittedOrdinal"] != 2
                    }),
                    "eligibility" => record["eligibility"]["selectedFacts"] = json!([hidden]),
                    _ => {
                        let key = if case == "source digest" {
                            "confirmedSourceDigest"
                        } else {
                            "originalTextSha256"
                        };
                        for edit in edits
                            .iter_mut()
                            .filter(|edit| edit["anchor"]["factId"] == hidden.id)
                        {
                            edit[key] = json!("0".repeat(64));
                        }
                    }
                }
                reseal_material(&path, &current, record, false);
                require_refusal(case);
            }
            for (case, sql) in [
                (
                    "oversized capture",
                    "UPDATE material_reviews SET record=hex(zeroblob(131072)) WHERE operation=?",
                ),
                (
                    "crossed capture",
                    "UPDATE material_reviews SET review_digest=lower(hex(zeroblob(32))) WHERE operation=?",
                ),
                (
                    "damaged bytes",
                    "UPDATE material_reviews SET docx=zeroblob(length(docx)) WHERE operation=?",
                ),
                (
                    "unexpected capture field",
                    "UPDATE material_reviews SET record=json_set(record,'$.other',0) WHERE operation=?",
                ),
            ] {
                assert_eq!(
                    Connection::open(&path)
                        .unwrap()
                        .execute(sql, [captured.head.operation.operation_id.to_string()])
                        .unwrap(),
                    1
                );
                require_refusal(case);
            }
            let absent = remove_support(&root, &captured.head.operation);
            // The removed capture might itself have been the previous cursor.
            let earlier = json!({"goalId":goal,"before":first.head.operation.operation_id});
            assert_eq!(invoke(&window, earlier).unwrap(), expected);
            for row in [original, absent, parent] {
                replace_support(&root, row);
            }
            assert_eq!(exact().unwrap(), complete);
            assert!(registered.presented.lock().unwrap().is_empty());
            assert!(registered.draft_presented.lock().unwrap().is_empty());
            assert!(
                accepted.is_empty(),
                "Ignored retained evidence: {accepted:?}"
            );
        },
    );
}

#[test]
fn a_missing_original_material_keeps_an_all_unavailable_page_and_older_positions() {
    registered_test(
        "a_missing_original_material_keeps_an_all_unavailable_page_and_older_positions",
        |root, window, registered| {
            let goal_id = goal(&root);
            let reviews = Reviews::default();
            let adoption =
                tauri::async_runtime::block_on(draft_order_fixture::retained_panta(&root, goal_id));
            let mut base = material(
                &adoption,
                Kind::Cv,
                vec![
                    fact(&root, "Printed labels."),
                    fact(&root, "Sorted packages."),
                ],
            );
            base.operation_id = Some(controlled_id(false, 1));
            let original = selected(&root, &reviews.review(&root, base).unwrap());
            let mut previous =
                membership_save(&root, &original, omit(&original, &original.head.order[0]));
            let mut expected = vec![missing_item(&previous)];
            for index in 1..20 {
                let mut material = previous.review.draft.clone();
                material.request.operation_id = Some(controlled_id(true, index));
                let revision =
                    write(&root, |db| append_fixture(db, &previous, material.clone())).unwrap();
                previous.head = revision.clone();
                previous.review.operation = revision.operation;
                previous.review.content_digest = keyed_content(&root, &previous.review.operation);
                previous.review.draft = material;
                expected.push(missing_item(&previous));
            }
            expected.reverse();
            let list =
                |before: Option<Uuid>| invoke(&window, json!({"goalId":goal_id,"before":before}));
            let healthy = list(None).unwrap();
            for (full, item) in healthy["reviews"].as_array().unwrap().iter().zip(&expected) {
                assert_eq!(full["operation"], item["operation"]);
            }
            let path = root.join(crate::campaign_materials::FILE);
            let bytes = fs::read(&path).unwrap();
            let original_id = original.root.operation_id;
            for sql in [
                "UPDATE material_reviews SET record='{' WHERE operation=?",
                "UPDATE material_reviews SET record=hex(zeroblob(1048576)) WHERE operation=?",
                "UPDATE material_reviews SET review_digest=lower(hex(zeroblob(32))) WHERE operation=?",
            ] {
                assert_eq!(
                    Connection::open(&path)
                        .unwrap()
                        .execute(sql, [original_id.to_string()])
                        .unwrap(),
                    1
                );
                let held = list(None).unwrap();
                let rows = held["reviews"].as_array().unwrap();
                assert_eq!(rows.len(), expected.len());
                for (row, item) in rows.iter().zip(&expected) {
                    assert_eq!(row["state"], "unreadable_review", "{sql}");
                    assert_eq!(
                        row["operationId"], item["operation"]["operationId"],
                        "{sql}"
                    );
                }
                fs::write(&path, &bytes).unwrap();
            }
            remove_support(&root, &original.root);
            let unchanged = fs::read(&path).unwrap();
            let page =
                list(None).expect("the exact retained root revision survives its missing material");
            assert_eq!(page, json!({"reviews":expected,"nextBefore":null}));
            capture("all-unavailable", &page);
            assert_eq!(fs::read(&path).unwrap(), unchanged);

            let mut next = material(
                &adoption,
                Kind::Cv,
                vec![fact(&root, "Reviewed the shift log.")],
            );
            next.operation_id = Some(controlled_id(true, 50));
            let first = reviews.review(&root, next).unwrap();
            let before = fs::read(&path).unwrap();
            let mixed = list(None).unwrap();
            assert_eq!(mixed["reviews"][0], json!(first));
            assert_eq!(&mixed["reviews"].as_array().unwrap()[1..], &expected[..19]);
            assert_eq!(
                mixed["nextBefore"],
                expected[18]["operation"]["operationId"]
            );
            let older = list(Some(
                serde_json::from_value(mixed["nextBefore"].clone()).unwrap(),
            ))
            .unwrap();
            assert_eq!(older, json!({"reviews":[expected[19]],"nextBefore":null}));
            capture("mixed", &mixed);
            capture("older-unavailable", &older);
            assert_eq!(fs::read(&path).unwrap(), before);
            assert!(registered.presented.lock().unwrap().is_empty());
            assert!(registered.draft_presented.lock().unwrap().is_empty());
        },
    );
}

fn keyed_content(root: &Path, operation: &Operation) -> String {
    lookup_in_test(root, operation).digest
}

/// Twenty five reviews of one goal, newest first.
fn many_reviews(root: &Path, reviews: &Reviews) -> (Uuid, Vec<Operation>) {
    let goal_id = goal(root);
    let adoption =
        tauri::async_runtime::block_on(draft_order_fixture::current_campaign(root, goal_id, "42"));
    let row = material(&adoption, Kind::Cv, vec![fact(root, "Sorted cartons.")]);
    let operations = (0..25)
        .map(|position| {
            let mut row = row.clone();
            row.operation_id = Some(controlled_id(false, 25 - position));
            reviews.review(root, row).unwrap().operation
        })
        .collect();
    (goal_id, operations)
}

#[test]
fn one_unreadable_record_keeps_its_place_and_the_rest_of_history_open() {
    registered_test(
        "one_unreadable_record_keeps_its_place_and_the_rest_of_history_open",
        |root, window, reviews| {
            let (goal, operations) = many_reviews(&root, &reviews);
            let third = operations[2].operation_id;
            let twentieth = operations[19].operation_id;
            let path = root.join(crate::campaign_materials::FILE);
            let baseline = fs::read(&path).unwrap();
            let page = |before: Option<Uuid>, history: bool| {
                let mut input = json!({"goalId":goal,"before":before});
                if history {
                    input["view"] = json!("document_history");
                }
                invoke(&window, input)
            };
            let healthy = page(None, false).unwrap();
            let older = page(Some(twentieth), false).unwrap();
            assert_eq!(older["reviews"].as_array().unwrap().len(), 5);
            let damage = |sql: &str, id: Uuid| {
                fs::write(&path, &baseline).unwrap();
                assert_eq!(
                    Connection::open(&path)
                        .unwrap()
                        .execute(sql, [id.to_string()])
                        .unwrap(),
                    1
                );
            };
            for (sql, kind, reason) in [
                (
                    "UPDATE material_reviews SET record='{' WHERE operation=?",
                    json!(null),
                    "damaged",
                ),
                (
                    "UPDATE material_reviews SET docx=zeroblob(length(docx)) WHERE operation=?",
                    json!("cv"),
                    "damaged",
                ),
                (
                    "UPDATE material_reviews SET review_digest='short' WHERE operation=?",
                    json!("cv"),
                    "damaged",
                ),
                (
                    "UPDATE material_reviews SET review_digest=CAST(X'ff' AS TEXT) WHERE operation=?",
                    json!("cv"),
                    "damaged",
                ),
                (
                    "UPDATE material_reviews SET record=CAST(X'80' AS TEXT) WHERE operation=?",
                    json!(null),
                    "damaged",
                ),
                (
                    // A later version adds a part and computes its digests over it.
                    r#"UPDATE material_reviews SET draft_digest=lower(hex(zeroblob(32))),
                       record=json_set(record,'$.contactDetails',json('{"version":"1"}'))
                       WHERE operation=?"#,
                    json!("cv"),
                    "newer",
                ),
                (
                    r#"UPDATE material_reviews SET
                       record=json_set(record,'$.authoredWording',json('{"version":"2"}'))
                       WHERE operation=?"#,
                    json!("cv"),
                    "newer",
                ),
            ] {
                damage(sql, third);
                let bytes = fs::read(&path).unwrap();
                let held = json!({"state":"unreadable_review","goalId":goal,"operationId":third,
                    "kind":kind,"reason":reason});
                let mut expected = healthy.clone();
                expected["reviews"][2] = held.clone();
                assert_eq!(page(None, false).expect(sql), expected, "{sql}");
                assert_eq!(page(None, true).expect(sql)["reviews"][2], held);
                assert_eq!(page(Some(twentieth), false).unwrap(), older);
                let exact = json!({"goalId":goal,"before":null,"operationId":third});
                assert!(invoke(&window, exact).is_err(), "{sql}");
                assert_eq!(fs::read(&path).unwrap(), bytes);
            }
            // A held twentieth position is still the cursor for the next page.
            damage(
                "UPDATE material_reviews SET review_digest='short' WHERE operation=?",
                twentieth,
            );
            assert_eq!(page(None, false).unwrap()["nextBefore"], json!(twentieth));
            assert_eq!(page(Some(twentieth), false).unwrap(), older);
            assert_eq!(
                page(Some(twentieth), true).unwrap()["reviews"],
                older["reviews"]
            );

            // A store that cannot be read still fails the page.
            fs::write(&path, b"not a database").unwrap();
            assert!(page(None, false).is_err());
            assert!(page(None, true).is_err());
        },
    );
}

#[test]
fn the_known_field_names_judge_only_a_record_which_cannot_be_read() {
    registered_test(
        "the_known_field_names_judge_only_a_record_which_cannot_be_read",
        |root, _, reviews| {
            let (goal, operations) = many_reviews(&root, &reviews);
            let page =
                || serde_json::to_value(reviews.catalogue(&root, goal, None).unwrap()).unwrap();
            let healthy = page();
            let _forgotten = crate::campaign_materials::catalogue::forget_known_fields();
            assert!(page() == healthy);
            // The same names do choose the words once a record cannot be read.
            Connection::open(root.join(crate::campaign_materials::FILE))
                .unwrap()
                .execute(
                    "UPDATE material_reviews SET docx=zeroblob(length(docx)) WHERE operation=?",
                    [operations[2].operation_id.to_string()],
                )
                .unwrap();
            assert_eq!(page()["reviews"][2]["reason"], "newer");
        },
    );
}

#[test]
fn a_review_whose_only_newer_part_is_its_revision_record_is_from_a_later_version() {
    registered_test(
        "a_review_whose_only_newer_part_is_its_revision_record_is_from_a_later_version",
        |root, _, reviews| {
            let goal_id = goal(&root);
            let adoption = tauri::async_runtime::block_on(draft_order_fixture::current_campaign(
                &root, goal_id, "42",
            ));
            let row = material(&adoption, Kind::Cv, vec![fact(&root, "Sorted cartons.")]);
            let review = reviews.review(&root, row).unwrap();
            selected(&root, &review);
            let path = root.join(crate::campaign_materials::FILE);
            assert_eq!(
                Connection::open(&path)
                    .unwrap()
                    .execute(
                        "UPDATE cv_draft_revisions SET record=json_set(record,'$.laterPart',1)
                         WHERE operation=?",
                        [review.operation.operation_id.to_string()],
                    )
                    .unwrap(),
                1
            );
            let bytes = fs::read(&path).unwrap();
            assert_eq!(
                serde_json::to_value(reviews.catalogue(&root, goal_id, None).unwrap()).unwrap(),
                json!({"reviews":[{"state":"unreadable_review","goalId":goal_id,
                    "operationId":review.operation.operation_id,"kind":"cv","reason":"newer"}],
                    "nextBefore":null})
            );
            assert_eq!(fs::read(&path).unwrap(), bytes);
        },
    );
}
