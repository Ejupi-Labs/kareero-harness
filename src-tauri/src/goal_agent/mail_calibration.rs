//! A disposable single-application journey using the ordinary native review and claim.

use super::{LiveOperations, Store, UpdateAction, UpdateInput, delivery, types::*, update};
use crate::{
    application_packet::PacketReviews,
    goal_store::GoalStore,
    goals::CreateGoalInput,
    mail_calibration::Case,
    mail_request_observer::Operation,
    profile_fact_store::ProfileFactStore,
    profile_facts::{ConfirmationInput, ConfirmationResult, normalize},
    vacancies::Lead,
    vacancy_store::VacancyStore,
};
use delivery::{Account, Envelope, Lookup, Mail, MailResult, SendBoundary};
use provider_connections::gmail::{
    Attachment, ClaimedEmail, DeliveryOutcome,
    local_calibration::{BODY, LocalCalibration, RECIPIENT, SUBJECT},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

const MARKER: &str = ".mail-calibration-receipt";

struct FixtureMail<'a>(&'a LocalCalibration);

impl FixtureMail<'_> {
    fn account_record(&self) -> Account {
        let account = self.0.account();
        Account {
            id: account.id.to_string(),
            generation: account.generation.to_string(),
            label: account.label.clone(),
            sender_key: super::store::sha_hex(account.google_subject.as_bytes()),
        }
    }
}

impl Mail for FixtureMail<'_> {
    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        let account = self.account_record();
        if account.id != id || account.generation != generation {
            return Err(unavailable());
        }
        Ok(account)
    }

    async fn verify_observed(&self, account: &Account, observation: Operation) -> Result<()> {
        observation.preflight_entered();
        self.account(&account.id, &account.generation)?;
        self.0
            .verify(&|event| observation.observe_request(event))
            .await
            .map_err(|_| AgentError::new("calibration_preflight_refused"))
    }

    async fn send(&self, message: Envelope) -> MailResult {
        self.send_observed(message, Operation::default()).await
    }

    async fn send_observed(&self, message: Envelope, observation: Operation) -> MailResult {
        observation.dispatch_entered();
        if self
            .account(&message.account.id, &message.account.generation)
            .is_err()
        {
            return MailResult::NotSent;
        }
        let Ok(attempt_id) = Uuid::parse_str(&message.attempt_id) else {
            return MailResult::NotSent;
        };
        let claimed = ClaimedEmail {
            account_id: self.0.account().id,
            account_generation: self.0.account().generation,
            attempt_id,
            message_id: message.message_id,
            recipient: message.recipient,
            subject: message.subject,
            body: message.body,
            expires_at: message.expires_at.map(std::time::SystemTime::from),
            attachments: message
                .attachments
                .into_iter()
                .map(|file| Attachment {
                    filename: file.name,
                    content_type: file.content_type.into(),
                    bytes: file.bytes,
                })
                .collect(),
        };
        match self
            .0
            .send(&claimed, &|event| observation.observe_request(event))
            .await
        {
            DeliveryOutcome::Sent { provider_ref } => MailResult::Sent(provider_ref),
            DeliveryOutcome::NotSent => MailResult::NotSent,
            DeliveryOutcome::NotConnected => MailResult::NotConnected,
            DeliveryOutcome::Uncertain => MailResult::Uncertain,
        }
    }

    async fn reconcile(&self, _: Lookup) -> MailResult {
        MailResult::Uncertain
    }
}

fn apply_fixture(
    root: &Path,
    goal: &str,
    mail: &FixtureMail<'_>,
    action: UpdateAction,
) -> Result<Session> {
    update(
        root,
        mail,
        UpdateInput {
            goal_id: goal.into(),
            request_id: new_id(),
            expected_revision: Store::new(root).read(goal)?.revision,
            action,
        },
    )
}

