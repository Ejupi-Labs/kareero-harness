//! Exact admission identities shared with the native custody supplier.
use super::{Hash, Id, SavedBinding, valid_hash, valid_id};
use serde::{Deserialize, Serialize};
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
    #[cfg(test)]
    VerifiedUnusedBinding,
    #[cfg(test)]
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

/// Compact identity of the current native confirmation for one original.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "PassageCommitmentFields")]
pub struct PassageCommitment {
    operation: Uuid,
    revision: u32,
    evidence_digest: Hash,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PassageCommitmentFields {
    operation: Uuid,
    revision: u32,
    evidence_digest: Hash,
}

impl TryFrom<PassageCommitmentFields> for PassageCommitment {
    type Error = &'static str;

    fn try_from(fields: PassageCommitmentFields) -> Result<Self, Self::Error> {
        Self::new(fields.operation, fields.revision, fields.evidence_digest)
            .ok_or("invalid passage commitment")
    }
}

impl PassageCommitment {
    pub(crate) fn new(operation: Uuid, revision: u32, evidence_digest: Hash) -> Option<Self> {
        (operation.get_version_num() == 4
            && operation.get_variant() == uuid::Variant::RFC4122
            && revision > 0
            && valid_hash(&evidence_digest))
        .then_some(Self {
            operation,
            revision,
            evidence_digest,
        })
    }
}

fn present_commitment<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<PassageCommitment>, D::Error> {
    PassageCommitment::deserialize(deserializer).map(Some)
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
    #[serde(
        default,
        deserialize_with = "present_commitment",
        skip_serializing_if = "Option::is_none"
    )]
    pub passage_commitment: Option<PassageCommitment>,
}

#[cfg(any(test, all(target_os = "linux", feature = "cv-inspection-workspace")))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(test), allow(dead_code))]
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
    #[cfg(test)]
    fn reserve(&self, reservation: &AdmissionReservation) -> ReservationResult;

    /// Atomically fence the exact unpublished reservation before allowing the local witness
    /// write. Return true only to the caller that acquired this permission. From here on
    /// neither Continue nor replay may try to reconstruct a missing snapshot.
    #[cfg(test)]
    fn fence_publication(&self, reservation: &AdmissionReservation) -> bool;

    /// Once the local witness is synced and verified under the same lock, atomically advance
    /// the exact fenced reservation to SnapshotPublicationClaimed. Only the caller that
    /// acquires this permission may install the snapshot. An uncertain reply holds publication.
    #[cfg(test)]
    fn claim_snapshot_publication(&self, reservation: &AdmissionReservation) -> bool;
}
