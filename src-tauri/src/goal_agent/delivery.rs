use super::{
    LiveOperations,
    store::{self, Store, sha_hex},
    tools,
    types::*,
};
use crate::packet_export::VersionDocuments;
use rusqlite::Transaction;
use std::{collections::HashSet, future::Future, path::Path};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

pub(crate) struct Account {
    pub id: String,
    pub label: String,
    pub generation: String,
    pub sender_key: String,
}
pub(crate) struct MailAttachment {
    pub name: String,
    pub bytes: Vec<u8>,
}
pub(crate) struct Envelope {
    pub account: Account,
    pub attempt_id: String,
    pub message_id: String,
    pub recipient: String,
    pub subject: String,
    pub body: String,
    pub attachments: Vec<MailAttachment>,
    pub expires_at: Option<OffsetDateTime>,
}
pub(crate) struct Lookup {
    pub account: Account,
    pub attempt_id: String,
    pub message_id: String,
}
pub(crate) enum MailResult {
    Sent(String),
    NotSent,
    Uncertain,
}

pub(crate) trait Mail: Sync {
    fn account(&self, id: &str, generation: &str) -> Result<Account>;
    fn verify(&self, _account: &Account) -> impl Future<Output = Result<()>> + Send {
        std::future::ready(Ok(()))
    }
    fn send(&self, message: Envelope) -> impl Future<Output = MailResult> + Send;
    fn reconcile(&self, lookup: Lookup) -> impl Future<Output = MailResult> + Send;
}

