use super::*;
use rusqlite::{Connection, params};
use serde_json::{Value, json};

struct DisconnectedMail;
impl Mail for DisconnectedMail {
    fn account(&self, _: &str, _: &str) -> Result<Account> {
        panic!("a person's report must not resolve the live mail account")
    }
    async fn verify(&self, _: &Account) -> Result<()> {
        panic!("a person's report must not verify mail connectivity")
    }
    async fn send(&self, _: Envelope) -> MailResult {
        panic!("a person's report must not send mail")
    }
    async fn reconcile(&self, _: Lookup) -> MailResult {
        panic!("a person's report must not query the provider")
    }
}

fn fixture() -> Fixture {
    let f = Fixture::new();
    f.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    f
}

fn delivered(
    f: &Fixture,
    goal: &str,
    posting: &str,
    mail: &FakeMail,
    result: MailResult,
) -> Application {
    let reviewed = f.review(goal, posting);
    let id = reviewed.id.clone();
    let send = f.approve(goal, reviewed);
    let before = mail.sends.load(Ordering::SeqCst);
    *mail.response.lock().unwrap() = Some(result);
    let session = tauri::async_runtime::block_on(delivery::send(
        f.root(),
        &LiveOperations::default(),
        mail,
        send,
    ))
    .unwrap();
    assert_eq!(mail.sends.load(Ordering::SeqCst), before + 1);
    session
        .applications
        .into_iter()
        .find(|app| app.id == id)
        .unwrap()
}

fn accepted(
    f: &Fixture,
    goal: &str,
    posting: &str,
    mail: &FakeMail,
    provider: &str,
) -> Application {
    let app = delivered(f, goal, posting, mail, MailResult::Sent(provider.into()));
    assert_eq!(app.status, DeliveryStatus::Sent);
    let receipt = app.receipt.as_ref().unwrap();
    assert_eq!(receipt.provider_ref, provider);
    assert_eq!(app.attempt_id.as_deref(), Some(receipt.attempt_id.as_str()));
    app
}

fn request(
    goal: &str,
    revision: u64,
    app: &Application,
    response: &str,
    day: Option<&str>,
    note: &str,
) -> Value {
    let receipt = app.receipt.as_ref().unwrap();
    json!({
        "goalId": goal,
        "requestId": new_id(),
        "expectedRevision": revision,
        "action": {
            "kind": "record_employer_reply",
            "applicationId": app.id,
            "reviewDigest": app.review_digest,
            "attemptId": receipt.attempt_id,
            "providerRef": receipt.provider_ref,
            "settledAt": receipt.settled_at,
            "response": response,
            "receivedOn": day,
            "note": note,
        }
    })
}

fn submit(root: &Path, wire: &Value) -> Result<Session> {
    update(
        root,
        &DisconnectedMail,
        serde_json::from_value(wire.clone()).unwrap(),
    )
}

fn reopen(root: &Path, goal: &str) -> Session {
    present_person_session(
        original_person_session(root, goal).unwrap(),
        root,
        &LiveOperations::default(),
        &[],
    )
}

fn replies(session: &Session) -> Value {
    serde_json::to_value(session)
        .unwrap()
        .get("reportedReplies")
        .expect("the native response must distinguish absent projection from unavailable history")
        .clone()
}

fn assert_report(row: &Value, request: &Value, revision: u64) {
    assert_eq!(row["goalId"], request["goalId"]);
    assert_eq!(row["requestId"], request["requestId"]);
    assert_eq!(row["revision"], revision);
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
        assert_eq!(row[key], request["action"][key], "{key}");
    }
    let recorded = OffsetDateTime::parse(row["recordedAt"].as_str().unwrap(), &Rfc3339).unwrap();
    assert_eq!(recorded.offset(), time::UtcOffset::UTC);
}

#[cfg(target_os = "linux")]
const INTERVIEW: &str = "The bakery asked for an interview.\nBring a sample menu.";
#[cfg(target_os = "linux")]
const OFFER: &str = "Offered the morning shift.";

