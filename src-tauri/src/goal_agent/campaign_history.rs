//! Read the original Campaign mail attempt under an already held native scope.
use super::{
    delivery::{delivery_key, review_digest},
    employer_replies,
    history::{SubmissionIdentity, posting_key},
    store::Store,
    types::{
        Application, DeliveryReceipt, DeliveryStatus, MailPacketBinding, Result, text, unavailable,
        uuid,
    },
};
use crate::{
    campaign_document_packet::{Operation, Receipt},
    vacancy_assessment::{
        Selection,
        matching::{AssessmentBinding, ObservationVersion},
    },
};
use rusqlite::{Connection, params};
use std::{collections::HashSet, path::Path};
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};
use uuid::Uuid;

pub(crate) struct OriginalCampaignMailScope<'a> {
    pub(crate) assessment_id: Uuid,
    pub(crate) binding: &'a AssessmentBinding,
    pub(crate) version: &'a ObservationVersion,
    pub(crate) selection: &'a Selection,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum OriginalCampaignMail {
    Uncertain { reference: String, preview: String },
    Accepted { reference: String, preview: String },
    ProvedEmpty,
}

pub(crate) use super::employer_replies::CampaignReply;

pub(crate) struct OriginalCampaignReplies {
    pub(crate) reference: String,
    pub(crate) preview: String,
    pub(crate) replies: Vec<CampaignReply>,
}

pub(crate) type ReadOriginalCampaignPacket<'a> =
    Box<dyn FnOnce(&Receipt, &dyn Fn() -> Result<()>) -> Result<()> + 'a>;

