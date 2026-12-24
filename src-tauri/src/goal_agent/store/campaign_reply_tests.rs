use super::*;
use crate::goal_agent::types::new_id;
use serde_json::{Value, json};

fn ordinary(version: i64) -> Connection {
    let db = Connection::open_in_memory().unwrap();
    for (_, statement) in SCHEMA
        .iter()
        .chain(
            (version >= 2)
                .then_some(HISTORY_SCHEMA.as_slice())
                .unwrap_or_default(),
        )
        .chain(
            (version >= 3)
                .then_some(MANDATE_SCHEMA.as_slice())
                .unwrap_or_default(),
        )
        .chain(
            (version >= 4)
                .then_some(employer_replies::SCHEMA.as_slice())
                .unwrap_or_default(),
        )
    {
        db.execute(statement, []).unwrap();
    }
    db.pragma_update(None, "application_id", APPLICATION_ID)
        .unwrap();
    db.pragma_update(None, "user_version", version).unwrap();
    db
}

fn state(goal: &str, revision: u64) -> Value {
    let mut session = Session::empty(goal);
    session.revision = revision;
    let mut state = serde_json::to_value(session).unwrap();
    state.as_object_mut().unwrap().remove("reportedReplies");
    state
}

fn save_session(db: &Connection, goal: &str, revision: i64, storage: &Value) {
    db.execute(
        "INSERT INTO sessions VALUES (?1,?2,?3)
         ON CONFLICT(goal_id) DO UPDATE SET revision=excluded.revision,state=excluded.state",
        params![goal, revision, storage.to_string()],
    )
    .unwrap();
}

#[test]
fn a_complete_campaign_reply_session_never_synthesizes_missing_or_crossed_state() {
    let db = ordinary(4);
    let goal = new_id();
    assert!(complete_campaign_reply_session(&db, &goal).is_err());
    assert!(check_campaign_population(&goal, &goal, 0, 0, 0).is_err());
    for (revision, data) in [
        (1, state(&new_id(), 1)),
        (1, state(&goal, 2)),
        (1, state(&goal, 0)),
        (
            1,
            json!({"goalId": goal, "revision": 1, "applications": []}),
        ),
    ] {
        save_session(&db, &goal, revision, &data);
        assert!(complete_campaign_reply_session(&db, &goal).is_err());
    }
    save_session(&db, &goal, 1, &state(&goal, 1));
    let session = complete_campaign_reply_session(&db, &goal).unwrap();
    assert!(employer_replies::read(&db, &session).unwrap().is_empty());
}

#[test]
fn old_exact_layouts_are_passive_and_new_layouts_require_their_complete_ledger() {
    let goal = new_id();
    for version in 1..=4 {
        let db = ordinary(version);
        assert_eq!(verified_application_history_version(&db).unwrap(), version);
        let mut saved = state(&goal, 2);
        save_session(&db, &goal, 2, &saved);
        let session = complete_campaign_reply_session(&db, &goal).unwrap();
        assert!(employer_replies::read(&db, &session).unwrap().is_empty());
        saved["employerReplyCount"] = json!(1);
        save_session(&db, &goal, 2, &saved);
        let session = complete_campaign_reply_session(&db, &goal).unwrap();
        assert!(employer_replies::read(&db, &session).is_err());
        assert_eq!(verified_application_history_version(&db).unwrap(), version);
    }
    let db = ordinary(1);
    db.execute_batch(
        "CREATE TABLE protected_claims (id TEXT NOT NULL);
                      CREATE TABLE protected_sources (id TEXT NOT NULL);",
    )
    .unwrap();
    db.pragma_update(None, "user_version", 4).unwrap();
    assert!(verified_application_history_version(&db).is_err());
}
