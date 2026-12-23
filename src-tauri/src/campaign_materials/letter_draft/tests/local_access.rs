//! The stored personal edit has the same owner boundary as its original letter.
use super::*;
use crate::{
    applicant_enrollment_review::local_letter_test_owner as owner,
    campaign_materials::{prepared_letter, standalone_letter::HistoryAnchor},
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
        wording("Dear selection committee", "My personal revision", "Kind regards"),
    );
    // Model an already committed save from the verified original owner.
    let saved = prepared_letter::with_original(Some(config), root, &operation, |access| {
        let retained = access.lookup(root, &operation)?.unwrap();
        let order = draft_order::MaterialsWrite::for_first_draft(root)?;
        draft_order::write_with_commit(
            root,
            &order,
            |db| {
                assert!(access.lookup_in(db, &operation)?.unwrap() == retained);
                assert!(admit(db, &input)?.is_none());
                let result = append(db, &input)?;
                access.recheck()?;
                Ok((result, None))
            },
            crate::campaign::now,
        )
    })
    .unwrap();
    assert!(matches!(saved.outcome, Outcome::Saved { .. }));

    owner::withdraw(&applicant, &direction, Uuid::new_v4()).unwrap();
    let catalogue = root.join(crate::campaign_materials::FILE);
    let frozen = fs::read(&catalogue).unwrap();
    assert!(save(root, input.clone()).is_err());
    assert!(standalone_letter::read_active(root, input.anchor.clone()).is_err());
    let goal = Uuid::parse_str(&input.anchor.selection.goal_id).unwrap();
    assert!(standalone_letter::read_history(
        root,
        HistoryAnchor { goal, original: operation.clone() },
    ).is_err());
    assert!(recovery::history(root, recovery::History {
        goal,
        original: operation.clone(),
        before: None,
    }).is_err());
    let query = || recovery::Request {
        goal,
        original: operation.clone(),
        request_id: input.request_id,
        expected_parent: input.expected_parent,
        wording: input.wording.clone(),
    };
    assert!(recovery::check(root, query()).is_err());
    assert!(recovery::continue_save(root, query()).is_err());
    assert_eq!(fs::read(catalogue).unwrap(), frozen);
}
