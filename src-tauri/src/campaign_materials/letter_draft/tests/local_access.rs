//! The stored personal edit has the same owner boundary as its original letter.
use super::*;
use crate::{
    applicant_enrollment_review::local_letter_test_owner as owner,
    campaign_materials::{
        letter_draft::file, prepared_letter, standalone_letter::HistoryAnchor, storage_schema,
    },
    career_documents::StoredDocument,
};

#[test]
fn an_exact_personal_save_receipt_cannot_be_read_unqualified() {
    let Some(applicant) = owner::initialized() else {
        return;
    };
    let (config, root) = (&applicant.config, &applicant.root);
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let direction = owner::save_short(&applicant);
    let mut application = fixture.request.clone();
    application.operation_id = Some(Uuid::new_v4());
    // The shared fixture writes in English, which a saved direction never covers.
    application.language = "it".into();
    let expected = prepared_letter::expected(config, root, &application).unwrap();
    let review = prepared_letter::prepare(
        &Reviews::default(),
        config,
        root,
        &application,
        &expected.intent,
    )
    .unwrap();
    let operation = review.operation;
    let input = request(
        anchor(&fixture, operation.clone()),
        None,
        wording(
            "Dear selection committee",
            "My personal revision",
            "Kind regards",
        ),
    );
    let saved = prepared_letter::with_original(Some(config), root, &operation, |access| {
        save_with_access(root, input.clone(), access)
    })
    .unwrap();
    assert!(matches!(&saved.outcome, Outcome::Saved { .. }));
    let saved = serde_json::to_value(saved).unwrap();

    owner::withdraw(&applicant, &direction, Uuid::new_v4()).unwrap();
    let catalogue = root.join(crate::campaign_materials::FILE);
    let frozen = fs::read(&catalogue).unwrap();
    assert!(save(root, input.clone()).is_err());
    assert!(standalone_letter::read_active(root, input.anchor.clone()).is_err());
    let goal = Uuid::parse_str(&input.anchor.selection.goal_id).unwrap();
    assert!(
        standalone_letter::read_history(
            root,
            HistoryAnchor {
                goal,
                original: operation.clone()
            },
        )
        .is_err()
    );
    assert!(
        recovery::history(
            root,
            recovery::History {
                goal,
                original: operation.clone(),
                before: None,
            }
        )
        .is_err()
    );
    let query = || recovery::Request {
        goal,
        original: operation.clone(),
        request_id: input.request_id,
        expected_parent: input.expected_parent,
        wording: input.wording.clone(),
    };
    assert!(recovery::check(root, query()).is_err());
    assert!(recovery::continue_save(root, query()).is_err());

    prepared_letter::with_original(Some(config), root, &operation, |access| {
        assert_eq!(
            serde_json::to_value(save_with_access(root, input.clone(), access)?).unwrap(),
            saved
        );
        let history = standalone_letter::read_history_with_access(
            root,
            HistoryAnchor {
                goal,
                original: operation.clone(),
            },
            access,
        )?;
        assert!(history.local_letter.is_some());
        let active =
            standalone_letter::read_active_with_access(root, input.anchor.clone(), access)?;
        let OriginalLetter::Editable {
            draft_revision: Some(revision),
            ..
        } = active
        else {
            panic!("the same applicant should reopen the personal revision");
        };
        assert_eq!(revision.wording, input.wording);
        let history = recovery::history_with_access(
            root,
            recovery::History {
                goal,
                original: operation.clone(),
                before: None,
            },
            access,
        )?;
        assert_eq!(
            serde_json::to_value(history).unwrap()["saves"],
            json!([saved])
        );
        let checked =
            serde_json::to_value(recovery::check_with_access(root, query(), access)?).unwrap();
        let continued =
            serde_json::to_value(recovery::continue_save_with_access(root, query(), access)?)
                .unwrap();
        assert_eq!(checked["result"]["save"], saved);
        assert_eq!(continued, checked);
        Ok(())
    })
    .unwrap();

    assert_eq!(fs::read(catalogue).unwrap(), frozen);
}