// Exercise the ordinary recorder after leaving Direct. The disconnected adapter fails
// every attempt to resolve an account, submit mail or reconcile delivery.
#[cfg(target_os = "linux")]
pub(crate) fn record_original_campaign_responses(root: &Path, goal: &str, attempt: uuid::Uuid) {
    let before = reopen(root, goal);
    let [app] = before.applications.as_slice() else {
        panic!("one accepted Campaign application")
    };
    assert!(app.status == DeliveryStatus::Sent && app.review.campaign_mail.is_some());
    assert!(app.receipt.as_ref().unwrap().attempt_id == attempt.to_string());
    assert!(replies(&before) == json!([]));
    let owners = ownership(root);
    assert_ownership(&owners, goal, app, true);

    let interview = request(
        goal,
        before.revision,
        app,
        "interview",
        Some(sent_day(app)),
        INTERVIEW,
    );
    let first = submit(root, &interview).expect("record a dated interview locally");
    assert!(first.revision == before.revision + 1);
    let offer = request(goal, first.revision, app, "offer", None, OFFER);
    let second = submit(root, &offer).expect("record an offer with unknown day");
    assert!(second.revision == first.revision + 1);
    let history = replies(&second);
    assert!(history.as_array().is_some_and(|reports| reports.len() == 2));
    assert_report(&history[0], &interview, first.revision);
    assert_report(&history[1], &offer, second.revision);
    for original in [&interview, &offer] {
        let replay = submit(root, original).expect("recover the exact original request");
        assert!(replay.revision == second.revision && replies(&replay) == history);
    }
    let current = reopen(root, goal);
    assert!(current.revision == second.revision && replies(&current) == history);
    assert!(
        serde_json::to_value(&current.applications).unwrap()
            == serde_json::to_value(&before.applications).unwrap()
    );
    assert!(ownership(root) == owners);
}

// Read the Agent projection independently in each process. No response text,
// receipt or account data crosses the process boundary in the test handoff.
#[cfg(target_os = "linux")]
pub(crate) fn expected_campaign_responses(root: &Path, goal: &str, attempt: uuid::Uuid) -> Value {
    let session = reopen(root, goal);
    let history = replies(&session);
    let Some([interview, offer]) = history.as_array().map(Vec::as_slice) else {
        panic!("two verified local responses")
    };
    let expected = |row: &Value, revision: u64, response: &str, day: Option<&str>, note: &str| {
        assert!(row["goalId"] == goal && row["attemptId"] == json!(attempt));
        assert!(
            row["response"] == response
                && row["receivedOn"] == json!(day)
                && row["note"] == note
                && row["revision"] == revision
        );
        let at = OffsetDateTime::parse(row["recordedAt"].as_str().unwrap(), &Rfc3339).unwrap();
        assert!(at.offset() == time::UtcOffset::UTC);
        json!({"revision":revision, "response":response, "receivedOn":day,
            "note":note, "recordedAt":row["recordedAt"]})
    };
    json!([
        expected(offer, session.revision, "offer", None, OFFER),
        expected(
            interview,
            session.revision - 1,
            "interview",
            Some(sent_day(&session.applications[0])),
            INTERVIEW
        )
    ])
}

/// A reply day the recorder accepts, and the same one in every process.
fn sent_day(app: &Application) -> &str {
    &app.receipt.as_ref().unwrap().settled_at[..10]
}

type DeliveryClaim = (String, String, String);
type PostingReservation = (String, Option<String>, String, String, String, i64);

#[derive(Debug, PartialEq, Eq)]
struct Ownership {
    claims: Vec<DeliveryClaim>,
    reservations: Vec<PostingReservation>,
}

fn database(root: &Path) -> Connection {
    Connection::open(root.join("goal-agent.sqlite3")).unwrap()
}

fn ownership(root: &Path) -> Ownership {
    let db = database(root);
    let mut claims = db
        .prepare("SELECT delivery_key,attempt_id,goal_id FROM delivery_claims ORDER BY attempt_id")
        .unwrap();
    let claims = claims
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<std::result::Result<Vec<_>, _>>()
        .unwrap();
    let mut reservations = db.prepare(
        "SELECT posting_key,url_key,attempt,goal,channel,settled FROM submission_sources ORDER BY attempt",
    ).unwrap();
    let reservations = reservations
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })
        .unwrap()
        .collect::<std::result::Result<Vec<_>, _>>()
        .unwrap();
    Ownership {
        claims,
        reservations,
    }
}

fn assert_ownership(ownership: &Ownership, goal: &str, app: &Application, settled: bool) {
    let key = delivery::delivery_key(&app.review).unwrap();
    let attempt = app.attempt_id.as_ref().unwrap();
    assert!(
        ownership
            .claims
            .iter()
            .any(|(delivery_key, attempt_id, goal_id)| {
                delivery_key == &key && attempt_id == attempt && goal_id == goal
            })
    );
    assert!(ownership.reservations.iter().any(
        |(posting, _, attempt_id, owner, channel, state)| {
            posting == &app.review.posting_identity
                && attempt_id == attempt
                && owner == goal
                && channel == "mail"
                && *state == i64::from(settled)
        }
    ));
}

