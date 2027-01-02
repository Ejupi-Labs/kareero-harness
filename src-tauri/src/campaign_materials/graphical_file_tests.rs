use super::*;
use crate::{
    campaign_materials::draft_order::{graphical_file as native, layout_preview},
    career_documents::{DocumentMember, DocumentOrigin, DocumentStore},
};
use serde_json::Value;

#[path = "retained_photo_tests.rs"]
mod retained_photo_journey;

fn composition(view: &DraftView, widths: &str) -> Value {
    json!({"binding": view.binding, "root": view.root, "revision": view.head.operation,
        "layout": {"profile":"two_columns_v1", "widths": widths, "startNext": view.head.order.get(1)}})
}

fn review_request(root: &Path, composition: &Value, request_id: Uuid) -> (Value, Vec<u8>) {
    let (preview, bytes) =
        layout_preview::preview_bytes(root, layout_preview::Input::parse(composition).unwrap())
            .unwrap();
    let preview = serde_json::to_value(preview).unwrap();
    (
        json!({"kind":"review", "requestId":request_id, "composition":composition,
        "photo":"off", "contentDigest":preview["contentDigest"], "byteLength":preview["byteLength"]}),
        bytes,
    )
}

fn apply(reviews: &Reviews, root: &Path, value: &Value) -> Result<native::GraphicalReview, Error> {
    match native::handle(reviews, root, native::Input::parse(value)?)? {
        Some(native::Response::Review(review)) => Ok(*review),
        _ => Err(Error::ReviewUnavailable),
    }
}

fn save_request(goal: Uuid, operation: &Operation) -> Value {
    json!({"kind":"save", "goalId":goal, "operation":operation})
}

fn readback(root: &Path, goal: Uuid, operation: &Operation) -> native::GraphicalReview {
    native::check(
        root,
        goal,
        operation.operation_id,
        Some(&operation.review_digest),
    )
    .unwrap()
    .unwrap()
}

fn state(record: &native::GraphicalReview) -> Value {
    serde_json::to_value(record).unwrap()["state"].clone()
}

fn stored_bytes(root: &Path, file: &crate::career_documents::StoredDocument) -> Vec<u8> {
    DocumentStore::new(root)
        .read_verified_members(&[DocumentMember {
            file_version_id: file.file_version_id.clone(),
            filename: file.filename.clone(),
            content_digest: file.content_digest.clone(),
        }])
        .unwrap()
        .pop()
        .unwrap()
        .bytes
}

fn file_count(root: &Path) -> usize {
    DocumentStore::new(root)
        .list_documents(None)
        .unwrap()
        .documents
        .len()
}