/// Serialize the joined reply while the selected scope and the original
/// SQLite History checkpoint are still held. For a match, acquire the exact
/// packet within that History read, in the same order as the delivery claim.
/// The packet owner checks its own opened file, refuses contention and only
/// returns success after releasing a still-qualified original loan.
pub(crate) fn with_original_campaign_mail<T>(
    root: &Path,
    scope: OriginalCampaignMailScope<'_>,
    is_current: impl Fn() -> bool,
    with_packet: impl FnOnce(&Operation, ReadOriginalCampaignPacket<'_>) -> Result<()>,
    publish: impl FnOnce(OriginalCampaignMail, &dyn Fn() -> Result<()>) -> Result<T>,
) -> Result<T> {
    let posting = original_posting_key(&scope)?;
    Store::new(root).with_complete_mail_population(
        &scope.selection.goal_id,
        None,
        is_current,
        |db, applications, current| {
            with_mail_in_snapshot(
                db,
                &applications,
                &scope,
                &posting,
                current,
                with_packet,
                |attempt, _, current| publish(attempt, current),
            )
        },
    )
}

/// Read a reply ledger only for the already proved accepted email. The
/// acceptance, whole session, requests and replies share one held snapshot.
pub(crate) fn with_original_campaign_replies<T>(
    root: &Path,
    scope: OriginalCampaignMailScope<'_>,
    is_current: impl Fn() -> bool,
    with_packet: impl FnOnce(&Operation, ReadOriginalCampaignPacket<'_>) -> Result<()>,
    publish: impl FnOnce(OriginalCampaignReplies, &dyn Fn() -> Result<()>) -> Result<T>,
) -> Result<T> {
    let posting = original_posting_key(&scope)?;
    Store::new(root).with_complete_campaign_reply_session(
        &scope.selection.goal_id,
        is_current,
        |db, session, current| {
            with_mail_in_snapshot(
                db,
                &session.applications,
                &scope,
                &posting,
                current,
                with_packet,
                |attempt, application, current| {
                    let OriginalCampaignMail::Accepted { reference, preview } = attempt else {
                        return Err(unavailable());
                    };
                    let application = application.ok_or_else(unavailable)?;
                    let receipt = application.receipt.as_ref().ok_or_else(unavailable)?;
                    employer_replies::verify_accepted_application(session, application, receipt)?;
                    let verified = employer_replies::read(db, session)?;
                    let replies = employer_replies::select_campaign_replies(
                        verified,
                        &session.goal_id,
                        &application.id,
                        &application.review_digest,
                        receipt,
                    )?;
                    current()?;
                    publish(
                        OriginalCampaignReplies {
                            reference,
                            preview,
                            replies,
                        },
                        current,
                    )
                },
            )
        },
    )
}

fn original_posting_key(scope: &OriginalCampaignMailScope<'_>) -> Result<String> {
    let goal = scope.binding.goal_id.to_string();
    let version = scope.version;
    let identity = &version.identity;
    if scope.selection.goal_id != goal
        || scope.binding.verification_id != version.verification_id
        || scope.binding.revision <= 0
        || version.title.is_empty()
        || version.title.chars().count() > 400
        || version.title.chars().any(char::is_control)
    {
        return Err(unavailable());
    }
    posting_key(
        &format!("{}:{}", identity.authority, identity.tenant),
        &identity.posting_id,
    )
    .ok_or_else(unavailable)
}

fn with_mail_in_snapshot<T>(
    db: &Connection,
    applications: &[Application],
    scope: &OriginalCampaignMailScope<'_>,
    posting: &str,
    history_current: &dyn Fn() -> Result<()>,
    with_packet: impl FnOnce(&Operation, ReadOriginalCampaignPacket<'_>) -> Result<()>,
    publish: impl FnOnce(
        OriginalCampaignMail,
        Option<&Application>,
        &dyn Fn() -> Result<()>,
    ) -> Result<T>,
) -> Result<T> {
    let goal = &scope.selection.goal_id;
    let mut ids = HashSet::new();
    let mut attempts = HashSet::new();
    let mut matched = None;
    for app in applications {
        uuid(&app.id)?;
        if !ids.insert(&app.id) {
            return Err(unavailable());
        }
        if let Some(attempt) = app.attempt_id.as_deref() {
            uuid(attempt)?;
            if !attempts.insert(attempt) {
                return Err(unavailable());
            }
        }
        if !owns_possible_attempt(app, scope, posting)? {
            continue;
        }
        if matched.is_some() {
            return Err(unavailable());
        }
        matched = Some(app);
    }
    let mut statement = db.prepare("SELECT attempt_id FROM delivery_claims WHERE goal_id=?1")?;
    let mut claims = statement.query([goal])?;
    while let Some(row) = claims.next()? {
        let attempt: String = row.get(0)?;
        if !attempts.contains(attempt.as_str()) {
            return Err(unavailable());
        }
    }
    if let Some(app) = matched {
        let operation = &campaign_packet(app)?.operation;
        let mut result = None;
        history_current()?;
        with_packet(
            operation,
            Box::new(|packet, packet_current| {
                let joined = || {
                    history_current()?;
                    packet_current()
                };
                joined()?;
                let attempt = original_attempt(db, app, scope, packet)?;
                joined()?;
                let value = publish(attempt, Some(app), &joined)?;
                joined()?;
                result = Some(value);
                Ok(())
            }),
        )?;
        history_current()?;
        return result.ok_or_else(unavailable);
    }
    let reserved: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM submission_sources WHERE posting_key=?1 AND goal=?2 AND channel='mail')",
        params![posting, goal],
        |row| row.get(0),
    )?;
    if reserved {
        return Err(unavailable());
    }
    history_current()?;
    let result = publish(OriginalCampaignMail::ProvedEmpty, None, history_current)?;
    history_current()?;
    Ok(result)
}

fn owns_possible_attempt(
    app: &Application,
    scope: &OriginalCampaignMailScope<'_>,
    posting: &str,
) -> Result<bool> {
    let review = &app.review;
    let same_publication =
        review.posting_identity == posting || review.vacancy_id == scope.selection.vacancy_id;
    let Some(evidence) = &review.campaign_mail else {
        return if same_publication {
            Err(unavailable())
        } else {
            Ok(false)
        };
    };
    let MailPacketBinding::Campaign(packet) = &evidence.packet else {
        return Ok(false);
    };
    let exact = packet.campaign_id == scope.binding.campaign_id
        && packet.assessment_id == scope.assessment_id
        && evidence.verification_id == scope.version.verification_id
        && evidence.source_url == scope.version.source_url
        && review.posting_identity == posting
        && review.vacancy_id == scope.selection.vacancy_id;
    if !exact
        && (same_publication
            || packet.assessment_id == scope.assessment_id
            || evidence.verification_id == scope.version.verification_id)
    {
        return Err(unavailable());
    }
    Ok(exact)
}

fn original_attempt(
    db: &Connection,
    app: &Application,
    scope: &OriginalCampaignMailScope<'_>,
    packet: &Receipt,
) -> Result<OriginalCampaignMail> {
    let review = &app.review;
    let mail_packet = campaign_packet(app)?;
    let attempt = app.attempt_id.as_deref().ok_or_else(unavailable)?;
    let source = packet.source();
    let official = source.official_source.as_ref().ok_or_else(unavailable)?;
    let version = scope.version;
    let identity = &version.identity;
    if app.expiry_before_handoff.is_some()
        || app.review_digest != review_digest(review)?
        || review.vacancy_title != version.title
        || review.packet_version != 1
        || review.packet_operation_id != mail_packet.operation.packet_version_id.to_string()
        || packet.operation != mail_packet.operation
        || !packet.belongs_to(
            scope.binding.goal_id,
            scope.binding.campaign_id,
            scope.assessment_id,
        )
        || packet.selection() != scope.selection
        || official.authority != identity.authority
        || official.tenant != identity.tenant
        || official.posting_id != identity.posting_id
        || official.verification_id != version.verification_id
        || official.response_sha256 != version.response_sha256
        || official.content_sha256 != version.content_sha256
        || official.text_sha256 != version.text_sha256
    {
        return Err(unavailable());
    }
    let claimed: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM delivery_claims WHERE delivery_key=?1 AND attempt_id=?2 AND goal_id=?3)",
        params![delivery_key(review)?, attempt, scope.selection.goal_id],
        |row| row.get(0),
    )?;
    if !claimed {
        return Err(unavailable());
    }
    let reservation = SubmissionIdentity::for_original_source(source)?;
    let goal = &scope.selection.goal_id;
    match (app.status, &app.receipt) {
        (DeliveryStatus::Uncertain, None)
            if reservation.matches_pending_mail(db, goal, attempt)? =>
        {
            Ok(OriginalCampaignMail::Uncertain {
                reference: attempt.into(),
                preview: review.vacancy_title.clone(),
            })
        }
        (DeliveryStatus::Sent, Some(receipt))
            if reservation.matches_settled_mail(db, goal, attempt)? =>
        {
            uuid(app.mandate_id.as_deref().ok_or_else(unavailable)?)?;
            verify_accepted_receipt(receipt, attempt)?;
            Ok(OriginalCampaignMail::Accepted {
                reference: attempt.into(),
                preview: review.vacancy_title.clone(),
            })
        }
        _ => Err(unavailable()),
    }
}

