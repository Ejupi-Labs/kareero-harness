use super::*;
use serde_json::json;

fn position(ordinal: u32) -> Uuid {
    Uuid::parse_str(&format!("00000000-0000-4000-8000-{ordinal:012x}")).unwrap()
}

fn legacy_row(db: &rusqlite::Connection, goal: Uuid, id: Uuid) {
    db.execute(
        "INSERT INTO material_reviews VALUES (?1,?2,?3,'','','',X'','',0)",
        params![id.to_string(), goal.to_string(), "a".repeat(64)],
    )
    .unwrap();
}

fn graphical_row(db: &rusqlite::Connection, goal: Uuid, id: Uuid, record: &str) {
    db.execute(
        "INSERT INTO graphical_cv_reviews VALUES (?1,?2,?3,?4,X'',NULL,NULL)",
        params![id.to_string(), goal.to_string(), "a".repeat(64), record],
    )
    .unwrap();
}

fn graphical_store(root: &Path) -> BoundDatabase {
    let mut bound = store(root, true).unwrap().unwrap();
    let tx = bound
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    storage_schema::ensure_cv_drafts(&tx, || Ok(())).unwrap();
    storage_schema::enable_graphical_cvs(&tx).unwrap();
    tx.commit().unwrap();
    bound
}

fn page(root: &Path, goal: Uuid, before: Option<Uuid>) -> Value {
    let result = Reviews::default()
        .mixed_catalogue(None, root, goal, before)
        .unwrap();
    serde_json::to_value(result).unwrap()
}

fn unavailable(goal: Uuid, id: Uuid, reason: &str) -> Value {
    json!({"state":"graphical_unavailable","goalId":goal,"operationId":id,"reason":reason})
}

#[test]
fn mixed_history_holds_one_collision_at_the_page_boundary_without_exposing_other_goals() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let goal = Uuid::new_v4();
    let foreign = Uuid::new_v4();
    {
        let bound = graphical_store(root);
        for ordinal in 1..=22 {
            graphical_row(&bound.db, goal, position(ordinal), "{");
        }
        // The same-goal collision is exactly the twentieth position. The foreign
        // collision appears in the second page even though its graphical row belongs elsewhere.
        legacy_row(&bound.db, goal, position(4));
        legacy_row(&bound.db, foreign, position(2));
        graphical_row(&bound.db, foreign, position(23), "{");
        graphical_row(&bound.db, foreign, position(24), "{");
        legacy_row(&bound.db, goal, position(24));
    }
    let baseline = std::fs::read(root.join(FILE)).unwrap();
    let first = page(root, goal, None);
    let expected_first = std::iter::once(unavailable(goal, position(24), "collision"))
        .chain(
            (5..=22)
                .rev()
                .map(|n| unavailable(goal, position(n), "unavailable")),
        )
        .chain(std::iter::once(unavailable(goal, position(4), "collision")))
        .collect::<Vec<_>>();
    assert_eq!(
        first,
        json!({"reviews":expected_first,"nextBefore":position(4)})
    );
    assert_eq!(
        page(root, goal, Some(position(4))),
        json!({"reviews":[unavailable(goal, position(3), "unavailable"), unavailable(goal, position(2), "collision"), unavailable(goal, position(1), "unavailable")], "nextBefore":null})
    );
    assert_eq!(
        page(root, goal, Some(position(3))),
        json!({"reviews":[unavailable(goal, position(2), "collision"), unavailable(goal, position(1), "unavailable")], "nextBefore":null})
    );
    let reviews = Reviews::default();
    assert!(matches!(
        reviews.mixed_catalogue(None, root, goal, Some(position(23))),
        Err(Error::ReviewUnavailable)
    ));
    // The list without two-column reviews holds each shared identity on its own.
    assert_eq!(
        serde_json::to_value(reviews.catalogue(root, goal, None).unwrap()).unwrap(),
        json!({"reviews":[
            unreadable(goal, position(24), None, "damaged"),
            unreadable(goal, position(4), None, "damaged"),
        ],"nextBefore":null})
    );
    assert_eq!(std::fs::read(root.join(FILE)).unwrap(), baseline);
}

