use super::*;
use serde_json::{Value, json};

struct OfflineMail;
impl Mail for OfflineMail {
    fn account(&self, _: &str, _: &str) -> Result<Account> {
        panic!("a local report must not read the connected account")
    }
    async fn send(&self, _: Envelope) -> MailResult {
        panic!("a local report must not send a message")
    }
    async fn reconcile(&self, _: Lookup) -> MailResult {
        panic!("a local report must not read provider outcomes")
    }
}

fn accepted(f: &Fixture, posting: &str) -> Application {
    let app = f.review(FIRST, posting);
    let id = app.id.clone();
    let send = f.approve(FIRST, app);
    let mail = FakeMail::default();
    let session = tauri::async_runtime::block_on(delivery::send(
        f.root(),
        &LiveOperations::default(),
        &mail,
        send,
    ))
    .unwrap();
    assert_eq!(mail.sends.load(Ordering::SeqCst), 1);
    let app = session
        .applications
        .into_iter()
        .find(|app| app.id == id)
        .unwrap();
    assert_eq!(app.status, DeliveryStatus::Sent);
    app
}

fn fixture() -> (Fixture, Application) {
    let f = Fixture::new();
    f.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let app = accepted(&f, "example/coast");
    (f, app)
}

fn report(f: &Fixture, app: &Application) -> Value {
    let receipt = app.receipt.as_ref().unwrap();
    json!({
        "goalId": FIRST, "requestId": new_id(), "expectedRevision": f.session(FIRST).revision,
        "action": {
            "kind": "record_employer_reply", "applicationId": app.id,
            "reviewDigest": app.review_digest, "attemptId": receipt.attempt_id,
            "providerRef": receipt.provider_ref, "settledAt": receipt.settled_at,
            "response": "interview", "receivedOn": &receipt.settled_at[..10], "note": "An interview invitation.\nNext step\tconfirmed."
        }
    })
}

fn submit(f: &Fixture, wire: &Value) -> Result<Session> {
    update(
        f.root(),
        &OfflineMail,
        serde_json::from_value(wire.clone()).unwrap(),
    )
}

fn projection(session: &Session) -> Value {
    let wire = serde_json::to_value(session).unwrap();
    wire.get("reportedReplies")
        .expect("The native reply includes its verified projection")
        .clone()
}

fn database(f: &Fixture) -> rusqlite::Connection {
    rusqlite::Connection::open(f.root().join("goal-agent.sqlite3")).unwrap()
}

fn version(f: &Fixture) -> i64 {
    database(f)
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap()
}

#[test]
fn records_the_original_accepted_attempt_offline_and_replays_its_exact_request() {
    let (f, app) = fixture();
    f.update(
        FIRST,
        UpdateAction::SaveFollowup {
            application_id: app.id.clone(),
            note: "Keep the reminder separate.".into(),
            reminder_on: Some("2026-12-30".into()),
        },
    );
    let _later = f.review(FIRST, "example/other-coast");
    let before = f.session(FIRST);
    assert_eq!(projection(&before), json!([]));
    assert_eq!(version(&f), 2);
    let request = report(&f, &app);
    let saved = submit(&f, &request).unwrap();
    assert_eq!(saved.revision, before.revision + 1);
    assert_eq!(version(&f), 4);
    assert_eq!(
        serde_json::to_value(&saved.applications).unwrap(),
        serde_json::to_value(&before.applications).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&saved.packet).unwrap(),
        serde_json::to_value(&before.packet).unwrap()
    );
    let rows = projection(&saved);
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    let action = &request["action"];
    for key in [
        "applicationId",
        "reviewDigest",
        "attemptId",
        "providerRef",
        "settledAt",
        "response",
        "receivedOn",
        "note",
    ] {
        assert_eq!(row[key], action[key], "{key}");
    }
    assert_eq!(row["goalId"], FIRST);
    assert_eq!(row["requestId"], request["requestId"]);
    assert_eq!(row["revision"], saved.revision);
    assert!(OffsetDateTime::parse(row["recordedAt"].as_str().unwrap(), &Rfc3339).is_ok());
    let event = saved.events.last().unwrap();
    assert_eq!(event.kind, "employer_reply_recorded");
    assert!(!event.detail.contains("interview") && !event.detail.contains("Next step"));

    let replay = submit(&f, &request).unwrap();
    assert_eq!(replay.revision, saved.revision);
    assert_eq!(projection(&replay), projection(&saved));
    assert_eq!(replay.events.len(), saved.events.len());
    let ordinary = f.update(
        FIRST,
        UpdateAction::SaveContext {
            note: "A different decision.".into(),
        },
    );
    let replay = submit(&f, &request).unwrap();
    assert_eq!(replay.revision, ordinary.revision);
    assert_eq!(projection(&replay), projection(&saved));

    let mut second = request.clone();
    second["requestId"] = json!(new_id());
    second["expectedRevision"] = json!(ordinary.revision);
    let saved_again = submit(&f, &second).unwrap();
    let rows = projection(&saved_again);
    assert_eq!(rows.as_array().unwrap().len(), 2);
    assert_eq!(rows[0], row.clone());
    assert_eq!(rows[1]["requestId"], second["requestId"]);
    assert_eq!(rows[1]["note"], row["note"]);
    assert_eq!(rows[1]["revision"], saved_again.revision);
    let mut changed = second.clone();
    changed["action"]["note"] = json!("A different set of words.");
    assert_eq!(submit(&f, &changed).unwrap_err().code, "request_conflict");
    assert_eq!(projection(&f.session(FIRST)), rows);
    assert_eq!(projection(&f.session(SECOND)), json!([]));
    let raw: String = database(&f)
        .query_row(
            "SELECT state FROM sessions WHERE goal_id=?1",
            [FIRST],
            |row| row.get(0),
        )
        .unwrap();
    let state: Value = serde_json::from_str(&raw).unwrap();
    assert!(state.get("reportedReplies").is_none());
    assert!(!raw.contains("An interview invitation."));
}