#[test]
fn older_same_title_application_retains_its_reports_after_newer_attempts_and_trimmed_activity() {
    let f = fixture();
    let mail = FakeMail::default();
    let older = accepted(&f, FIRST, "example/older-posting", &mail, "accepted-older");
    f.update(
        FIRST,
        UpdateAction::SaveFollowup {
            application_id: older.id.clone(),
            note: "Remember to check the application after the holiday.".into(),
            reminder_on: Some("2029-01-02".into()),
        },
    );
    let newer = accepted(&f, FIRST, "example/newer-posting", &mail, "accepted-newer");
    let uncertain = delivered(
        &f,
        FIRST,
        "example/uncertain-posting",
        &mail,
        MailResult::Uncertain,
    );
    assert_eq!(uncertain.status, DeliveryStatus::Uncertain);
    assert!(uncertain.receipt.is_none());
    let other_goal = accepted(
        &f,
        SECOND,
        "example/another-goal",
        &mail,
        "accepted-other-goal",
    );
    for sibling in [&newer, &uncertain, &other_goal] {
        assert_eq!(older.review.vacancy_title, sibling.review.vacancy_title);
        assert_eq!(older.review.recipient, sibling.review.recipient);
        assert_ne!(older.id, sibling.id);
        assert_ne!(older.review.vacancy_id, sibling.review.vacancy_id);
        assert_ne!(older.review_digest, sibling.review_digest);
        assert_ne!(older.attempt_id, sibling.attempt_id);
    }

    let before = reopen(f.root(), FIRST);
    let before_other = reopen(f.root(), SECOND);
    assert_eq!(
        before
            .applications
            .iter()
            .map(|app| app.id.as_str())
            .collect::<Vec<_>>(),
        [older.id.as_str(), newer.id.as_str(), uncertain.id.as_str()]
    );
    assert_eq!(replies(&before), json!([]));
    let original_applications = serde_json::to_value(&before.applications).unwrap();
    let original_packet = serde_json::to_value(&before.packet).unwrap();
    let original_other = serde_json::to_value(&before_other).unwrap();
    let original_ownership = ownership(f.root());
    assert_eq!(original_ownership.claims.len(), 4);
    assert_eq!(original_ownership.reservations.len(), 4);
    assert_ownership(&original_ownership, FIRST, &older, true);
    assert_ownership(&original_ownership, FIRST, &newer, true);
    assert_ownership(&original_ownership, FIRST, &uncertain, false);
    assert_ownership(&original_ownership, SECOND, &other_goal, true);
    assert_eq!(mail.sends.load(Ordering::SeqCst), 4);
    assert_eq!(mail.envelopes.lock().unwrap().len(), 4);
    drop(mail);

    let first = request(
        FIRST,
        before.revision,
        &older,
        "reply",
        None,
        "Asked for more details.",
    );
    let first_saved = submit(f.root(), &first).unwrap();
    assert_eq!(first_saved.revision, before.revision + 1);
    let first_rows = replies(&first_saved);
    assert_eq!(first_rows.as_array().unwrap().len(), 1);
    assert_report(&first_rows[0], &first, first_saved.revision);
    let first_event = first_saved.events.last().unwrap().id.clone();

    let second = request(
        FIRST,
        first_saved.revision,
        &older,
        "interview",
        Some(sent_day(&older)),
        "Interview invitation.\nBring a sample\tfor discussion.",
    );
    let second_saved = submit(f.root(), &second).unwrap();
    assert_eq!(second_saved.revision, first_saved.revision + 1);
    let two_rows = replies(&second_saved);
    assert_eq!(two_rows.as_array().unwrap().len(), 2);
    assert_eq!(two_rows[0], first_rows[0]);
    assert_report(&two_rows[1], &second, second_saved.revision);
    let second_event = second_saved.events.last().unwrap().id.clone();
    assert_ne!(second_event, first_event);
    assert_eq!(
        serde_json::to_value(&second_saved.applications).unwrap(),
        original_applications
    );
    assert_eq!(
        serde_json::to_value(&second_saved.packet).unwrap(),
        original_packet
    );
    assert_eq!(ownership(f.root()), original_ownership);

    // Reusing the older receipt for a same-title newer or uncertain sibling cannot transfer it.
    for sibling in [&newer, &uncertain] {
        let mut wrong = request(FIRST, second_saved.revision, &older, "offer", None, "");
        wrong["action"]["applicationId"] = json!(sibling.id);
        wrong["action"]["reviewDigest"] = json!(sibling.review_digest);
        wrong["action"]["attemptId"] = json!(sibling.attempt_id);
        assert!(submit(f.root(), &wrong).is_err());
    }
    let cross_goal = request(SECOND, before_other.revision, &older, "rejection", None, "");
    assert!(submit(f.root(), &cross_goal).is_err());
    assert_eq!(
        serde_json::to_value(reopen(f.root(), SECOND)).unwrap(),
        original_other
    );
    assert_eq!(reopen(f.root(), FIRST).revision, second_saved.revision);

    // The local note writer normally replaces session JSON and keeps only 64 activity events.
    // Use the disconnected adapter here too, throughout the period without mail authority.
    let mut revision = second_saved.revision;
    for n in 0..65 {
        let next = update(
            f.root(),
            &DisconnectedMail,
            UpdateInput {
                goal_id: FIRST.into(),
                request_id: new_id(),
                expected_revision: revision,
                action: UpdateAction::SaveContext {
                    note: format!("Unrelated local decision {n}"),
                },
            },
        )
        .unwrap();
        revision += 1;
        assert_eq!(next.revision, revision);
    }
    drop(before);
    drop(before_other);
    drop(first_saved);
    drop(second_saved);
    let cold = reopen(f.root(), FIRST);
    assert_eq!(cold.revision, revision);
    assert_eq!(cold.events.len(), 64);
    assert!(
        cold.events
            .iter()
            .all(|event| event.id != first_event && event.id != second_event)
    );
    assert_eq!(cold.context.note, "Unrelated local decision 64");
    assert_eq!(replies(&cold), two_rows);
    assert_eq!(
        serde_json::to_value(&cold.applications).unwrap(),
        original_applications
    );
    assert_eq!(serde_json::to_value(&cold.packet).unwrap(), original_packet);
    assert_eq!(ownership(f.root()), original_ownership);
    assert_eq!(
        serde_json::to_value(reopen(f.root(), SECOND)).unwrap(),
        original_other
    );
    assert_eq!(
        cold.applications[0]
            .followup
            .as_ref()
            .unwrap()
            .reminder_on
            .as_deref(),
        Some("2029-01-02")
    );
    assert_eq!(cold.applications[2].status, DeliveryStatus::Uncertain);
    assert!(cold.applications[2].receipt.is_none());
}

