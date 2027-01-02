#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(crate) mod protected_application;

use super::material_claim::MaterialClaim;
use super::{
    LiveOperations,
    employer_exclusions::{self, Contact, Mode},
    store::{self, Store, sha_hex},
    tools,
    types::*,
};
use crate::mail_request_observer::{DispatchOutcome, Operation};
use crate::{
    application_packet::{self, VersionId},
    campaign, campaign_document_packet,
    packet_export::{CV_NAME, LETTER_NAME, VersionDocuments},
    vacancy_assessment::EvidenceSource,
};
use provider_connections::{
    gmail,
    gmail_handoff::{BeforeHandoffExpiry, HandoffClock},
};
use rusqlite::{Connection, Transaction, params};
use std::{collections::HashSet, future::Future, path::Path};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Eq, PartialEq)]
pub(crate) struct Account {
    pub id: String,
    pub label: String,
    pub generation: String,
    pub sender_key: String,
}
const PDF: &str = "application/pdf";
const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

pub(crate) struct MailAttachment {
    pub name: String,
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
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
    pub(super) authority: Option<OriginalMailAuthority>,
    #[cfg(target_os = "linux")]
    pub(super) verified_expiring_account: Option<VerifiedNativeMailAccount>,
    #[cfg(target_os = "linux")]
    pub(super) native_admission: Option<NativeMailAdmission>,
}

impl Envelope {
    pub(super) fn retain_expiring_account(&mut self, verification: ExpiringAccountVerification) {
        #[cfg(target_os = "linux")]
        {
            self.verified_expiring_account = verification.native;
        }
        #[cfg(not(target_os = "linux"))]
        let _ = verification;
    }
}

#[derive(Default)]
pub(crate) struct ExpiringAccountVerification {
    #[cfg(target_os = "linux")]
    pub(super) native: Option<VerifiedNativeMailAccount>,
    // Only the explicit loopback comparison supplies a legacy pager.
    #[cfg(all(test, target_os = "linux"))]
    pub(super) legacy_transport_root: Option<std::path::PathBuf>,
}

#[cfg(target_os = "linux")]
pub(super) struct VerifiedNativeMailAccount {
    pub(super) account: gmail::GmailAccount,
    pub(super) stores: private_sqlite::MailStoreBinding,
}

#[cfg(target_os = "linux")]
pub(super) enum NativeMailAdmission {
    Timely {
        history: private_sqlite::MailHistoryBinding,
        clock: HandoffClock,
    },
    RolledBackAtCutoff(private_sqlite::MailHistoryBinding),
}

pub(super) enum OriginalMailAuthority {
    DirectBatch(Box<BatchMailClaim>),
    EmployerMandate(Box<super::gmail_mandate::EmployerMailClaim>),
}

impl OriginalMailAuthority {
    pub(super) fn current(&self, db: &Connection, goal: &str, attempt: &str) -> Result<bool> {
        store::verify_mail_history(db, matches!(self, Self::EmployerMandate(_)))?;
        match self {
            Self::DirectBatch(claim) => claim.current(db, goal, attempt),
            Self::EmployerMandate(claim) => claim.current(db, goal, attempt),
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn rolled_back(&self, db: &Connection, goal: &str, attempt: &str) -> Result<bool> {
        match self {
            Self::DirectBatch(claim) => claim.rolled_back(db, goal, attempt),
            Self::EmployerMandate(claim) => claim.rolled_back(db, goal, attempt),
        }
    }

    pub(super) fn close_expired(
        &self,
        tx: &Transaction<'_>,
        goal: &str,
        attempt: &str,
        proof: BeforeHandoffExpiry,
    ) -> Result<MailExpiryClosure> {
        let (cutoff, reserved) = match self {
            Self::DirectBatch(claim) => (
                OffsetDateTime::parse(&claim.cutoff, &Rfc3339).map_err(|_| unavailable())?,
                &claim.reserved,
            ),
            Self::EmployerMandate(claim) => (claim.cutoff()?, claim.reservation()),
        };
        let cutoff_time = std::time::SystemTime::from(cutoff);
        if proof.attempt().to_string() != attempt
            || proof.cutoff() != cutoff_time
            || proof.sampled_at() < cutoff_time
        {
            return Err(unavailable());
        }
        // A later matching Stop or Pause does not undo a closed transport boundary.
        self.current(tx, goal, attempt)?;
        let (wall, lower, upper) = proof.elapsed();
        let nanos =
            |value: std::time::Duration| u64::try_from(value.as_nanos()).map_err(|_| unavailable());
        let closure = MailExpiryClosure {
            attempt_id: attempt.to_owned(),
            cutoff: cutoff.format(&Rfc3339).map_err(|_| unavailable())?,
            observed_at: OffsetDateTime::from(proof.sampled_at())
                .format(&Rfc3339)
                .map_err(|_| unavailable())?,
            wall_elapsed_ns: nanos(wall)?,
            monotonic_lower_ns: nanos(lower)?,
            monotonic_upper_ns: nanos(upper)?,
        };
        reserved.release_pending_mail(tx, goal, attempt)?;
        Ok(closure)
    }
}

pub(super) struct BatchMailClaim {
    id: String,
    approval: String,
    batch: String,
    members: Vec<String>,
    cutoff: String,
    attempt: String,
    review: ApplicationReview,
    digest: String,
    delivery_key: String,
    reserved: super::history::SubmissionIdentity,
    #[cfg(target_os = "linux")]
    prior_revision: u64,
    #[cfg(target_os = "linux")]
    prior_version: i64,
}

impl BatchMailClaim {
    #[cfg(target_os = "linux")]
    fn rolled_back(&self, db: &Connection, goal: &str, attempt: &str) -> Result<bool> {
        let version = store::verified_application_history_version(db)?;
        let session = store::load_ordinary_session(db, goal)?;
        let app = session
            .applications
            .iter()
            .find(|app| app.id == self.id)
            .ok_or_else(unavailable)?;
        let batch = session
            .batches
            .iter()
            .find(|batch| batch.id == self.batch)
            .ok_or_else(unavailable)?;
        let unclaimed: bool = db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM delivery_claims WHERE attempt_id=?1 OR delivery_key=?2)",
            params![attempt, self.delivery_key], |row| row.get(0),
        )?;
        Ok(self.attempt == attempt
            && version == self.prior_version
            && session.revision == self.prior_revision
            && app.status == DeliveryStatus::Approved
            && app.receipt.is_none()
            && app.attempt_id.is_none()
            && app.mandate_id.as_deref() == Some(self.approval.as_str())
            && app.batch_id.as_deref() == Some(self.batch.as_str())
            && app.approved_until.as_deref() == Some(self.cutoff.as_str())
            && app.review_digest == self.digest
            && app.review == self.review
            && review_digest(&app.review)? == self.digest
            && batch.status == BatchStatus::Running
            && batch.application_ids == self.members
            && batch.expires_at == self.cutoff
            && unclaimed
            && (version == 1 || self.reserved.unclaimed(db, attempt)?))
    }

