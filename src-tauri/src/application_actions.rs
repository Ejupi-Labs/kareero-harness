use crate::{
    application_packet::{self, PacketVersion, VersionId},
    controlled_portal::{ControlledPortal, canonical_id, digest_text},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

#[path = "application_action_store.rs"]
mod store;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ApplicationForm {
    pub name: String,
    pub reply_address: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DocumentView {
    pub filename: String,
    pub sha256: String,
    pub paragraphs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ApplicationPreview {
    #[serde(default)]
    pub goal_title: String,
    #[serde(default)]
    pub version_number: Option<u32>,
    pub attempt_id: String,
    pub preview_id: String,
    pub goal_id: String,
    pub vacancy_id: String,
    pub packet_version: String,
    pub role: String,
    pub source: String,
    pub observed_at: String,
    pub destination: String,
    pub destination_id: String,
    pub requires_checkpoint: bool,
    pub payload_sha256: String,
    pub form: ApplicationForm,
    pub documents: [DocumentView; 2],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortalReceipt {
    pub state: String,
    pub attempt_id: String,
    pub preview_id: String,
    pub payload_sha256: String,
    pub receipt_id: String,
    pub received_at: String,
    pub destination_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ActionState {
    Approved,
    Stopped,
    Unconfirmed,
    RetryAvailable,
    Sent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApplicationSummary {
    pub attempt_id: String,
    pub preview_id: String,
    pub goal_id: String,
    pub vacancy_id: String,
    pub packet_version: String,
    pub role: String,
    pub source: String,
    pub observed_at: String,
    pub destination: String,
    pub destination_id: String,
    pub payload_sha256: String,
    pub generation: i64,
    pub approved_at: String,
    pub state: ActionState,
    pub receipt: Option<PortalReceipt>,
}

pub(crate) struct ApprovedPortalAction {
    summary: ApplicationSummary,
}
impl ApprovedPortalAction {
    pub(crate) fn generation(&self) -> i64 {
        self.summary.generation
    }
    pub(crate) fn attempt_id(&self) -> &str {
        &self.summary.attempt_id
    }
    pub(crate) fn preview_id(&self) -> &str {
        &self.summary.preview_id
    }
    pub(crate) fn payload_sha256(&self) -> &str {
        &self.summary.payload_sha256
    }
    pub(crate) fn destination_id(&self) -> &str {
        &self.summary.destination_id
    }
    #[cfg(all(test, windows))]
    pub(crate) fn test_fixture(
        attempt: &str,
        preview: &str,
        digest: &str,
        destination: &str,
    ) -> Self {
        Self {
            summary: ApplicationSummary {
                attempt_id: attempt.into(),
                preview_id: preview.into(),
                payload_sha256: digest.into(),
                destination_id: destination.into(),
                goal_id: String::new(),
                vacancy_id: String::new(),
                packet_version: String::new(),
                role: String::new(),
                source: String::new(),
                observed_at: String::new(),
                destination: String::new(),
                approved_at: String::new(),
                generation: 0,
                state: ActionState::Approved,
                receipt: None,
            },
        }
    }
}

pub(crate) struct PacketMaterial {
    pub goal_title: String,
    pub version_number: u32,
    pub goal_id: String,
    pub vacancy_id: String,
    pub packet_version: String,
    pub role: String,
    pub source: String,
    pub observed_at: String,
    pub text: [Vec<String>; 2],
    pub bytes: [Vec<u8>; 2],
}
pub(crate) struct ReviewedAction {
    pub preview: ApplicationPreview,
    encoded_payload: String,
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(crate) fn build_review(
    packet: PacketMaterial,
    form: ApplicationForm,
    portal: &ControlledPortal,
) -> Result<ReviewedAction> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    application_packet::require_delivery_vacancy(&packet.vacancy_id).map_err(|error| error.code)?;
    if form.name.chars().count() > 160
        || form.reply_address.chars().count() > 320
        || form.message.chars().count() > 4000
        || form.name.chars().any(char::is_control)
        || form.reply_address.chars().any(char::is_control)
        || form.message.contains('\0')
        || packet
            .bytes
            .iter()
            .any(|b| b.is_empty() || b.len() > 2 * 1024 * 1024)
    {
        return Err("invalid_application");
    }
    let names = ["CV.docx", "Cover letter.docx"];
    let documents = std::array::from_fn(|i| DocumentView {
        filename: names[i].into(),
        sha256: hash(&packet.bytes[i]),
        paragraphs: packet.text[i].clone(),
    });
    let outgoing: Vec<_> = documents
        .iter()
        .zip(packet.bytes.iter())
        .map(|(doc, bytes)| {
            serde_json::json!({
                "filename":doc.filename,"sha256":doc.sha256,"content":STANDARD.encode(bytes)
            })
        })
        .collect();
    let payload=serde_json::to_vec(&serde_json::json!({"destinationId":portal.destination_id(),"form":form,"documents":outgoing})).map_err(|_|"invalid_application")?;
    let encoded_payload = STANDARD.encode(&payload);
    if encoded_payload.len() + 1024 > crate::controlled_portal::MAX_REQUEST_BYTES {
        return Err("documents_too_large");
    }
    Ok(ReviewedAction {
        preview: ApplicationPreview {
            goal_title: packet.goal_title,
            version_number: Some(packet.version_number),
            attempt_id: Uuid::new_v4().to_string(),
            preview_id: Uuid::new_v4().to_string(),
            goal_id: packet.goal_id,
            vacancy_id: packet.vacancy_id,
            packet_version: packet.packet_version,
            role: packet.role,
            source: packet.source,
            observed_at: packet.observed_at,
            destination: portal.destination(),
            destination_id: portal.destination_id().into(),
            requires_checkpoint: portal.requires_checkpoint(),
            payload_sha256: hash(&payload),
            form,
            documents,
        },
        encoded_payload,
    })
}

fn review_packet_record(dir: &Path, review: &ApplicationPreview) -> Result<Option<PacketVersion>> {
    let id = VersionId {
        goal_id: review.goal_id.clone(),
        vacancy_id: review.vacancy_id.clone(),
        operation_id: review.packet_version.clone(),
    };
    let packet =
        application_packet::delivery_packet_record(dir, &id).map_err(|error| error.code)?;
    if packet.as_ref().is_some_and(|packet| {
        review
            .version_number
            .is_some_and(|version| version != packet.version)
    }) {
        return Err("review_changed");
    }
    Ok(packet)
}

pub(crate) fn require_reviewed_packet(
    dir: &Path,
    review: &ApplicationPreview,
) -> Result<PacketVersion> {
    review_packet_record(dir, review)?.ok_or("packet_not_found")
}

fn summary_packet_record(dir: &Path, item: &ApplicationSummary) -> Result<Option<PacketVersion>> {
    application_packet::require_delivery_vacancy(&item.vacancy_id).map_err(|error| error.code)?;
    let review = store::stored_review(dir, &item.attempt_id, &item.preview_id)?;
    if review.goal_id != item.goal_id
        || review.vacancy_id != item.vacancy_id
        || review.packet_version != item.packet_version
        || review.source != item.source
        || review.destination != item.destination
    {
        return Err("review_changed");
    }
    review_packet_record(dir, &review)
}

pub(crate) fn require_approved_packet(
    dir: &Path,
    action: &ApprovedPortalAction,
) -> Result<PacketVersion> {
    let current = store::record(dir, action.attempt_id(), action.preview_id())?;
    if current.state != ActionState::Approved
        || current.generation != action.generation()
        || current.payload_sha256 != action.payload_sha256()
        || current.destination_id != action.destination_id()
        || current.destination != action.summary.destination
        || current.goal_id != action.summary.goal_id
        || current.vacancy_id != action.summary.vacancy_id
        || current.packet_version != action.summary.packet_version
        || current.source != action.summary.source
    {
        return Err("already_attempted");
    }
    summary_packet_record(dir, &current)?.ok_or("packet_not_found")
}

pub(crate) fn require_retry_packet(
    dir: &Path,
    attempt: &str,
    preview: &str,
    generation: i64,
) -> Result<()> {
    let item = store::record(dir, attempt, preview)?;
    if item.state != ActionState::RetryAvailable || generation <= 0 || item.generation != generation
    {
        return Err("stale_review");
    }
    let packet = summary_packet_record(dir, &item)?.ok_or("packet_not_found")?;
    application_packet::validate_delivery_source(dir, &packet).map_err(|error| error.code)?;
    crate::goal_agent::employer_exclusions::check_saved(dir, &packet.reviewed.source)
        .map_err(|error| error.code)
}

pub(crate) fn approve(dir: &Path, review: &ReviewedAction) -> Result<ApplicationSummary> {
    review_packet_record(dir, &review.preview)?;
    store::approve(
        dir,
        review,
        OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|_| "unavailable")?,
    )
}
pub(crate) fn application_history(dir: &Path) -> Result<Vec<ApplicationSummary>> {
    store::history(dir)
}
pub(crate) fn approved(dir: &Path, attempt: &str, preview: &str) -> Result<ApprovedPortalAction> {
    if !canonical_id(attempt) || !canonical_id(preview) {
        return Err("invalid_application");
    }
    let item = store::record(dir, attempt, preview)?;
    if item.state != ActionState::Approved {
        return Err("already_attempted");
    }
    summary_packet_record(dir, &item)?;
    Ok(ApprovedPortalAction { summary: item })
}

fn confirm_receipt(
    dir: &Path,
    item: &ApplicationSummary,
    value: serde_json::Value,
) -> Result<ApplicationSummary> {
    let receipt: PortalReceipt = serde_json::from_value(value).map_err(|_| "portal_unconfirmed")?;
    if receipt.state != "received"
        || receipt.attempt_id != item.attempt_id
        || receipt.preview_id != item.preview_id
        || receipt.destination_id != item.destination_id
        || receipt.payload_sha256 != item.payload_sha256
        || !canonical_id(&receipt.receipt_id)
        || !digest_text(&receipt.payload_sha256)
        || OffsetDateTime::parse(&receipt.received_at, &Rfc3339).is_err()
    {
        return Err("portal_unconfirmed");
    }
    crate::goal_agent::history::confirm_portal(dir, &item.attempt_id)
        .map_err(|error| error.code)?;
    store::confirm(dir, item, &receipt)
}

pub(crate) fn prior_submission_sources(
    dir: &Path,
) -> Result<Vec<crate::vacancy_assessment::EvidenceSource>> {
    let mut sources = Vec::new();
    for item in store::submitted(dir)? {
        let packet = crate::application_packet::get(
            dir,
            &crate::application_packet::VersionId {
                goal_id: item.goal_id,
                vacancy_id: item.vacancy_id,
                operation_id: item.packet_version,
            },
        )
        .map_err(|error| error.code)?;
        if let Some(packet) = packet {
            sources.push(packet.reviewed.source);
        }
    }
    Ok(sources)
}

fn exact_stopped(current: &ApplicationSummary, approved: &ApplicationSummary) -> bool {
    current.state == ActionState::Stopped
        && current.attempt_id == approved.attempt_id
        && current.preview_id == approved.preview_id
        && current.destination_id == approved.destination_id
        && current.payload_sha256 == approved.payload_sha256
        && current.generation == approved.generation
}

// Reject ineligible evidence before polling the portal. A ready reply cannot
// authorize an observation that changed while the person was at the checkpoint.
pub(crate) async fn await_delivery_checkpoint(
    dir: &Path,
    packet: &PacketVersion,
    ready: impl Future<Output = Result<()>>,
) -> Result<()> {
    application_packet::validate_delivery_source(dir, packet).map_err(|error| error.code)?;
    ready.await?;
    application_packet::validate_delivery_source(dir, packet).map_err(|error| error.code)
}

pub(crate) async fn dispatch(
    dir: &Path,
    action: &ApprovedPortalAction,
    portal: &ControlledPortal,
) -> Result<ApplicationSummary> {
    let packet = require_approved_packet(dir, action)?;
    if portal.destination_id() != action.destination_id()
        || portal.destination() != action.summary.destination
    {
        return Err("portal_changed");
    }
    if portal.requires_checkpoint() {
        await_delivery_checkpoint(dir, &packet, async {
            let v = portal
                .checkpoint_request(reqwest::Method::GET, action.attempt_id(), "status", None)
                .await?;
            if v.get("state").and_then(|v| v.as_str()) != Some("ready")
                || v.get("attemptId").and_then(|v| v.as_str()) != Some(action.attempt_id())
                || v.get("previewId").and_then(|v| v.as_str()) != Some(action.preview_id())
                || v.get("payloadSha256").and_then(|v| v.as_str()) != Some(action.payload_sha256())
            {
                return Err("checkpoint_required");
            }
            Ok(())
        })
        .await?;
        if require_approved_packet(dir, action)? != packet {
            return Err("review_changed");
        }
    } else {
        application_packet::validate_delivery_source(dir, &packet).map_err(|error| error.code)?;
    }
    let version = VersionId {
        goal_id: action.summary.goal_id.clone(),
        vacancy_id: action.summary.vacancy_id.clone(),
        operation_id: action.summary.packet_version.clone(),
    };
    let saved = store::stored_review(dir, action.attempt_id(), action.preview_id())?;
    let current =
        crate::application_commands::review_packet(dir, version, saved.form.clone())?.preview;
    if current.payload_sha256 != saved.payload_sha256
        || current.documents != saved.documents
        || current.role != saved.role
        || current.source != saved.source
        || current.observed_at != saved.observed_at
        || current.destination_id != saved.destination_id
        || current.destination != saved.destination
        || current.requires_checkpoint != saved.requires_checkpoint
        || saved
            .version_number
            .is_some_and(|version| current.version_number != Some(version))
    {
        return Err("review_changed");
    }
    crate::goal_agent::history::claim_portal(dir, &packet.reviewed.source, action.attempt_id())
        .map_err(|error| error.code)?;
    let body = match store::claim(dir, &action.summary) {
        Ok(body) => body,
        Err("already_attempted") => {
            release_if_stopped(dir, &action.summary)?;
            return Err("already_attempted");
        }
        Err(error) => return Err(error),
    };
    match portal.submit(&body).await {
        Ok(v) => confirm_receipt(dir, &action.summary, v),
        Err(_) => Err("portal_unconfirmed"),
    }
}

pub(crate) async fn reconcile(
    dir: &Path,
    attempt: &str,
    preview: &str,
) -> Result<ApplicationSummary> {
    let item = store::record(dir, attempt, preview)?;
    if item.state != ActionState::Unconfirmed {
        return Ok(item);
    }
    summary_packet_record(dir, &item)?.ok_or("packet_not_found")?;
    let portal = ControlledPortal::open(dir)?;
    if portal.destination_id() != item.destination_id || portal.destination() != item.destination {
        return Err("portal_changed");
    }
    let value = portal.status(attempt).await?;
    if value.get("state").and_then(|v| v.as_str()) == Some("unconfirmed")
        && value.get("attemptId").and_then(|v| v.as_str()) == Some(attempt)
        && value.get("destinationId").and_then(|v| v.as_str()) == Some(item.destination_id.as_str())
    {
        return Ok(item);
    }
    confirm_receipt(dir, &item, value)
}

fn release_if_stopped(dir: &Path, approved: &ApplicationSummary) -> Result<()> {
    crate::goal_agent::history::release_portal_if(dir, &approved.attempt_id, || {
        let current = store::record(dir, &approved.attempt_id, &approved.preview_id)?;
        Ok(((), exact_stopped(&current, approved)))
    })
    .map_err(|error| error.code)
}

pub(crate) fn stop(dir: &Path, attempt: &str, preview: &str) -> Result<ApplicationSummary> {
    let item = store::stop(dir, attempt, preview)?;
    if item.state == ActionState::Stopped {
        release_if_stopped(dir, &item)?;
    }
    Ok(item)
}

pub(crate) async fn fence(dir: &Path, attempt: &str, preview: &str) -> Result<ApplicationSummary> {
    let item = store::record(dir, attempt, preview)?;
    if item.state != ActionState::Unconfirmed {
        return Ok(item);
    }
    summary_packet_record(dir, &item)?.ok_or("packet_not_found")?;
    let portal = ControlledPortal::open(dir)?;
    if portal.destination_id() != item.destination_id || portal.destination() != item.destination {
        return Err("portal_changed");
    }
    let value=portal.fence(attempt, &serde_json::json!({"previewId":preview,"payloadSha256":item.payload_sha256,"generation":item.generation})).await?;
    if value.get("state").and_then(|v| v.as_str()) == Some("received") {
        return confirm_receipt(dir, &item, value);
    }
    if value.get("state").and_then(|v| v.as_str()) != Some("fenced")
        || value.get("attemptId").and_then(|v| v.as_str()) != Some(attempt)
        || value.get("previewId").and_then(|v| v.as_str()) != Some(preview)
        || value.get("payloadSha256").and_then(|v| v.as_str()) != Some(item.payload_sha256.as_str())
        || value.get("destinationId").and_then(|v| v.as_str()) != Some(item.destination_id.as_str())
        || value.get("generation").and_then(|v| v.as_i64()) != item.generation.checked_add(1)
    {
        return Err("portal_unconfirmed");
    }
    crate::goal_agent::history::release_portal_if(dir, attempt, || {
        let checkpoint = store::mark_fenced(dir, &item)?;
        Ok((checkpoint, true))
    })
    .map_err(|error| error.code)
}

pub(crate) fn allow_retry(
    dir: &Path,
    attempt: &str,
    preview: &str,
    generation: i64,
) -> Result<ApplicationSummary> {
    require_retry_packet(dir, attempt, preview, generation)?;
    crate::goal_agent::history::release_portal_if(dir, attempt, || {
        let reapproved = store::allow_retry(dir, attempt, preview, generation)?;
        // RetryAvailable is persisted only after the controlled receiver fences
        // the prior generation. CAS above binds recovery to that exact state.
        Ok((reapproved, true))
    })
    .map_err(|error| error.code)
}

pub(crate) fn stored_review(
    dir: &Path,
    attempt: &str,
    preview: &str,
) -> Result<ApplicationPreview> {
    store::stored_review(dir, attempt, preview)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{goal_agent::history, vacancy_assessment::EvidenceSource};
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    #[test]
    fn manual_or_missing_packet_cannot_recover_real_portal_operations() {
        for manual in [true, false] {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let vacancy = Uuid::new_v4().to_string();
            let body = b"{}";
            let review = ReviewedAction {
                preview: ApplicationPreview {
                    goal_title: "Synthetic goal".into(),
                    version_number: Some(1),
                    attempt_id: Uuid::new_v4().to_string(),
                    preview_id: Uuid::new_v4().to_string(),
                    goal_id: Uuid::new_v4().to_string(),
                    vacancy_id: if manual {
                        format!("manual:{vacancy}")
                    } else {
                        vacancy
                    },
                    packet_version: Uuid::new_v4().to_string(),
                    role: "Synthetic role".into(),
                    source: "https://example.invalid/job".into(),
                    observed_at: "2026-01-01T00:00:00Z".into(),
                    destination: "https://example.invalid/applications".into(),
                    destination_id: Uuid::new_v4().to_string(),
                    requires_checkpoint: true,
                    payload_sha256: hash(body),
                    form: ApplicationForm {
                        name: "Synthetic applicant".into(),
                        reply_address: "candidate@example.invalid".into(),
                        message: String::new(),
                    },
                    documents: ["CV.docx", "Cover letter.docx"].map(|filename| DocumentView {
                        filename: filename.into(),
                        sha256: hash(body),
                        paragraphs: Vec::new(),
                    }),
                },
                encoded_payload: STANDARD.encode(body),
            };
            let expected = if manual {
                "manual_listing_read_only"
            } else {
                "packet_not_found"
            };
            if manual {
                assert_eq!(approve(root, &review).unwrap_err(), expected);
                assert!(application_history(root).unwrap().is_empty());
            }
            // Simulate an already-persisted approval without calling a portal or mail provider.
            let prior = store::approve(root, &review, "2026-01-01T00:00:00Z".into()).unwrap();
            store::claim(root, &prior).unwrap();
            let attempt = &prior.attempt_id;
            let preview = &prior.preview_id;
            assert_eq!(
                tauri::async_runtime::block_on(reconcile(root, attempt, preview)).unwrap_err(),
                expected
            );
            assert_eq!(
                tauri::async_runtime::block_on(fence(root, attempt, preview)).unwrap_err(),
                expected
            );
            let saved = store::record(root, attempt, preview).unwrap();
            assert_eq!(saved.state, ActionState::Unconfirmed);
            assert_eq!(saved.generation, prior.generation);
            assert!(saved.receipt.is_none());
        }
    }

    #[test]
    fn interrupted_stop_releases_only_a_proven_pre_dispatch_reservation() {
        for claimed in [false, true] {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let source = EvidenceSource {
                goal_id: Uuid::new_v4().to_string(),
                goal_title: "Synthetic goal".into(),
                vacancy_id: Uuid::new_v4().to_string(),
                listing_id: "synthetic-posting".into(),
                listing_title: "Synthetic role".into(),
                provider: "synthetic-source".into(),
                posting_index: None,
                source: None,
                observed_at: "2026-01-01T00:00:00Z".into(),
                last_checked_at: None,
                reference_state: "observed".into(),
                advertised_type: None,
                browser_observation: None,
                official_source: None,
                manual_observation: None,
            };
            let body = b"{}";
            let review = ReviewedAction {
                preview: ApplicationPreview {
                    goal_title: source.goal_title.clone(),
                    version_number: Some(1),
                    attempt_id: Uuid::new_v4().to_string(),
                    preview_id: Uuid::new_v4().to_string(),
                    goal_id: source.goal_id.clone(),
                    vacancy_id: source.vacancy_id.clone(),
                    packet_version: Uuid::new_v4().to_string(),
                    role: source.listing_title.clone(),
                    // The display name of a provider is not its evidence type.
                    source: "Manual".into(),
                    observed_at: source.observed_at.clone(),
                    destination: "https://example.invalid/applications".into(),
                    destination_id: Uuid::new_v4().to_string(),
                    requires_checkpoint: false,
                    payload_sha256: hash(body),
                    form: ApplicationForm {
                        name: "Synthetic applicant".into(),
                        reply_address: "candidate@example.invalid".into(),
                        message: String::new(),
                    },
                    documents: ["CV.docx", "Cover letter.docx"].map(|filename| DocumentView {
                        filename: filename.into(),
                        sha256: hash(body),
                        paragraphs: Vec::new(),
                    }),
                },
                encoded_payload: STANDARD.encode(body),
            };
            let approved = approve(root, &review).unwrap();
            history::claim_portal(root, &source, &approved.attempt_id).unwrap();
            if claimed {
                store::claim(root, &approved).unwrap();
            }
            let stop_without_settlement =
                store::stop(root, &approved.attempt_id, &approved.preview_id).unwrap();
            let mut other = source.clone();
            other.goal_id = Uuid::new_v4().to_string();
            let next = Uuid::new_v4().to_string();
            let competing_claim = || history::claim_portal(root, &other, &next);
            assert_eq!(competing_claim().unwrap_err().code, "duplicate_application");
            assert_eq!(
                store::claim(root, &approved).unwrap_err(),
                "already_attempted"
            );
            let recovered = stop(root, &approved.attempt_id, &approved.preview_id).unwrap();
            assert_eq!(recovered.state, stop_without_settlement.state);
            if claimed {
                assert_eq!(recovered.state, ActionState::Unconfirmed);
                assert_eq!(competing_claim().unwrap_err().code, "duplicate_application");
            } else {
                assert_eq!(recovered.state, ActionState::Stopped);
                competing_claim().unwrap();
            }
        }
    }
}
