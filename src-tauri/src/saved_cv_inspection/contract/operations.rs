//! Admission, retained evidence, and reading-state contracts.
use super::{Hash, Id, SavedBinding, display_text, required_option, sha256, valid_hash, valid_id};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

pub(crate) const INSPECTION_LOCK_FILE: &str = "saved-cv-inspection.lock";
pub(crate) const INSPECTION_SNAPSHOT_FILE: &str = "saved-cv-inspection.json";
pub(crate) const INSPECTION_SNAPSHOT_WITNESS_FILE: &str = "saved-cv-inspection-admission";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum AdmissionIntent {
    Start {},
    Retry { expected_predecessor: Id },
}

impl AdmissionIntent {
    pub fn predecessor(&self) -> Option<&Id> {
        match self {
            Self::Start {} => None,
            Self::Retry {
                expected_predecessor,
            } => Some(expected_predecessor),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdmissionRequest {
    pub operation_id: Id,
    pub binding: SavedBinding,
    pub intent: AdmissionIntent,
}

impl AdmissionRequest {
    pub fn valid(&self) -> bool {
        valid_id(&self.operation_id)
            && self.binding.valid()
            && self.intent.predecessor().is_none_or(|id| valid_id(id))
    }
}

/// Native profile custody supplies exact, surviving inspection history independently of the
/// inspection snapshot and its witness. Missing or unverified history is Unavailable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdmissionHistory {
    VerifiedUnusedStore,
    VerifiedUnusedBinding,
    Established,
    Unavailable,
}

/// The profile owner retains this exact local lock identity with the reservation.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AdmissionLockWitness {
    pub file: crate::store_file::Witness,
    pub nonce: Uuid,
}

/// The profile owner retains this exact identity before the inspection store may publish.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AdmissionReservation {
    pub request: AdmissionRequest,
    pub attempt_id: Id,
    pub requested_configuration: Hash,
    pub store_witness: Uuid,
    pub first_snapshot: bool,
    pub lock: AdmissionLockWitness,
}

/// Exact provider reservation proof for passive recovery and the separate Continue action.
/// Only an explicitly continuable readback authorizes offering Continue.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdmissionContinuation {
    pub request: AdmissionRequest,
    pub attempt_id: Id,
    pub requested_configuration: Hash,
    /// Commits to the exact native reservation, including its store and lock witnesses.
    pub reservation_digest: Hash,
}

