//! Each route which sends: approve, exclude, try to send.

use super::*;
use crate::goal_agent::employer_exclusions::{self, Input};

fn exclude(root: &Path, name: &str, domain: Option<&str>, job: Option<(&str, &str)>) -> String {
    let goal = job.map_or(FIRST, |(goal, _)| goal);
    let listed = employer_exclusions::execute(
        root,
        Input::Add {
            goal_id: goal.into(),
            name: name.into(),
            domain: domain.map(str::to_owned),
            all_goals: true,
            vacancy_id: job.map(|(_, vacancy)| vacancy.into()),
            include_board: false,
        },
    )
    .unwrap();
    listed["entries"].as_array().unwrap().last().unwrap()["id"]
        .as_str()
        .unwrap()
        .into()
}

fn allow_again(root: &Path, id: String) {
    employer_exclusions::execute(
        root,
        Input::Remove {
            goal_id: FIRST.into(),
            id,
        },
    )
    .unwrap();
}

fn send(root: &Path, mail: &FakeMail, input: &serde_json::Value) -> Result<Session> {
    tauri::async_runtime::block_on(delivery::send(
        root,
        &LiveOperations::default(),
        mail,
        serde_json::from_value(input.clone()).unwrap(),
    ))
}

fn rows(root: &Path) -> (i64, i64) {
    let db = rusqlite::Connection::open(root.join("goal-agent.sqlite3")).unwrap();
    let count = |table: &str| {
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .unwrap()
    };
    (count("delivery_claims"), count("submission_sources"))
}

fn fixture() -> Fixture {
    let f = Fixture::new();
    f.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    f
}