#[test]
fn exact_graphical_review_save_and_cold_read_keep_plain_and_equal_byte_siblings_distinct() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = if panta {
                draft_order_fixture::retained_panta(root, goal_id).await
            } else {
                draft_order_fixture::current_campaign(root, goal_id, "42").await
            };
            let reviews = Reviews::default();
            let original = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
            present_file(&reviews, root, export(&original)).unwrap();
            let plain = save_file(&reviews, root, export(&original)).unwrap();
            let plain_bytes = stored_bytes(root, &plain.document);
            let head = append_authored_paragraph(root, &original, "Contrôle & <six> 𐀀e\u{301}");
            let composition = composition(&head, "wider_left");
            let (request, expected) = review_request(root, &composition, Uuid::new_v4());
            assert_ne!(expected, plain_bytes);
            let before = material_counts(root);
            let count = file_count(root);
            let review = apply(&reviews, root, &request).unwrap();
            assert_eq!(
                review.operation.operation_id.to_string(),
                request["requestId"]
            );
            assert_eq!(review.content_digest, request["contentDigest"]);
            assert!(review.document.is_none());
            assert_eq!(
                serde_json::to_value(&review).unwrap(),
                json!({
                    "operation":review.operation, "composition":composition, "photo":"off", "paragraphs":head.review.draft.paragraphs,
                    "byteLength":expected.len(), "contentDigest":request["contentDigest"], "state":"reviewed", "document":null, "origin":null,
                })
            );
            assert_eq!(material_counts(root), before);
            assert_eq!(file_count(root), count);
            let frozen: Vec<u8> = read(root, |db| {
                db.query_row(
                    "SELECT docx FROM graphical_cv_reviews WHERE operation=?",
                    [review.operation.operation_id.to_string()],
                    |row| row.get(0),
                )
                .map_err(|_| Error::StoreUnavailable)
            })
            .unwrap()
            .unwrap();
            assert_eq!(frozen, expected);
            let materials = root.join(crate::campaign_materials::FILE);
            let before_check = fs::read(&materials).unwrap();
            let lost = native::check(root, goal_id, review.operation.operation_id, None)
                .unwrap()
                .unwrap();
            assert_eq!(state(&lost), "reviewed");
            assert_eq!(fs::read(&materials).unwrap(), before_check);
            let save = save_request(goal_id, &review.operation);
            let cold = Reviews::default();
            assert!(apply(&cold, root, &save).is_err());
            assert_eq!(file_count(root), count);
            let replayed = apply(&cold, root, &request).unwrap();
            assert_eq!(replayed.operation, review.operation);
            let saved = apply(&cold, root, &save).unwrap();
            let file = saved.document.clone().unwrap();
            assert_eq!(state(&saved), "saved");
            assert_eq!(file.filename, "CV variant.docx");
            assert_eq!(stored_bytes(root, &file), expected);
            let (_, origin) = DocumentStore::new(root)
                .document_operation(&file.file_version_id, &file.content_digest)
                .unwrap();
            assert_eq!(
                origin,
                DocumentOrigin::Generated {
                    review_operation: review.operation.operation_id.to_string(),
                    review_digest: review.operation.review_digest.clone()
                }
            );
            let second_request = review_request(root, &composition, Uuid::new_v4()).0;
            let sibling_review = apply(&reviews, root, &second_request).unwrap();
            assert_ne!(sibling_review.operation, review.operation);
            let sibling = apply(
                &reviews,
                root,
                &save_request(goal_id, &sibling_review.operation),
            )
            .unwrap();
            let sibling_file = sibling.document.unwrap();
            assert_eq!(stored_bytes(root, &sibling_file), expected);
            assert_ne!(sibling_file.file_version_id, file.file_version_id);
            assert_eq!(
                sibling_file.duplicate_of.as_ref(),
                Some(&file.file_version_id)
            );
            assert_eq!(file_count(root), count + 2);
            assert_eq!(stored_bytes(root, &plain.document), plain_bytes);
            let advanced = stage(
                root,
                super::request(&head, head.head.order.iter().rev().cloned().collect()),
            )
            .unwrap();
            settle(root, &advanced).unwrap();
            let before_check = fs::read(&materials).unwrap();
            let verified = readback(root, goal_id, &review.operation);
            assert_eq!(verified.document, Some(file.clone()));
            let history = Reviews::default();
            let page =
                serde_json::to_value(history.mixed_catalogue(None, root, goal_id, None).unwrap())
                    .unwrap();
            let rows = page["reviews"].as_array().unwrap();
            let graphical = rows
                .iter()
                .filter(|row| row["state"] == "graphical_cv")
                .collect::<Vec<_>>();
            assert_eq!(graphical.len(), 2);
            {
                // Records which read well are not judged by the known field names.
                let _forgotten = crate::campaign_materials::catalogue::forget_known_fields();
                let again = history.mixed_catalogue(None, root, goal_id, None).unwrap();
                assert!(serde_json::to_value(again).unwrap() == page);
            }
            for (reviewed, document) in [(&review, &file), (&sibling_review, &sibling_file)] {
                let expected = json!(reviewed.operation);
                let entry = graphical
                    .iter()
                    .find(|row| row["review"]["operation"] == expected)
                    .unwrap();
                let embedded = &entry["review"];
                assert_eq!(embedded["state"], "saved");
                assert_eq!(embedded["document"], json!(document));
                assert_eq!(embedded["composition"], composition);
                assert_eq!(embedded["photo"], "off");
                let origin = crate::campaign_materials::document_origin(
                    root,
                    &document.file_version_id,
                    &document.content_digest,
                )
                .unwrap();
                assert_eq!(
                    serde_json::to_value(origin).unwrap(),
                    json!({"kind":"graphical_cv","review":embedded})
                );
            }
            assert!(
                rows.iter()
                    .any(|row| row["document"] == json!(plain.document))
            );
            let strict =
                serde_json::to_value(history.catalogue(root, goal_id, None).unwrap()).unwrap();
            assert_eq!(strict["reviews"].as_array().unwrap().len() + 2, rows.len());
            assert!(
                crate::campaign_materials::document_origin(
                    root,
                    &file.file_version_id,
                    &plain.document.content_digest
                )
                .is_err()
            );
            assert_eq!(
                readback(root, goal_id, &sibling_review.operation).document,
                Some(sibling_file)
            );
            assert_eq!(
                apply(&Reviews::default(), root, &save).unwrap().document,
                Some(file)
            );
            assert_eq!(fs::read(&materials).unwrap(), before_check);
            assert_eq!(file_count(root), count + 2);
            assert_eq!(
                check_file(root, export(&original)).unwrap().document,
                Some(plain.document)
            );
            let from_history = || ReadInput {
                context: head.binding.scope.context.clone(),
                draft_id: Some(head.binding.draft_id),
                review: Some(head.head.operation.clone()),
            };
            let latest = read_draft(root, from_history()).unwrap().unwrap();
            assert!(latest.head.ordinal > head.head.ordinal);
            // A damaged current pointer cannot turn a previous draft into the
            // live editor for this review. Its saved file remains historical.
            let bound = store(root, true).unwrap().unwrap();
            assert_eq!(
                bound
                    .db
                    .execute(
                        "UPDATE cv_drafts SET head=? WHERE id=?",
                        params![
                            original.head.operation.operation_id.to_string(),
                            head.binding.draft_id.to_string()
                        ],
                    )
                    .unwrap(),
                1
            );
            drop(bound);
            assert!(read_draft(root, from_history()).is_err());
            assert_eq!(
                readback(root, goal_id, &review.operation).document,
                verified.document
            );
        }
    });
}

