//! Saved Word files stay readable where today's writer gives other bytes with the
//! same contents, as another system does. Each test saves as usual and then reads
//! while the writer writes as the other kind of system. Invented people and work.
use super::*;
use crate::campaign_materials::kept_word_files::write_as_another_system;
use sha2::{Digest, Sha256};

/// Each saved review of the store, with its Word file.
fn reviews(root: &Path) -> Vec<(Operation, Vec<u8>)> {
    read(root, |db| {
        let mut rows = db
            .prepare("SELECT operation,review_digest,docx FROM material_reviews ORDER BY rowid")
            .map_err(|_| Error::StoreUnavailable)?;
        rows.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get(2)?,
            ))
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|_| Error::StoreUnavailable)
    })
    .unwrap()
    .unwrap()
    .into_iter()
    .map(|(id, review_digest, bytes)| {
        let operation = Operation {
            operation_id: Uuid::parse_str(&id).unwrap(),
            review_digest,
        };
        (operation, bytes)
    })
    .collect()
}

/// The same file with the byte which names the system changed.
fn of_another_system(bytes: &[u8]) -> Vec<u8> {
    let mut other = bytes.to_vec();
    let at = (0..other.len())
        .find(|&at| other[at..].starts_with(b"PK\x01\x02"))
        .unwrap()
        + 5;
    other[at] ^= 3;
    other
}

fn replace_file(root: &Path, operation: &Operation, bytes: &[u8], content_digest: Option<&str>) {
    write(root, |db| {
        db.execute(
            "UPDATE material_reviews SET docx=?2,content_digest=coalesce(?3,content_digest) WHERE operation=?1",
            rusqlite::params![operation.operation_id.to_string(), bytes, content_digest],
        )
        .map_err(|_| Error::StoreUnavailable)?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn every_revision_of_an_edited_cv_opens_with_its_saved_file() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (adoption, original) = prepared_without_details(root).await;
        saved_document(root, &original);
        // A reordered revision, then a section left out, which rests on it and on
        // the original, then changed words.
        let reversed = original.head.order.iter().rev().cloned().collect();
        let admitted = stage(root, super::super::super::request(&original, reversed)).unwrap();
        settle(root, &admitted).unwrap();
        let reordered = reopen(root, &original);
        let labels = reordered.head.order[1].clone();
        let hidden = membership_save(root, &reordered, omit(&reordered, &labels));
        let target = hidden.head.order[1].clone();
        let worded = author_occurrence(root, &hidden, &target, 1, "Counted 𐀀 cartons.");
        let receipt = saved_document(root, &worded);
        let saved = reviews(root);

        let _other = write_as_another_system();
        for (operation, bytes) in &saved {
            let stored = lookup(root, operation).unwrap().unwrap();
            assert!(&stored.bytes == bytes, "the saved file is read");
        }
        let listed = Reviews::default()
            .mixed_catalogue(None, root, goal_of(&worded), None)
            .unwrap();
        let listed = serde_json::to_value(listed).unwrap();
        assert_eq!(listed["reviews"].as_array().unwrap().len(), saved.len());
        assert_eq!(
            saved_binding_document(root, &worded.review.draft, &receipt),
            "matches"
        );
        // An edited CV goes only into a packet kept on this computer, which
        // reads the saved file again and is not sent by Kareero.
        saved_packet(root, &adoption, &[(packet::Role::Cv, &receipt.document)]);
        let head = saved
            .iter()
            .find(|(operation, _)| *operation == worded.head.operation)
            .unwrap();
        let file = DocumentStore::new(root)
            .read_verified_members(&[DocumentMember {
                file_version_id: receipt.document.file_version_id.clone(),
                filename: receipt.document.filename.clone(),
                content_digest: receipt.document.content_digest.clone(),
            }])
            .unwrap();
        assert!(file[0].bytes == head.1, "the saved file is kept");
    });
}

pub(super) fn goal_of(view: &DraftView) -> Uuid {
    Uuid::parse_str(&view.review.draft.request.selection.goal_id).unwrap()
}