#[test]
fn a_saved_personal_letter_and_its_edit_are_named_and_refused_for_sending() {
    let Some(applicant) = owner::initialized() else {
        return;
    };
    let (config, root) = (&applicant.config, &applicant.root);
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    owner::save_short(&applicant);
    let mut application = fixture.request.clone();
    application.operation_id = Some(Uuid::new_v4());
    application.language = "it".into();
    let expected = prepared_letter::expected(config, root, &application).unwrap();
    let reviews = Reviews::default();
    let operation =
        prepared_letter::prepare(&reviews, config, root, &application, &expected.intent)
            .unwrap()
            .operation;
    prepared_letter::present(&reviews, config, root, &operation).unwrap();
    let document = prepared_letter::save(&reviews, config, root, &operation).unwrap();

    let edit = request(
        anchor(&fixture, operation.clone()),
        None,
        wording("Dear selection committee", "My personal revision", ""),
    );
    let edited = prepared_letter::with_original(Some(config), root, &operation, |access| {
        let Outcome::Saved { revision } = save_with_access(root, edit.clone(), access)?.outcome
        else {
            panic!("expected a saved revision");
        };
        let selected: file::ReviewInput =
            serde_json::from_value(json!({"anchor":edit.anchor,"revisionId":revision.id})).unwrap();
        let review =
            serde_json::to_value(file::review_with_access(root, selected.clone(), access)?)
                .unwrap();
        let input = serde_json::from_value(json!({
            "review":selected,"requestId":Uuid::new_v4(),
            "reviewDigest":review["file"]["reviewDigest"]
        }))
        .unwrap();
        let reply = serde_json::to_value(file::save_with_access(root, input, access)?).unwrap();
        Ok(serde_json::from_value::<StoredDocument>(reply["document"].clone()).unwrap())
    })
    .unwrap();
    assert_ne!(edited.file_version_id, document.file_version_id);

    for document in [document, edited] {
        assert!(crate::campaign_materials::is_personal_letter_document(
            root,
            &document.file_version_id,
            &document.content_digest
        ));
        let files = crate::career_documents::DocumentStore::new(root)
            .read_verified_members(&[crate::career_documents::DocumentMember {
                file_version_id: document.file_version_id.clone(),
                filename: document.filename.clone(),
                content_digest: document.content_digest.clone(),
            }])
            .unwrap();
        let refused = crate::goal_agent::material_claim_refusal(root, &files).unwrap();
        assert_eq!(refused.code, "personal_letter_not_delivered");
        assert_eq!(
            refused.letter_version.map(|id| id.to_string()),
            Some(document.file_version_id)
        );
    }
    println!(
        "KAREERO_ACCOUNT_CHECK a_saved_personal_letter_and_its_edit_are_named_and_refused_for_sending"
    );
}

/// Every catalogue shape a Materials store can be in. A two-column CV review or
/// a photo choice leaves the later ones, and earlier builds left the middle ones.
fn shapes_are_readable(applicant: &owner::Fixture, check: impl Fn(&str, i64)) {
    let (config, root) = (&applicant.config, &applicant.root);
    let path = root.join(crate::campaign_materials::FILE);
    let upgrade = |action: &dyn Fn(&rusqlite::Connection)| {
        let mut bound = crate::campaign_materials::store(root, true)
            .unwrap()
            .unwrap();
        let tx = bound.db.transaction().unwrap();
        action(&tx);
        tx.commit().unwrap();
    };
    assert!(config.is_dir());
    check("Legacy", 1);
    upgrade(&|db| {
        assert!(storage_schema::ensure_cv_drafts(db, || Ok(())).unwrap());
    });
    check("CvDraft", 2);
    // The two shapes which hold only one kind of authored table.
    let cv_drafts = fs::read(&path).unwrap();
    for (shape, absent) in [
        (
            "CvWording",
            &["letter_draft_revisions", "letter_draft_saves"][..],
        ),
        ("LetterDraft", &["cv_wording_saves"][..]),
    ] {
        upgrade(&|db| {
            storage_schema::enable_authored_drafts(db).unwrap();
            for table in absent {
                db.execute(&format!("DROP TABLE {table}"), []).unwrap();
            }
            db.pragma_update(None, "user_version", 3).unwrap();
        });
        check(shape, 3);
        fs::write(&path, &cv_drafts).unwrap();
    }
    upgrade(&|db| storage_schema::enable_authored_drafts(db).unwrap());
    check("Authored", 4);
}