/// An empty file of this user under the document store's name, with or without
/// the journal which SQLite had not synced yet.
fn stop_the_first_document_save(root: &Path, journal: bool) {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(root.join("career-documents.sqlite3")).unwrap();
    if journal {
        std::io::Write::write_all(
            &mut options
                .open(root.join("career-documents.sqlite3-journal"))
                .unwrap(),
            &[0; 512],
        )
        .unwrap();
    }
}

#[test]
fn a_two_column_save_after_a_stopped_first_document_save_takes_one_attempt() {
    tauri::async_runtime::block_on(async {
        for journal in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
            let reviews = Reviews::default();
            let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
            stop_the_first_document_save(root, journal);
            let (request, bytes) =
                review_request(root, &composition(&view, "equal"), Uuid::new_v4());
            let review = apply(&reviews, root, &request).unwrap();
            assert_eq!(state(&review), "reviewed");
            let save = save_request(goal_id, &review.operation);
            let saved = apply(&reviews, root, &save).unwrap();
            assert_eq!(state(&saved), "saved");
            let file = saved.document.clone().unwrap();
            assert!(stored_bytes(root, &file) == bytes);
            assert_eq!(apply(&reviews, root, &save).unwrap().document, Some(file));
            assert_eq!(file_count(root), 1);
        }
    });
}

#[test]
fn a_store_saved_between_the_claim_and_its_creation_gets_no_two_column_file() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        stop_the_first_document_save(root, false);
        let (request, _) = review_request(root, &composition(&view, "equal"), Uuid::new_v4());
        let review = apply(&reviews, root, &request).unwrap();
        let documents = root.join("career-documents.sqlite3");
        let mut other = Vec::new();
        let result =
            native::save_with_hook(&reviews, root, goal_id, review.operation.clone(), |point| {
                if point == native::SavePoint::AfterClaim {
                    let item = crate::career_documents::inspect(
                        "other.txt",
                        b"Saved by another window".to_vec(),
                    )
                    .unwrap();
                    DocumentStore::new(root)
                        .import(
                            &item,
                            &item.metadata().token,
                            &item.metadata().content_digest,
                            "narrative",
                            None,
                            &Uuid::new_v4().to_string(),
                        )
                        .unwrap();
                    other = fs::read(&documents).unwrap();
                }
                Ok(())
            });
        assert!(matches!(result, Err(Error::WriteOutcomeUnknown)));
        assert!(fs::read(&documents).unwrap() == other);
        assert_eq!(file_count(root), 1);
        let again = apply(&reviews, root, &save_request(goal_id, &review.operation)).unwrap();
        assert_eq!(state(&again), "save_pending");
        assert_eq!(file_count(root), 1);
    });
}

