//! Exercise the real document writer, then vary one observed relationship.
use super::*;
use crate::career_documents::{FILE as DOCUMENTS, inspect};

fn profile_copy(root: &Path) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for file in STORES {
        fs::copy(root.join(file), dir.path().join(file)).unwrap();
    }
    dir
}

fn blocked(root: &Path, receipt: &ExportReceipt) {
    let before = files(root);
    for input in references(receipt) {
        assert_eq!(
            reply("main", root, &input),
            json!({"state": "unconfirmed", "reason": "evidence_unavailable"}),
            "an ambiguous original must not confirm on {}",
            input["kind"]
        );
    }
    assert_eq!(files(root), before);
}

fn restore_original(root: &Path, view: &DraftView) -> DraftView {
    let target = &view.head.order[1];
    let hidden = membership_save(root, view, omit(view, target));
    membership_save(
        root,
        &hidden,
        restore(&hidden, target, view.head.order.clone()),
    )
}

fn import_peer(root: &Path, bytes: Vec<u8>) -> StoredDocument {
    let inspection = inspect("Another version.docx", bytes).unwrap();
    DocumentStore::new(root)
        .import(
            &inspection,
            &inspection.metadata().token,
            &inspection.metadata().content_digest,
            "document",
            None,
            &Uuid::new_v4().to_string(),
        )
        .unwrap()
}

fn link(root: &Path, selected: &ExportReceipt, duplicate: Option<&str>) -> ExportReceipt {
    let mut matched: ExportReceipt = serde_json::from_value(json!(selected)).unwrap();
    assert_eq!(
        Connection::open(root.join(DOCUMENTS))
            .unwrap()
            .execute(
                "UPDATE document_versions SET duplicate_of=? WHERE version_id=?",
                params![duplicate, selected.document.file_version_id],
            )
            .unwrap(),
        1
    );
    matched.document.duplicate_of = duplicate.map(str::to_owned);
    matched
}

#[test]
fn another_version_cannot_claim_the_selected_token_or_generated_operation() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let original = tempfile::tempdir().unwrap();
            let root = original.path();
            let view = section_revisions::reviewed_sections(root, panta).await;
            let file = save_and_check(root, &view);
            let peer = import_peer(root, read_saved_bytes(root, &file));
            let hidden = membership_save(root, &view, omit(&view, &view.head.order[1]));
            let other = save_and_check(root, &hidden);
            assert_eq!(
                peer.duplicate_of.as_ref(),
                Some(&file.document.file_version_id)
            );
            assert_ne!(other.document.content_digest, file.document.content_digest);
            confirmed(root, &file);
            let operation = file.revision.operation_id.to_string();
            for id in [&peer.file_version_id, &other.document.file_version_id] {
                for digest in [&file.revision.review_digest, &"d".repeat(64)] {
                    let copy = profile_copy(root);
                    assert_eq!(Connection::open(copy.path().join(DOCUMENTS)).unwrap().execute(
                        "UPDATE document_origins SET kind='generated',review_operation=?,review_digest=? WHERE version_id=?",
                        params![operation,digest,id]).unwrap(),1);
                    blocked(copy.path(), &file);
                }
                let copy = profile_copy(root);
                assert_eq!(Connection::open(copy.path().join(DOCUMENTS)).unwrap().execute(
                    "UPDATE document_versions SET token=(SELECT token FROM document_versions WHERE operation=?) WHERE version_id=?",
                    params![operation,id]).unwrap(),1);
                blocked(copy.path(), &file);
            }
            let copy = profile_copy(root);
            assert_eq!(
                Connection::open(copy.path().join(DOCUMENTS))
                    .unwrap()
                    .execute(
                        "INSERT INTO document_origins VALUES(?,'generated',?,?)",
                        params![
                            Uuid::new_v4().to_string(),
                            operation,
                            file.revision.review_digest
                        ]
                    )
                    .unwrap(),
                1
            );
            blocked(copy.path(), &file);
            // A conflict between two other operations is not evidence against this one.
            let db = Connection::open(root.join(DOCUMENTS)).unwrap();
            assert_eq!(db.execute("UPDATE document_origins SET kind='generated',review_operation=?,review_digest=? WHERE version_id=?",
                params![other.revision.operation_id.to_string(),other.revision.review_digest,peer.file_version_id]).unwrap(),1);
            assert_eq!(db.execute("UPDATE document_versions SET token=(SELECT token FROM document_versions WHERE version_id=?) WHERE version_id=?",
                params![peer.file_version_id,other.document.file_version_id]).unwrap(),1);
            drop(db);
            confirmed(root, &file);
            blocked(root, &other);
        }
    });
}