#[test]
fn personal_and_ordinary_letters_stay_readable_in_every_storage_layout() {
    let Some(applicant) = owner::initialized() else {
        return;
    };
    let (config, root) = (&applicant.config, &applicant.root);
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let crate::campaign_document_packet::Scope::Campaign(campaign) = fixture.scope else {
        unreachable!()
    };
    let reference = super::reviewed_file::provided_packet(root, &fixture);
    owner::save_short(&applicant);
    let mut application = fixture.request.clone();
    application.operation_id = Some(Uuid::new_v4());
    application.language = "it".into();
    let expected = prepared_letter::expected(config, root, &application).unwrap();
    let reviews = Reviews::default();
    let personal = prepared_letter::prepare(&reviews, config, root, &application, &expected.intent)
        .unwrap()
        .operation;
    prepared_letter::present(&reviews, config, root, &personal).unwrap();
    let original = prepared_letter::save(&reviews, config, root, &personal).unwrap();
    let ordinary = fixture.originals[0].0.clone();
    assert_eq!(fixture.request.campaign_id, Some(campaign));

    let read = |action: serde_json::Value, config: Option<&std::path::Path>| {
        use crate::campaign_document_packet::saved_letters;
        serde_json::to_value(
            saved_letters::Lookup::parse("main", &json!({ "input": action }))
                .unwrap()
                .read(config, root),
        )
        .unwrap()
    };
    let list = json!({"action":"list","reference":reference});
    // The original readers of both letters, whatever the store holds beside them.
    let originals_readable = |shape: &str| {
        let page = serde_json::to_value(
            reviews
                .catalogue_with_applicant(Some(config), root, goal_of(&fixture), None)
                .unwrap(),
        )
        .unwrap();
        for (operation, personal) in [(&personal, true), (&ordinary, false)] {
            let row = page["reviews"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["operation"] == json!(operation))
                .unwrap_or_else(|| panic!("{shape}: a letter left History"));
            assert_eq!(row.get("localLetter").is_some(), personal, "{shape}");
            assert!(row.get("draft").is_some(), "{shape}");
            assert_eq!(
                prepared_letter::is_personal_letter(root, operation),
                Ok(personal),
                "{shape}"
            );
            prepared_letter::with_original(Some(config), root, operation, |access| {
                let active = standalone_letter::read_active_with_access(
                    root,
                    anchor(&fixture, operation.clone()),
                    access,
                )?;
                assert!(matches!(active, OriginalLetter::Editable { .. }), "{shape}");
                Ok(())
            })
            .unwrap();
        }
        assert!(
            crate::campaign_materials::is_personal_letter_document(
                root,
                &original.file_version_id,
                &original.content_digest
            ),
            "{shape}"
        );
    };
    shapes_are_readable(&applicant, |shape, version| {
        assert_eq!(layout(root), version, "{shape}");
        originals_readable(shape);
        let listed = read(list.clone(), Some(config));
        assert_eq!(
            (&listed["state"], &listed["items"], &listed["incomplete"]),
            (&json!("listed"), &json!([]), &json!(false)),
            "{shape}"
        );
    });

    // One separately saved edit of each letter admits the letter file claims.
    let mut files = Vec::new();
    for (operation, words) in [
        (&ordinary, "My ordinary edit"),
        (&personal, "My personal edit"),
    ] {
        let edit = request(
            anchor(&fixture, operation.clone()),
            None,
            wording("Dear selection committee", words, "Kind regards"),
        );
        let claim = prepared_letter::with_original(Some(config), root, operation, |access| {
            let Outcome::Saved { revision } = save_with_access(root, edit.clone(), access)?.outcome
            else {
                panic!("expected a saved revision");
            };
            let selected: file::ReviewInput =
                serde_json::from_value(json!({"anchor":edit.anchor,"revisionId":revision.id}))
                    .unwrap();
            let review =
                serde_json::to_value(file::review_with_access(root, selected.clone(), access)?)
                    .unwrap();
            let input: file::FileSaveInput = serde_json::from_value(json!({
                "review":selected,"requestId":Uuid::new_v4(),
                "reviewDigest":review["file"]["reviewDigest"]
            }))
            .unwrap();
            let reply =
                serde_json::to_value(file::save_with_access(root, input.clone(), access)?).unwrap();
            assert_eq!(reply["status"], "saved");
            Ok(input)
        })
        .unwrap();
        files.push((operation.clone(), claim));
    }

    let claims_readable = |shape: &str| {
        originals_readable(shape);
        let listed = read(list.clone(), Some(config));
        assert_eq!(listed["incomplete"], false, "{shape}");
        let items = listed["items"].as_array().unwrap();
        assert_eq!(items.len(), 2, "{shape}");
        for (operation, claim) in &files {
            let is_personal = *operation == personal;
            let item = items
                .iter()
                .find(|item| item["pin"]["original"] == json!(operation))
                .unwrap_or_else(|| panic!("{shape}: a saved letter left the reader"));
            assert_eq!(item["status"], "saved", "{shape}");
            assert_eq!(
                item.get("personal"),
                is_personal.then(|| json!(true)).as_ref(),
                "{shape}"
            );
            let open = json!({"action":"open","reference":reference,"pin":item["pin"]});
            let opened = read(open.clone(), Some(config));
            assert_eq!(opened["state"], "opened", "{shape}");
            assert_eq!(
                opened["file"]["contents"].get("localLetter").is_some(),
                is_personal,
                "{shape}"
            );
            // Without its applicant a personal letter is withheld, never shown as ordinary.
            let unqualified = read(open, None);
            assert_eq!(
                unqualified["state"],
                if is_personal { "unavailable" } else { "opened" },
                "{shape}"
            );
            prepared_letter::with_original(Some(config), root, operation, |access| {
                let checked =
                    serde_json::to_value(file::check_with_access(root, claim.clone(), access)?)
                        .unwrap();
                assert_eq!(checked["status"], "saved", "{shape}");
                Ok(())
            })
            .unwrap();
        }
        let unqualified = read(list.clone(), None);
        assert_eq!(unqualified["items"].as_array().unwrap().len(), 1, "{shape}");
        assert_eq!(unqualified["incomplete"], true, "{shape}");
    };
    assert_eq!(layout(root), 5);
    claims_readable("AuthoredFiles");
    for (shape, version) in [("GraphicalCvs", 6), ("PhotoChoices", 7)] {
        let mut bound = crate::campaign_materials::store(root, true)
            .unwrap()
            .unwrap();
        let tx = bound.db.transaction().unwrap();
        if version == 6 {
            storage_schema::enable_graphical_cvs(&tx).unwrap();
        } else {
            storage_schema::enable_photo_choices(&tx).unwrap();
        }
        tx.commit().unwrap();
        drop(bound);
        assert_eq!(layout(root), version);
        claims_readable(shape);
    }
    eprintln!("PERSONAL_LETTER_LAYOUTS_CHECKED");
}