#[test]
fn original_claim_is_never_restarted_and_committed_import_reconciles_without_receipt_write() {
    tauri::async_runtime::block_on(async {
        for after_import in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
            let reviews = Reviews::default();
            let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
            let (request, bytes) =
                review_request(root, &composition(&view, "equal"), Uuid::new_v4());
            let review = apply(&reviews, root, &request).unwrap();
            let count = file_count(root);
            let boundary = if after_import {
                native::SavePoint::AfterImport
            } else {
                native::SavePoint::AfterClaim
            };
            let _ = native::save_with_hook(
                &reviews,
                root,
                goal_id,
                review.operation.clone(),
                |point| {
                    if point == boundary {
                        // This callback runs after the durable boundary. Page
                        // retirement must leave the original claim recoverable.
                        reviews.graphical_presented.page_replaced();
                        Err(Error::WriteOutcomeUnknown)
                    } else {
                        Ok(())
                    }
                },
            );
            let materials = root.join(crate::campaign_materials::FILE);
            let after = fs::read(&materials).unwrap();
            let observed = readback(root, goal_id, &review.operation);
            let expected = if after_import {
                "saved"
            } else {
                "save_pending"
            };
            assert_eq!(state(&observed), expected);
            if after_import {
                let file = observed.document.as_ref().unwrap();
                assert_eq!(stored_bytes(root, file), bytes);
                let result =
                    read_saved(root, &saved_read_request(goal_id, &review.operation, file))
                        .unwrap();
                assert_eq!(result["paragraphs"], json!(decoded_word_paragraphs(&bytes)));
                assert!(result["previewPng"].is_null());
            } else {
                assert!(observed.document.is_none());
                let pending = json!({"kind":"read_saved_file", "goalId":goal_id, "operation":review.operation,
                    "fileVersionId":Uuid::new_v4(), "contentDigest":review.content_digest, "byteLength":bytes.len()});
                assert!(read_saved(root, &pending).is_err());
            }
            let again = apply(&reviews, root, &save_request(goal_id, &review.operation)).unwrap();
            assert_eq!(state(&again), expected);
            assert_eq!(again.document, observed.document);
            assert_eq!(fs::read(&materials).unwrap(), after);
            assert_eq!(file_count(root), count + usize::from(after_import));
        }
    });
}

#[test]
fn replacing_the_page_retires_authority_even_after_an_identical_successor_review() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let (request, expected) =
            review_request(root, &composition(&view, "equal"), Uuid::new_v4());
        let review = apply(&reviews, root, &request).unwrap();
        let save = save_request(goal_id, &review.operation);
        // Bind the original request before its blocking worker runs.
        let original_page = reviews.graphical_presented.page().unwrap();
        let delayed_save = || {
            native::handle_on_page(
                &reviews,
                root,
                native::Input::parse(&save).unwrap(),
                Some(original_page),
            )
        };
        let materials = root.join(crate::campaign_materials::FILE);
        let before = fs::read(&materials).unwrap();
        let count = file_count(root);

        reviews.graphical_presented.page_replaced();
        assert_eq!(
            state(&readback(root, goal_id, &review.operation)),
            "reviewed"
        );
        assert!(apply(&reviews, root, &save).is_err());
        assert_eq!(fs::read(&materials).unwrap(), before);
        assert_eq!(file_count(root), count);

        let successor = apply(&reviews, root, &request).unwrap();
        assert_eq!(successor.operation, review.operation);
        assert!(delayed_save().is_err());
        assert_eq!(fs::read(&materials).unwrap(), before);
        assert_eq!(file_count(root), count);

        reviews.graphical_presented.page_replaced();
        reviews.graphical_presented.page_replaced();
        assert!(apply(&reviews, root, &save).is_err());
        assert_eq!(fs::read(&materials).unwrap(), before);

        let fresh = apply(&reviews, root, &request).unwrap();
        assert_eq!(fresh.operation, review.operation);
        let saved = apply(&reviews, root, &save).unwrap().document.unwrap();
        assert_eq!(stored_bytes(root, &saved), expected);
        assert_eq!(file_count(root), count + 1);
    });
}