#[test]
fn an_approved_application_is_not_sent_once_its_employer_is_excluded() {
    let f = fixture();
    let application = f.review(FIRST, "example/coast");
    let vacancy = application.review.vacancy_id.clone();
    let first = serde_json::to_value(f.approve(FIRST, application)).unwrap();
    let other = f.review(SECOND, "example/river");
    let second = serde_json::to_value(f.approve(SECOND, other)).unwrap();
    let mail = FakeMail::default();
    // The job itself, and the recipient's domain.
    for id in [
        exclude(f.root(), "Another name", None, Some((FIRST, &vacancy))),
        exclude(f.root(), "Another name", Some("example.invalid"), None),
    ] {
        let refused = send(f.root(), &mail, &first).unwrap_err();
        assert_eq!(refused.code, "employer_excluded");
        assert_eq!(rows(f.root()), (0, 0));
        assert_eq!(mail.sends.load(Ordering::SeqCst), 0);
        let application = &f.session(FIRST).applications[0];
        assert_eq!(application.status, DeliveryStatus::Approved);
        assert_eq!(application.attempt_id, None);
        allow_again(f.root(), id);
    }
    // While one job is excluded, another receives exactly one message.
    exclude(f.root(), "Another name", None, Some((FIRST, &vacancy)));
    send(f.root(), &mail, &second).unwrap();
    assert_eq!(mail.sends.load(Ordering::SeqCst), 1);
    assert_eq!(
        send(f.root(), &mail, &first).unwrap_err().code,
        "employer_excluded"
    );
    assert_eq!(mail.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn a_matching_name_asks_at_approval_and_the_answer_lets_the_job_leave_once() {
    let f = fixture();
    let application = f.review(FIRST, "example/coast");
    let vacancy = application.review.vacancy_id.clone();
    exclude(f.root(), "EXAMPLE LABORATORY", None, None);
    let approve = || {
        update(
            f.root(),
            &FakeMail::default(),
            UpdateInput {
                goal_id: FIRST.into(),
                request_id: new_id(),
                expected_revision: f.session(FIRST).revision,
                action: UpdateAction::ApproveApplication {
                    application_id: application.id.clone(),
                    review_digest: application.review_digest.clone(),
                },
            },
        )
    };
    assert_eq!(approve().unwrap_err().code, "employer_match_needs_answer");
    assert_eq!(
        f.session(FIRST).applications[0].status,
        DeliveryStatus::Review
    );
    employer_exclusions::execute(
        f.root(),
        Input::AllowJob {
            goal_id: FIRST.into(),
            vacancy_id: vacancy,
        },
    )
    .unwrap();
    let approved = approve().unwrap();
    let input = serde_json::to_value(SendInput {
        goal_id: FIRST.into(),
        request_id: new_id(),
        expected_revision: approved.revision,
        application_id: application.id.clone(),
        mandate_id: approved.applications[0].mandate_id.clone().unwrap(),
    })
    .unwrap();
    let mail = FakeMail::default();
    send(f.root(), &mail, &input).unwrap();
    send(f.root(), &mail, &input).unwrap();
    assert_eq!(mail.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn a_new_review_is_refused_for_an_excluded_recipient_domain() {
    let f = fixture();
    let application = f.review(FIRST, "example/coast");
    exclude(f.root(), "Another name", Some("example.invalid"), None);
    let before = f.session(FIRST);
    let refused = update(
        f.root(),
        &FakeMail::default(),
        UpdateInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: before.revision,
            action: UpdateAction::ReviewApplication {
                account_id: "synthetic-account".into(),
                account_generation: "original-generation".into(),
                recipient: application.review.recipient.clone(),
                subject: "Research application".into(),
                body: "Please find my materials attached.".into(),
                campaign_packet: None,
                panta_packet: None,
            },
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, "employer_excluded");
    assert_eq!(f.session(FIRST).applications.len(), 1);
}

#[cfg(target_os = "linux")]
#[test]
fn a_list_names_the_excluded_application_and_stops_before_it() {
    let f = fixture();
    let reviews = [
        f.review(FIRST, "example/coast"),
        f.review(FIRST, "example/river"),
    ];
    let batch = |mail: &FakeMail| {
        let input = BatchInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: f.session(FIRST).revision,
            applications: reviews
                .iter()
                .map(|app| BatchItem {
                    application_id: app.id.clone(),
                    review_digest: app.review_digest.clone(),
                })
                .collect(),
            expires_at: (OffsetDateTime::now_utc() + time::Duration::minutes(2))
                .format(&Rfc3339)
                .unwrap(),
        };
        tauri::async_runtime::block_on(delivery::batch(
            f.root(),
            &LiveOperations::default(),
            mail,
            input,
        ))
    };
    let mail = FakeMail::default();
    let id = exclude(
        f.root(),
        "Another name",
        None,
        Some((FIRST, &reviews[1].review.vacancy_id)),
    );
    let refused = batch(&mail).unwrap_err();
    assert_eq!(refused.code, "employer_excluded");
    assert_eq!(
        refused.application_id.map(|id| id.to_string()),
        Some(reviews[1].id.clone())
    );
    let session = f.session(FIRST);
    assert!(session.batches.is_empty());
    assert!(
        session
            .applications
            .iter()
            .all(|app| app.status == DeliveryStatus::Review)
    );
    assert_eq!(mail.sends.load(Ordering::SeqCst), 0);
    allow_again(f.root(), id);
    // Excluded while the first one is being sent: the list stops there and says why.
    struct ExcludingMail<'a>(&'a Path, String, FakeMail);
    impl Mail for ExcludingMail<'_> {
        fn account(&self, id: &str, generation: &str) -> Result<Account> {
            self.2.account(id, generation)
        }
        async fn send(&self, message: Envelope) -> MailResult {
            exclude(self.0, "Another name", None, Some((FIRST, &self.1)));
            self.2.send(message).await
        }
        async fn reconcile(&self, lookup: Lookup) -> MailResult {
            self.2.reconcile(lookup).await
        }
    }
    let mail = ExcludingMail(
        f.root(),
        reviews[1].review.vacancy_id.clone(),
        FakeMail::default(),
    );
    let input = BatchInput {
        goal_id: FIRST.into(),
        request_id: new_id(),
        expected_revision: f.session(FIRST).revision,
        applications: reviews
            .iter()
            .map(|app| BatchItem {
                application_id: app.id.clone(),
                review_digest: app.review_digest.clone(),
            })
            .collect(),
        expires_at: (OffsetDateTime::now_utc() + time::Duration::minutes(2))
            .format(&Rfc3339)
            .unwrap(),
    };
    let session = tauri::async_runtime::block_on(delivery::batch(
        f.root(),
        &LiveOperations::default(),
        &mail,
        input,
    ))
    .unwrap();
    assert_eq!(mail.2.sends.load(Ordering::SeqCst), 1);
    assert_eq!(session.batches[0].status, BatchStatus::Stopped);
    assert_eq!(rows(f.root()), (1, 1));
    let held = session.events.last().unwrap();
    assert_eq!(held.kind, "application_batch_held");
    assert!(held.detail.contains("you excluded this employer"));
}
