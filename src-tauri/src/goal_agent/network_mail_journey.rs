use super::*;
use provider_connections::campaign_fixture::{Receiver, SOURCE};
use std::{fs, io::Write as _, time::SystemTime};

fn emit(work: &Path, name: &str, value: &impl serde::Serialize) {
    fs::write(work.join(name), serde_json::to_vec(value).unwrap()).unwrap();
}

pub(crate) async fn submit_mail(
    root: &Path,
    goal: &str,
    receiver: &Receiver,
    packet: CampaignMailPacket,
) {
    submit_observed_mail(root, goal, receiver, packet, None).await;
}

pub(crate) async fn submit_observed_mail(
    root: &Path,
    goal: &str,
    receiver: &Receiver,
    packet: CampaignMailPacket,
    connector_log: Option<&Path>,
) {
    let store = Store::new(root);
    let work = root.parent().unwrap();
    let mail = ObservedMail {
        connections: providers::Connections::with_receiver(root, goal, receiver),
        connector_log,
    };
    let apply = |action| {
        update(
            root,
            &mail,
            UpdateInput {
                goal_id: goal.into(),
                request_id: new_id(),
                expected_revision: store.read(goal).unwrap().revision,
                action,
            },
        )
    };
    let review = |recipient: &str| {
        apply(UpdateAction::ReviewApplication {
            account_id: receiver.account.id.to_string(),
            account_generation: receiver.account.generation.to_string(),
            recipient: recipient.into(),
            subject: "Synthetic bakery application".into(),
            body: "Please find my two reviewed documents.".into(),
            campaign_packet: Some(Box::new(packet.clone())),
            panta_packet: None,
        })
    };
    assert_eq!(
        review("other@example.invalid").unwrap_err().code,
        "application_email_unverified"
    );
    let reviewed = review("hiring@example.invalid").unwrap();
    let [app] = reviewed.applications.as_slice() else {
        panic!("expected one application")
    };
    assert_eq!(app.status, DeliveryStatus::Review);
    let source = app.review.campaign_mail.as_ref().unwrap();
    assert_eq!(source.packet, MailPacketBinding::Campaign(packet.clone()));
    assert_eq!(source.source_url, SOURCE);
    assert!(source.excerpt.contains("hiring@example.invalid"));
    emit(work, "review.json", app);
    let approved = apply(UpdateAction::ApproveApplication {
        application_id: app.id.clone(),
        review_digest: app.review_digest.clone(),
    })
    .unwrap();
    let app = &approved.applications[0];
    assert_eq!(app.status, DeliveryStatus::Approved);
    emit(work, "approved.json", app);
    let send = SendInput {
        goal_id: goal.into(),
        request_id: new_id(),
        expected_revision: approved.revision,
        application_id: app.id.clone(),
        mandate_id: app.mandate_id.clone().unwrap(),
    };
    emit(work, "send-request.json", &send);
    let terminal = delivery::send(root, &LiveOperations::default(), &mail, send)
        .await
        .unwrap();
    let app = &terminal.applications[0];
    assert_eq!(
        app.status,
        if std::env::var("KAREERO_QA_NETWORK_MODE").unwrap() == "lost" {
            DeliveryStatus::Uncertain
        } else {
            DeliveryStatus::Sent
        }
    );
    emit(work, "terminal.json", app);
}

pub(crate) fn saved_mail_applications(root: &Path, goal: &str) -> serde_json::Value {
    serde_json::to_value(Store::new(root).read(goal).unwrap().applications).unwrap()
}

struct ObservedMail<'a> {
    connections: providers::Connections<'a>,
    connector_log: Option<&'a Path>,
}

impl ObservedMail<'_> {
    fn record(&self, operation: &str, attempt_id: Option<&str>) {
        if let Some(path) = self.connector_log {
            let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
            let recorded_ns = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let event = serde_json::json!({
                "pid": std::process::id(),
                "recordedNs": u64::try_from(recorded_ns).unwrap(),
                "operation": operation,
                "attemptId": attempt_id,
            });
            writeln!(file, "{event}").unwrap();
        }
    }
}

impl Mail for ObservedMail<'_> {
    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        self.connections.account(id, generation)
    }

    async fn verify(&self, account: &Account) -> Result<()> {
        self.record("verify_account", None);
        self.connections.verify(account).await
    }

    async fn send(&self, message: Envelope) -> MailResult {
        self.record("send", Some(&message.attempt_id));
        self.connections.send(message).await
    }

    async fn reconcile(&self, lookup: Lookup) -> MailResult {
        self.record("reconcile", Some(&lookup.attempt_id));
        self.connections.reconcile(lookup).await
    }
}

// Account lookup and send-only reconciliation are local. A replay must not verify or dispatch.
struct ColdReader<'a>(providers::Connections<'a>);
impl Mail for ColdReader<'_> {
    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        self.0.account(id, generation)
    }
    async fn verify(&self, _: &Account) -> Result<()> {
        panic!("cold read attempted verification")
    }
    async fn send(&self, _: Envelope) -> MailResult {
        panic!("cold read attempted delivery")
    }
    async fn reconcile(&self, lookup: Lookup) -> MailResult {
        self.0.reconcile(lookup).await
    }
}

#[test]
#[ignore = "run via tests/application-delivery/run_campaign_network.py after submit exits"]
fn cold() {
    let work = std::path::PathBuf::from(std::env::var_os("KAREERO_QA_NETWORK_WORK").unwrap());
    let root = work.join("app-profile");
    let request: SendInput =
        serde_json::from_slice(&fs::read(work.join("send-request.json")).unwrap()).unwrap();
    tauri::async_runtime::block_on(async {
        let session = Store::new(&root).read(&request.goal_id).unwrap();
        let [app] = session.applications.as_slice() else {
            panic!("expected one persisted application")
        };
        let goal = request.goal_id.clone();
        let mail = ColdReader(providers::Connections::new(&root, &goal));
        let live = LiveOperations::default();
        if app.status == DeliveryStatus::Uncertain {
            let checked = delivery::reconcile(
                &root,
                &live,
                &mail,
                ReconcileInput {
                    goal_id: goal.clone(),
                    request_id: new_id(),
                    expected_revision: session.revision,
                    application_id: app.id.clone(),
                },
            )
            .await
            .unwrap();
            assert_eq!(checked.applications[0].status, DeliveryStatus::Uncertain);
        }
        let replay = delivery::send(&root, &live, &mail, request).await.unwrap();
        assert_eq!(replay.applications[0].attempt_id, app.attempt_id);
        emit(
            &work,
            "cold.json",
            &Store::new(&root).read(&goal).unwrap().applications[0],
        );
    });
}
