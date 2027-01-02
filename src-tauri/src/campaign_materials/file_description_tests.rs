//! What Kareero says about each kind of saved file. Invented people and work.
use super::*;
use crate::{
    campaign_document_packet::file_descriptions::{
        Description, FileKind, Job, NotAdded, Reason, describe_choice, describe_packet, reason,
    },
    profile_facts::ConfirmationInput,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

fn member(role: packet::Role, file: &StoredDocument) -> packet::Member {
    packet::Member {
        role,
        file_version_id: file.file_version_id.clone(),
        filename: file.filename.clone(),
        content_digest: file.content_digest.clone(),
    }
}

fn imported(root: &Path) -> StoredDocument {
    let inspected = crate::career_documents::inspect(
        "synthetic.pdf",
        b"%PDF-1.7\nSynthetic original for this vacancy".to_vec(),
    )
    .unwrap();
    DocumentStore::new(root)
        .import(
            &inspected,
            &inspected.metadata().token,
            &inspected.metadata().content_digest,
            "document",
            None,
            &Uuid::new_v4().to_string(),
        )
        .unwrap()
}

fn word_file(root: &Path, request: Request, details: Option<&DocumentDetails>) -> Review {
    let reviews = Reviews::default();
    let review = reviews
        .review_at_commit(root, request, details, campaign::now)
        .unwrap();
    reviews.present(root, &review.operation).unwrap();
    reviews.save(root, &review.operation).unwrap();
    review
}

fn document_of(root: &Path, review: &Review) -> StoredDocument {
    let stored = lookup(root, &review.operation).unwrap().unwrap();
    crate::campaign_materials::saved_document(root, &review.operation, &stored)
        .unwrap()
        .unwrap()
}

/// A CV with one changed line in a section which it keeps, and one in a
/// section which it leaves out.
fn edited_cv(root: &Path, adoption: &draft_order_fixture::Adoption) -> StoredDocument {
    let request = material(
        adoption,
        Kind::Cv,
        vec![
            fact(root, "Counted test cartons."),
            fact(root, "Printed destination labels."),
        ],
    );
    let review = prepared(&Reviews::default(), root, request).unwrap();
    let view = selected(root, &review);
    let (kept, left_out) = (view.head.order[0].clone(), view.head.order[1].clone());
    let worded = author_occurrence(root, &view, &kept, 1, "Kept invented wording.");
    let worded = author_occurrence(root, &worded, &left_out, 1, "Left out invented wording.");
    let hidden = membership_save(root, &worded, omit(&worded, &left_out));
    let reviews = Reviews::default();
    present_file(&reviews, root, export(&hidden)).unwrap();
    save_file(&reviews, root, export(&hidden)).unwrap().document
}

fn edited_letter(
    root: &Path,
    adoption: &draft_order_fixture::Adoption,
    original: &Review,
) -> StoredDocument {
    let Scope::Campaign(campaign_id) = adoption.scope else {
        panic!("expected a Campaign fixture");
    };
    let anchor = standalone_letter::ActiveAnchor {
        vacancy: standalone_letter::Vacancy::Campaign { campaign_id },
        assessment: adoption.assessment,
        selection: adoption.selection.clone(),
        original: original.operation.clone(),
    };
    letter_draft::save(
        root,
        letter_draft::tests::request(
            anchor.clone(),
            None,
            letter_draft::tests::wording("Dear invented team,", "An invented reason.", ""),
        ),
    )
    .unwrap();
    let revision = letter_draft::head(root, &original.operation)
        .unwrap()
        .unwrap();
    let selected = serde_json::json!(
        {"anchor":anchor,"revisionId":serde_json::json!(revision)["id"]}
    );
    let review = serde_json::json!(
        letter_draft::file::review(root, serde_json::from_value(selected.clone()).unwrap())
            .unwrap()
    );
    let input = serde_json::from_value(serde_json::json!({
        "review": selected, "requestId": Uuid::new_v4(),
        "reviewDigest": review["file"]["reviewDigest"]
    }))
    .unwrap();
    let reply = serde_json::json!(letter_draft::file::save(root, input).unwrap());
    serde_json::from_value(reply["document"].clone()).unwrap()
}

async fn two_column_file(root: &Path) -> StoredDocument {
    let (view, input) = two_column_layout(
        root,
        ["Sorted invented parcels.", "Checked invented weights."],
        "equal",
        Some(&block()),
    )
    .await;
    let (_, bytes) = layout_preview::preview_bytes(root, input.clone()).unwrap();
    let reviews = Reviews::default();
    let handle = |value: serde_json::Value| {
        let input = graphical_file::Input::parse(&value).unwrap();
        let reply = graphical_file::handle(&reviews, root, input).unwrap();
        serde_json::to_value(reply.unwrap()).unwrap()
    };
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let review = handle(serde_json::json!({
        "kind": "review", "requestId": Uuid::new_v4(), "composition": input,
        "photo": "off", "contentDigest": digest, "byteLength": bytes.len()
    }));
    let saved = handle(serde_json::json!({
        "kind": "save", "goalId": view.review.draft.request.selection.goal_id,
        "operation": review["operation"]
    }));
    serde_json::from_value(saved["document"].clone()).unwrap()
}

fn describe(
    root: &Path,
    adoption: &draft_order_fixture::Adoption,
    members: &[packet::Member],
) -> Description {
    describe_choice(
        root,
        adoption.scope,
        adoption.assessment,
        &adoption.selection,
        members,
    )
    .unwrap()
}

/// Every file of the data folder with its bytes.
fn folder(root: &Path) -> BTreeMap<std::path::PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(next) = folders.pop() {
        for entry in std::fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                found.insert(path, bytes);
            }
        }
    }
    found
}