#[test]
fn malformed_or_unowned_first_reports_cannot_migrate_or_change_the_session() {
    let (f, app) = fixture();
    let original = report(&f, &app);
    let revision = f.session(FIRST).revision;
    let mut missing = original.clone();
    missing["action"]
        .as_object_mut()
        .unwrap()
        .remove("receivedOn");
    let mut extra = original.clone();
    extra["action"]["extra"] = json!(true);
    for mut malformed in [missing, extra] {
        assert!(serde_json::from_value::<UpdateInput>(malformed.take()).is_err());
    }
    for (field, invalid) in [
        ("response", json!("unknown")),
        ("receivedOn", json!("2027-02-29")),
        ("receivedOn", json!("2028-2-29")),
        ("receivedOn", json!("0000-01-01")),
        ("note", json!(" leading")),
        ("note", json!("line\u{0007}bad")),
        ("note", json!("x".repeat(2001))),
        ("reviewDigest", json!("0".repeat(64))),
        ("attemptId", json!(new_id())),
        ("providerRef", json!("different-provider-reference")),
        ("settledAt", json!("2026-12-10T00:00:00Z")),
        ("applicationId", json!(new_id())),
    ] {
        let mut bad = original.clone();
        bad["action"][field] = invalid;
        if let Ok(input) = serde_json::from_value::<UpdateInput>(bad) {
            assert!(update(f.root(), &OfflineMail, input).is_err(), "{field}");
        }
        assert_eq!(version(&f), 2);
        assert_eq!(f.session(FIRST).revision, revision);
        assert_eq!(projection(&f.session(FIRST)), json!([]));
    }
    let mut stale = original.clone();
    stale["expectedRevision"] = json!(revision - 1);
    assert_eq!(submit(&f, &stale).unwrap_err(), AgentError::stale(revision));
    database(&f)
        .execute("UPDATE submission_sources SET goal=?1", [SECOND])
        .unwrap();
    assert!(submit(&f, &original).is_err());
    assert_eq!(version(&f), 2);
    assert_eq!(f.session(FIRST).revision, revision);
    database(&f)
        .execute("UPDATE submission_sources SET goal=?1, settled=0", [FIRST])
        .unwrap();
    assert!(submit(&f, &original).is_err());
    assert_eq!(version(&f), 2);
}

#[test]
fn compatible_earlier_schemas_remain_passive_and_upgrade_only_on_the_first_report() {
    for prior in [1, 3] {
        let (f, app) = fixture();
        if prior == 1 {
            database(&f).execute_batch("DROP INDEX history_posting; DROP INDEX history_url;
                DROP TABLE submission_sources; DROP TABLE history_reviews; DROP TABLE history_requests; DROP TABLE history_rows;
                PRAGMA user_version=1;").unwrap();
        } else {
            Store::new(f.root())
                .write_history(store::ensure_mandates)
                .unwrap();
        }
        assert_eq!(version(&f), prior);
        assert_eq!(projection(&f.session(FIRST)), json!([]));
        assert_eq!(version(&f), prior);
        let mut first = report(&f, &app);
        first["action"]["receivedOn"] = Value::Null;
        first["action"]["note"] = json!("");
        let row = submit(&f, &first).unwrap();
        assert_eq!(version(&f), 4);
        assert_eq!(projection(&row)[0]["receivedOn"], Value::Null);
        assert_eq!(projection(&f.session(FIRST)), projection(&row));
        Store::new(f.root())
            .write_history(|tx| {
                store::ensure_mandates(tx)?;
                store::ensure_history(tx)
            })
            .unwrap();
        assert_eq!(version(&f), 4);
        assert_eq!(projection(&f.session(FIRST)), projection(&row));
    }
}

#[test]
fn loss_of_a_persisted_report_is_not_an_empty_history_or_successful_replay() {
    let (f, app) = fixture();
    let original = report(&f, &app);
    let recorded = submit(&f, &original).unwrap();
    assert_eq!(projection(&recorded).as_array().unwrap().len(), 1);
    database(&f)
        .execute(
            "DELETE FROM employer_reply_reports WHERE goal_id=?1",
            [FIRST],
        )
        .unwrap();
    let read = f.session(FIRST);
    assert_eq!(read.revision, recorded.revision);
    assert_eq!(projection(&read), Value::Null);
    assert!(submit(&f, &original).is_err());
    assert_eq!(f.session(FIRST).revision, recorded.revision);
    assert_eq!(projection(&f.session(SECOND)), json!([]));
}

#[test]
fn a_reply_day_before_the_send_or_in_the_future_saves_nothing() {
    let (f, app) = fixture();
    let original = report(&f, &app);
    let revision = f.session(FIRST).revision;
    let format = time::macros::format_description!("[year]-[month]-[day]");
    let shifted = |days| {
        (OffsetDateTime::now_utc() + time::Duration::days(days))
            .date()
            .format(&format)
            .unwrap()
    };
    for day in [shifted(-3), shifted(3)] {
        let mut request = original.clone();
        request["action"]["receivedOn"] = json!(day);
        assert_eq!(submit(&f, &request).unwrap_err().code, "validation");
    }
    assert_eq!(f.session(FIRST).revision, revision);
    assert_eq!(projection(&f.session(FIRST)), json!([]));
}
