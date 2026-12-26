use super::passage_actions::{Action, parse};
use super::*;
use serde_json::json;

#[test]
fn the_only_words_that_can_be_sent_back_are_their_original_positions() {
    let reference = json!({"kind":"history"});
    let operation = Uuid::new_v4();
    let input = |action: &str| json!({"reference":reference,"action":action});
    let named =
        |action: &str| json!({"reference":reference,"action":action,"operationId":operation});
    assert!(
        matches!(parse(&input("read")), Some((Action::Read,supplied)) if *supplied == reference)
    );
    assert!(matches!(
        parse(&input("prepare")),
        Some((Action::Prepare, _))
    ));
    assert!(matches!(parse(&named("cancel")), Some((Action::Cancel(id),_)) if id == operation));
    assert!(matches!(parse(&named("check")), Some((Action::Check(id),_)) if id == operation));
    let mut ok = named("confirm");
    ok["positions"] = json!({"name":2, "contact":[2,3], "essential":[2,64]});
    let (Action::Confirm(id, positions), used) = parse(&ok).unwrap() else {
        panic!()
    };
    assert_eq!(id, operation);
    assert_eq!(*used, reference);
    assert_eq!(positions.essential, [2, 64]);
    assert_eq!(positions.name, 2);
    assert_eq!(positions.contact, [2, 3]);

    for action in [
        "check", "confirm", "cancel", "setup", "start", "retry", "write", "",
    ] {
        assert!(parse(&input(action)).is_none());
    }
    for action in ["prepare", "read", "confirm", "start", "retry", "setup", ""] {
        assert!(parse(&named(action)).is_none());
    }
    for key in [
        "path",
        "revision",
        "predecessor",
        "previous",
        "binding",
        "paragraphs",
        "accountUid",
        "owner",
        "reviewer",
        "confirmedAtMs",
        "claim",
        "generation",
        "workspace",
    ] {
        let mut extra = ok.clone();
        extra[key] = Value::Null;
        assert!(parse(&extra).is_none());
    }
    for token in [
        json!(Uuid::nil()),
        json!(operation.simple().to_string()),
        json!("3aee3cc8-d17f-48f4-4d33-4eee6314fe2b"),
        json!("11EA9235-9206-443E-AB1B-653F9C3EB409"),
        json!("3aee3cc8-d17f-78f4-8d33-4eee6314fe2b"),
        Value::Null,
        json!(false),
        json!(18),
    ] {
        let mut bad = ok.clone();
        bad["operationId"] = token;
        assert!(parse(&bad).is_none());
    }
    for (field, invalid) in [
        ("name", json!(0)),
        ("name", json!(65)),
        ("name", json!("2")),
        ("name", json!(2.0)),
        ("name", json!([2])),
        ("name", json!(-1)),
        ("name", Value::Null),
        ("contact", json!([])),
        ("contact", json!([3, 3])),
        ("contact", json!([4, 3])),
        ("contact", json!(2)),
        ("essential", json!([])),
        ("essential", json!([65])),
        ("essential", json!([1, 1])),
        ("essential", json!([1.5])),
        ("essential", json!(vec![1; 65])),
        ("text", json!("edited")),
        ("id", json!(operation)),
    ] {
        let mut bad = ok.clone();
        bad["positions"][field] = invalid;
        assert!(parse(&bad).is_none(), "{field}");
    }
    for action in ["prepare", "read", "cancel", "check"] {
        let mut bad = ok.clone();
        bad["action"] = json!(action);
        assert!(parse(&bad).is_none());
    }
}

#[test]
fn permission_to_record_a_passage_cannot_initialize_an_inspection_workspace() {
    let (directory, caller, entries, goal) = super::tests::goal_profile();
    let owner = entries.inspection_owner(&caller, goal).unwrap();
    let offers = Offers::default();
    let first = offers.start(owner.clone(), "file".into()).unwrap();
    let key = passage_actions::key("file");
    assert!(offers.matching(&owner, &key, first.id).is_none());
    let second = offers.start(owner.clone(), key.clone()).unwrap();
    assert!(offers.matching(&owner, "file", second.id).is_none());
    assert!(!first.permission.current());
    assert!(second.permission.claim());
    offers.retire();
    assert!(offers.matching(&owner, &key, second.id).is_none());
    assert!(
        second
            .permission
            .reserve(|| true, &mut || panic!("retired consent wrote"))
            .is_err()
    );
    drop(directory);
}