#[test]
fn a_competing_request_cannot_share_the_revision_or_recover_as_the_winner() {
    let f = fixture();
    let app = accepted(
        &f,
        FIRST,
        "example/concurrent-posting",
        &FakeMail::default(),
        "accepted-race",
    );
    let revision = reopen(f.root(), FIRST).revision;
    let left = request(FIRST, revision, &app, "reply", None, "Original detail");
    let right = request(FIRST, revision, &app, "reply", None, "Original detail");
    let ready = std::sync::Barrier::new(2);
    let (a, b) = std::thread::scope(|threads| {
        let writer = threads.spawn(|| {
            ready.wait();
            submit(f.root(), &left)
        });
        ready.wait();
        let b = submit(f.root(), &right);
        (writer.join().unwrap(), b)
    });
    let (winner, loser, saved, refused) = match (a, b) {
        (Ok(saved), Err(refused)) => (&left, &right, saved, refused),
        (Err(refused), Ok(saved)) => (&right, &left, saved, refused),
        outcomes => panic!("expected one successful writer and one refusal: {outcomes:?}"),
    };
    assert!(matches!(
        refused.code,
        "stale_revision" | "store_unavailable"
    ));
    assert_eq!(saved.revision, revision + 1);
    let cold = reopen(f.root(), FIRST);
    assert_eq!(cold.revision, revision + 1);
    let rows = replies(&cold);
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_report(&rows[0], winner, revision + 1);
    assert_eq!(
        submit(f.root(), loser).unwrap_err(),
        AgentError::stale(revision + 1)
    );
    let replayed = submit(f.root(), winner).unwrap();
    assert_eq!(replayed.revision, cold.revision);
    assert_eq!(replies(&replayed), rows);
    assert_eq!(replayed.events.len(), cold.events.len());
}

