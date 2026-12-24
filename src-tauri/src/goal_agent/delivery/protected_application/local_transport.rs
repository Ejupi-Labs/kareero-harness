//! One guarded transfer to an independent local observer of the reviewed application.
use crate::goal_agent::{
    delivery::{DOCX, Envelope, MailAttachment, PDF, message_id, review_digest, reviewed_account},
    store::sha_hex,
    types::{
        AgentError, Application, Attachment, DeliveryStatus, MailPacketBinding, Result, new_id,
        text, unavailable, uuid,
    },
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc::{self, TryRecvError},
};

const RECIPIENT: &str = "hiring@example.invalid";

struct ClaimedMessage {
    application_id: String,
    mandate_id: String,
    review_digest: String,
    envelope: Envelope,
}

impl ClaimedMessage {
    fn verify(&self, original: &Application) -> Result<()> {
        let envelope = &self.envelope;
        let review = &original.review;
        let Some(evidence) = &review.campaign_mail else {
            return Err(unavailable());
        };
        let MailPacketBinding::Campaign(packet) = &evidence.packet else {
            return Err(unavailable());
        };
        uuid(&self.application_id)?;
        uuid(&self.mandate_id)?;
        uuid(&envelope.attempt_id)?;
        if original.status != DeliveryStatus::Uncertain
            || original.id != self.application_id
            || original.mandate_id.as_deref() != Some(self.mandate_id.as_str())
            || original.attempt_id.as_deref() != Some(envelope.attempt_id.as_str())
            || original.batch_id.is_some()
            || original.approved_until.is_some()
            || original.receipt.is_some()
            || original.followup.is_some()
            || original.expiry_before_handoff.is_some()
            || envelope.expires_at.is_some()
            || envelope.authority.is_some()
            || envelope.verified_expiring_account.is_some()
            || envelope.native_admission.is_some()
            || envelope.message_id != message_id(&envelope.attempt_id)
            || review.packet_operation_id != packet.operation.packet_version_id.to_string()
            || review.packet_version != 1
        {
            return Err(unavailable());
        }

        let account = &envelope.account;
        if account.id != "synthetic-account"
            || account.generation != "original-generation"
            || account.label != "Sender example"
            || account.sender_key != "synthetic-sender"
            || *account != reviewed_account(review)
            || envelope.recipient != RECIPIENT
            || envelope.recipient != review.recipient
            || envelope.subject != review.subject
            || envelope.body != review.body
            || envelope.subject != text(&envelope.subject, 180, false, false)?
            || envelope.body != text(&envelope.body, 4000, false, true)?
            || self.review_digest != original.review_digest
            || self.review_digest != review_digest(review)?
        {
            return Err(unavailable());
        }
        verify_attachments(&envelope.attachments, &review.attachments, &envelope.body)
    }
}

fn verify_attachments(files: &[MailAttachment], reviewed: &[Attachment], body: &str) -> Result<()> {
    if files.len() != 2
        || reviewed.len() != 2
        || !provider_connections::gmail::supports_attachments(
            body.len(),
            files
                .iter()
                .map(|file| (file.name.as_str(), file.content_type, file.bytes.len())),
        )
    {
        return Err(unavailable());
    }
    for (file, expected) in files.iter().zip(reviewed) {
        let content_type = match file
            .name
            .rsplit_once('.')
            .map(|(_, extension)| extension.to_ascii_lowercase())
            .as_deref()
        {
            Some("pdf") => PDF,
            Some("docx") => DOCX,
            _ => return Err(unavailable()),
        };
        if file.name != expected.name
            || file.content_type != content_type
            || file.bytes.is_empty()
            || file.bytes.len() != expected.bytes
            || sha_hex(&file.bytes) != expected.sha256
        {
            return Err(unavailable());
        }
    }
    Ok(())
}

#[derive(Default)]
struct Observations {
    entries: AtomicUsize,
    arrivals: AtomicUsize,
}

#[derive(Clone)]
pub(in crate::goal_agent) struct Counts(Arc<Observations>);

impl Counts {
    pub(in crate::goal_agent) fn entries(&self) -> usize {
        self.0.entries.load(Ordering::SeqCst)
    }

    pub(in crate::goal_agent) fn arrivals(&self) -> usize {
        self.0.arrivals.load(Ordering::SeqCst)
    }
}

pub(super) struct Transfer {
    sender: mpsc::SyncSender<ClaimedMessage>,
    message: ClaimedMessage,
    counts: Counts,
}

impl Transfer {
    pub(super) fn enter(self, _: super::EntryGuard<'_>) -> Result<()> {
        let sent = self.sender.try_send(self.message);
        self.counts.0.entries.fetch_add(1, Ordering::SeqCst);
        sent.map_err(|_| AgentError::new("write_outcome_unknown"))
    }
}

pub(in crate::goal_agent) struct Receiver {
    receiver: mpsc::Receiver<ClaimedMessage>,
    original: Application,
    counts: Counts,
}

impl Receiver {
    /// Observe after the transfer was consumed or dropped. A still-open
    /// channel cannot establish that the original message never arrived.
    pub(in crate::goal_agent) fn observe(self) -> Result<Option<Arrival>> {
        let message = match self.receiver.try_recv() {
            Ok(message) => message,
            Err(TryRecvError::Disconnected) => return Ok(None),
            Err(TryRecvError::Empty) => return Err(AgentError::new("delivery_unconfirmed")),
        };
        message.verify(&self.original)?;
        self.counts.0.arrivals.fetch_add(1, Ordering::SeqCst);
        Ok(Some(Arrival {
            attempt_id: message.envelope.attempt_id,
            reference: format!("local-application-receipt-{}", new_id()),
        }))
    }
}

pub(in crate::goal_agent) struct Arrival {
    attempt_id: String,
    reference: String,
}

impl Arrival {
    pub(in crate::goal_agent) fn into_reference(self, expected_attempt: &str) -> Result<String> {
        (self.attempt_id == expected_attempt)
            .then_some(self.reference)
            .ok_or_else(unavailable)
    }
}

pub(super) fn prepare(
    message: Envelope,
    original: &Application,
) -> Result<(Transfer, Receiver, Counts)> {
    let message = ClaimedMessage {
        application_id: original.id.clone(),
        mandate_id: original.mandate_id.clone().ok_or_else(unavailable)?,
        review_digest: original.review_digest.clone(),
        envelope: message,
    };
    message.verify(original)?;
    let (sender, receiver) = mpsc::sync_channel(1);
    let counts = Counts(Arc::new(Observations::default()));
    Ok((
        Transfer {
            sender,
            message,
            counts: counts.clone(),
        },
        Receiver {
            receiver,
            original: original.clone(),
            counts: counts.clone(),
        },
        counts,
    ))
}

#[cfg(test)]
mod tests;