fn layout(root: &std::path::Path) -> i64 {
    rusqlite::Connection::open(root.join(crate::campaign_materials::FILE))
        .unwrap()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap()
}

fn goal_of(fixture: &standalone_letter::tests::LetterFixture) -> Uuid {
    Uuid::parse_str(&fixture.request.selection.goal_id).unwrap()
}

#[test]
fn a_personal_letter_and_its_edit_end_with_the_details_which_are_no_input_of_its_preparation() {
    use super::reviewed_file::{DETAIL_LINES, details, signed_lines};

    let Some(applicant) = owner::initialized() else {
        return;
    };
    let (config, root) = (&applicant.config, &applicant.root);
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    owner::save_short(&applicant);
    let mut application = fixture.request.clone();
    application.operation_id = Some(Uuid::new_v4());
    application.language = "it".into();
    // Expected from the inputs alone, and accepted with the details.
    let intent = prepared_letter::expected(config, root, &application)
        .unwrap()
        .intent;
    let reviews = Reviews::default();
    let review = prepared_letter::prepare_with_details(
        &reviews,
        config,
        root,
        &application,
        &intent,
        Some(&details()),
    )
    .unwrap();
    let operation = review.operation.clone();
    let snapshot = json!(review);
    assert_eq!(snapshot["draft"]["contactDetails"], json!(details()));
    let record: String = rusqlite::Connection::open(root.join(crate::campaign_materials::FILE))
        .unwrap()
        .query_row(
            "SELECT record FROM material_reviews WHERE operation=?",
            [operation.operation_id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    let record: serde_json::Value = serde_json::from_str(&record).unwrap();
    for detail in DETAIL_LINES {
        assert!(!record["proof"].to_string().contains(detail));
    }

    // The same words are written without any details.
    let mut plain = application.clone();
    plain.operation_id = Some(Uuid::new_v4());
    let other = prepared_letter::expected(config, root, &plain)
        .unwrap()
        .intent;
    let plain =
        prepared_letter::prepare(&Reviews::default(), config, root, &plain, &other).unwrap();
    assert_eq!(
        json!(plain.local_letter.unwrap())["letter"],
        snapshot["localLetter"]["letter"]
    );

    // A repeated or recovered preparation keeps the details it was made with.
    let replayed =
        prepared_letter::prepare(&Reviews::default(), config, root, &application, &intent).unwrap();
    assert_eq!(json!(replayed), snapshot);
    let recovered = prepared_letter::recover(config, root, &application, &intent).unwrap();
    assert_eq!(json!(recovered.unwrap()), snapshot);

    let document = prepared_letter::save(&reviews, config, root, &operation).unwrap();
    signed_lines(root, &json!(document));
    assert_eq!(
        prepared_letter::check(config, root, &operation).unwrap(),
        Some(document.clone())
    );
    let reopened = prepared_letter::present(&Reviews::default(), config, root, &operation).unwrap();
    assert_eq!(json!(reopened.draft), snapshot["draft"]);
    assert_eq!(reopened.document, Some(document));

    let edit = request(
        anchor(&fixture, operation.clone()),
        None,
        wording(
            "Dear selection committee",
            "My personal revision",
            "Kind regards",
        ),
    );
    prepared_letter::with_original(Some(config), root, &operation, |access| {
        let Outcome::Saved { revision } = save_with_access(root, edit.clone(), access)?.outcome
        else {
            panic!("expected a saved revision");
        };
        let selected = json!({"anchor": edit.anchor, "revisionId": revision.id});
        let present = || {
            json!(
                file::review_with_access(
                    root,
                    serde_json::from_value(selected.clone()).unwrap(),
                    access
                )
                .unwrap()
            )
        };
        let ready = present();
        assert_eq!(
            ready["file"]["contents"]["contactDetails"],
            json!(details())
        );
        let request_id = Uuid::new_v4();
        let input = || -> file::FileSaveInput {
            serde_json::from_value(json!({
                "review": selected, "requestId": request_id,
                "reviewDigest": ready["file"]["reviewDigest"],
            }))
            .unwrap()
        };
        let finished = std::cell::Cell::new(false);
        let result = json!(file::save_with_hooks_with_access(
            root,
            input(),
            || {},
            || {
                let pending = json!(file::check_with_access(root, input(), access).unwrap());
                assert_eq!(pending["status"], "pending");
                let done = json!(file::finish_with_access(root, input(), access).unwrap());
                assert_eq!(done["status"], "saved");
                finished.set(true);
            },
            access,
        )?);
        assert!(finished.get());
        assert_eq!(result["status"], "saved");
        let lines = signed_lines(root, &result["document"]);
        assert_eq!(lines[lines.len() - DETAIL_LINES.len() - 1], "Kind regards");
        assert_eq!(
            json!(file::check_with_access(root, input(), access)?),
            result
        );
        assert_eq!(present()["file"], ready["file"]);
        Ok(())
    })
    .unwrap();
    eprintln!(
        "KAREERO_ACCOUNT_CHECK a_personal_letter_and_its_edit_end_with_the_details_which_are_no_input_of_its_preparation"
    );
}