impl AdmissionReservation {
    pub fn continuation(&self) -> Result<AdmissionContinuation, serde_json::Error> {
        Ok(AdmissionContinuation {
            request: self.request.clone(),
            attempt_id: self.attempt_id.clone(),
            requested_configuration: self.requested_configuration.clone(),
            reservation_digest: sha256(&serde_json::to_vec(self)?),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReservationResult {
    /// This call definitely made no reservation.
    Refused,
    /// The exact submitted reservation is durable and has never been cleared for publication.
    Confirmed,
    /// The reservation may be durable. Neither fresh admission nor publication is authorized.
    Uncertain,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReservationPhase {
    Unpublished,
    /// Local witness publication is allowed. No snapshot publication has been claimed.
    PublicationFenced,
    /// Snapshot publication may have occurred. Loss of local state grants no replay authority.
    SnapshotPublicationClaimed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReservedAdmission {
    pub reservation: AdmissionReservation,
    pub phase: ReservationPhase,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdmissionCustody {
    pub store: Option<AdmissionStoreCustody>,
    pub operation: Option<ReservedAdmission>,
    pub latest_for_binding: Option<ReservedAdmission>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdmissionStoreCustody {
    pub lock: AdmissionLockWitness,
    pub snapshot_witness: Uuid,
}

/// Supplied by initialized native profile persistence, independently of local inspection files.
/// Resolve the saved binding and release its source guards before entering inspection. Reservation
/// and fencing run under the bound inspection lock, commit before acknowledging, and release the
/// provider transaction before returning without calling back into inspection.
pub trait AdmissionProvenance: Send + Sync {
    /// Read the exact binding and profile provenance without writing. An unused binding in
    /// an established store authorizes first use only with that store's snapshot present.
    /// A possibly committed reservation consumes first use even before local publication.
    fn history(&self, binding: &SavedBinding) -> AdmissionHistory;

    /// One passive read of initialized custody. The operation lookup is profile-wide. The
    /// latest reservation for the binding includes fenced rows, even if local publication
    /// failed. Return None if any requested proof is unavailable. An empty operation field
    /// positively proves profile-wide reservation absence for the requested ID.
    fn custody(&self, binding: &SavedBinding, operation: Option<&str>) -> Option<AdmissionCustody>;

    /// Atomically bind every fresh Start or Retry to the exact operation, configuration,
    /// attempt, store and lock. Refuse profile-wide reuse, changed binding or lock, or an
    /// overlapping unpublished reservation for this binding. First use requires positive
    /// unused history. A Retry retains the exact predecessor revalidated by inspection.
    fn reserve(&self, reservation: &AdmissionReservation) -> ReservationResult;

    /// Atomically fence the exact unpublished reservation before allowing the local witness
    /// write. Return true only to the caller that acquired this permission. From here on
    /// neither Continue nor replay may try to reconstruct a missing snapshot.
    fn fence_publication(&self, reservation: &AdmissionReservation) -> bool;

    /// Once the local witness is synced and verified under the same lock, atomically advance
    /// the exact fenced reservation to SnapshotPublicationClaimed. Only the caller that
    /// acquires this permission may install the snapshot. An uncertain reply holds publication.
    fn claim_snapshot_publication(&self, reservation: &AdmissionReservation) -> bool;
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum AdmissionCheck {
    SavedBinding {
        binding: SavedBinding,
    },
    OriginalOperation {
        request: AdmissionRequest,
    },
    /// Keep a previously verified reservation fixed across subsequent readbacks.
    OriginalReservation {
        reservation: AdmissionContinuation,
    },
    /// A separate passive lookup after refusal or exact absence. Use the submitted intent
    /// to select the original Start or the actual direct child of the Retry predecessor.
    /// A still-current eligible predecessor has its own readback when no child exists.
    AdmissionWinner {
        request: AdmissionRequest,
    },
}

impl AdmissionCheck {
    pub fn binding(&self) -> &SavedBinding {
        match self {
            Self::SavedBinding { binding } => binding,
            Self::OriginalOperation { request } | Self::AdmissionWinner { request } => {
                &request.binding
            }
            Self::OriginalReservation { reservation } => &reservation.request.binding,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnresolvedReason {
    BindingUnconfirmed,
    InspectionStateUnreadable,
    AdmissionAmbiguous,
    OperationUnobserved,
    ChangedIntent,
    AttemptAlreadyExists,
    CleanupUnconfirmed,
    RetryUnavailable,
    PredecessorUnconfirmed,
    AttemptFenced,
    EvidenceUnconfirmed,
    ConfigurationUnavailable,
    RevisionChanged,
    ReviewIncomplete,
    DecisionPending,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Admitted,
    Rendering,
    TextCompared,
    PagesReady,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cleanup {
    Unknown,
    Exited,
    Contained,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    RenderFailed,
    TimedOut,
    Interrupted,
    CustodyUnconfirmed,
    EvidenceUnavailable,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AttemptStatus {
    Open {},
    Finished {},
    Ended { reason: EndReason, cleanup: Cleanup },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextEvidence {
    pub attempt_id: Id,
    pub input_digest: Hash,
    pub output_digest: Hash,
    pub ordered_text_digest: Hash,
    pub comparison_digest: Hash,
    pub matches: bool,
}

impl TextEvidence {
    pub fn valid_for(&self, attempt: &str, input: &str) -> bool {
        self.attempt_id == attempt
            && self.input_digest == input
            && valid_hash(&self.output_digest)
            && valid_hash(&self.ordered_text_digest)
            && valid_hash(&self.comparison_digest)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EvidenceKey {
    pub attempt_id: Id,
    pub output_digest: Hash,
    pub page_set_digest: Hash,
    pub comparison_digest: Hash,
    pub coverage_digest: Hash,
}

impl EvidenceKey {
    pub fn valid(&self) -> bool {
        valid_id(&self.attempt_id)
            && [
                &self.output_digest,
                &self.page_set_digest,
                &self.comparison_digest,
                &self.coverage_digest,
            ]
            .into_iter()
            .all(|hash| valid_hash(hash))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageKey {
    pub ordinal: u32,
    pub image_digest: Hash,
    pub text_digest: Hash,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageEvidence {
    pub key: PageKey,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComponentIdentity {
    pub name: String,
    pub version: String,
    pub artifact_digest: Hash,
}

impl ComponentIdentity {
    fn valid(&self) -> bool {
        display_text(&self.name, 160)
            && display_text(&self.version, 160)
            && valid_hash(&self.artifact_digest)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FontRole {
    Regular,
    Bold,
    Fallback,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EffectiveFont {
    pub face: ComponentIdentity,
    pub face_index: u32,
    pub role: FontRole,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenderIdentity {
    pub configuration_digest: Hash,
    pub renderer: ComponentIdentity,
    pub decoder: ComponentIdentity,
    pub decoder_library: ComponentIdentity,
    pub effective_fonts: Vec<EffectiveFont>,
    pub output_format: OutputFormat,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    Pdf,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageSet {
    pub key: EvidenceKey,
    pub render: RenderIdentity,
    pub pages: Vec<PageEvidence>,
    pub text_matches: bool,
    pub coverage_complete: bool,
}

impl PageSet {
    pub const MAX_PAGES: usize = 128;

    pub fn valid(&self) -> bool {
        self.key.valid()
            && valid_hash(&self.render.configuration_digest)
            && self.render.renderer.valid()
            && self.render.decoder.valid()
            && self.render.decoder_library.valid()
            && (1..=64).contains(&self.render.effective_fonts.len())
            && self
                .render
                .effective_fonts
                .iter()
                .all(|font| font.face.valid())
            && [FontRole::Regular, FontRole::Bold].into_iter().all(|role| {
                self.render
                    .effective_fonts
                    .iter()
                    .any(|font| font.role == role)
            })
            && (1..=Self::MAX_PAGES).contains(&self.pages.len())
            && self.pages.iter().enumerate().all(|(index, page)| {
                page.key.ordinal as usize == index + 1
                    && (1..=32768).contains(&page.width)
                    && (1..=32768).contains(&page.height)
                    && valid_hash(&page.key.image_digest)
                    && valid_hash(&page.key.text_digest)
            })
    }

    pub fn contains(&self, page: &PageKey) -> bool {
        page.ordinal
            .checked_sub(1)
            .and_then(|i| self.pages.get(i as usize))
            .is_some_and(|item| &item.key == page)
    }

    pub fn has_all_checks(&self, checks: &[PageCheck]) -> bool {
        let completed: HashSet<_> = checks
            .iter()
            .filter(|check| check.state == CheckState::Completed)
            .map(|check| (&check.page, check.kind))
            .collect();
        self.pages.iter().all(|page| {
            CheckKind::required(page.key.ordinal, self.pages.len())
                .all(|kind| completed.contains(&(&page.key, kind)))
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResumePosition {
    pub evidence: EvidenceKey,
    pub page: PageKey,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PositionOrder {
    /// The admission operation that owns this attempt.
    pub operation_id: Id,
    /// Assigned by the native store before publication.
    pub revision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visit_id: Option<Id>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PositionVisit {
    pub id: Id,
    /// An earlier local visit known when this navigation started.
    pub predecessor_id: Option<Id>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "outcome",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PositionReservation {
    Reserved {
        position: Box<ResumePosition>,
        order: PositionOrder,
        /// The last issued order when an exact disposition let this visit pass it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        retired_predecessor: Option<PositionOrder>,
    },
    Refused {
        reason: UnresolvedReason,
    },
    Unconfirmed {
        reason: UnresolvedReason,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "outcome",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PositionWrite {
    Saved {
        position: Box<ResumePosition>,
        order: PositionOrder,
    },
    Refused {
        reason: UnresolvedReason,
    },
    Unconfirmed {
        reason: UnresolvedReason,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckKind {
    Readability,
    Clipping,
    Overlap,
    Glyphs,
    BlankPage,
    FrameAndMargins,
    HeadingAdjacency,
    Continuity,
    ContinuityFromPrevious,
    ContinuityToNext,
    ApprovedContent,
}

impl CheckKind {
    pub fn required(ordinal: u32, count: usize) -> impl Iterator<Item = Self> {
        use CheckKind::*;
        [
            Readability,
            Clipping,
            Overlap,
            Glyphs,
            BlankPage,
            FrameAndMargins,
            HeadingAdjacency,
            Continuity,
            ApprovedContent,
            ContinuityFromPrevious,
            ContinuityToNext,
        ]
        .into_iter()
        .filter(move |kind| match kind {
            ContinuityFromPrevious => ordinal > 1,
            ContinuityToNext => (ordinal as usize) < count,
            _ => true,
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Completed,
    Problem,
    Unverified,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageCheck {
    pub page: PageKey,
    pub kind: CheckKind,
    pub state: CheckState,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FindingLocation {
    Page { page: PageKey },
    Section { section: String },
    Unverified {},
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Finding {
    pub id: Id,
    pub check_name: String,
    pub state: CheckState,
    pub reason: String,
    pub location: FindingLocation,
    pub recovery: String,
    pub expected_passages: Vec<String>,
}

impl Finding {
    pub fn valid_for(&self, set: &PageSet) -> bool {
        valid_id(&self.id)
            && display_text(&self.check_name, 160)
            && display_text(&self.reason, 2048)
            && display_text(&self.recovery, 2048)
            && self.expected_passages.len() <= 64
            && self
                .expected_passages
                .iter()
                .all(|text| !text.trim().is_empty() && text.len() <= 8192)
            && match &self.location {
                FindingLocation::Page { page } => set.contains(page),
                FindingLocation::Section { section } => display_text(section, 160),
                FindingLocation::Unverified {} => true,
            }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Disposition {
    Reviewed {},
    Incomplete { finding: Finding },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DecisionRequest {
    pub operation_id: Id,
    pub binding: SavedBinding,
    pub evidence: EvidenceKey,
    pub settlement_revision: u32,
    pub disposition: Disposition,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reviewer {
    pub name: String,
    pub time: String,
}

impl Reviewer {
    pub fn valid(&self) -> bool {
        display_text(&self.name, 256)
            && self.time.len() <= 64
            && OffsetDateTime::parse(&self.time, &Rfc3339).is_ok()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Decision {
    pub request: DecisionRequest,
    pub page_count: u32,
    pub reviewer: Reviewer,
    pub checks: Vec<PageCheck>,
    pub findings: Vec<Finding>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "outcome",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum DecisionReadback {
    Pending {
        request: DecisionRequest,
    },
    Committed {
        decision: Box<Decision>,
    },
    Refused {
        request: DecisionRequest,
        reason: UnresolvedReason,
    },
    Unconfirmed {
        reason: UnresolvedReason,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttemptReadback {
    pub request: AdmissionRequest,
    pub attempt_id: Id,
    pub requested_configuration: Hash,
    pub configuration_current: bool,
    /// Present when replay or admission has verified the submitted reservation proof.
    #[serde(deserialize_with = "required_option")]
    pub reservation_digest: Option<Hash>,
    pub stage: Stage,
    pub status: AttemptStatus,
    pub retry_eligible: bool,
    #[serde(deserialize_with = "required_option")]
    pub text_evidence: Option<TextEvidence>,
    pub text_evidence_current: bool,
    #[serde(deserialize_with = "required_option")]
    pub pages: Option<PageSet>,
    #[serde(deserialize_with = "required_option")]
    pub position: Option<ResumePosition>,
    /// Durable visit ordering, independent of the settlement revision.
    #[serde(default)]
    pub position_revision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_visit_id: Option<Id>,
    pub checks: Vec<PageCheck>,
    pub findings: Vec<Finding>,
    pub settlement_revision: u32,
    pub evidence_current: bool,
    #[serde(deserialize_with = "required_option")]
    pub decision: Option<Box<Decision>>,
    #[serde(deserialize_with = "required_option")]
    pub pending_decision: Option<DecisionRequest>,
    #[serde(deserialize_with = "required_option")]
    pub decision_recovery: Option<DecisionReadback>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "outcome",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum AdmissionReadback {
    Uninspected,
    OperationAbsent {
        request: Box<AdmissionRequest>,
    },
    StartReserved {
        continuation: Box<AdmissionContinuation>,
    },
    RetryReserved {
        continuation: Box<AdmissionContinuation>,
    },
    ReservationHeld {
        reservation: Box<AdmissionContinuation>,
        publication_fenced: bool,
        reason: UnresolvedReason,
    },
    RetryPredecessorEligible {
        request: Box<AdmissionRequest>,
        attempt: Box<AttemptReadback>,
    },
    Confirmed {
        attempt: Box<AttemptReadback>,
    },
    Unconfirmed {
        reason: UnresolvedReason,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "outcome",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum AdmissionResult {
    Admitted {
        attempt: Box<AttemptReadback>,
    },
    Replay {
        attempt: Box<AttemptReadback>,
    },
    Existing {
        attempt: Box<AttemptReadback>,
    },
    Superseded {
        attempt: Box<AttemptReadback>,
    },
    Refused {
        reason: UnresolvedReason,
    },
    Unconfirmed {
        request: Box<AdmissionRequest>,
        reason: UnresolvedReason,
    },
}