#[test]
fn a_delayed_review_cannot_grant_save_to_the_successor_page() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let (request, _) = review_request(root, &composition(&view, "equal"), Uuid::new_v4());
        let review = apply(&reviews, root, &request).unwrap();
        let delayed_review = native::Input::parse(&request).unwrap();
        let original_page = reviews.graphical_presented.page().unwrap();

        reviews.graphical_presented.page_replaced();
        let materials = root.join(crate::campaign_materials::FILE);
        let before = fs::read(&materials).unwrap();
        let count = file_count(root);
        assert!(
            native::handle_on_page(&reviews, root, delayed_review, Some(original_page)).is_err()
        );
        let recovered = readback(root, goal_id, &review.operation);
        assert_eq!(recovered.operation, review.operation);
        assert_eq!(state(&recovered), "reviewed");
        assert!(apply(&reviews, root, &save_request(goal_id, &review.operation)).is_err());
        assert_eq!(fs::read(&materials).unwrap(), before);
        assert_eq!(file_count(root), count);
    });
}

#[test]
fn page_retirement_before_claim_commit_rolls_back_the_tentative_marker() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let (request, _) = review_request(root, &composition(&view, "equal"), Uuid::new_v4());
        let review = apply(&reviews, root, &request).unwrap();
        let materials = root.join(crate::campaign_materials::FILE);
        let before = fs::read(&materials).unwrap();
        let count = file_count(root);
        let mut reached = false;

        let result =
            native::save_with_hook(&reviews, root, goal_id, review.operation.clone(), |point| {
                assert_eq!(point, native::SavePoint::BeforeClaimCommit);
                assert!(!reached);
                reached = true;
                // The worker has done its tentative write, but has yet to
                // acquire the page mutex. Retirement can win without a wait.
                reviews.graphical_presented.page_replaced();
                Ok(())
            });
        assert!(reached);
        assert!(matches!(result, Err(Error::ReviewUnavailable)));
        assert_eq!(
            state(&readback(root, goal_id, &review.operation)),
            "reviewed"
        );
        assert_eq!(fs::read(&materials).unwrap(), before);
        assert_eq!(file_count(root), count);
        assert!(apply(&reviews, root, &save_request(goal_id, &review.operation)).is_err());

        let fresh = apply(&reviews, root, &request).unwrap();
        let saved = apply(&reviews, root, &save_request(goal_id, &fresh.operation)).unwrap();
        assert_eq!(state(&saved), "saved");
        assert_eq!(file_count(root), count + 1);
    });
}

#[test]
fn stale_preview_and_foreign_review_or_wire_cannot_reserve_or_import() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let composition = composition(&view, "equal");
        let (request, _) = review_request(root, &composition, Uuid::new_v4());
        let materials = root.join(crate::campaign_materials::FILE);
        let before = fs::read(&materials).unwrap();
        for (field, replacement) in [
            ("photo", json!("on")),
            ("byteLength", json!(0)),
            ("contentDigest", json!("bad")),
            ("requestId", json!("bad")),
        ] {
            let mut bad = request.clone();
            bad[field] = replacement;
            assert!(native::Input::parse(&bad).is_err());
        }
        let mut bad = request.clone();
        bad["contentDigest"] = json!("b".repeat(64));
        assert!(apply(&reviews, root, &bad).is_err());
        let mut bad = request.clone();
        bad["requestId"] = json!(view.root.operation_id);
        assert!(matches!(
            apply(&reviews, root, &bad),
            Err(Error::RequestConflict)
        ));
        let mut bad = request.clone();
        bad["path"] = json!("somewhere");
        assert!(native::Input::parse(&bad).is_err());
        assert_eq!(fs::read(&materials).unwrap(), before);
        let reviewed = apply(&reviews, root, &request).unwrap();
        let head = append_authored_paragraph(root, &view, "Changed saved wording.");
        assert_ne!(head.head.operation, view.head.operation);
        let before = fs::read(&materials).unwrap();
        assert!(apply(&reviews, root, &request).is_err());
        assert!(apply(&reviews, root, &save_request(goal_id, &reviewed.operation)).is_err());
        assert!(
            native::check(root, Uuid::new_v4(), reviewed.operation.operation_id, None).is_err()
        );
        assert!(
            native::check(
                root,
                goal_id,
                reviewed.operation.operation_id,
                Some(&"a".repeat(64))
            )
            .is_err()
        );
        assert_eq!(
            state(&readback(root, goal_id, &reviewed.operation)),
            "reviewed"
        );
        assert_eq!(fs::read(&materials).unwrap(), before);
        assert_eq!(file_count(root), 0);
    });
}