#[test]
fn every_kind_of_saved_file_is_described_by_its_own_record() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        keep_details(root, &invented());
        // The two-column CV has a job of its own, so it is asked about first.
        let two_column = two_column_file(root).await;
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "43").await;
        let cv_request = material(
            &adoption,
            Kind::Cv,
            vec![fact(root, "Recorded invented totals.")],
        );
        let letter_request = material(&adoption, Kind::Letter, cv_request.facts.clone());
        let cv = document_of(root, &word_file(root, cv_request, Some(&block())));
        let letter_review = word_file(root, letter_request, None);
        let letter = document_of(root, &letter_review);
        let changed_cv = edited_cv(root, &adoption);
        let changed_letter = edited_letter(root, &adoption, &letter_review);
        let provided = imported(root);
        let members = [
            member(packet::Role::Other, &provided),
            member(packet::Role::Cv, &cv),
            member(packet::Role::CoverLetter, &letter),
            member(packet::Role::Cv, &changed_cv),
            member(packet::Role::CoverLetter, &changed_letter),
            member(packet::Role::Cv, &two_column),
        ];
        let before = folder(root);
        let answer = describe(root, &adoption, &members);
        assert!(folder(root) == before, "asking wrote something");

        assert_eq!(answer.job, Job::Current);
        assert!(!answer.details_unreadable);
        assert!(answer.saved_not_added.is_empty());
        let drafts: Vec<_> = answer.files.iter().map(|file| file.saved_draft).collect();
        assert_eq!(drafts, [false, false, false, true, false, true]);
        // The page reads these members and no others.
        let page = serde_json::to_value(&answer).unwrap();
        assert!(
            page["files"][0]
                == serde_json::json!({
                    "fileVersionId": provided.file_version_id, "filename": "synthetic.pdf",
                    "role": "other", "kind": "imported", "notAdded": [],
                    "detailsChanged": false, "savedDraft": false, "words": []
                }),
            "the members of a described file changed"
        );
        assert_eq!(page["job"], "current");
        assert_eq!(page["detailsUnreadable"], false);
        assert_eq!(page["savedNotAdded"], serde_json::json!([]));
        assert_eq!(page["files"][4]["reason"], "edited_letter");
        assert_eq!(page["files"][4]["notAdded"], serde_json::json!(["details"]));
        let kinds: Vec<_> = answer.files.iter().map(|file| file.kind).collect();
        assert_eq!(
            kinds,
            [
                FileKind::Imported,
                FileKind::Cv,
                FileKind::CoverLetter,
                FileKind::EditedCv,
                FileKind::EditedLetter,
                FileKind::TwoColumnCv,
            ]
            .map(Some)
        );
        let reasons: Vec<_> = answer.files.iter().map(|file| file.reason).collect();
        assert_eq!(
            reasons,
            [
                None,
                None,
                None,
                None,
                Some(Reason::EditedLetter),
                Some(Reason::TwoColumnCv),
            ]
        );
        // The letter was prepared without details, and its edit keeps none.
        let without = [NotAdded::Details];
        let missing: Vec<_> = answer
            .files
            .iter()
            .map(|file| file.not_added.as_slice())
            .collect();
        assert_eq!(missing, [&[][..], &[], &without, &[], &without, &[]]);
        let changed: Vec<_> = answer
            .files
            .iter()
            .map(|file| file.details_changed)
            .collect();
        assert_eq!(changed, [false, false, true, false, true, false]);
        assert!(
            answer.files[3].words == ["Kept invented wording."],
            "the words of the edited CV are not the ones which it holds"
        );
        assert!(
            answer.files[4].words == ["Dear invented team,", "An invented reason."],
            "the words of the edited letter are not the ones which it holds"
        );
        for index in [0, 1, 2, 5] {
            assert!(answer.files[index].words.is_empty());
        }

        // The list of saved documents marks a file whose record cannot be read,
        // also an edited letter and a two-column CV, and no readable one.
        let listed = |file: &StoredDocument| {
            crate::campaign_materials::is_personal_letter_document(
                root,
                &file.file_version_id,
                &file.content_digest,
            )
        };
        assert!(listed(&changed_letter) == Ok(false));
        assert!(listed(&two_column) == Ok(false));
        let database =
            rusqlite::Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
        for (table, column, file) in [
            ("letter_file_claims", "frozen", &changed_letter),
            ("graphical_cv_reviews", "record", &two_column),
        ] {
            let kept: String = database
                .query_row(&format!("SELECT {column} FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            let write = format!("UPDATE {table} SET {column}=?1");
            database.execute(&write, ["{}"]).unwrap();
            assert!(listed(file).is_err(), "an unreadable record was not marked");
            database.execute(&write, [kept]).unwrap();
            assert!(listed(file) == Ok(false));
        }

        // Other details, of which the name and both ways to answer are gone.
        std::fs::remove_file(root.join("contact-details.json")).unwrap();
        keep_details(
            root,
            &Details {
                place: Some("Invented Town".into()),
                ..Details::default()
            },
        );
        let answer = describe(root, &adoption, &members);
        let changed: Vec<_> = answer
            .files
            .iter()
            .map(|file| file.details_changed)
            .collect();
        assert_eq!(changed, [false, true, true, true, true, true]);
        assert_eq!(
            answer.saved_not_added,
            [NotAdded::Name, NotAdded::EmailOrPhone]
        );
        // The same details again are no change, and none saved is said as such.
        std::fs::remove_file(root.join("contact-details.json")).unwrap();
        assert_eq!(
            describe(root, &adoption, &members).saved_not_added,
            [NotAdded::Details]
        );
        keep_details(root, &invented());
        let changed: Vec<_> = describe(root, &adoption, &members)
            .files
            .iter()
            .map(|file| file.details_changed)
            .collect();
        assert_eq!(changed, [false, false, true, false, true, false]);
        std::fs::remove_file(root.join("contact-details.json")).unwrap();
        keep_details(
            root,
            &Details {
                place: Some("Invented Town".into()),
                ..Details::default()
            },
        );
        let bare = block_of(&Details {
            place: Some("Invented Town".into()),
            ..Details::default()
        });
        let review = word_file(
            root,
            material(
                &adoption,
                Kind::Cv,
                vec![fact(root, "Packed invented crates.")],
            ),
            bare.as_ref(),
        );
        let file = document_of(root, &review);
        let answer = describe(root, &adoption, &[member(packet::Role::Cv, &file)]);
        assert_eq!(
            answer.files[0].not_added,
            [NotAdded::Name, NotAdded::EmailOrPhone]
        );
        assert!(!answer.files[0].details_changed);

        std::fs::write(root.join("contact-details.json"), b"damaged").unwrap();
        let answer = describe(root, &adoption, &members);
        assert!(answer.details_unreadable);
        assert!(answer.files.iter().all(|file| !file.details_changed));
    });
}