#[test]
fn a_duplicate_depends_on_its_first_match_and_not_an_intermediate_peer() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            for provided in [false, true] {
                let profile = tempfile::tempdir().unwrap();
                let root = profile.path();
                let view = section_revisions::reviewed_sections(root, panta).await;
                let material = lookup_in_test(root, &view.head.operation);
                let a = if provided {
                    Some(import_peer(root, material.bytes))
                } else {
                    None
                };
                let first = save_and_check(root, &view);
                let first_id = &a.as_ref().unwrap_or(&first.document).file_version_id;
                let second_view = restore_original(root, &view);
                let b = save_and_check(root, &second_view);
                let third_view = restore_original(root, &second_view);
                let c = save_and_check(root, &third_view);
                assert_eq!(b.document.duplicate_of.as_ref(), Some(first_id));
                assert_eq!(c.document.duplicate_of.as_ref(), Some(first_id));
                for file in [&first, &b, &c] {
                    confirmed(root, file);
                }
                for target in [
                    None,
                    Some(b.document.file_version_id.as_str()),
                    Some(c.document.file_version_id.as_str()),
                ] {
                    let copy = profile_copy(root);
                    let changed = link(copy.path(), &b, target);
                    confirmed(copy.path(), &first);
                    confirmed(copy.path(), &c);
                    blocked(copy.path(), &changed);
                }
                let indirect = profile_copy(root);
                let changed = link(indirect.path(), &c, Some(&b.document.file_version_id));
                blocked(indirect.path(), &changed);
                for sql in [
                    "DELETE FROM document_origins WHERE version_id=?",
                    "UPDATE document_origins SET kind='generated', review_operation='wrong', review_digest='wrong' WHERE version_id=?",
                    "UPDATE document_versions SET bytes=zeroblob(byte_length) WHERE version_id=?",
                    "DELETE FROM document_versions WHERE version_id=?",
                ] {
                    let copy = profile_copy(root);
                    assert_eq!(
                        Connection::open(copy.path().join(DOCUMENTS))
                            .unwrap()
                            .execute(sql, [first_id])
                            .unwrap(),
                        1
                    );
                    blocked(copy.path(), &c);
                }
                if !provided {
                    let backward = link(root, &first, Some(&b.document.file_version_id));
                    blocked(root, &backward);
                    blocked(root, &b);
                    blocked(root, &c);
                    let _ = link(root, &b, None);
                    blocked(root, &backward);
                }
            }
        }
    });
}

#[test]
fn original_private_token_must_still_match_at_release() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let view = section_revisions::reviewed_sections(root, panta).await;
            let receipt = save_and_check(root, &view);
            confirmed(root, &receipt);
            let inputs = references(&receipt);
            let observed = inputs.each_ref().map(|input| {
                saved_binding::Lookup::parse("main", input)
                    .unwrap()
                    .observe(root)
                    .unwrap()
            });
            let token = Uuid::new_v4().to_string();
            let op = receipt.revision.operation_id.to_string();
            for (file, statement) in [
                (
                    FILE,
                    "UPDATE material_reviews SET token=? WHERE operation=? AND token<>?",
                ),
                (
                    DOCUMENTS,
                    "UPDATE document_versions SET token=? WHERE operation=? AND token<>?",
                ),
            ] {
                assert_eq!(
                    Connection::open(root.join(file))
                        .unwrap()
                        .execute(statement, params![token, op, token])
                        .unwrap(),
                    1
                );
            }
            let after = files(root);
            for pending in observed {
                assert_eq!(
                    serde_json::to_value(pending.finish()).unwrap(),
                    json!({"state":"unconfirmed","reason":"evidence_unavailable"})
                );
            }
            assert_eq!(after, files(root));
        }
    });
}
