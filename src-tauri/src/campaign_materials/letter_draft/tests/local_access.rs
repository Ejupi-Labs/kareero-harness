//! The stored personal edit has the same owner boundary as its original letter.
use super::*;
use crate::{
    applicant_enrollment_review::local_letter_test_owner as owner,
    campaign_materials::{
        letter_draft::file, prepared_letter, standalone_letter::HistoryAnchor,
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
            serde_json::to_value(file::review_with_access(root, selected.clone(), access)?).unwrap();
        let input = serde_json::from_value(json!({
            "review":selected,"requestId":Uuid::new_v4(),
            "reviewDigest":review["file"]["reviewDigest"]
        }))
        .unwrap();
        let reply =
            serde_json::to_value(file::save_with_access(root, input, access)?).unwrap();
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
}