#[test]
fn a_full_width_narrative_without_a_retained_body_cannot_be_reviewed_as_graphical_file() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let narrative = crate::career_documents::inspect(
            "Narrative.txt",
            b"Synthetic opening paragraph".to_vec(),
        )
        .unwrap();
        let stored = DocumentStore::new(root)
            .import(
                &narrative,
                &narrative.metadata().token,
                &narrative.metadata().content_digest,
                "narrative",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let mut initial = material(
            &adoption,
            Kind::Cv,
            vec![fact(root, "Synthetic contribution")],
        );
        initial.narrative = Some(crate::campaign_materials::NarrativeChoice {
            file_version_id: stored.file_version_id,
            content_digest: stored.content_digest,
            excerpt: "Synthetic opening paragraph".into(),
        });
        let original = selected(root, &reviews.review(root, initial).unwrap());
        let mut remove = request(&original, Vec::new());
        remove.intent = OrderIntent::OmitSection {
            target: original.head.order[0].clone(),
        };
        let removing = stage(root, remove).unwrap();
        settle(root, &removing).unwrap();
        let head = reopen(root, &original);
        assert!(head.head.order.is_empty());
        let (request, _) = review_request(root, &composition(&head, "equal"), Uuid::new_v4());
        let materials = root.join(crate::campaign_materials::FILE);
        let before = fs::read(&materials).unwrap();
        assert!(matches!(
            apply(&reviews, root, &request),
            Err(Error::ReviewUnavailable)
        ));
        assert_eq!(fs::read(&materials).unwrap(), before);
        assert_eq!(file_count(root), 1);
    });
}

fn saved_read_request(
    goal: Uuid,
    operation: &Operation,
    file: &crate::career_documents::StoredDocument,
) -> Value {
    json!({
        "kind":"read_saved_file", "goalId":goal, "operation":operation,
        "fileVersionId":file.file_version_id, "contentDigest":file.content_digest,
        "byteLength":file.byte_length
    })
}

fn read_saved(root: &Path, request: &Value) -> Result<Value, Error> {
    serde_json::to_value(native::handle(
        &Reviews::default(),
        root,
        native::Input::parse(request)?,
    )?)
    .map_err(|_| Error::StoreUnavailable)
}

fn decoded_word_paragraphs(bytes: &[u8]) -> Vec<String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml.split("<w:t xml:space=\"preserve\">")
        .skip(1)
        .map(|part| {
            part.split_once("</w:t>")
                .unwrap()
                .0
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&")
        })
        .collect()
}

fn profile_contents(
    root: &Path,
) -> std::collections::BTreeMap<std::path::PathBuf, Option<Vec<u8>>> {
    fn collect(
        root: &Path,
        dir: &Path,
        files: &mut std::collections::BTreeMap<std::path::PathBuf, Option<Vec<u8>>>,
    ) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            if entry.file_type().unwrap().is_dir() {
                files.insert(relative, None);
                collect(root, &path, files);
            } else {
                files.insert(relative, Some(fs::read(path).unwrap()));
            }
        }
    }
    let mut files = std::collections::BTreeMap::new();
    collect(root, root, &mut files);
    files
}

