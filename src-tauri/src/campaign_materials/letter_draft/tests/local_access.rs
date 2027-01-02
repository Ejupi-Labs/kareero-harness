//! The stored personal edit has the same owner boundary as its original letter.
use super::*;
use crate::{
    applicant_enrollment_review::local_letter_test_owner as owner,
    campaign_materials::{
        FactChoice, letter_draft::file, prepared_letter, standalone_letter::HistoryAnchor,
        storage_schema,
    },
    career_documents::StoredDocument,
    profile_fact_store::ProfileFactStore,
    profile_facts::{ConfirmationInput, ConfirmationResult},
};

#[test]
#[ignore = "needs an isolated account"]
fn an_exact_personal_save_receipt_cannot_be_read_unqualified() {
    let applicant = owner::initialized();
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
#[ignore = "needs an isolated account"]
fn a_saved_personal_letter_and_its_edit_are_named_and_refused_for_sending() {
    let applicant = owner::initialized();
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
        assert_eq!(
            crate::campaign_materials::is_personal_letter_document(
                root,
                &document.file_version_id,
                &document.content_digest
            ),
            Ok(true)
        );
        let files = crate::career_documents::DocumentStore::new(root)
            .read_verified_members(&[crate::career_documents::DocumentMember {
                file_version_id: document.file_version_id.clone(),
                filename: document.filename.clone(),
                content_digest: document.content_digest.clone(),
            }])
            .unwrap();
        let verified = &files[0];
        let described = crate::campaign_materials::saved_file::read(root, verified)
            .unwrap()
            .unwrap();
        assert!(
            described.kind == crate::campaign_materials::saved_file::PreparedKind::PersonalLetter
        );
        assert!(described.words.is_empty() && !described.changed_bytes);
        let page = crate::campaign_document_packet::file_descriptions::describe_choice(
            root,
            fixture.scope,
            fixture.request.assessment_id,
            &fixture.request.selection,
            &[crate::campaign_document_packet::Member {
                role: crate::campaign_document_packet::Role::CoverLetter,
                file_version_id: document.file_version_id.clone(),
                filename: document.filename.clone(),
                content_digest: document.content_digest.clone(),
            }],
        )
        .unwrap();
        let page = serde_json::to_value(page).unwrap();
        let about = &page["files"][0];
        assert_eq!(about["kind"], "personal_letter");
        assert_eq!(about["reason"], "personal_letter");
        assert_eq!(about["notAdded"], json!(["details"]));
        assert_eq!(about["detailsChanged"], false);
        assert_eq!(about["words"], json!([]));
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
#[ignore = "needs an isolated account"]
fn personal_and_ordinary_letters_stay_readable_in_every_storage_layout() {
    let applicant = owner::initialized();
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
            let origin = crate::career_documents::DocumentOrigin::Generated {
                review_operation: operation.operation_id.to_string(),
                review_digest: operation.review_digest.clone(),
            };
            assert_eq!(
                crate::campaign_materials::saved_file::holder_of(root, &origin)
                    .map(|holder| holder.is_some_and(|holder| holder.is_personal())),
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
        assert_eq!(
            crate::campaign_materials::is_personal_letter_document(
                root,
                &original.file_version_id,
                &original.content_digest
            ),
            Ok(true),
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
#[ignore = "needs an isolated account"]
fn a_personal_letter_and_its_edit_end_with_the_details_which_are_no_input_of_its_preparation() {
    use super::reviewed_file::{DETAIL_LINES, details, signed_lines};

    let applicant = owner::initialized();
    let (config, root) = (&applicant.config, &applicant.root);
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let reference = super::reviewed_file::provided_packet(root, &fixture);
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
    let (revision, reviewed) =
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
            Ok((revision.id, ready["file"].clone()))
        })
        .unwrap();

    // The packet's reader of separately saved letters opens the same file.
    let read = |action: serde_json::Value| {
        use crate::campaign_document_packet::saved_letters;
        json!(
            saved_letters::Lookup::parse("main", &json!({ "input": action }))
                .unwrap()
                .read(Some(config), root)
        )
    };
    let listed = read(json!({"action":"list", "reference":reference}));
    let pin = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| &item["pin"])
        .find(|pin| pin["original"] == json!(operation) && pin["revisionId"] == json!(revision))
        .unwrap_or_else(|| panic!("the edited personal letter is not listed: {listed}"));
    let opened = read(json!({"action":"open", "reference":reference, "pin":pin}));
    assert_eq!(opened["state"], "opened", "{opened}");
    assert_eq!(opened["file"], reviewed);
    eprintln!(
        "KAREERO_ACCOUNT_CHECK a_personal_letter_and_its_edit_end_with_the_details_which_are_no_input_of_its_preparation"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn a_personal_letter_which_fits_only_without_its_details_is_refused_before_anything_is_kept() {
    let applicant = owner::initialized();
    let (config, root) = (&applicant.config, &applicant.root);
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    owner::save_short(&applicant);
    // Long details, of which the record holds one copy.
    let long = |length: usize| Some("長".repeat(length));
    let block = crate::contact_details::DocumentDetails::of(&crate::contact_details::Details {
        name: long(150),
        email: long(200),
        place: long(150),
        lines: vec!["長".repeat(200)],
        phone: None,
    })
    .unwrap();
    let block_bytes = serde_json::to_string(&block).unwrap().len();

    let fact = |length: usize| {
        let ConfirmationResult::Committed { current_fact, .. } = ProfileFactStore::new(root)
            .confirm(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: None,
                expected_revision: None,
                kind: "employment".into(),
                contribution: "a".repeat(length),
                source: "Synthetic work log".into(),
            })
            .unwrap()
        else {
            panic!("expected a confirmed fact");
        };
        FactChoice {
            id: current_fact.id,
            revision: current_fact.revision,
            wording: current_fact.contribution,
        }
    };
    let application = |facts: &[FactChoice]| {
        let mut application = fixture.request.clone();
        application.operation_id = Some(Uuid::new_v4());
        application.language = "it".into();
        application.facts = facts.to_vec();
        application
    };
    let count = || -> i64 {
        rusqlite::Connection::open(root.join(crate::campaign_materials::FILE))
            .unwrap()
            .query_row("SELECT count(*) FROM material_reviews", [], |row| {
                row.get(0)
            })
            .unwrap()
    };
    // The length of the record which a letter without details is kept in.
    let record_of = |facts: &[FactChoice]| -> usize {
        let application = application(facts);
        let intent = prepared_letter::expected(config, root, &application)
            .unwrap()
            .intent;
        let operation =
            prepared_letter::prepare(&Reviews::default(), config, root, &application, &intent)
                .unwrap()
                .operation;
        let length: u32 = rusqlite::Connection::open(root.join(crate::campaign_materials::FILE))
            .unwrap()
            .query_row(
                "SELECT length(CAST(record AS BLOB)) FROM material_reviews WHERE operation=?",
                [operation.operation_id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        length as usize
    };
    // How the record grows with a fact, measured far below the limit: a fixed
    // part for each fact and a part for each of its characters.
    let mut facts = vec![fact(1000)];
    let one = record_of(&facts);
    facts.push(fact(1000));
    let two = record_of(&facts);
    facts.push(fact(2000));
    let per_thousand = (record_of(&facts) - two) - (two - one);
    let fixed = (two - one) - per_thousand;
    let of = |length: usize| fixed + per_thousand * length / 1000;
    // Aim between the limit and the limit less the details.
    let target = 128 * 1024 - block_bytes / 2;
    let mut length = record_of(&facts);
    while target - length > of(2000) + of(1000) {
        facts.push(fact(2000));
        length += of(2000);
    }
    if target - length > of(2000) {
        facts.push(fact(1000));
        length += of(1000);
    }
    facts.push(fact((target - length - fixed) * 1000 / per_thousand));
    let length = record_of(&facts);
    assert!(
        length <= 128 * 1024 && length + block_bytes > 128 * 1024,
        "{length} with {block_bytes} for the details"
    );

    let too_long = application(&facts);
    let before = count();
    let intent = prepared_letter::expected(config, root, &too_long)
        .unwrap()
        .intent;
    assert_eq!(
        prepared_letter::expected_with_details(config, root, &too_long, Some(&block)).map(drop),
        Err(Error::TooLongWithContactDetails)
    );
    let refused = prepared_letter::prepare_with_details(
        &Reviews::default(),
        config,
        root,
        &too_long,
        &intent,
        Some(&block),
    );
    assert_eq!(refused.map(drop), Err(Error::TooLongWithContactDetails));
    assert_eq!(count(), before);
    assert!(
        prepared_letter::recover(config, root, &too_long, &intent)
            .unwrap()
            .is_none()
    );

    // Too long even without them is not put down to the details.
    facts.push(fact(2000));
    facts.push(fact(2000));
    let refused =
        prepared_letter::expected_with_details(config, root, &application(&facts), Some(&block));
    assert_eq!(refused.map(drop), Err(Error::ReviewUnavailable));
    eprintln!(
        "KAREERO_ACCOUNT_CHECK a_personal_letter_which_fits_only_without_its_details_is_refused_before_anything_is_kept"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn a_new_personal_letter_takes_the_saved_details_and_none_which_cannot_be_read() {
    use crate::contact_details::{self, DocumentDetails, SaveInput, Stored, TypedDetails};

    let applicant = owner::initialized();
    let (config, root) = (&applicant.config, &applicant.root);
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    owner::save_short(&applicant);
    let keep = |name: &str| {
        let replaces = match contact_details::read(root) {
            Stored::Saved { record } => Some(record.revision),
            _ => None,
        };
        let details = TypedDetails {
            name: name.into(),
            email: "zoe@example.invalid".into(),
            phone: String::new(),
            place: String::new(),
            lines: Vec::new(),
        };
        contact_details::save(
            root,
            &SaveInput {
                request_id: Uuid::new_v4().to_string(),
                replaces,
                details,
            },
        )
        .unwrap();
        let Stored::Saved { record } = contact_details::read(root) else {
            panic!("the details were not saved");
        };
        DocumentDetails::of(&record.details).unwrap()
    };
    let count = || {
        rusqlite::Connection::open(root.join(crate::campaign_materials::FILE))
            .unwrap()
            .query_row("SELECT count(*) FROM material_reviews", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap()
    };
    let application = || {
        let mut application = fixture.request.clone();
        application.operation_id = Some(Uuid::new_v4());
        application.language = "it".into();
        let intent = prepared_letter::expected(config, root, &application)
            .unwrap()
            .intent;
        (application, intent)
    };
    let prepare = |application: &_, intent: &_| {
        prepared_letter::prepare(&Reviews::default(), config, root, application, intent)
    };

    let (first, intent) = application();
    let saved = keep("Zoë Placeholder-Åkesson");
    let review = prepare(&first, &intent).unwrap();
    assert!(review.draft.contact_details == Some(saved));
    let snapshot = json!(review);

    // A repeated preparation keeps what it was made with, and reads nothing.
    keep("Noa Example");
    assert!(json!(prepare(&first, &intent).unwrap()) == snapshot);
    let (second, second_intent) = application();
    std::fs::write(root.join("contact-details.json"), "{").unwrap();
    assert!(json!(prepare(&first, &intent).unwrap()) == snapshot);

    // A new letter is not prepared without details which cannot be read.
    let before = count();
    assert_eq!(
        prepared_letter::expected(config, root, &second).map(drop),
        Err(Error::ContactDetailsUnreadable)
    );
    assert_eq!(
        prepare(&second, &second_intent).map(drop),
        Err(Error::ContactDetailsUnreadable)
    );
    assert_eq!(count(), before);
    assert!(
        prepared_letter::recover(config, root, &second, &second_intent)
            .unwrap()
            .is_none()
    );
    eprintln!(
        "KAREERO_ACCOUNT_CHECK a_new_personal_letter_takes_the_saved_details_and_none_which_cannot_be_read"
    );
}