    fn current(&self, db: &Connection, goal: &str, attempt: &str) -> Result<bool> {
        if attempt != self.attempt {
            return Err(unavailable());
        }
        let session = store::load_ordinary_session(db, goal)?;
        let app = session
            .applications
            .iter()
            .find(|app| app.id == self.id)
            .ok_or_else(unavailable)?;
        let batch = session
            .batches
            .iter()
            .find(|batch| batch.id == self.batch)
            .ok_or_else(unavailable)?;
        let claimed: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM delivery_claims WHERE delivery_key=?1 AND attempt_id=?2 AND goal_id=?3)",
            params![self.delivery_key, attempt, goal], |row| row.get(0),
        )?;
        if app.status != DeliveryStatus::Uncertain
            || app.receipt.is_some()
            || app.attempt_id.as_deref() != Some(attempt)
            || app.mandate_id.as_deref() != Some(self.approval.as_str())
            || app.batch_id.as_deref() != Some(self.batch.as_str())
            || app.approved_until.as_deref() != Some(self.cutoff.as_str())
            || app.review_digest != self.digest
            || app.review != self.review
            || review_digest(&app.review)? != self.digest
            || batch.expires_at != self.cutoff
            || batch.application_ids != self.members
            || !claimed
            || !self.reserved.matches_pending_mail(db, goal, attempt)?
        {
            return Err(unavailable());
        }
        match batch.status {
            BatchStatus::Running => Ok(true),
            BatchStatus::Stopped => Ok(false),
            _ => Err(unavailable()),
        }
    }
}
pub(crate) struct Lookup {
    pub account: Account,
    pub attempt_id: String,
    pub message_id: String,
}
pub(crate) enum MailResult {
    Sent(String),
    NotSent,
    /// No connection to Gmail opened, so nothing was sent.
    NotConnected,
    #[cfg_attr(
        not(target_os = "linux"),
        expect(
            dead_code,
            reason = "The guarded sender produces this outcome only on Linux"
        )
    )]
    HandoffRefused(provider_connections::gmail_handoff::HandoffRefusal),
    #[cfg_attr(
        not(target_os = "linux"),
        expect(
            dead_code,
            reason = "The guarded sender produces this outcome only on Linux"
        )
    )]
    ExpiredBeforeHandoff {
        proof: BeforeHandoffExpiry,
        original: OriginalMailAuthority,
    },
    Uncertain,
}

pub(crate) trait Mail: Sync {
    fn account(&self, id: &str, generation: &str) -> Result<Account>;
    /// Whether the saved connections still hold this account as approved,
    /// without the network, the password store or a write.
    fn saved_account(&self, approved: &Account) -> Result<()> {
        if self.account(&approved.id, &approved.generation)? != *approved {
            return Err(AgentError::new("account_changed"));
        }
        Ok(())
    }
    fn expiring_ready(&self) -> bool {
        true
    }

    fn commit_expiring_claim(
        &self,
        tx: Transaction<'_>,
        _message: &mut Envelope,
        _verification: &ExpiringAccountVerification,
        _clock: HandoffClock,
    ) -> Result<()> {
        tx.commit()
            .map_err(|_| AgentError::new("write_outcome_unknown"))
    }
    fn verify_expiring_admission(&self, _message: &Envelope) -> Result<()> {
        Ok(())
    }
    fn verify(&self, _account: &Account) -> impl Future<Output = Result<()>> + Send {
        std::future::ready(Ok(()))
    }
    fn verify_observed(
        &self,
        account: &Account,
        _observation: Operation,
    ) -> impl Future<Output = Result<()>> + Send {
        self.verify(account)
    }
    fn verify_expiring(
        &self,
        account: &Account,
    ) -> impl Future<Output = Result<ExpiringAccountVerification>> + Send {
        async {
            if self.account(&account.id, &account.generation)? != *account {
                return Err(AgentError::new("account_changed"));
            }
            self.verify(account).await?;
            Ok(ExpiringAccountVerification::default())
        }
    }
    fn send(&self, message: Envelope) -> impl Future<Output = MailResult> + Send;
    fn send_observed(
        &self,
        message: Envelope,
        _observation: Operation,
    ) -> impl Future<Output = MailResult> + Send {
        self.send(message)
    }
    fn send_expiring(&self, message: Envelope) -> impl Future<Output = MailResult> + Send {
        send_with_existing_timeout(self, message, Operation::default())
    }
    fn reconcile(&self, lookup: Lookup) -> impl Future<Output = MailResult> + Send;
}