#[test]
fn saved_file_read_returns_exact_decoded_occurrences_and_rejects_crossed_equal_versions() {
    tauri::async_runtime::block_on(async {
        let empty = tempfile::tempdir().unwrap();
        for panta in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = if panta {
                draft_order_fixture::retained_panta(root, goal_id).await
            } else {
                draft_order_fixture::current_campaign(root, goal_id, "42").await
            };
            let reviews = Reviews::default();
            let repeated = "Contrôle & <six> &lt; 𐀀e\u{301}";
            let source = reviews
                .review(
                    root,
                    material(
                        &adoption,
                        Kind::Cv,
                        vec![
                            fact(root, &format!("{repeated}\n{repeated}")),
                            fact(root, "Final contribution."),
                        ],
                    ),
                )
                .unwrap();
            let draft = selected(root, &source);
            let composition = composition(&draft, "wider_left");
            let (request, _) = review_request(root, &composition, Uuid::new_v4());
            let review = apply(&reviews, root, &request).unwrap();
            let saved = apply(&reviews, root, &save_request(goal_id, &review.operation)).unwrap();
            let file = saved.document.unwrap();
            let bytes = stored_bytes(root, &file);
            let text = decoded_word_paragraphs(&bytes);
            assert_eq!(
                text.iter().filter(|word| word.as_str() == repeated).count(),
                2
            );
            assert_eq!(
                text,
                draft
                    .review
                    .draft
                    .paragraphs
                    .iter()
                    .map(|p| p.text.clone())
                    .collect::<Vec<_>>()
            );
            let original = saved_read_request(goal_id, &review.operation, &file);
            assert!(read_saved(empty.path(), &original).is_err());
            assert!(profile_contents(empty.path()).is_empty());
            let sibling_request = review_request(root, &composition, Uuid::new_v4()).0;
            let sibling_review = apply(&reviews, root, &sibling_request).unwrap();
            let sibling = apply(
                &reviews,
                root,
                &save_request(goal_id, &sibling_review.operation),
            )
            .unwrap()
            .document
            .unwrap();
            assert_eq!(bytes, stored_bytes(root, &sibling));
            assert_ne!(file.file_version_id, sibling.file_version_id);
            let sibling_read = saved_read_request(goal_id, &sibling_review.operation, &sibling);
            let pending = apply(
                &reviews,
                root,
                &review_request(root, &composition, Uuid::new_v4()).0,
            )
            .unwrap();
            let pending_read = saved_read_request(goal_id, &pending.operation, &file);
            let advanced = stage(
                root,
                super::request(&draft, draft.head.order.iter().rev().cloned().collect()),
            )
            .unwrap();
            settle(root, &advanced).unwrap();
            let before = profile_contents(root);
            let expected = json!({"goalId":goal_id,"operation":review.operation,"fileVersionId":file.file_version_id,
                "contentDigest":file.content_digest,"byteLength":file.byte_length,"paragraphs":text,"previewPng":null});
            assert_eq!(read_saved(root, &original).unwrap(), expected);
            assert_eq!(read_saved(root, &original).unwrap(), expected);
            assert_eq!(
                read_saved(root, &sibling_read).unwrap()["fileVersionId"],
                sibling.file_version_id
            );
            for field in [
                "goalId",
                "operation",
                "fileVersionId",
                "contentDigest",
                "byteLength",
            ] {
                let mut missing = original.clone();
                missing.as_object_mut().unwrap().remove(field);
                assert!(read_saved(root, &missing).is_err());
            }
            for (field, value) in [
                ("goalId", json!(Uuid::new_v4())),
                ("fileVersionId", json!(sibling.file_version_id)),
                ("contentDigest", json!("0".repeat(64))),
                ("byteLength", json!(file.byte_length + 1)),
                ("operation", json!(sibling_review.operation)),
                ("path", json!("arbitrary.docx")),
            ] {
                let mut crossed = original.clone();
                crossed[field] = value;
                assert!(read_saved(root, &crossed).is_err());
            }
            let mut crossed = original.clone();
            crossed["operation"]["reviewDigest"] = json!(sibling_review.operation.review_digest);
            assert!(read_saved(root, &crossed).is_err());
            assert!(read_saved(root, &pending_read).is_err());
            assert_eq!(profile_contents(root), before);
            // Damaging the sibling's actual Word XML cannot change the first version's proof.
            let mut damaged = bytes.clone();
            let word = "Contrôle".as_bytes();
            let position = damaged
                .windows(word.len())
                .position(|window| window == word)
                .unwrap();
            damaged[position] = b'X';
            assert_eq!(
                Connection::open(root.join(crate::career_documents::FILE))
                    .unwrap()
                    .execute(
                        "UPDATE document_versions SET bytes=? WHERE version_id=?",
                        params![damaged, sibling.file_version_id]
                    )
                    .unwrap(),
                1
            );
            let after_damage = profile_contents(root);
            assert!(read_saved(root, &sibling_read).is_err());
            assert_eq!(read_saved(root, &original).unwrap(), expected);
            assert_eq!(profile_contents(root), after_damage);
        }
    });
}