#[test]
fn a_changed_fact_a_wrong_use_and_an_unreadable_record_are_told_apart() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let two_column = two_column_file(root).await;
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "43").await;
        let cv_request = material(
            &adoption,
            Kind::Cv,
            vec![fact(root, "Recorded invented totals.")],
        );
        let shared = cv_request.facts[0].clone();
        let letter_request = material(&adoption, Kind::Letter, cv_request.facts.clone());
        let cv_review = word_file(root, cv_request, Some(&block()));
        let cv = document_of(root, &cv_review);
        let letter = document_of(root, &word_file(root, letter_request, Some(&block())));
        let provided = imported(root);
        let members = [
            member(packet::Role::Cv, &letter),
            member(packet::Role::Cv, &cv),
            member(packet::Role::Other, &provided),
        ];
        let saved = saved_packet(
            root,
            &adoption,
            &[
                (packet::Role::CoverLetter, &letter),
                (packet::Role::Cv, &cv),
                (packet::Role::Other, &provided),
            ],
        );
        let before = folder(root);
        let answer = describe_packet(root, &saved.operation).unwrap();
        assert!(folder(root) == before, "asking wrote something");
        assert_eq!(answer.job, Job::Current);
        assert!(answer.files.iter().all(|file| file.reason.is_none()));
        assert_eq!(
            describe(root, &adoption, &members).files[0].reason,
            Some(Reason::WrongUse)
        );

        // A two-column CV is refused as such, also one of another job.
        let other = describe(root, &adoption, &[member(packet::Role::Cv, &two_column)]);
        assert_eq!(other.files[0].kind, Some(FileKind::TwoColumnCv));
        assert_eq!(other.files[0].reason, Some(Reason::TwoColumnCv));

        ProfileFactStore::new(root)
            .confirm(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: Some(shared.id),
                expected_revision: Some(shared.revision),
                kind: "employment".into(),
                contribution: "Recorded other invented totals.".into(),
                source: "Synthetic work log".into(),
            })
            .unwrap();
        // The assessment does not rest on this fact, so only the files tell.
        let answer = describe_packet(root, &saved.operation).unwrap();
        assert_eq!(answer.job, Job::Current);
        let reasons: Vec<_> = answer.files.iter().map(|file| file.reason).collect();
        assert_eq!(
            reasons,
            [Some(Reason::FactChanged), Some(Reason::FactChanged), None]
        );

        let Scope::Campaign(campaign_id) = adoption.scope else {
            panic!("expected a Campaign fixture");
        };
        draft_order_fixture::retain_newer_observation(root, campaign_id, false);
        let answer = describe_packet(root, &saved.operation).unwrap();
        assert_eq!(answer.job, Job::Changed);
        assert_eq!(answer.files[0].reason, Some(Reason::FactChanged));

        // One record which two kinds hold, and one which cannot be read.
        let database =
            rusqlite::Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
        database
            .execute(
                "INSERT INTO graphical_cv_reviews(operation,goal,review_digest,record,docx,claim,receipt)
                 SELECT ?1,goal,review_digest,record,docx,NULL,NULL FROM graphical_cv_reviews LIMIT 1",
                [cv_review.operation.operation_id.to_string()],
            )
            .unwrap();
        let answer = describe_packet(root, &saved.operation).unwrap();
        assert_eq!(answer.files[1].kind, None);
        assert_eq!(answer.files[1].reason, Some(Reason::Unreadable));
        assert_eq!(answer.files[0].kind, Some(FileKind::CoverLetter));
        assert!(
            crate::campaign_materials::is_personal_letter_document(
                root,
                &cv.file_version_id,
                &cv.content_digest
            )
            .is_err()
        );
        let files = DocumentStore::new(root)
            .read_verified_members(&[crate::career_documents::DocumentMember {
                file_version_id: cv.file_version_id.clone(),
                filename: cv.filename.clone(),
                content_digest: cv.content_digest.clone(),
            }])
            .unwrap();
        assert!(material_claim_refusal(root, &files).is_some());

        database
            .execute("UPDATE material_reviews SET record='{}'", [])
            .unwrap();
        let answer = describe_packet(root, &saved.operation).unwrap();
        for file in &answer.files[..2] {
            assert_eq!(file.kind, None);
            assert_eq!(file.reason, Some(Reason::Unreadable));
        }
        assert_eq!(answer.files[2].kind, Some(FileKind::Imported));
        // The list of saved documents marks it as well.
        assert!(
            crate::campaign_materials::is_personal_letter_document(
                root,
                &letter.file_version_id,
                &letter.content_digest
            )
            .is_err()
        );
    });
}