pub(super) fn address(input: &str) -> Result<String> {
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
    pub campaign_packet: Option<&'a CampaignMailPacket>,
    pub panta_packet: Option<&'a PantaMailPacket>,
}

struct Materials {
    claim: MaterialClaim,
    source: EvidenceSource,
    operation: String,
    version: u32,
    files: Vec<MailAttachment>,
    campaign_mail: Option<Box<CampaignMailEvidence>>,
}

impl Materials {
    fn attachments(&self) -> Vec<Attachment> {
        self.files
            .iter()
            .map(|file| attachment_receipt(&file.name, &file.bytes))
            .collect()
    }
    fn check_transport(&self, body: &str) -> Result<()> {
        if self.campaign_mail.is_some()
            && !gmail::supports_attachments(
                body.len(),
                self.files
                    .iter()
                    .map(|file| (file.name.as_str(), file.content_type, file.bytes.len())),
            )
        {
            return Err(AgentError::new("unsupported_mail_attachments"));
        }
        Ok(())
    }
}

fn legacy_materials(root: &Path, goal: &str, vacancy: &str, operation: &str) -> Result<Materials> {
    let docs = tools::documents(root, goal, vacancy, operation)?;
    Ok(legacy_materials_from_documents(operation, docs))
}

fn legacy_materials_from_documents(operation: &str, docs: VersionDocuments) -> Materials {
    Materials {
        claim: MaterialClaim::default(),
        source: docs.version.reviewed.source,
        operation: operation.into(),
        version: docs.version.version,
        files: [(CV_NAME, docs.cv), (LETTER_NAME, docs.letter)]
            .into_iter()
            .map(|(name, bytes)| MailAttachment {
                name: name.into(),
                bytes,
                content_type: DOCX,
            })
            .collect(),
        campaign_mail: None,
    }
}

fn attachment_receipt(name: &str, bytes: &[u8]) -> Attachment {
    Attachment {
        name: name.into(),
        sha256: sha_hex(bytes),
        bytes: bytes.len(),
    }
}

pub(super) fn captured_attachment_receipts(docs: &VersionDocuments) -> [Attachment; 2] {
    [
        attachment_receipt(CV_NAME, &docs.cv),
        attachment_receipt(LETTER_NAME, &docs.letter),
    ]
}