#[test]
fn a_shortened_cv_is_listed_without_its_original_where_the_writer_differs() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (_, original) = prepared_without_details(root).await;
        let target = original.head.order[1].clone();
        let hidden = membership_save(root, &original, omit(&original, &target));
        write(root, |db| {
            db.execute(
                "DELETE FROM material_reviews WHERE operation=?",
                [original.root.operation_id.to_string()],
            )
            .map_err(|_| Error::StoreUnavailable)
        })
        .unwrap();
        let listed = || {
            let listed = Reviews::default()
                .mixed_catalogue(None, root, goal_of(&hidden), None)
                .unwrap();
            serde_json::to_value(listed).unwrap()
        };
        let here = listed();
        assert_eq!(here["reviews"][0]["state"], "section_unavailable");

        let _other = write_as_another_system();
        assert!(listed() == here, "listed as on the system which saved it");
    });
}

#[test]
fn a_file_with_the_same_parts_and_another_digest_stays_refused() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (_, original) = prepared_without_details(root).await;
        let target = original.head.order[1].clone();
        let worded = author_occurrence(root, &original, &target, 1, "Counted crates.");
        let head = &worded.head.operation;
        let bytes = lookup(root, head).unwrap().unwrap().bytes;
        let other = of_another_system(&bytes);
        assert!(crate::packet_export::same_parts::holds_the_same_parts(
            &other, &bytes
        ));

        replace_file(root, head, &other, None);
        assert_eq!(
            lookup(root, head).map(drop),
            Err(Error::StoreUnavailable),
            "the recorded digest of the file"
        );
        let digest = format!("{:x}", Sha256::digest(&other));
        replace_file(root, head, &other, Some(&digest));
        assert_eq!(
            lookup(root, head).map(drop),
            Err(Error::StoreUnavailable),
            "the review digest over it"
        );
    });
}

#[test]
fn a_saved_personal_letter_and_its_claim_open_where_the_writer_differs() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("personal_letters.sqlite3");
    std::fs::write(
        &path,
        include_bytes!("saved_records/personal_letters.sqlite3"),
    )
    .unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    let (id, review_digest): (String, String) = db
        .query_row(
            "SELECT operation,review_digest FROM material_reviews",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let operation = Operation {
        operation_id: Uuid::parse_str(&id).unwrap(),
        review_digest,
    };
    let (frozen, bytes): (String, Vec<u8>) = db
        .query_row("SELECT frozen,docx FROM letter_file_claims", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();

    let _other = write_as_another_system();
    crate::campaign_materials::prepared_letter::reread_saved_record(&db, &operation).unwrap();
    let check = |bytes: &[u8]| {
        letter_draft::file::verify_saved_claim(&db, &frozen, bytes, |original| {
            let (draft, projection) =
                crate::campaign_materials::prepared_letter::reread_saved_record(&db, original)?;
            Ok((draft, projection))
        })
    };
    check(&bytes).unwrap();
    assert_eq!(
        check(&of_another_system(&bytes)),
        Err(Error::StoreUnavailable)
    );
    // The letter's own review proves its file in the same way.
    let reviewed: Vec<u8> = db
        .query_row("SELECT docx FROM material_reviews", [], |row| row.get(0))
        .unwrap();
    db.execute(
        "UPDATE material_reviews SET docx=?",
        [of_another_system(&reviewed)],
    )
    .unwrap();
    assert_eq!(
        crate::campaign_materials::prepared_letter::reread_saved_record(&db, &operation).map(drop),
        Err(Error::StoreUnavailable)
    );
}

#[test]
fn a_recorded_letter_save_is_checked_against_the_claimed_file() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let fixture = standalone_letter::tests::letter_fixture(root, false).await;
        let anchor = letter_draft::tests::anchor(&fixture, fixture.originals[0].0.clone());
        letter_draft::save(
            root,
            letter_draft::tests::request(
                anchor.clone(),
                None,
                letter_draft::tests::wording("Dear hiring team,", "My reason.", ""),
            ),
        )
        .unwrap();
        let revision = letter_draft::head(root, &anchor.original).unwrap().unwrap();
        let review = serde_json::json!(
            {"anchor":anchor,"revisionId":serde_json::json!(revision)["id"]}
        );
        let shown = serde_json::json!(
            letter_draft::file::review(root, serde_json::from_value(review.clone()).unwrap())
                .unwrap()
        );
        let input = || -> letter_draft::file::FileSaveInput {
            serde_json::from_value(serde_json::json!({"review":review,
                "requestId":"8f1c2f7e-52c4-4a4b-9a43-0f4f5a6a7b8c",
                "reviewDigest":shown["file"]["reviewDigest"]}))
            .unwrap()
        };
        let reply = |result: Result<letter_draft::file::FileReply, Error>| {
            serde_json::json!(result.unwrap())
        };
        let saved = reply(letter_draft::file::save(root, input()));
        assert_eq!(saved["status"], "saved");

        let _other = write_as_another_system();
        for again in [
            reply(letter_draft::file::check(root, input())),
            reply(letter_draft::file::finish(root, input())),
            reply(letter_draft::file::save(root, input())),
        ] {
            assert_eq!(again["status"], "saved");
            assert_eq!(again["file"], saved["file"]);
            assert_eq!(again["document"], saved["document"]);
        }
    });
}