#[test]
fn a_shared_identity_at_the_page_end_still_reaches_the_older_reviews() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let goal = Uuid::new_v4();
    {
        let bound = graphical_store(root);
        for ordinal in 1..=22 {
            legacy_row(&bound.db, goal, position(ordinal));
        }
        graphical_row(&bound.db, goal, position(3), "{");
    }
    let baseline = std::fs::read(root.join(FILE)).unwrap();
    let list = |before| {
        serde_json::to_value(Reviews::default().catalogue(root, goal, before).unwrap()).unwrap()
    };
    assert_eq!(list(None)["nextBefore"], json!(position(3)));
    assert_eq!(
        list(Some(position(3))),
        json!({"reviews":[
            unreadable(goal, position(2), None, "damaged"),
            unreadable(goal, position(1), None, "damaged"),
        ],"nextBefore":null})
    );
    assert_eq!(std::fs::read(root.join(FILE)).unwrap(), baseline);
}

#[test]
fn mixed_history_does_not_migrate_legacy_or_create_an_absent_store() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let goal = Uuid::new_v4();
    let empty = json!({"reviews":[],"nextBefore":null});
    assert_eq!(page(root, goal, None), empty);
    assert!(!root.join(FILE).exists());
    drop(store(root, true).unwrap().unwrap());
    let baseline = std::fs::read(root.join(FILE)).unwrap();
    assert_eq!(page(root, goal, None), empty);
    assert_eq!(std::fs::read(root.join(FILE)).unwrap(), baseline);
    assert!(matches!(
        Reviews::default().mixed_catalogue(None, root, goal, Some(position(1))),
        Err(Error::ReviewUnavailable)
    ));
    assert_eq!(std::fs::read(root.join(FILE)).unwrap(), baseline);
}

#[test]
fn mixed_history_refuses_an_invalid_identity_instead_of_inventing_a_cursor() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let goal = Uuid::new_v4();
    {
        let bound = graphical_store(root);
        bound.db.execute("INSERT INTO graphical_cv_reviews VALUES ('not-an-operation',?1,'','',X'',NULL,NULL)", [goal.to_string()]).unwrap();
    }
    assert!(matches!(
        Reviews::default().mixed_catalogue(None, root, goal, None),
        Err(Error::StoreUnavailable)
    ));
}

#[test]
fn a_graphical_hold_never_becomes_a_complete_strict_page() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let goal = Uuid::new_v4();
    {
        let bound = graphical_store(root);
        graphical_row(&bound.db, goal, position(1), "{");
    }
    let result = Reviews::default()
        .mixed_catalogue(None, root, goal, None)
        .unwrap();
    assert!(matches!(result.complete(), Err(Error::ReviewUnavailable)));
}