fn review_fixture(root: &Path, goal: &str, mail: &FixtureMail<'_>) -> Result<Session> {
    GoalStore::new(root)
        .create_goal(CreateGoalInput {
            id: goal.into(),
            title: "Synthetic mail calibration goal".into(),
            aim: None,
        })
        .map_err(|_| unavailable())?;
    let fact = normalize(ConfirmationInput {
        request_id: new_id(),
        fact_id: None,
        expected_revision: None,
        kind: "project".into(),
        contribution: "Completed a synthetic research exercise.".into(),
        source: "Synthetic calibration record".into(),
    })
    .map_err(|_| unavailable())?;
    if !matches!(
        ProfileFactStore::new(root)
            .confirm(fact)
            .map_err(|_| unavailable())?,
        ConfirmationResult::Committed { .. }
    ) {
        return Err(unavailable());
    }
    let vacancy = VacancyStore::new(root)
        .observe(
            goal,
            &Lead {
                listing_id: "local-mail-observation".into(),
                title: "Synthetic vacancy".into(),
                employer: Some("Synthetic organisation".into()),
                location_class: "physical_ch".into(),
                location_text: None,
                employment_type: None,
                job_url: None,
                job_open_key: None,
                active_in_index: Some(true),
                sources: Vec::new(),
                matched_location: None,
                countries: Vec::new(),
            },
            OffsetDateTime::now_utc(),
            true,
        )
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    let apply = |action| apply_fixture(root, goal, mail, action);
    let mut draft = apply(UpdateAction::PrepareMaterials {
        vacancy_id: vacancy.vacancy_id.clone(),
    })?
    .packet
    .and_then(|packet| packet.draft)
    .ok_or_else(unavailable)?;
    draft.name = "Synthetic Applicant".into();
    draft.contact = "candidate@example.invalid".into();
    draft.narrative = "Synthetic cover letter for the local receiver.".into();
    draft.narrative_approved = true;
    for fact in &mut draft.facts {
        fact.wording_approved = true;
    }
    let packets = PacketReviews::default();
    let operation = packets
        .preview(root, draft)
        .map_err(|_| unavailable())?
        .operation
        .ok_or_else(unavailable)?;
    packets
        .save(root, operation.clone())
        .map_err(|_| unavailable())?;
    apply(UpdateAction::UseReviewedPacket {
        vacancy_id: vacancy.vacancy_id,
        packet_operation_id: operation.operation_id,
    })?;
    let account = mail.account_record();
    apply(UpdateAction::ReviewApplication {
        account_id: account.id,
        account_generation: account.generation,
        recipient: RECIPIENT.into(),
        subject: SUBJECT.into(),
        body: BODY.into(),
        campaign_packet: None,
        panta_packet: None,
    })
}

fn approve_fixture(
    root: &Path,
    goal: &str,
    mail: &FixtureMail<'_>,
    reviewed: &Session,
) -> Result<SendInput> {
    let app = reviewed.applications.last().ok_or_else(unavailable)?;
    let authorized = apply_fixture(
        root,
        goal,
        mail,
        UpdateAction::ApproveApplication {
            application_id: app.id.clone(),
            review_digest: app.review_digest.clone(),
        },
    )?;
    let app = authorized.applications.last().ok_or_else(unavailable)?;
    Ok(SendInput {
        goal_id: goal.into(),
        request_id: new_id(),
        expected_revision: authorized.revision,
        application_id: app.id.clone(),
        mandate_id: app.mandate_id.clone().ok_or_else(unavailable)?,
    })
}