fn campaign_materials(
    root: &Path,
    goal: &str,
    packet: &MailPacketBinding,
    recipient: &str,
) -> Result<Materials> {
    // The check of the job reads the connections and does not repair them.
    provider_connections::end_stopped_saves(root);
    let check = |eligibility: &crate::vacancy_assessment::matching::Eligibility,
                 observation: &crate::vacancy_assessment::official_observation::OfficialObservation| {
            if eligibility.goal_id.to_string() != goal {
                return Err(campaign::Error::ReviewUnavailable);
            }
            Ok((|| {
                let proof = observation
                    .application_email
                    .as_ref()
                    .filter(|proof| proof.mailbox == recipient)
                    .ok_or(AgentError::new("application_email_unverified"))?;
                let (saved, members, operation) = match packet {
                    MailPacketBinding::Campaign(packet)=>{
                        let (saved,members)=campaign_document_packet::verify_for_claim(root,packet.campaign_id,&packet.operation,eligibility,observation).map_err(|_|AgentError::new("stale_packet"))?;
                        (saved,members,&packet.operation)
                    }
                    MailPacketBinding::Panta(packet)=>{
                        let goal_id=uuid::Uuid::parse_str(goal).map_err(|_|AgentError::new("stale_evidence"))?;
                        let (saved,members)=campaign_document_packet::verify_panta_for_claim(root,goal_id,packet.context_id,&packet.operation,eligibility,observation).map_err(|_|AgentError::new("stale_packet"))?;
                        (saved,members,&packet.operation)
                    }
                };
                let claim = MaterialClaim::from_files(root, &members)?;
                let files = members
                    .into_iter()
                    .map(|file| {
                        let name = file.member.filename;
                        let content_type = match name
                            .rsplit_once('.')
                            .map(|(_, ext)| ext.to_ascii_lowercase())
                            .as_deref()
                        {
                            Some("pdf") => PDF,
                            Some("docx") => DOCX,
                            _ => return Err(AgentError::new("unsupported_mail_attachments")),
                        };
                        Ok(MailAttachment {
                            name,
                            bytes: file.bytes,
                            content_type,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                let evidence = CampaignMailEvidence {
                    packet: packet.clone(),
                    verification_id: observation.verification_id,
                    source_url: observation.source_url.clone(),
                    evidence_digest: observation
                        .application_email_digest()
                        .ok_or_else(unavailable)?,
                    excerpt: proof.excerpt.clone(),
                };
                Ok(Materials {
                    claim,
                    source: saved.source().clone(),
                    operation: operation.packet_version_id.to_string(),
                    version: 1,
                    files,
                    campaign_mail: Some(Box::new(evidence)),
                })
            })())
        };
    // The reason for a refused send is more useful than stale evidence.
    // Eligibility has no age rule, so an unread check refuses too.
    if let MailPacketBinding::Campaign(packet) = packet
        && let Some(code) = campaign::source_check::send_hold(
            root,
            packet.campaign_id,
            packet.assessment_id,
            campaign::now(),
        )
        .map_err(|_| AgentError::new("stale_evidence"))?
    {
        return Err(AgentError::new(code));
    }
    let result = match packet {
        MailPacketBinding::Campaign(packet) => {
            campaign::with_eligible_vacancy(root, packet.campaign_id, packet.assessment_id, check)
        }
        MailPacketBinding::Panta(packet) => {
            let goal_id =
                uuid::Uuid::parse_str(goal).map_err(|_| AgentError::new("stale_evidence"))?;
            campaign::with_eligible_panta(
                root,
                goal_id,
                packet.context_id,
                packet.assessment_id,
                check,
            )
        }
    };
    result.map_err(|_| AgentError::new("stale_evidence"))?
}

pub(super) fn review(
    root: &Path,
    session: &mut Session,
    mail: &impl Mail,
    draft: MailDraft<'_>,
) -> Result<EvidenceSource> {
    let recipient = address(draft.recipient)?;
    let subject = text(draft.subject, 180, false, false)?;
    let body = text(draft.body, 4000, false, true)?;
    let docs = if let Some(packet) = draft.campaign_packet {
        if draft.panta_packet.is_some() {
            return Err(AgentError::new("stale_packet"));
        }
        campaign_materials(
            root,
            &session.goal_id,
            &MailPacketBinding::Campaign(packet.clone()),
            &recipient,
        )?
    } else if let Some(packet) = draft.panta_packet {
        campaign_materials(
            root,
            &session.goal_id,
            &MailPacketBinding::Panta(packet.clone()),
            &recipient,
        )?
    } else {
        let packet = session
            .packet
            .as_ref()
            .ok_or(AgentError::new("packet_not_found"))?;
        application_packet::require_delivery_vacancy(&packet.vacancy_id)
            .map_err(tools::vacancy_error)?;
        let operation = packet
            .operation_id
            .as_deref()
            .ok_or(AgentError::new("packet_not_found"))?;
        legacy_materials(root, &session.goal_id, &packet.vacancy_id, operation)?
    };
    docs.check_transport(&body)?;
    let source = &docs.source;
    let posting_identity = tools::posting_identity(source)?;
    let account = mail.account(
        &text(draft.account_id, 160, false, false)?,
        &text(draft.account_generation, 240, false, false)?,
    )?;
    if account.id != draft.account_id || account.generation != draft.account_generation {
        return Err(AgentError::new("account_changed"));
    }
    let review = ApplicationReview {
        account_id: account.id,
        account_label: text(&account.label, 200, false, false)?,
        account_generation: text(&account.generation, 240, false, false)?,
        sender_key: text(&account.sender_key, 128, false, false)?,
        recipient,
        subject,
        body,
        vacancy_id: source.vacancy_id.clone(),
        vacancy_title: source.listing_title.clone(),
        posting_identity,
        packet_operation_id: docs.operation.clone(),
        packet_version: docs.version,
        attachments: docs.attachments(),
        campaign_mail: docs.campaign_mail,
    };
    let review_digest = review_digest(&review)?;
    if session.applications.len() >= MAX_SESSION_APPLICATIONS {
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
        expiry_before_handoff: None,
    });
    Ok(docs.source)
}

pub(super) const MAX_SESSION_APPLICATIONS: usize = 128;

pub(super) fn review_digest(review: &ApplicationReview) -> Result<String> {
    Ok(sha_hex(
        &serde_json::to_vec(review).map_err(|_| unavailable())?,
    ))
}

pub(super) fn delivery_key(review: &ApplicationReview) -> Result<String> {
    Ok(sha_hex(
        &serde_json::to_vec(&(
            &review.sender_key,
            &review.posting_identity,
            review.recipient.to_ascii_lowercase(),
        ))
        .map_err(|_| unavailable())?,
    ))
}

fn reviewed_account(review: &ApplicationReview) -> Account {
    Account {
        id: review.account_id.clone(),
        label: review.account_label.clone(),
        generation: review.account_generation.clone(),
        sender_key: review.sender_key.clone(),
    }
}

fn require_reviewed_account(review: &ApplicationReview, account: Account) -> Result<Account> {
    if account != reviewed_account(review) {
        return Err(AgentError::new("account_changed"));
    }
    Ok(account)
}

fn bound_account(review: &ApplicationReview, mail: &impl Mail) -> Result<Account> {
    let account = mail.account(&review.account_id, &review.account_generation)?;
    require_reviewed_account(review, account)
}

fn validate_review(
    root: &Path,
    goal: &str,
    app: &Application,
    mail: &impl Mail,
) -> Result<(Account, Materials)> {
    validate_review_with_account(root, goal, app, |review| bound_account(review, mail))
}

fn validate_review_with_account(
    root: &Path,
    goal: &str,
    app: &Application,
    resolve: impl FnOnce(&ApplicationReview) -> Result<Account>,
) -> Result<(Account, Materials)> {
    let review = &app.review;
    if review_digest(review)? != app.review_digest {
        return Err(unavailable());
    }
    application_packet::require_delivery_vacancy(&review.vacancy_id)
        .map_err(tools::vacancy_error)?;
    let docs = if let Some(binding) = &review.campaign_mail {
        campaign_materials(root, goal, &binding.packet, &review.recipient)?
    } else {
        legacy_materials(root, goal, &review.vacancy_id, &review.packet_operation_id)?
    };
    docs.check_transport(&review.body)?;
    if docs.operation != review.packet_operation_id
        || docs.source.vacancy_id != review.vacancy_id
        || docs.version != review.packet_version
        || docs.attachments() != review.attachments
        || tools::posting_identity(&docs.source)? != review.posting_identity
        || docs.campaign_mail != review.campaign_mail
    {
        return Err(AgentError::new("stale_packet"));
    }
    Ok((resolve(review)?, docs))
}

// Receipt recovery needs the frozen, scope-bound packet identity. Current source
// or attachment changes cannot disprove a historical delivery.
fn verify_stored_packet(root: &Path, goal: &str, app: &Application) -> Result<()> {
    let review = &app.review;
    if review_digest(review)? != app.review_digest {
        return Err(unavailable());
    }
    application_packet::require_delivery_vacancy(&review.vacancy_id)
        .map_err(tools::vacancy_error)?;
    let stale = || AgentError::new("stale_packet");
    if let Some(binding) = &review.campaign_mail {
        let goal_id = uuid::Uuid::parse_str(goal).map_err(|_| stale())?;
        let (receipt, belongs) = match &binding.packet {
            MailPacketBinding::Campaign(packet) => {
                let receipt = campaign_document_packet::check(root, &packet.operation)
                    .map_err(|_| stale())?
                    .ok_or_else(stale)?;
                let belongs = receipt.belongs_to(goal_id, packet.campaign_id, packet.assessment_id);
                (receipt, belongs)
            }
            MailPacketBinding::Panta(packet) => {
                let receipt = campaign_document_packet::check(root, &packet.operation)
                    .map_err(|_| stale())?
                    .ok_or_else(stale)?;
                let belongs =
                    receipt.belongs_to_panta(goal_id, packet.context_id, packet.assessment_id);
                (receipt, belongs)
            }
        };
        if !belongs {
            return Err(stale());
        }
        let source = receipt.source();
        application_packet::require_delivery_evidence(source).map_err(tools::vacancy_error)?;
        application_packet::require_delivery_vacancy(&receipt.selection().vacancy_id)
            .map_err(tools::vacancy_error)?;
        if source.goal_id != goal
            || receipt.selection().vacancy_id != review.vacancy_id
            || source.vacancy_id != review.vacancy_id
            || review.packet_operation_id != receipt.operation.packet_version_id.to_string()
            || review.packet_version != 1
            || source
                .official_source
                .as_ref()
                .is_none_or(|official| official.verification_id != binding.verification_id)
            || tools::posting_identity(source)? != review.posting_identity
        {
            return Err(stale());
        }
    } else {
        let id = VersionId {
            goal_id: goal.into(),
            vacancy_id: review.vacancy_id.clone(),
            operation_id: review.packet_operation_id.clone(),
        };
        let packet =
            application_packet::require_delivery_packet(root, &id).map_err(tools::vacancy_error)?;
        if packet.version != review.packet_version
            || tools::posting_identity(&packet.reviewed.source)? != review.posting_identity
        {
            return Err(stale());
        }
    }
    Ok(())
}

pub(super) fn approve(
    root: &Path,
    goal: &str,
    session: &mut Session,
    mail: &impl Mail,
    id: &str,
    digest: &str,
) -> Result<EvidenceSource> {
    let app = session.application(id)?;
    if app.status != DeliveryStatus::Review || app.review_digest != digest {
        return Err(AgentError::new("review_changed"));
    }
    let (_, docs) = validate_review(root, goal, app, mail)?;
    app.status = DeliveryStatus::Approved;
    app.mandate_id = Some(new_id());
    Ok(docs.source)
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

pub(super) fn message_id(attempt: &str) -> String {
    format!("<{attempt}@application.kareero.local>")
}

fn claim(
    root: &Path,
    goal: &str,
    tx: &Transaction<'_>,
    app: &mut Application,
    mandate: &str,
    batch: Option<&str>,
    resolve: impl FnOnce(&ApplicationReview) -> Result<Account>,
) -> Result<(Envelope, MaterialClaim, super::history::SubmissionIdentity)> {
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
    let (account, docs) = validate_review_with_account(root, goal, app, resolve)?;
    let attempt = new_id();
    let reserved = super::history::claim_application(
        root,
        tx,
        &docs.source,
        &attempt,
        super::history::SubmissionChannel::Mail,
        Contact {
            recipient: Some(&app.review.recipient),
            mode: Mode::Reviewed,
        },
    )?;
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
        authority: None,
        #[cfg(target_os = "linux")]
        verified_expiring_account: None,
        #[cfg(target_os = "linux")]
        native_admission: None,
        attachments: docs.files,
    };
    Ok((message, docs.claim, reserved))
}

/// Only the save of Gmail's answer is repeated, and only until this long after the claim.
const ANSWER_SAVE_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// After this many failures in a row, and after as many again, a repeat ends a save
/// which a stopped process left behind.
const FAILURES_BEFORE_REPAIR: u32 = 3;

/// Repeat a save which another save, or a history that did not answer, stopped.
/// The caller claimed its attempt at `claimed`. Nothing is contacted or claimed again.
pub(super) async fn save_until_limit<T>(
    root: &Path,
    claimed: std::time::Instant,
    mut save: impl FnMut() -> Result<T>,
) -> Result<T> {
    let pause = std::time::Duration::from_millis(250);
    let mut failures = 0_u32;
    loop {
        match save() {
            Err(error)
                if matches!(error.code, "store_unavailable" | "write_outcome_unknown")
                    && claimed.elapsed() + pause < ANSWER_SAVE_LIMIT =>
            {
                failures += 1;
                // A process which died in the middle of its save keeps the history
                // closed. The repair leaves a save alone which is still being made.
                if failures.is_multiple_of(FAILURES_BEFORE_REPAIR) {
                    super::store::end_stopped_save(root);
                }
                tokio::time::sleep(pause).await;
                // The recovery and the pause take time of their own.
                if claimed.elapsed() >= ANSWER_SAVE_LIMIT {
                    return Err(error);
                }
            }
            result => return result,
        }
    }
}

/// The save of a claim reported a failure, so no message was handed to Gmail.
/// Read the attempt again and, if the claim was saved after all, close it as not
/// sent. `None` when there is no claim to close.
async fn close_unconfirmed_claim(
    root: &Path,
    store: &Store<'_>,
    goal: &str,
    id: &str,
    attempt: &str,
    claimed: std::time::Instant,
) -> Result<Option<Session>> {
    save_until_limit(root, claimed, || {
        // Set when the history holds no claim of this attempt, so nothing is written.
        let mut unclaimed = false;
        let closed = store.checkpoint(goal, |tx, session| {
            let app = session.application(id)?;
            if app.attempt_id.as_deref() != Some(attempt) {
                unclaimed = true;
                return Err(unavailable());
            }
            if app.status != DeliveryStatus::Uncertain {
                return Ok(());
            }
            store::release(tx, goal, attempt)?;
            super::history::settle_mail(tx, attempt, false)?;
            app.status = DeliveryStatus::NotSent;
            session.event(
                "delivery_outcome",
                "Kareero could not confirm that it had recorded the attempt, so it did not send the application.",
            )
        });
        match closed {
            Ok((session, ())) => Ok(Some(session)),
            Err(_) if unclaimed => Ok(None),
            Err(error) => Err(error),
        }
    })
    .await
}

fn settle(
    store: &Store<'_>,
    goal: &str,
    id: &str,
    attempt: &str,
    reply: &MailResult,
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
                    if text(reference, 256, false, false).as_deref() == Ok(reference.as_str()) =>
                {
                    super::history::settle_mail(tx, attempt, true)?;
                    app.status = DeliveryStatus::Sent;
                    app.receipt = Some(DeliveryReceipt {
                        attempt_id: attempt.into(),
                        provider_ref: reference.clone(),
                        settled_at: now()?,
                    });
                    "The mail connector accepted the application."
                }
                MailResult::NotSent | MailResult::NotConnected if dispatch => {
                    store::release(tx, goal, attempt)?;
                    super::history::settle_mail(tx, attempt, false)?;
                    app.status = DeliveryStatus::NotSent;
                    if matches!(reply, MailResult::NotConnected) {
                        "Nothing was sent. Kareero could not reach Gmail. Check your network, then review the application again."
                    } else {
                        "The connector refused the application before submission."
                    }
                }
                MailResult::ExpiredBeforeHandoff {
                    proof,
                    original: original @ OriginalMailAuthority::DirectBatch(_),
                } if dispatch => {
                    let closure = original.close_expired(tx, goal, attempt, *proof)?;
                    store::release(tx, goal, attempt)?;
                    app.status = DeliveryStatus::NotSent;
                    app.expiry_before_handoff = Some(closure);
                    "Approval expired before Kareero sent this application."
                }
                MailResult::HandoffRefused(
                    provider_connections::gmail_handoff::HandoffRefusal::AuthorityEnded,
                ) => "The original mail authority ended before first transport acceptance.",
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
    let (goal, application) = (input.goal_id.clone(), input.application_id.clone());
    send_at_boundary(root, live, mail, input, SendBoundary::ThroughDispatch)
        .await
        .map_err(|refusal| excluded_application_first(root, &goal, &application, refusal))
}

/// The exclusion of a saved application's employer, named before a vacancy check.
pub(super) fn excluded_application_first(
    root: &Path,
    goal: &str,
    application: &str,
    refusal: AgentError,
) -> AgentError {
    let Ok(mut session) = Store::new(root).read(goal) else {
        return refusal;
    };
    let Ok(saved) = session.application(application) else {
        return refusal;
    };
    match saved
        .review
        .campaign_mail
        .as_deref()
        .map(|mail| &mail.packet)
    {
        Some(MailPacketBinding::Campaign(packet)) => super::employer_exclusions::named_first(
            root,
            &packet.operation,
            Some(&saved.review.recipient),
            refusal,
        ),
        _ => refusal,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SendBoundary {
    ThroughDispatch,
    #[cfg(target_os = "linux")]
    BeforeClaim,
    #[cfg(target_os = "linux")]
    BeforeDispatch,
}

pub(super) async fn send_at_boundary(
    root: &Path,
    live: &LiveOperations,
    mail: &impl Mail,
    input: SendInput,
    boundary: SendBoundary,
) -> Result<Session> {
    #[cfg(not(target_os = "linux"))]
    let _ = boundary;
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
    let observation = Operation::new();
    verify(
        mail,
        &validate_review(root, &input.goal_id, app, mail)?.0,
        observation,
    )
    .await?;
    #[cfg(target_os = "linux")]
    if boundary == SendBoundary::BeforeClaim {
        return Ok(before);
    }
    let claimed_at = std::time::Instant::now();
    let mut claiming = None;
    let mut commit = || {
        store.apply_with_materials(input.request(), "send", &input, |tx, session, materials| {
            let (message, checked, _) = claim(
                root,
                &input.goal_id,
                tx,
                session.application(&input.application_id)?,
                &input.mandate_id,
                None,
                |review| bound_account(review, mail),
            )?;
            *materials = checked;
            session.event(
                "delivery_claimed",
                "Kareero claimed the reviewed application for one submission.",
            )?;
            claiming = Some(message.attempt_id.clone());
            Ok(message)
        })
    };
    let change = if app.review.campaign_mail.is_some() {
        campaign::with_application_claim(root, commit)
            .map_err(|_| AgentError::new("stale_evidence"))
            .and_then(|change| change)
    } else {
        commit()
    };
    let change = match change {
        Ok(change) => change,
        Err(refusal) => {
            if let Some(attempt) = claiming
                && let Ok(Some(session)) = close_unconfirmed_claim(
                    root,
                    &store,
                    &input.goal_id,
                    &input.application_id,
                    &attempt,
                    claimed_at,
                )
                .await
            {
                return Ok(session);
            }
            return Err(refusal);
        }
    };
    let Some(message) = change.effect else {
        return Ok(change.session);
    };
    let observation = observation.claimed(&message.attempt_id);
    #[cfg(target_os = "linux")]
    if boundary == SendBoundary::BeforeDispatch {
        return Ok(change.session);
    }
    lease.sending()?;
    let attempt = message.attempt_id.clone();
    let reply = dispatch(mail, message, observation).await;
    // The message may have left. No failure to save the answer may read as a
    // refusal, which would say that nothing was sent.
    save_until_limit(root, claimed_at, || {
        settle(
            &store,
            &input.goal_id,
            &input.application_id,
            &attempt,
            &reply,
            true,
        )
    })
    .await
    .map_err(|_| AgentError::new("write_outcome_unknown"))
}

async fn bounded(operation: impl Future<Output = MailResult>) -> MailResult {
    tokio::time::timeout(std::time::Duration::from_secs(30), operation)
        .await
        .unwrap_or(MailResult::Uncertain)
}

pub(super) async fn verify(
    mail: &impl Mail,
    account: &Account,
    observation: Operation,
) -> Result<()> {
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(12),
        mail.verify_observed(account, observation),
    )
    .await
    .unwrap_or_else(|_| Err(AgentError::new("account_unavailable")));
    observation.preflight_finished(result.is_ok());
    result
}

pub(super) async fn verify_expiring(
    mail: &impl Mail,
    account: &Account,
) -> Result<ExpiringAccountVerification> {
    tokio::time::timeout(
        std::time::Duration::from_secs(12),
        mail.verify_expiring(account),
    )
    .await
    .map_err(|_| AgentError::new("account_unavailable"))?
}

async fn send_with_existing_timeout(
    mail: &(impl Mail + ?Sized),
    message: Envelope,
    observation: Operation,
) -> MailResult {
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
    match tokio::time::timeout(limit, mail.send_observed(message, observation)).await {
        Ok(reply) => reply,
        Err(_) => {
            observation.dispatch_timed_out();
            MailResult::Uncertain
        }
    }
}

pub(super) async fn dispatch(
    mail: &impl Mail,
    message: Envelope,
    observation: Operation,
) -> MailResult {
    if message.authority.is_some() {
        // The guarded transport has a separate release boundary.
        return mail.send_expiring(message).await;
    }
    let result = send_with_existing_timeout(mail, message, observation).await;
    observation.dispatch_finished(match &result {
        MailResult::Sent(_) => DispatchOutcome::Accepted,
        MailResult::NotSent | MailResult::NotConnected => DispatchOutcome::NotSent,
        MailResult::Uncertain
        | MailResult::HandoffRefused(_)
        | MailResult::ExpiredBeforeHandoff { .. } => DispatchOutcome::Uncertain,
    });
    result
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
        verify_stored_packet(root, &input.goal_id, app)?;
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
        &reply,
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
    if !(1..=5).contains(&input.applications.len()) {
        return Err(AgentError::new("invalid_batch"));
    }
    let mut before = store.read(&input.goal_id)?;
    if before.revision != input.expected_revision {
        return Err(AgentError::stale(before.revision));
    }
    for item in &input.applications {
        let app = before.application(&item.application_id)?;
        if app.status != DeliveryStatus::Review || app.review_digest != item.review_digest {
            return Err(AgentError::new("review_changed"));
        }
        verify_stored_packet(root, &input.goal_id, app)?;
    }
    if !mail.expiring_ready() {
        return Err(AgentError::new("mail_authority_unavailable"));
    }
    let clock = HandoffClock::sample();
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
            let source = approve(
                root,
                &input.goal_id,
                session,
                mail,
                &item.application_id,
                &item.review_digest,
            )?;
            let app = session.application(&item.application_id)?;
            // Every item is checked before any is approved, and the refusal
            // says which one it was.
            employer_exclusions::check(
                root,
                tx,
                &source,
                Contact {
                    recipient: Some(&app.review.recipient),
                    mode: Mode::Reviewed,
                },
            )
            .map_err(|error| error.about(&app.id))?;
            if app.review.campaign_mail.is_some() {
                return Err(AgentError::new("individual_application_required"));
            }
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
    let mut handed_over = false;
    let outcome: Result<Session> = async {
        let mut status = BatchStatus::Completed;
        let mut held = None;
        for (id, mandate) in approved {
            if expiry <= OffsetDateTime::now_utc() {
                status = BatchStatus::Expired;
                break;
            }
            let lease = live.claim(&id)?;
            let mut current = store.read(&input.goal_id)?;
            let selected = current.application(&id)?;
            if selected.status != DeliveryStatus::Approved
                || selected.batch_id.as_deref() != Some(&batch_id)
            {
                status = BatchStatus::Stopped;
                break;
            }
            let account =
                match validate_review_with_account(root, &input.goal_id, selected, |review| {
                    Ok(reviewed_account(review))
                }) {
                    Ok((account, _)) => account,
                    Err(error)
                        if matches!(error.code, "store_unavailable" | "write_outcome_unknown") =>
                    {
                        return Err(error);
                    }
                    Err(_) => {
                        status = BatchStatus::Stopped;
                        break;
                    }
                };
            let Ok(verified) = verify_expiring(mail, &account).await else {
                status = BatchStatus::Stopped;
                break;
            };
            let claimed_at = std::time::Instant::now();
            let progress = store
                .checkpoint_with_commit(
                    &input.goal_id,
                    Some(&verified),
                    |tx, session| {
                        let Some(batch) = session.batches.iter().find(|batch| {
                            batch.id == batch_id && batch.status == BatchStatus::Running
                        }) else {
                            return Ok(None);
                        };
                        let members = batch.application_ids.clone();
                        let cutoff = batch.expires_at.clone();
                        #[cfg(target_os = "linux")]
                        let prior_revision = session.revision;
                        #[cfg(target_os = "linux")]
                        let prior_version = store::verified_application_history_version(tx)?;
                        #[cfg(not(target_os = "linux"))]
                        store::verified_application_history_version(tx)?;
                        let app = session.application(&id)?;
                        if app.approved_until.as_deref() != Some(cutoff.as_str())
                            || !members.contains(&id)
                        {
                            return Err(unavailable());
                        }
                        let (mut message, _, reserved) = claim(
                            root,
                            &input.goal_id,
                            tx,
                            app,
                            &mandate,
                            Some(&batch_id),
                            |review| require_reviewed_account(review, account),
                        )?;
                        message.authority = Some(OriginalMailAuthority::DirectBatch(Box::new(
                            BatchMailClaim {
                                id: id.clone(),
                                approval: mandate.clone(),
                                batch: batch_id.clone(),
                                members,
                                cutoff,
                                attempt: message.attempt_id.clone(),
                                review: app.review.clone(),
                                digest: app.review_digest.clone(),
                                delivery_key: delivery_key(&app.review)?,
                                reserved,
                                #[cfg(target_os = "linux")]
                                prior_revision,
                                #[cfg(target_os = "linux")]
                                prior_version,
                            },
                        )));
                        session.event(
                            "delivery_claimed",
                            "Kareero claimed an application from the approved list.",
                        )?;
                        Ok(Some(message))
                    },
                    |tx, message| match message {
                        Some(message) => mail.commit_expiring_claim(tx, message, &verified, clock),
                        None => tx
                            .commit()
                            .map_err(|_| AgentError::new("write_outcome_unknown")),
                    },
                )
                .and_then(|mut progress| {
                    // The history writer has closed. A rollback is attributed from an existing-only read.
                    if let Some(message) = &mut progress.1 {
                        message.retain_expiring_account(verified);
                        mail.verify_expiring_admission(message)?;
                    }
                    Ok(progress)
                });
            let message = match progress {
                Ok((_, Some(message))) => message,
                Ok((session, None)) => return Ok(session),
                Err(error) if error.code == "mandate_expired" => {
                    status = BatchStatus::Expired;
                    break;
                }
                Err(error)
                    if error.code != "write_outcome_unknown"
                        && error.code != "store_unavailable" =>
                {
                    status = BatchStatus::Stopped;
                    held = employer_exclusions::stopped_list(error.code).map(|reason| (id, reason));
                    break;
                }
                Err(error) => return Err(error),
            };
            let attempt = message.attempt_id.clone();
            lease.sending()?;
            handed_over = true;
            let reply = dispatch(mail, message, Operation::default()).await;
            let expired = matches!(&reply, MailResult::ExpiredBeforeHandoff { .. });
            let still_uncertain = save_until_limit(root, claimed_at, || {
                settle(&store, &input.goal_id, &id, &attempt, &reply, true)
            })
            .await?
            .applications
            .iter()
            .any(|app| app.id == id && app.status == DeliveryStatus::Uncertain);
            if still_uncertain {
                status = BatchStatus::Uncertain;
                break;
            }
            if expired {
                status = BatchStatus::Expired;
                break;
            }
        }
        store
            .checkpoint(&input.goal_id, |_, session| {
                end_batch(session, &batch_id, status)?;
                let Some((id, reason)) = held else {
                    return Ok(());
                };
                let title = session.application(&id)?.review.vacancy_title.clone();
                session.event(
                    "application_batch_held",
                    &format!("Kareero stopped the list before sending “{title}”: {reason}"),
                )
            })
            .map(|(session, ())| session)
    }
    .await;
    // Once a message of the list was handed over, no later failure may read as
    // a refusal, which would say that nothing was sent.
    outcome.map_err(|error| {
        if handed_over {
            AgentError::new("write_outcome_unknown")
        } else {
            error
        }
    })
}