#[test]
fn a_reordered_cv_another_job_and_each_unusable_record_have_their_own_answer() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "43").await;
        let elsewhere = draft_order_fixture::current_campaign(root, goal(root), "44").await;
        let shared = fact(root, "Recorded invented totals.");
        let cv_request = material(&adoption, Kind::Cv, vec![shared.clone()]);
        let review = word_file(root, cv_request, Some(&block()));
        let cv = document_of(root, &review);
        let one = |file: &StoredDocument| [member(packet::Role::Cv, file)];
        let listed = |file: &StoredDocument| {
            crate::campaign_materials::is_personal_letter_document(
                root,
                &file.file_version_id,
                &file.content_digest,
            )
        };
        assert!(!describe(root, &adoption, &one(&cv)).files[0].saved_draft);
        // The original of a saved CV draft belongs to it with nothing changed.
        selected(root, &review);
        let answer = describe(root, &adoption, &one(&cv));
        assert_eq!(answer.files[0].kind, Some(FileKind::Cv));
        assert!(answer.files[0].saved_draft);
        assert_eq!(listed(&cv), Ok(false));

        let other_review = word_file(
            root,
            material(&elsewhere, Kind::Cv, vec![shared.clone()]),
            None,
        );
        let other = document_of(root, &other_review);
        assert_eq!(
            describe(root, &adoption, &one(&other)).files[0].reason,
            Some(Reason::OtherJob)
        );
        let earlier = describe_choice(
            root,
            adoption.scope,
            Uuid::new_v4(),
            &adoption.selection,
            &one(&cv),
        )
        .unwrap();
        assert_eq!(earlier.job, Job::Changed);
        assert_eq!(earlier.files[0].reason, Some(Reason::EarlierAssessment));

        // A file which was admitted with other bytes than its record holds.
        let reviews = Reviews::default();
        let unsaved = reviews
            .review_at_commit(
                root,
                material(
                    &adoption,
                    Kind::Cv,
                    vec![fact(root, "Packed invented crates.")],
                ),
                None,
                campaign::now,
            )
            .unwrap();
        let bytes = lookup(root, &other_review.operation)
            .unwrap()
            .unwrap()
            .bytes;
        let inspected =
            crate::career_documents::inspect(crate::campaign_materials::CV_FILENAME, bytes)
                .unwrap();
        let foreign = DocumentStore::new(root)
            .import_generated(
                &inspected,
                &inspected.metadata().token,
                &inspected.metadata().content_digest,
                &unsaved.operation.operation_id.to_string(),
                &unsaved.operation.review_digest,
                crate::career_documents::DocumentFormat::Word,
            )
            .unwrap();
        assert_eq!(
            describe(root, &adoption, &one(&foreign)).files[0].reason,
            Some(Reason::ChangedBytes)
        );

        let database =
            rusqlite::Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
        let change = |sql: &str| {
            assert!(
                database
                    .execute(sql, [review.operation.operation_id.to_string()])
                    .unwrap()
                    == 1
            );
        };
        change(
            r#"UPDATE material_reviews SET record=replace(record,'"contactDetails":{"version":"1"','"contactDetails":{"version":"2"') WHERE operation=?1"#,
        );
        let answer = describe(root, &adoption, &one(&cv));
        assert_eq!(answer.files[0].kind, None);
        assert_eq!(answer.files[0].reason, Some(Reason::LaterVersion));
        assert_eq!(listed(&cv), Err(Error::LaterVersion));
        change("UPDATE material_reviews SET record='{\"a\":1}' WHERE operation=?1");
        assert_eq!(listed(&cv), Err(Error::StoreUnavailable));

        std::fs::write(root.join("campaigns.sqlite3"), b"damaged").unwrap();
        assert_eq!(describe(root, &adoption, &one(&other)).job, Job::Unreadable);
    });
}

/// No stored state reaches this answer today: a file in Documents was saved, and
/// a record which says otherwise is refused as unreadable. The order of the
/// reasons is therefore checked on what a record says.
#[test]
fn a_save_which_was_not_finished_is_named() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "43").await;
        let request = material(
            &adoption,
            Kind::Cv,
            vec![fact(root, "Recorded invented totals.")],
        );
        let file = document_of(root, &word_file(root, request, None));
        let verified = DocumentStore::new(root)
            .read_verified_members(&[crate::career_documents::DocumentMember {
                file_version_id: file.file_version_id.clone(),
                filename: file.filename.clone(),
                content_digest: file.content_digest.clone(),
            }])
            .unwrap();
        let mut prepared = crate::campaign_materials::saved_file::read(root, &verified[0])
            .unwrap()
            .unwrap();
        prepared.unfinished_save = true;
        assert_eq!(
            reason(
                &prepared,
                &packet::Role::Cv,
                adoption.scope,
                adoption.assessment,
                &adoption.selection,
                None,
            ),
            Some(Reason::UnfinishedSave)
        );
    });
}