async fn dispatch_expiring_fixture(
    root: &Path,
    goal: &str,
    mail: &FixtureMail<'_>,
    reviewed: &Session,
) -> Result<Session> {
    let [app] = reviewed.applications.as_slice() else {
        return Err(unavailable());
    };
    // Let ordinary batch approval capture the original cutoff for this one synthetic item.
    let expiry =
        OffsetDateTime::from_unix_timestamp(OffsetDateTime::now_utc().unix_timestamp() + 6)
            .map_err(|_| unavailable())?
            .format(&Rfc3339)
            .map_err(|_| unavailable())?;
    delivery::batch(
        root,
        &LiveOperations::default(),
        mail,
        BatchInput {
            goal_id: goal.into(),
            request_id: new_id(),
            expected_revision: reviewed.revision,
            applications: vec![BatchItem {
                application_id: app.id.clone(),
                review_digest: app.review_digest.clone(),
            }],
            expires_at: expiry,
        },
    )
    .await
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CalibrationReceipt {
    scope: String,
    goal: String,
    application: String,
    attempt: Option<String>,
}

fn cold(root: &Path, scope: &str) -> Result<Value> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(root.join(MARKER))
        .map_err(|_| unavailable())?;
    let meta = file.metadata().map_err(|_| unavailable())?;
    if !meta.is_file()
        || meta.mode() & 0o7777 != 0o600
        || meta.nlink() != 1
        || meta.uid() != unsafe { libc::geteuid() }
        || meta.len() > 1024
    {
        return Err(unavailable());
    }
    let mut body = Vec::new();
    file.take(1025)
        .read_to_end(&mut body)
        .map_err(|_| unavailable())?;
    let receipt: CalibrationReceipt = serde_json::from_slice(&body).map_err(|_| unavailable())?;
    if receipt.scope != scope {
        return Err(unavailable());
    }
    let session = Store::new(root).read(&receipt.goal)?;
    let [app] = session.applications.as_slice() else {
        return Err(unavailable());
    };
    if app.id != receipt.application || app.attempt_id != receipt.attempt {
        return Err(unavailable());
    }
    Ok(json!({"outcome":app.status,"attemptRetained":app.attempt_id.is_some()}))
}

pub(crate) async fn run(
    root: &Path,
    scope: &str,
    case: Case,
    route: &LocalCalibration,
) -> Result<Value> {
    match case {
        Case::Cold => return cold(root, scope),
        Case::Quiet => return Ok(json!({"outcome":"quiet"})),
        _ => (),
    }
    let goal = new_id();
    let mail = FixtureMail(route);
    let reviewed = review_fixture(root, &goal, &mail)?;
    let boundary = match case {
        Case::BeforeDispatch => SendBoundary::BeforeDispatch,
        Case::PreflightOnly => SendBoundary::BeforeClaim,
        _ => SendBoundary::ThroughDispatch,
    };
    let outcome = if case == Case::FinalExpiry {
        dispatch_expiring_fixture(root, &goal, &mail, &reviewed).await
    } else {
        let send = approve_fixture(root, &goal, &mail, &reviewed)?;
        delivery::send_at_boundary(root, &LiveOperations::default(), &mail, send, boundary).await
    };
    let (session, refused) = match outcome {
        Ok(session) => (session, false),
        Err(error)
            if error.code == "calibration_preflight_refused"
                && matches!(case, Case::LocalRefusal | Case::TokenRefusal) =>
        {
            (Store::new(root).read(&goal)?, true)
        }
        Err(error) => return Err(error),
    };
    let [app] = session.applications.as_slice() else {
        return Err(unavailable());
    };
    let expected = match case {
        Case::Accepted | Case::HeldDispatch => DeliveryStatus::Sent,
        Case::LostReply | Case::BeforeDispatch | Case::TransportFailure => {
            DeliveryStatus::Uncertain
        }
        // Preserve the actual outcome even when the ordinary deadline wins before the
        // requested fixture boundary. The receiver qualifies the observations independently.
        Case::FinalExpiry => app.status,
        Case::PreflightOnly => DeliveryStatus::Approved,
        Case::LocalRefusal | Case::TokenRefusal if refused => DeliveryStatus::Approved,
        _ => return Err(unavailable()),
    };
    if app.status != expected {
        return Err(unavailable());
    }
    let receipt = CalibrationReceipt {
        scope: scope.into(),
        goal,
        application: app.id.clone(),
        attempt: app.attempt_id.clone(),
    };
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(root.join(MARKER))
        .map_err(|_| unavailable())?;
    serde_json::to_writer(&mut file, &receipt).map_err(|_| unavailable())?;
    file.flush().map_err(|_| unavailable())?;
    file.sync_all().map_err(|_| unavailable())?;
    Ok(json!({"outcome":app.status,"hasAttempt":app.attempt_id.is_some()}))
}