#[test]
fn recorded_wording_requests_stay_readable_where_the_writer_differs() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (_, original) = prepared_without_details(root).await;
        let mut input = wording_input(&original, "Counted crates.");
        input.target.emitted_ordinal = 1;
        let review = wording::review(root, input).unwrap();
        wording::stage(root, approved_wording(&review)).unwrap();
        let committed = wording::commit(root, wording_key(&review)).unwrap();
        let head = reopen(root, &original);
        let mut input = wording_input(&head, "Counted pallets.");
        input.target.emitted_ordinal = 1;
        let next = wording::review(root, input).unwrap();
        let pending = wording::stage(root, approved_wording(&next)).unwrap();

        let _other = write_as_another_system();
        assert!(wording::check(root, &wording_key(&review)).unwrap() == Some(committed));
        assert!(wording::check(root, &wording_key(&next)).unwrap() == Some(pending.clone()));
        assert!(wording::latest(root, head.binding.clone()).unwrap() == Some(pending));
        // The approved file cannot be written here, so nothing is saved.
        assert_eq!(
            wording::commit(root, wording_key(&next)).map(drop),
            Err(Error::StaleEvidence)
        );
        assert!(reopen(root, &original).head == head.head);
    });
}

#[test]
fn a_reviewed_two_column_cv_is_repeated_and_saved_where_the_writer_differs() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let facts = ["Counted cartons.", "Printed labels."];
        let (view, layout) = two_column_layout(root, facts, "equal", None).await;
        let (preview, reviewed) = layout_preview::preview_bytes(root, layout.clone()).unwrap();
        let preview = serde_json::to_value(preview).unwrap();
        let reviews = Reviews::default();
        let answer = |value: &serde_json::Value| {
            let input = graphical_file::Input::parse(value).unwrap();
            serde_json::to_value(graphical_file::handle(&reviews, root, input).unwrap()).unwrap()
        };
        let request = serde_json::json!({"kind":"review", "requestId":Uuid::new_v4(),
            "composition":layout, "photo":"off",
            "contentDigest":preview["contentDigest"], "byteLength":preview["byteLength"]});
        let first = answer(&request);

        let _other = write_as_another_system();
        let again = answer(&request);
        assert_eq!(again["contentDigest"], first["contentDigest"]);
        let saved = answer(&serde_json::json!({"kind":"save",
            "goalId":goal_of(&view), "operation":first["operation"]}));
        assert_eq!(saved["state"], "saved", "{saved}");
        let document: StoredDocument = serde_json::from_value(saved["document"].clone()).unwrap();
        let file = DocumentStore::new(root)
            .read_verified_members(&[DocumentMember {
                file_version_id: document.file_version_id,
                filename: document.filename,
                content_digest: document.content_digest,
            }])
            .unwrap();
        assert!(file[0].bytes == reviewed, "the reviewed file is saved");
    });
}