#[test]
fn failure_after_creating_the_first_report_rolls_back_migration_revision_and_request() {
    let f = fixture();
    let app = accepted(
        &f,
        FIRST,
        "example/rollback-posting",
        &FakeMail::default(),
        "accepted-rollback",
    );
    let before = reopen(f.root(), FIRST);
    let original = serde_json::to_value(&before).unwrap();
    let original_ownership = ownership(f.root());
    let wire = request(
        FIRST,
        before.revision,
        &app,
        "rejection",
        None,
        "A local report.",
    );
    let input: UpdateInput = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(
        database(f.root())
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );

    let injected = std::cell::Cell::new(false);
    let failure = Store::new(f.root()).apply(input.request(), "update", &input, |tx, session| {
        super::super::employer_replies::record(tx, session, &input)?;
        assert_eq!(session.revision, before.revision + 1);
        assert_eq!(
            tx.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            4
        );
        assert_eq!(
            tx.query_row("SELECT count(*) FROM employer_reply_reports", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        // Force the actual request insert at the end of Store::apply to fail. The
        // migration, report and updated session have all happened within this transaction.
        let binding = store::digest(&("update", &input))?;
        tx.execute(
            "INSERT INTO requests VALUES (?1,?2,?3)",
            params![input.request_id, input.goal_id, binding.as_slice()],
        )?;
        injected.set(true);
        Ok(())
    });
    assert!(injected.get());
    assert_eq!(failure.err().unwrap().code, "store_unavailable");

    let db = database(f.root());
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name='employer_reply_reports'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM requests WHERE id=?1",
            [&input.request_id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    drop(db);
    assert_eq!(
        serde_json::to_value(reopen(f.root(), FIRST)).unwrap(),
        original
    );
    assert_eq!(ownership(f.root()), original_ownership);

    let saved = submit(f.root(), &wire).unwrap();
    assert_eq!(saved.revision, before.revision + 1);
    let rows = replies(&saved);
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_report(&rows[0], &wire, saved.revision);
    assert_eq!(replies(&reopen(f.root(), FIRST)), rows);

    // Exercise the existing mail claim and settlement writer through version 4 as well.
    let later = accepted(
        &f,
        FIRST,
        "example/after-report-posting",
        &FakeMail::default(),
        "accepted-after-report",
    );
    let after_send = reopen(f.root(), FIRST);
    assert_eq!(replies(&after_send), rows);
    let after_ownership = ownership(f.root());
    assert_eq!(after_ownership.claims.len(), 2);
    assert_eq!(after_ownership.reservations.len(), 2);
    assert_ownership(&after_ownership, FIRST, &app, true);
    assert_ownership(&after_ownership, FIRST, &later, true);
    assert_eq!(
        database(f.root())
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        4
    );
}

#[test]
fn a_modified_existing_report_cannot_be_read_or_replayed_as_verified_history() {
    let f = fixture();
    let app = accepted(
        &f,
        FIRST,
        "example/altered-report-posting",
        &FakeMail::default(),
        "accepted-proof",
    );
    let revision = reopen(f.root(), FIRST).revision;
    let note = "é".repeat(2000);
    let wire = request(FIRST, revision, &app, "offer", None, &note);
    let saved = submit(f.root(), &wire).unwrap();
    let rows = replies(&saved);
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_report(&rows[0], &wire, revision + 1);
    let mut over_limit = request(FIRST, saved.revision, &app, "offer", None, &note);
    over_limit["action"]["note"] = json!(format!("{note}é"));
    assert!(submit(f.root(), &over_limit).is_err());
    assert_eq!(replies(&reopen(f.root(), FIRST)), rows);

    let replacement = "z".repeat(2000);
    let db = database(f.root());
    let request_id = wire["requestId"].as_str().unwrap();
    assert_eq!(db.execute(
        "UPDATE employer_reply_reports SET record = replace(record, ?1, ?2) WHERE goal_id=?3 AND request_id=?4",
        params![note, replacement, FIRST, request_id],
    ).unwrap(), 1);
    let tampered: String = db
        .query_row(
            "SELECT record FROM employer_reply_reports WHERE goal_id=?1 AND request_id=?2",
            [FIRST, request_id],
            |row| row.get(0),
        )
        .unwrap();
    let tampered: Value = serde_json::from_str(&tampered).unwrap();
    assert_eq!(tampered["reply"]["note"], replacement);
    drop(db);

    let cold = reopen(f.root(), FIRST);
    assert_eq!(cold.revision, revision + 1);
    assert_eq!(replies(&cold), Value::Null);
    assert!(submit(f.root(), &wire).is_err());
    assert_eq!(reopen(f.root(), FIRST).revision, revision + 1);
    assert_eq!(replies(&reopen(f.root(), SECOND)), json!([]));
}