fn address(input: &str) -> Result<String> {
    let value = input.trim();
    let bad = || AgentError::new("invalid_recipient");
    let (local, domain) = value.split_once('@').ok_or_else(bad)?;
    if value.len() > 254
        || local.is_empty()
        || local.len() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_`{|}~".contains(&b))
        || !domain.contains('.')
        || !domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(bad());
    }
    Ok(format!("{local}@{}", domain.to_ascii_lowercase()))
}

pub(super) struct MailDraft<'a> {
    pub account_id: &'a str,
    pub account_generation: &'a str,
    pub recipient: &'a str,
    pub subject: &'a str,
    pub body: &'a str,
}

pub(super) fn review(
    root: &Path,
    session: &mut Session,
    mail: &impl Mail,
    draft: MailDraft<'_>,
) -> Result<()> {
    let recipient = address(draft.recipient)?;
    let subject = text(draft.subject, 180, false, false)?;
    let body = text(draft.body, 4000, false, true)?;
    let account = mail.account(
        &text(draft.account_id, 160, false, false)?,
        &text(draft.account_generation, 240, false, false)?,
    )?;
    if account.id != draft.account_id || account.generation != draft.account_generation {
        return Err(AgentError::new("account_changed"));
    }
    let packet = session
        .packet
        .as_ref()
        .ok_or(AgentError::new("packet_not_found"))?;
    let operation = packet
        .operation_id
        .as_deref()
        .ok_or(AgentError::new("packet_not_found"))?;
    let docs = tools::documents(root, &session.goal_id, &packet.vacancy_id, operation)?;
    let source = &docs.version.reviewed.source;
    let review = ApplicationReview {
        account_id: account.id,
        account_label: text(&account.label, 200, false, false)?,
        account_generation: text(&account.generation, 240, false, false)?,
        sender_key: text(&account.sender_key, 128, false, false)?,
        recipient,
        subject,
        body,
        vacancy_id: packet.vacancy_id.clone(),
        vacancy_title: source.listing_title.clone(),
        posting_identity: tools::posting_identity(source)?,
        packet_operation_id: operation.into(),
        packet_version: docs.version.version,
        attachments: tools::attachments(&docs),
    };
    let review_digest = review_digest(&review)?;
    if session.applications.len() >= 128 {
        return Err(AgentError::new("session_limit"));
    }
    session.applications.push(Application {
        id: new_id(),
        status: DeliveryStatus::Review,
        review_digest,
        review,
        mandate_id: None,
        receipt: None,
        followup: None,
        attempt_id: None,
        approved_until: None,
        batch_id: None,
    });
    Ok(())
}

fn review_digest(review: &ApplicationReview) -> Result<String> {
    Ok(sha_hex(
        &serde_json::to_vec(review).map_err(|_| unavailable())?,
    ))
}

fn delivery_key(review: &ApplicationReview) -> Result<String> {
    Ok(sha_hex(
        &serde_json::to_vec(&(
            &review.sender_key,
            &review.posting_identity,
            review.recipient.to_ascii_lowercase(),
        ))
        .map_err(|_| unavailable())?,
    ))
}

fn bound_account(review: &ApplicationReview, mail: &impl Mail) -> Result<Account> {
    let account = mail.account(&review.account_id, &review.account_generation)?;
    if account.id != review.account_id
        || account.label != review.account_label
        || account.generation != review.account_generation
        || account.sender_key != review.sender_key
    {
        return Err(AgentError::new("account_changed"));
    }
    Ok(account)
}

fn validate_review(
    root: &Path,
    goal: &str,
    app: &Application,
    mail: &impl Mail,
) -> Result<(Account, VersionDocuments)> {
    let review = &app.review;
    if review_digest(review)? != app.review_digest {
        return Err(unavailable());
    }
    let account = bound_account(review, mail)?;
    let docs = tools::documents(root, goal, &review.vacancy_id, &review.packet_operation_id)?;
    if docs.version.version != review.packet_version
        || tools::attachments(&docs) != review.attachments
        || tools::posting_identity(&docs.version.reviewed.source)? != review.posting_identity
    {
        return Err(AgentError::new("stale_packet"));
    }
    Ok((account, docs))
}

pub(super) fn approve(
    root: &Path,
    goal: &str,
    session: &mut Session,
    mail: &impl Mail,
    id: &str,
    digest: &str,
) -> Result<()> {
    let app = session.application(id)?;
    if app.status != DeliveryStatus::Review || app.review_digest != digest {
        return Err(AgentError::new("review_changed"));
    }
    validate_review(root, goal, app, mail)?;
    app.status = DeliveryStatus::Approved;
    app.mandate_id = Some(new_id());
    Ok(())
}

pub(super) fn revoke(session: &mut Session, id: &str, mandate: &str) -> Result<()> {
    uuid(mandate)?;
    let app = session.application(id)?;
    if app.status != DeliveryStatus::Approved || app.mandate_id.as_deref() != Some(mandate) {
        return Err(AgentError::new("mandate_unavailable"));
    }
    app.status = DeliveryStatus::Revoked;
    Ok(())
}

pub(super) fn followup(
    session: &mut Session,
    id: &str,
    note: &str,
    reminder: Option<String>,
) -> Result<()> {
    let note = text(note, 2000, true, true)?;
    if let Some(date) = &reminder {
        let format = time::macros::format_description!("[year]-[month]-[day]");
        let date_value =
            time::Date::parse(date, &format).map_err(|_| AgentError::new("validation"))?;
        if date_value.format(&format).ok().as_deref() != Some(date) {
            return Err(AgentError::new("validation"));
        }
    }
    let app = session.application(id)?;
    if app.status != DeliveryStatus::Sent {
        return Err(AgentError::new("delivery_unconfirmed"));
    }
    app.followup = Some(Followup {
        note,
        reminder_on: reminder,
        updated_at: now()?,
    });
    Ok(())
}

fn message_id(attempt: &str) -> String {
    format!("<{attempt}@application.kareero.local>")
}

fn claim(
    root: &Path,
    goal: &str,
    tx: &Transaction<'_>,
    app: &mut Application,
    mandate: &str,
    batch: Option<&str>,
    mail: &impl Mail,
) -> Result<Envelope> {
    if app.status != DeliveryStatus::Approved
        || app.mandate_id.as_deref() != Some(mandate)
        || app.batch_id.as_deref() != batch
    {
        return Err(AgentError::new("mandate_unavailable"));
    }
    let expires_at = app
        .approved_until
        .as_deref()
        .map(|value| OffsetDateTime::parse(value, &Rfc3339))
        .transpose()
        .map_err(|_| unavailable())?;
    if expires_at.is_some_and(|expiry| expiry <= OffsetDateTime::now_utc()) {
        return Err(AgentError::new("mandate_expired"));
    }
    let (account, docs) = validate_review(root, goal, app, mail)?;
    let attempt = new_id();
    store::claim(tx, goal, &delivery_key(&app.review)?, &attempt)?;
    app.attempt_id = Some(attempt.clone());
    // At the durable claim no later observer can safely assume the provider was not contacted.
    app.status = DeliveryStatus::Uncertain;
    let message = Envelope {
        account,
        message_id: message_id(&attempt),
        attempt_id: attempt,
        recipient: app.review.recipient.clone(),
        subject: app.review.subject.clone(),
        body: app.review.body.clone(),
        expires_at,
        attachments: [("CV.docx", docs.cv), ("Cover letter.docx", docs.letter)]
            .into_iter()
            .map(|(name, bytes)| MailAttachment {
                name: name.into(),
                bytes,
            })
            .collect(),
    };
    Ok(message)
}

fn settle(
    store: &Store<'_>,
    goal: &str,
    id: &str,
    attempt: &str,
    reply: MailResult,
    dispatch: bool,
) -> Result<Session> {
    store
        .checkpoint(goal, |tx, session| {
            let app = session.application(id)?;
            if app.attempt_id.as_deref() != Some(attempt) {
                return Err(unavailable());
            }
            if app.status != DeliveryStatus::Uncertain {
                return Ok(());
            }
            let detail = match reply {
                MailResult::Sent(reference)
                    if text(&reference, 256, false, false).as_deref() == Ok(reference.as_str()) =>
                {
                    app.status = DeliveryStatus::Sent;
                    app.receipt = Some(DeliveryReceipt {
                        attempt_id: attempt.into(),
                        provider_ref: reference,
                        settled_at: now()?,
                    });
                    "The mail connector accepted the application."
                }
                MailResult::NotSent if dispatch => {
                    store::release(tx, goal, attempt)?;
                    app.status = DeliveryStatus::NotSent;
                    "The connector refused the application before submission."
                }
                _ => "The application outcome remains uncertain.",
            };
            session.event("delivery_outcome", detail)
        })
        .map(|(session, ())| session)
}

pub(super) async fn send(
    root: &Path,
    live: &LiveOperations,
    mail: &impl Mail,
    input: SendInput,
) -> Result<Session> {
    uuid(&input.application_id)?;
    uuid(&input.mandate_id)?;
    let store = Store::new(root);
    if let Some(session) = store.replay(input.request(), "send", &input)? {
        return Ok(session);
    }
    let lease = live.claim(&input.application_id)?;
    let mut before = store.read(&input.goal_id)?;
    if before.revision != input.expected_revision {
        return Err(AgentError::stale(before.revision));
    }
    let app = before.application(&input.application_id)?;
    if app.status != DeliveryStatus::Approved
        || app.mandate_id.as_deref() != Some(input.mandate_id.as_str())
        || app.batch_id.is_some()
    {
        return Err(AgentError::new("mandate_unavailable"));
    }
    verify(mail, &validate_review(root, &input.goal_id, app, mail)?.0).await?;
    let change = store.apply(input.request(), "send", &input, |tx, session| {
        let message = claim(
            root,
            &input.goal_id,
            tx,
            session.application(&input.application_id)?,
            &input.mandate_id,
            None,
            mail,
        )?;
        session.event(
            "delivery_claimed",
            "Kareero claimed the reviewed application for one submission.",
        )?;
        Ok(message)
    })?;
    let Some(message) = change.effect else {
        return Ok(change.session);
    };
    lease.sending()?;
    let attempt = message.attempt_id.clone();
    let reply = dispatch(mail, message).await;
    settle(
        &store,
        &input.goal_id,
        &input.application_id,
        &attempt,
        reply,
        true,
    )
}

async fn bounded(operation: impl Future<Output = MailResult>) -> MailResult {
    tokio::time::timeout(std::time::Duration::from_secs(30), operation)
        .await
        .unwrap_or(MailResult::Uncertain)
}

async fn verify(mail: &impl Mail, account: &Account) -> Result<()> {
    tokio::time::timeout(std::time::Duration::from_secs(12), mail.verify(account))
        .await
        .map_err(|_| AgentError::new("account_unavailable"))?
}

async fn dispatch(mail: &impl Mail, message: Envelope) -> MailResult {
    let mut limit = std::time::Duration::from_secs(30);
    if let Some(expiry) = message.expires_at {
        let Ok(remaining) = std::time::Duration::try_from(expiry - OffsetDateTime::now_utc())
        else {
            return MailResult::NotSent;
        };
        if remaining.is_zero() {
            return MailResult::NotSent;
        }
        limit = limit.min(remaining);
    }
    tokio::time::timeout(limit, mail.send(message))
        .await
        .unwrap_or(MailResult::Uncertain)
}

pub(super) async fn reconcile(
    root: &Path,
    live: &LiveOperations,
    mail: &impl Mail,
    input: ReconcileInput,
) -> Result<Session> {
    uuid(&input.application_id)?;
    let store = Store::new(root);
    if let Some(session) = store.replay(input.request(), "reconcile", &input)? {
        return Ok(session);
    }
    let _lease = live.claim(&input.application_id)?;
    let changed = store.apply(input.request(), "reconcile", &input, |_, session| {
        let app = session.application(&input.application_id)?;
        if app.status != DeliveryStatus::Uncertain {
            return Err(AgentError::new("delivery_not_uncertain"));
        }
        let account = bound_account(&app.review, mail)?;
        let attempt_id = app.attempt_id.clone().ok_or_else(unavailable)?;
        Ok(Lookup {
            account,
            message_id: message_id(&attempt_id),
            attempt_id,
        })
    })?;
    let Some(lookup) = changed.effect else {
        return Ok(changed.session);
    };
    let attempt = lookup.attempt_id.clone();
    let reply = bounded(mail.reconcile(lookup)).await;
    settle(
        &store,
        &input.goal_id,
        &input.application_id,
        &attempt,
        reply,
        false,
    )
}

fn end_batch(session: &mut Session, id: &str, status: BatchStatus) -> Result<()> {
    let batch = session
        .batches
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or(AgentError::new("batch_not_found"))?;
    if batch.status != BatchStatus::Running {
        return Ok(());
    }
    batch.status = status;
    for app in session
        .applications
        .iter_mut()
        .filter(|app| app.batch_id.as_deref() == Some(id))
    {
        if app.status == DeliveryStatus::Approved {
            app.status = DeliveryStatus::Revoked;
        }
    }
    session.event(
        "application_batch_settled",
        "The application batch stopped admitting new deliveries.",
    )
}

pub(super) fn stop_batch(root: &Path, input: StopBatchInput) -> Result<Session> {
    uuid(&input.batch_id)?;
    let changed = Store::new(root).apply(input.request(), "stop_batch", &input, |_, session| {
        end_batch(session, &input.batch_id, BatchStatus::Stopped)
    })?;
    Ok(changed.session)
}

pub(super) async fn batch(
    root: &Path,
    live: &LiveOperations,
    mail: &impl Mail,
    input: BatchInput,
) -> Result<Session> {
    let store = Store::new(root);
    if let Some(session) = store.replay(input.request(), "batch", &input)? {
        return Ok(session);
    }
    let batch_id = new_id();
    let _batch_lease = live.claim(&batch_id)?;
    let expiry = OffsetDateTime::parse(&input.expires_at, &Rfc3339)
        .map_err(|_| AgentError::new("validation"))?;
    let change = store.apply(input.request(), "batch", &input, |tx, session| {
        let current = OffsetDateTime::now_utc();
        if !(1..=5).contains(&input.applications.len())
            || expiry <= current
            || expiry > current + Duration::minutes(10)
        {
            return Err(AgentError::new("invalid_batch"));
        }
        let mut keys = HashSet::new();
        let mut approved = Vec::new();
        for item in &input.applications {
            approve(
                root,
                &input.goal_id,
                session,
                mail,
                &item.application_id,
                &item.review_digest,
            )?;
            let app = session.application(&item.application_id)?;
            let key = delivery_key(&app.review)?;
            if store::claimed(tx, &key)? || !keys.insert(key) {
                return Err(AgentError::new("duplicate_application"));
            }
            app.batch_id = Some(batch_id.clone());
            app.approved_until = Some(input.expires_at.clone());
            approved.push((
                app.id.clone(),
                app.mandate_id.clone().ok_or_else(unavailable)?,
            ));
        }
        session.batches.push(Batch {
            id: batch_id.clone(),
            application_ids: approved.iter().map(|(id, _)| id.clone()).collect(),
            expires_at: input.expires_at.clone(),
            status: BatchStatus::Running,
        });
        session.event(
            "application_batch_approved",
            "Kareero recorded the reviewed application list and its expiry.",
        )?;
        Ok(approved)
    })?;
    let Some(approved) = change.effect else {
        return Ok(change.session);
    };
    let mut status = BatchStatus::Completed;
    for (id, mandate) in approved {
        if expiry <= OffsetDateTime::now_utc() {
            status = BatchStatus::Expired;
            break;
        }
        let lease = live.claim(&id)?;
        let mut current = store.read(&input.goal_id)?;
        let selected = current.application(&id)?;
        let verified = bound_account(&selected.review, mail);
        if selected.status != DeliveryStatus::Approved
            || selected.batch_id.as_deref() != Some(&batch_id)
        {
            status = BatchStatus::Stopped;
            break;
        }
        if let Ok(account) = verified {
            if verify(mail, &account).await.is_err() {
                status = BatchStatus::Stopped;
                break;
            }
        } else {
            status = BatchStatus::Stopped;
            break;
        }
        let progress = store.checkpoint(&input.goal_id, |tx, session| {
            if !session
                .batches
                .iter()
                .any(|batch| batch.id == batch_id && batch.status == BatchStatus::Running)
            {
                return Ok(None);
            }
            let message = claim(
                root,
                &input.goal_id,
                tx,
                session.application(&id)?,
                &mandate,
                Some(&batch_id),
                mail,
            )?;
            session.event(
                "delivery_claimed",
                "Kareero claimed an application from the approved list.",
            )?;
            Ok(Some(message))
        });
        let message = match progress {
            Ok((_, Some(message))) => message,
            Ok((session, None)) => return Ok(session),
            Err(error) if error.code == "mandate_expired" => {
                status = BatchStatus::Expired;
                break;
            }
            Err(error)
                if error.code != "write_outcome_unknown" && error.code != "store_unavailable" =>
            {
                status = BatchStatus::Stopped;
                break;
            }
            Err(error) => return Err(error),
        };
        let attempt = message.attempt_id.clone();
        lease.sending()?;
        let reply = dispatch(mail, message).await;
        let still_uncertain = settle(&store, &input.goal_id, &id, &attempt, reply, true)?
            .applications
            .iter()
            .any(|app| app.id == id && app.status == DeliveryStatus::Uncertain);
        if still_uncertain {
            status = BatchStatus::Uncertain;
            break;
        }
    }
    store
        .checkpoint(&input.goal_id, |_, session| {
            end_batch(session, &batch_id, status)
        })
        .map(|(session, ())| session)
}
