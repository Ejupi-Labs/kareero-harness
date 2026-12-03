use super::*;
use crate::profile_facts::ConfirmationInput;
const FACT: &str = "00000001-f025-4d07-b79a-97e9f105f2a0";
const DECISION: &str = "00000002-f025-4d07-b79a-97e9f105f2a0";
const EDIT: &str = "00000003-f025-4d07-b79a-97e9f105f2a0";
const SECOND: &str = "00000004-f025-4d07-b79a-97e9f105f2a0";
const OTHER: &str = "00000005-f025-4d07-b79a-97e9f105f2a0";
fn initial() -> DecisionRequest {
    let example = |direction: &str, transfer: Option<&str>| DirectionExample {
        direction: direction.into(),
        example: format!("{direction} summer internship"),
        source: "Employer listing in the course pack".into(),
        excerpt: format!("Work alongside the {direction} team."),
        transfer: transfer.map(String::from),
        open_question: "What training is offered?".into(),
    };
    DecisionRequest {
        comparison_id: DECISION.into(),
        operation_id: DECISION.into(),
        previous_revision: None,
        evidence: Some(Evidence {
            fact_id: FACT.into(),
            fact_revision: FACT.into(),
            options: [
                example("Data quality", Some("I audited the survey inputs.")),
                example("Research operations", None),
            ],
        }),
        choice: Choice::Deferred,
    }
}
fn fact(edit: bool) -> ConfirmationInput {
    ConfirmationInput {
        request_id: if edit { EDIT } else { FACT }.into(),
        fact_id: edit.then(|| FACT.into()),
        expected_revision: edit.then(|| FACT.into()),
        kind: "project".into(),
        contribution: if edit {
            "Updated coursework"
        } else {
            "Cleaned survey data"
        }
        .into(),
        source: "Course report".into(),
    }
}
fn change(op: &str) -> DecisionRequest {
    DecisionRequest {
        operation_id: op.into(),
        comparison_id: DECISION.into(),
        previous_revision: Some(DECISION.into()),
        evidence: None,
        choice: Choice::First,
    }
}
#[test]
fn first_choice_shares_the_fact_transaction_and_reopens_with_its_original_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProfileFactStore::new(dir.path());
    assert!(store.direction_comparisons().unwrap().is_empty());
    assert!(store.check_direction(&initial()).unwrap().is_none());
    assert!(!dir.path().join("career-profile.sqlite3").exists());
    store.confirm(fact(false)).unwrap();
    let other_connection = ProfileFactStore::new(dir.path());
    store.choose_direction(initial()).unwrap();
    other_connection.confirm(fact(true)).unwrap();
    drop(store);
    let reopened = ProfileFactStore::new(dir.path());
    let saved = reopened.direction_comparisons().unwrap().pop().unwrap();
    assert_eq!(saved.fact.revision, FACT);
    assert_eq!(saved.fact.contribution, "Cleaned survey data");
    assert_eq!(saved.choice, Choice::Deferred);
    assert!(saved.options[1].transfer.is_none());
    assert_eq!(reopened.get(FACT).unwrap().unwrap().revision, EDIT);
    let later = reopened.choose_direction(change(SECOND)).unwrap();
    assert_eq!(later.current.choice, Choice::First);
    let mut redundant = change(OTHER);
    redundant.previous_revision = Some(SECOND.into());
    assert!(matches!(
        reopened.choose_direction(redundant.clone()),
        Err(Unchanged)
    ));
    assert!(reopened.check_direction(&redundant).unwrap().is_none());
    assert!(matches!(
        reopened.choose_direction(change(OTHER)),
        Err(Conflict)
    ));
    let replay = reopened.choose_direction(initial()).unwrap();
    assert_eq!(replay.request.choice, Choice::Deferred);
    assert_eq!(replay.current.revision, SECOND);
    assert_eq!(reopened.direction_comparisons().unwrap().len(), 1);
    let mut conflicting = initial();
    conflicting.choice = Choice::Second;
    assert!(matches!(
        reopened.check_direction(&conflicting),
        Err(Conflict)
    ));
}
#[test]
fn amendment_winning_the_writer_lock_rejects_the_stale_review_and_rolls_back_migration() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProfileFactStore::new(dir.path());
    store.confirm(fact(false)).unwrap();
    let stale = initial();
    let path = dir.path().join("career-profile.sqlite3");
    let mut held = Connection::open(&path).unwrap();
    let lock = held
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    assert!(matches!(
        store.choose_direction(stale.clone()),
        Err(Unavailable)
    ));
    lock.rollback().unwrap();
    ProfileFactStore::new(dir.path())
        .confirm(fact(true))
        .unwrap();
    assert!(matches!(
        store.choose_direction(stale.clone()),
        Err(FactChanged)
    ));
    assert_eq!(version(&held).unwrap(), 1);
    assert!(store.direction_comparisons().unwrap().is_empty());
    let mut revised = stale;
    revised.evidence.as_mut().unwrap().fact_revision = EDIT.into();
    let saved = store.choose_direction(revised).unwrap();
    assert_eq!(saved.current.fact.contribution, "Updated coursework");
    assert_eq!(version(&held).unwrap(), 2);
}
#[test]
fn invalid_options_remain_unwritten_and_unknown_profile_schema_stays_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProfileFactStore::new(dir.path());
    store.confirm(fact(false)).unwrap();
    let mut request = initial();
    request.evidence.as_mut().unwrap().options[1].direction = "DATA QUALITY".into();
    assert!(matches!(store.choose_direction(request), Err(Invalid)));
    let db = Connection::open(dir.path().join("career-profile.sqlite3")).unwrap();
    assert_eq!(version(&db).unwrap(), 1);
    db.pragma_update(None, "user_version", 17).unwrap();
    assert!(matches!(store.direction_comparisons(), Err(Unavailable)));
    assert!(matches!(
        store.choose_direction(initial()),
        Err(Unavailable)
    ));
    assert_eq!(version(&db).unwrap(), 17);
}