#[test]
fn mixed_history_names_future_versions_and_holds_damaged_graphical_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let goal = Uuid::new_v4();
    {
        let bound = graphical_store(root);
        graphical_row(&bound.db, goal, position(1), r#"{"version":3}"#);
        graphical_row(&bound.db, goal, position(2), r#"{"version":0}"#);
        graphical_row(&bound.db, goal, position(3), r#"{"version":"2"}"#);
        graphical_row(&bound.db, goal, position(4), "{");
        graphical_row(&bound.db, goal, position(5), "{");
        graphical_row(&bound.db, goal, position(6), r#"{"version":2}"#);
        bound
            .db
            .execute(
                "UPDATE graphical_cv_reviews SET record=hex(zeroblob(262144)) WHERE operation=?1",
                [position(4).to_string()],
            )
            .unwrap();
        bound
            .db
            .execute(
                "UPDATE graphical_cv_reviews SET record=CAST(X'80' AS TEXT) WHERE operation=?1",
                [position(5).to_string()],
            )
            .unwrap();
        bound.db.execute("UPDATE graphical_cv_reviews SET review_digest=CAST(X'ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff' AS TEXT) WHERE operation=?1",[position(6).to_string()]).unwrap();
    }
    let expected = (1..=6)
        .rev()
        .map(|n| {
            unavailable(
                goal,
                position(n),
                if n == 1 { "unsupported" } else { "unavailable" },
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        page(root, goal, None),
        json!({"reviews":expected,"nextBefore":null})
    );
}

#[test]
fn photo_ownership_of_another_position_does_not_hide_a_damaged_legacy_row() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let goal = Uuid::new_v4();
    {
        let mut bound = graphical_store(root);
        let tx = bound.db.transaction().unwrap();
        storage_schema::enable_photo_choices(&tx).unwrap();
        legacy_row(&tx, goal, position(2));
        legacy_row(&tx, goal, position(1));
        tx.execute(
            "INSERT INTO cv_photo_edits VALUES (?1,'other-draft',1,'generation','digest','{}')",
            [position(2).to_string()],
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let before = std::fs::read(root.join(FILE)).unwrap();
    assert_eq!(
        page(root, goal, None),
        json!({"reviews":[
            unavailable(goal, position(2), "collision"),
            unreadable(goal, position(1), None, "damaged"),
        ],"nextBefore":null})
    );
    assert_eq!(std::fs::read(root.join(FILE)).unwrap(), before);
}

fn unreadable(goal: Uuid, id: Uuid, kind: Option<&str>, reason: &str) -> Value {
    json!({"state":"unreadable_review","goalId":goal,"operationId":id,"kind":kind,"reason":reason})
}

#[test]
fn mixed_history_holds_letters_and_two_column_records_from_a_later_version() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let goal = Uuid::new_v4();
    {
        let bound = graphical_store(root);
        for (ordinal, record) in [
            // Personal letters, then ordinary ones: later versions and one damaged.
            (
                7,
                r#"{"localLetterRecord":"v2","sourceDraft":{"request":{"kind":"letter"}}}"#,
            ),
            (
                6,
                r#"{"localLetterRecord":"v1","sourceDraft":{"request":{"kind":"letter"},"contactDetails":{"version":"2"}},"proof":{}}"#,
            ),
            (
                5,
                r#"{"request":{"kind":"letter"},"contactDetails":{"version":"2"}}"#,
            ),
            // A block of this version is no sign of a later one.
            (
                4,
                r#"{"request":{"kind":"letter"},"contactDetails":{"version":"1"}}"#,
            ),
        ] {
            legacy_row(&bound.db, goal, position(ordinal));
            bound
                .db
                .execute(
                    // The other columns of a personal letter are well formed.
                    "UPDATE material_reviews SET record=?2,content_digest=review_digest WHERE operation=?1",
                    [position(ordinal).to_string(), record.to_owned()],
                )
                .unwrap();
        }
        for (ordinal, record) in [
            (
                3,
                r#"{"version":2,"draft":{"contactDetails":{"version":"2"}}}"#,
            ),
            (2, r#"{"version":2,"later":1,"draft":{}}"#),
            (1, r#"{"version":2,"draft":{"facts":[]}}"#),
        ] {
            graphical_row(&bound.db, goal, position(ordinal), record);
        }
    }
    let before = std::fs::read(root.join(FILE)).unwrap();
    assert_eq!(
        page(root, goal, None),
        json!({"reviews":[
            unreadable(goal, position(7), Some("letter"), "newer"),
            unreadable(goal, position(6), Some("letter"), "newer"),
            unreadable(goal, position(5), Some("letter"), "newer"),
            unreadable(goal, position(4), Some("letter"), "damaged"),
            unavailable(goal, position(3), "unsupported"),
            unavailable(goal, position(2), "unsupported"),
            unavailable(goal, position(1), "unavailable"),
        ],"nextBefore":null})
    );
    assert_eq!(std::fs::read(root.join(FILE)).unwrap(), before);
}
