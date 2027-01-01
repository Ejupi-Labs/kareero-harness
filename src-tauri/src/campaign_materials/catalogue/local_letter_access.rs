//! A personal letter occupies its original catalogue position even without custody.
use super::*;
use crate::{
    applicant_enrollment_review::local_letter_test_owner as owner,
    campaign_materials::{prepared_letter, standalone_letter::tests::letter_fixture},
    goal_store::GoalStore,
    goals::CreateGoalInput,
};
use rusqlite::Connection;
use serde_json::json;

fn ordered_id(position: u128) -> Uuid {
    Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0000_u128 + position)
}

#[test]
#[ignore = "needs an isolated account"]
fn a_personal_letter_without_custody_is_a_redacted_row_and_a_valid_cursor() {
    let applicant = owner::initialized();
    let (config, root) = (&applicant.config, &applicant.root);
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let goal = Uuid::parse_str(&fixture.request.selection.goal_id).unwrap();
    let reviews = Reviews::default();
    let mut created = Vec::new();
    for position in std::iter::once(1).chain(3..=18) {
        let mut request = fixture.request.clone();
        request.operation_id = Some(ordered_id(position));
        created.push(reviews.review(root, request).unwrap().operation);
    }
    let direction = owner::save_short(&applicant);
    let mut request = fixture.request.clone();
    request.operation_id = Some(ordered_id(2));
    request.language = "it".into();
    let expected = prepared_letter::expected(config, root, &request).unwrap();
    let personal =
        prepared_letter::prepare(&reviews, config, root, &request, &expected.intent).unwrap();
    owner::withdraw(&applicant, &direction, Uuid::new_v4()).unwrap();

    let marker = json!({
        "state": "local_letter_unavailable",
        "goalId": goal,
        "operation": personal.operation,
        "contentDigest": personal.content_digest,
    });
    let catalogue = root.join(FILE);
    let before = std::fs::read(&catalogue).unwrap();
    let page = reviews.catalogue(root, goal, None).unwrap();
    assert_eq!(page.next_before, Some(personal.operation.operation_id));
    assert_eq!(page.reviews.len(), 20);
    let snapshot = serde_json::to_value(page).unwrap();
    assert_eq!(snapshot["reviews"][19], marker);
    let mut expected_ordinaries = fixture
        .originals
        .iter()
        .map(|(op, _)| op.clone())
        .chain(std::iter::once(fixture.cv.clone()))
        .chain(created.iter().skip(1).cloned())
        .collect::<Vec<_>>();
    expected_ordinaries.sort_by_key(|operation| std::cmp::Reverse(operation.operation_id));
    for (row, operation) in snapshot["reviews"].as_array().unwrap()[..19]
        .iter()
        .zip(expected_ordinaries)
    {
        assert_eq!(row["operation"], json!(operation));
        assert!(row.get("draft").is_some());
    }
    let rest = reviews
        .catalogue(root, goal, Some(personal.operation.operation_id))
        .unwrap();
    assert_eq!(rest.next_before, None);
    assert_eq!(rest.reviews.len(), 1);
    let rest = serde_json::to_value(rest).unwrap();
    assert_eq!(rest["reviews"][0]["operation"], json!(created[0]));
    assert!(matches!(
        reviews.list_goal(root, goal, None, None),
        Err(Error::ReviewUnavailable)
    ));
    assert!(
        reviews
            .catalogue(root, Uuid::new_v4(), Some(personal.operation.operation_id))
            .is_err()
    );
    assert_eq!(std::fs::read(&catalogue).unwrap(), before);

    let qualified = || {
        reviews
            .catalogue_with_applicant(Some(config), root, goal, None)
            .unwrap()
    };
    let page = qualified();
    assert_eq!(page.next_before, Some(personal.operation.operation_id));
    let complete = page.complete().unwrap();
    assert_eq!(complete.reviews.len(), 20);
    assert_eq!(json!(complete.reviews[19]), json!(personal));
    assert_eq!(std::fs::read(&catalogue).unwrap(), before);
    {
        // A letter whose record reads well is not judged by the known field
        // names, whether or not its applicant can be asked.
        let _forgotten = super::forget_known_fields();
        let complete = qualified().complete().unwrap();
        assert!(json!(complete.reviews[19]) == json!(personal));
        let unasked = reviews.catalogue(root, goal, None).unwrap();
        assert!(serde_json::to_value(unasked).unwrap() == snapshot);
    }

    let original_digest: String = {
        let bound = store(root, true).unwrap().unwrap();
        let original = bound
            .db
            .query_row(
                "SELECT draft_digest FROM material_reviews WHERE operation=?",
                [personal.operation.operation_id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        bound
            .db
            .execute(
                "UPDATE material_reviews SET draft_digest=? WHERE operation=?",
                params!["0".repeat(64), personal.operation.operation_id.to_string()],
            )
            .unwrap();
        original
    };
    let altered = std::fs::read(&catalogue).unwrap();
    let held = serde_json::to_value(qualified()).unwrap();
    assert_eq!(held, snapshot);
    assert_eq!(std::fs::read(&catalogue).unwrap(), altered);
    {
        let bound = store(root, true).unwrap().unwrap();
        bound
            .db
            .execute(
                "UPDATE material_reviews SET draft_digest=? WHERE operation=?",
                params![original_digest, personal.operation.operation_id.to_string()],
            )
            .unwrap();
    }
    let restored = serde_json::to_value(qualified().complete().unwrap()).unwrap();
    assert_eq!(restored["reviews"][19], json!(personal));

    owner::retire(&applicant);
    let retired = std::fs::read(&catalogue).unwrap();
    assert_eq!(serde_json::to_value(qualified()).unwrap(), snapshot);
    assert_eq!(std::fs::read(catalogue).unwrap(), retired);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_personal_letter_keeps_its_position_between_graphical_rows_in_the_mixed_page() {
    let applicant = owner::initialized();
    let (config, root) = (&applicant.config, &applicant.root);
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let goal = Uuid::parse_str(&fixture.request.selection.goal_id).unwrap();
    let reviews = Reviews::default();
    owner::save_short(&applicant);
    let mut request = fixture.request.clone();
    request.operation_id = Some(ordered_id(2));
    request.language = "it".into();
    let expected = prepared_letter::expected(config, root, &request).unwrap();
    let personal =
        prepared_letter::prepare(&reviews, config, root, &request, &expected.intent).unwrap();
    {
        let mut bound = store(root, true).unwrap().unwrap();
        let tx = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        storage_schema::ensure_cv_drafts(&tx, || Ok(())).unwrap();
        storage_schema::enable_graphical_cvs(&tx).unwrap();
        for position in [1, 3] {
            tx.execute(
                "INSERT INTO graphical_cv_reviews VALUES (?1,?2,?3,'{',X'',NULL,NULL)",
                params![
                    ordered_id(position).to_string(),
                    goal.to_string(),
                    "a".repeat(64)
                ],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    let catalogue = root.join(FILE);
    let before = std::fs::read(&catalogue).unwrap();
    let graphical = |position| {
        json!({"state":"graphical_unavailable","goalId":goal,
            "operationId":ordered_id(position),"reason":"unavailable"})
    };
    let tail = |page: CataloguePage| {
        let page = serde_json::to_value(page).unwrap();
        assert_eq!(page["nextBefore"], serde_json::Value::Null);
        let rows = page["reviews"].as_array().unwrap();
        rows[rows.len() - 3..].to_vec()
    };
    assert_eq!(
        tail(
            reviews
                .mixed_catalogue(Some(config), root, goal, None)
                .unwrap()
        ),
        [graphical(3), json!(personal), graphical(1)]
    );
    assert_eq!(
        tail(reviews.mixed_catalogue(None, root, goal, None).unwrap()),
        [
            graphical(3),
            json!({"state":"local_letter_unavailable","goalId":goal,
                "operation":personal.operation,"contentDigest":personal.content_digest}),
            graphical(1)
        ]
    );
    assert_eq!(std::fs::read(catalogue).unwrap(), before);
}

#[derive(Clone, Copy)]
enum Conflict {
    Graphical,
    Photo,
}

impl Conflict {
    fn insert(self, db: &Connection, operation: Uuid, foreign: Uuid) {
        let operation = operation.to_string();
        let foreign = foreign.to_string();
        match self {
            Self::Graphical => db
                .execute(
                    "INSERT INTO graphical_cv_reviews VALUES (?1,?2,?3,'{}',X'',NULL,NULL)",
                    params![operation, foreign, "a".repeat(64)],
                )
                .unwrap(),
            Self::Photo => db
                .execute(
                    "INSERT INTO cv_photo_edits VALUES (?1,?2,1,?3,?4,'{}')",
                    params![
                        operation,
                        foreign,
                        Uuid::new_v4().to_string(),
                        "a".repeat(64)
                    ],
                )
                .unwrap(),
        };
    }
}

fn protected_letter_collision_isolated(conflict: Conflict) {
    let applicant = owner::initialized();
    let (config, root) = (&applicant.config, &applicant.root);
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let goal = Uuid::parse_str(&fixture.request.selection.goal_id).unwrap();
    let foreign = Uuid::new_v4();
    GoalStore::new(root)
        .create_goal(CreateGoalInput {
            id: foreign.to_string(),
            title: "Synthetic warehouse goal".into(),
            aim: None,
        })
        .unwrap();
    let reviews = Reviews::default();

    let mut lower = fixture.request.clone();
    lower.operation_id = Some(ordered_id(1));
    let lower = reviews.review(root, lower).unwrap();
    for position in 4..=18 {
        let mut request = fixture.request.clone();
        request.operation_id = Some(ordered_id(position));
        reviews.review(root, request).unwrap();
    }

    owner::save_short(&applicant);
    let make_letter = |position, language: &str| {
        let mut request = fixture.request.clone();
        request.operation_id = Some(ordered_id(position));
        request.language = language.into();
        let expected = prepared_letter::expected(config, root, &request).unwrap();
        prepared_letter::prepare(&reviews, config, root, &request, &expected.intent).unwrap()
    };
    let letter = make_letter(2, "it");
    let neighbor = make_letter(3, "fr-CH");
    let materials = root.join(FILE);
    let targeted = |id| {
        reviews
            .list_goal_with_applicant(Some(config), root, goal, None, Some(id))
            .map(|page| json!(page.reviews))
    };
    let mixed = |before| {
        reviews
            .mixed_catalogue(Some(config), root, goal, before)
            .map(|page| json!(page))
    };
    {
        let bound = store(root, false).unwrap().unwrap();
        let layout = storage_schema::recognize(&bound.db).unwrap();
        assert!(!layout.has_graphical_cvs());
        assert!(!layout.has_photo_choices());
    }
    let legacy_bytes = std::fs::read(&materials).unwrap();
    let legacy_page = mixed(None).unwrap();
    assert_eq!(
        targeted(letter.operation.operation_id).unwrap(),
        json!([letter])
    );
    assert_eq!(std::fs::read(&materials).unwrap(), legacy_bytes);
    {
        // A letter whose record reads well is not judged by the known field
        // names, whether or not its applicant can be asked.
        let unasked = || json!(reviews.catalogue(root, goal, None).unwrap());
        let without_applicant = unasked();
        let _forgotten = super::forget_known_fields();
        assert!(mixed(None).unwrap() == legacy_page);
        assert!(unasked() == without_applicant);
    }

    {
        let mut bound = store(root, true).unwrap().unwrap();
        let tx = bound.db.transaction().unwrap();
        storage_schema::ensure_cv_drafts(&tx, || Ok(())).unwrap();
        storage_schema::enable_photo_choices(&tx).unwrap();
        // An unrelated reservation in the other family must leave this goal readable.
        // A separate photo has its own draft. Two initial edits of the same
        // draft would fail the catalogue constraint before the ownership read.
        let unrelated_owner = match conflict {
            Conflict::Graphical => foreign,
            Conflict::Photo => Uuid::new_v4(),
        };
        conflict.insert(&tx, Uuid::new_v4(), unrelated_owner);
        tx.commit().unwrap();
    }

    let before = std::fs::read(&materials).unwrap();
    let original_page = mixed(None).unwrap();
    assert_eq!(original_page, legacy_page);
    assert_eq!(
        original_page["nextBefore"],
        json!(letter.operation.operation_id)
    );
    assert_eq!(original_page["reviews"][18], json!(neighbor));
    assert_eq!(original_page["reviews"][19], json!(letter));
    let following_page = mixed(Some(letter.operation.operation_id)).unwrap();
    assert_eq!(
        following_page["reviews"][0]["operation"],
        json!(lower.operation)
    );
    assert_eq!(
        targeted(letter.operation.operation_id).unwrap(),
        json!([letter])
    );
    assert_eq!(std::fs::read(&materials).unwrap(), before);

    // Qualify the genuine applicant first, then introduce the reservation so
    // this lookup must recheck the protected row itself, without re-routing.
    let protected =
        prepared_letter::with_original(Some(config), root, &letter.operation, |access| {
            assert!(access.lookup(root, &letter.operation)?.is_some());
            {
                let bound = store(root, true)?.unwrap();
                conflict.insert(&bound.db, letter.operation.operation_id, foreign);
            }
            let conflicted = std::fs::read(&materials).unwrap();
            let result = access.lookup(root, &letter.operation);
            assert_eq!(std::fs::read(&materials).unwrap(), conflicted);
            Ok(result)
        })
        .unwrap();

    let conflicted = std::fs::read(&materials).unwrap();
    let exact = targeted(letter.operation.operation_id);
    let page = mixed(None);
    assert_eq!(
        targeted(neighbor.operation.operation_id).unwrap(),
        json!([neighbor])
    );
    assert_eq!(
        mixed(Some(letter.operation.operation_id)).unwrap(),
        following_page
    );
    assert_eq!(std::fs::read(&materials).unwrap(), conflicted);

    let mut expected = original_page;
    expected["reviews"][19] = json!({
        "state":"graphical_unavailable",
        "goalId":goal,
        "operationId":letter.operation.operation_id,
        "reason":"collision",
    });
    assert_eq!(page.unwrap(), expected);
    assert!(matches!(exact, Err(Error::RequestConflict)));
    assert!(matches!(protected, Err(Error::RequestConflict)));
}

#[test]
#[ignore = "needs an isolated account"]
fn a_graphical_reservation_in_another_goal_holds_only_the_conflicting_letter() {
    protected_letter_collision_isolated(Conflict::Graphical);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_photo_reservation_holds_only_the_conflicting_letter() {
    protected_letter_collision_isolated(Conflict::Photo);
}
