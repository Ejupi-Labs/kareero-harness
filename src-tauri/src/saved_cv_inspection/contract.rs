//! Exact saved-version and evidence identities shared by the inspection operations.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

// Both controlled targets must take the same physical inspection lock.
#[cfg(test)]
#[path = "contract/inspection_lock.rs"]
mod inspection_lock;
#[cfg(test)]
pub(crate) use inspection_lock::InspectionFileLock;

// The custody supplier and the reader-state tests share these admission identities.
#[cfg(any(test, all(target_os = "linux", feature = "cv-inspection-workspace")))]
#[path = "contract/operations.rs"]
mod operations;
#[cfg(any(test, all(target_os = "linux", feature = "cv-inspection-workspace")))]
pub use operations::*;

// Library reader-state tests use the Unix profile ordering gate. The standalone
// test target also loads these portable contracts on Windows.
#[cfg(any(
    all(test, unix),
    all(target_os = "linux", feature = "cv-inspection-workspace")
))]
#[path = "contract/reading.rs"]
mod reading;
#[cfg(any(
    all(test, unix),
    all(target_os = "linux", feature = "cv-inspection-workspace")
))]
pub use reading::*;

pub type Id = String;
pub type Hash = String;

pub fn required_option<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(deserializer)
}

pub fn sha256(bytes: &[u8]) -> Hash {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn valid_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 160
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

pub(crate) fn display_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewKey {
    pub operation_id: Id,
    pub review_digest: Hash,
}

impl ReviewKey {
    pub fn valid(&self) -> bool {
        valid_id(&self.operation_id) && valid_hash(&self.review_digest)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum OpportunityContext {
    Campaign { campaign_id: Id },
    Panta { panta_context_id: Id },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OfficialObservation {
    pub authority: String,
    pub tenant: String,
    pub posting_id: String,
    pub verification_id: Id,
    pub response_sha256: Hash,
    pub content_sha256: Hash,
    pub text_sha256: Hash,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Opportunity {
    pub goal_id: Id,
    pub context: OpportunityContext,
    pub assessment_id: Id,
    pub vacancy_id: Id,
    #[serde(deserialize_with = "required_option")]
    pub posting_index: Option<u32>,
    pub selection_revision: Hash,
    pub observation: OfficialObservation,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyProof {
    SavedUnderV1,
    GenericSaveUnderV2,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum SavedLineage {
    Legacy {
        proof: LegacyProof,
    },
    Draft {
        claim_id: Id,
        draft_id: Id,
        root: ReviewKey,
        revision_id: Id,
        #[serde(deserialize_with = "required_option")]
        parent_revision_id: Option<Id>,
        exported_review: ReviewKey,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileFormat {
    Docx,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileInterpretation {
    Document,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SavedBinding {
    pub opportunity: Opportunity,
    pub review: ReviewKey,
    pub generated_origin: ReviewKey,
    pub file_version_id: Id,
    pub filename: String,
    pub format: FileFormat,
    pub interpretation: FileInterpretation,
    pub byte_length: u64,
    pub content_digest: Hash,
    pub lineage: SavedLineage,
}

impl SavedBinding {
    pub fn valid(&self) -> bool {
        let scope = &self.opportunity;
        let observation = &scope.observation;
        let context_id = match &scope.context {
            OpportunityContext::Campaign { campaign_id } => campaign_id,
            OpportunityContext::Panta { panta_context_id } => panta_context_id,
        };
        [
            context_id,
            &scope.goal_id,
            &scope.assessment_id,
            &scope.vacancy_id,
            &observation.verification_id,
            &self.file_version_id,
        ]
        .into_iter()
        .all(|id| valid_id(id))
            && [
                &scope.selection_revision,
                &observation.response_sha256,
                &observation.content_sha256,
                &observation.text_sha256,
                &self.content_digest,
            ]
            .into_iter()
            .all(|hash| valid_hash(hash))
            && [
                &observation.authority,
                &observation.tenant,
                &observation.posting_id,
            ]
            .into_iter()
            .all(|text| display_text(text, 256))
            && self.review.valid()
            && self.generated_origin == self.review
            && display_text(&self.filename, 255)
            && !self.filename.contains(['/', '\\'])
            && self.filename.to_ascii_lowercase().ends_with(".docx")
            && (1..=512 * 1024).contains(&self.byte_length)
            && match &self.lineage {
                SavedLineage::Legacy { .. } => true,
                SavedLineage::Draft {
                    claim_id,
                    draft_id,
                    root,
                    revision_id,
                    parent_revision_id,
                    exported_review,
                } => {
                    valid_id(claim_id)
                        && valid_id(draft_id)
                        && root.valid()
                        && valid_id(revision_id)
                        && parent_revision_id
                            .as_ref()
                            .is_none_or(|parent| valid_id(parent) && parent != revision_id)
                        && exported_review == &self.review
                }
            }
    }
}

/// Issued by the native custody seam after verifying typed scope, CV kind, origin and frozen
/// Save-time lineage. The byte comparison is independent of the metadata comparison.
#[derive(Clone, Debug)]
pub struct VerifiedSavedVersion(SavedBinding);

impl VerifiedSavedVersion {
    #[cfg(test)]
    pub fn from_custody(binding: SavedBinding, original: &[u8], retained: &[u8]) -> Option<Self> {
        Self::with_matching_content(binding, original, original == retained)
    }

    /// The material guard has independently rehashed the original review's retained DOCX.
    pub(super) fn from_guarded_review_digest(
        binding: SavedBinding,
        original: &[u8],
        review_content_digest: &str,
    ) -> Option<Self> {
        let matches_review = review_content_digest == binding.content_digest;
        Self::with_matching_content(binding, original, matches_review)
    }

    fn with_matching_content(
        binding: SavedBinding,
        original: &[u8],
        matches_review: bool,
    ) -> Option<Self> {
        (matches_review
            && binding.valid()
            && original.len() as u64 == binding.byte_length
            && sha256(original) == binding.content_digest)
            .then_some(Self(binding))
    }

    pub fn binding(&self) -> &SavedBinding {
        &self.0
    }
}