fn verify_accepted_receipt(receipt: &DeliveryReceipt, attempt: &str) -> Result<()> {
    accepted_receipt_time(receipt, attempt).map(|_| ())
}

fn accepted_receipt_time(receipt: &DeliveryReceipt, attempt: &str) -> Result<OffsetDateTime> {
    // The mail owner records its UTC clock with this formatter when it settles.
    let settled =
        OffsetDateTime::parse(&receipt.settled_at, &Rfc3339).map_err(|_| unavailable())?;
    if uuid(attempt).is_err()
        || receipt.attempt_id != attempt
        || text(&receipt.provider_ref, 256, false, false).as_deref()
            != Ok(receipt.provider_ref.as_str())
        || settled.offset() != UtcOffset::UTC
        || settled.format(&Rfc3339).map_err(|_| unavailable())? != receipt.settled_at
    {
        return Err(unavailable());
    }
    Ok(settled)
}

fn campaign_packet(app: &Application) -> Result<&super::types::CampaignMailPacket> {
    match app.review.campaign_mail.as_deref().map(|mail| &mail.packet) {
        Some(MailPacketBinding::Campaign(packet)) => Ok(packet),
        _ => Err(unavailable()),
    }
}

#[cfg(feature = "protected-employer-discovery")]
mod earlier;
#[cfg(feature = "protected-employer-discovery")]
pub(crate) use earlier::{
    EarlierMailCandidate, EarlierMailRead, earlier_mail_population, with_earlier_mail,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal_agent::types::{new_id, now};

    fn receipt_from_native_clock(attempt: &str) -> DeliveryReceipt {
        DeliveryReceipt {
            attempt_id: attempt.into(),
            provider_ref: "synthetic-mail-reference".into(),
            settled_at: now().unwrap(),
        }
    }

    #[test]
    fn accepted_receipt_uses_the_native_clock_and_original_provider_reference() {
        let attempt = new_id();
        let mut receipt = receipt_from_native_clock(&attempt);
        verify_accepted_receipt(&receipt, &attempt).unwrap();

        receipt.provider_ref = "é".repeat(256);
        receipt.settled_at = "2026-02-01T10:34:27.431Z".into();
        verify_accepted_receipt(&receipt, &attempt).unwrap();

        receipt.provider_ref = " synthetic-mail-reference ".into();
        assert_eq!(
            text(&receipt.provider_ref, 256, false, false).unwrap(),
            "synthetic-mail-reference"
        );
        assert!(verify_accepted_receipt(&receipt, &attempt).is_err());
    }

    #[test]
    fn accepted_receipt_refuses_missing_invalid_and_stale_evidence() {
        let attempt = new_id();
        let mut receipt = receipt_from_native_clock(&attempt);
        let other_attempt = new_id();
        assert!(verify_accepted_receipt(&receipt, &other_attempt).is_err());
        for id in ["", "not an attempt"] {
            receipt.attempt_id = id.into();
            assert!(verify_accepted_receipt(&receipt, &attempt).is_err());
            assert!(verify_accepted_receipt(&receipt, id).is_err());
        }
        receipt.attempt_id = attempt.clone();

        for reference in [
            "".to_owned(),
            "\u{2003}".into(),
            "a\nb".into(),
            "é".repeat(257),
        ] {
            receipt.provider_ref = reference;
            assert!(verify_accepted_receipt(&receipt, &attempt).is_err());
        }
        receipt.provider_ref = "synthetic-mail-reference".into();
        let mut missing = serde_json::to_value(&receipt).unwrap();
        missing.as_object_mut().unwrap().remove("providerRef");
        assert!(serde_json::from_value::<DeliveryReceipt>(missing).is_err());

        for timestamp in [
            "",
            "2026-02-31T10:34:27Z",
            "2026-02-01T10:34:27",
            "2026-02-01T11:34:27+01:00",
            "2026-02-01T10:34:27+00:00",
        ] {
            receipt.settled_at = timestamp.into();
            assert!(verify_accepted_receipt(&receipt, &attempt).is_err());
        }
    }
}
