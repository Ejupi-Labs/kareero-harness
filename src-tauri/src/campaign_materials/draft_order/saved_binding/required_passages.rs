//! Reconstruct the words for an explicit, workspace-owned passage confirmation.
//! Only the structural commitments and positions enter the inspection ledger.
use super::{ComparedParagraph, OriginalObservation, Reason};
use crate::saved_cv_inspection::{
    contract::{PassageCommitment, ReviewKey, Reviewer, VerifiedSavedVersion, sha256, valid_hash},
    native_custody::{PassageClaim, PassageConfirmation, PassagePositions},
    plain_content::{self, Provenance, RetainedReview, Style},
    role_evidence::{ApprovedSpan, Role, RoleAuthority, RoleEvidence, RoleMapping},
};
use serde::Serialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

#[cfg(test)]
#[path = "required_passages/tests.rs"]
mod tests;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct InspectionPassageEvidence {
    pub(crate) claim: PassageClaim,
    /// Untagged saved binding digest used by the ordered page comparison.
    pub(crate) page_binding_digest: String,
    pub(crate) generation: Uuid,
    pub(crate) operation: Uuid,
    pub(crate) revision: u32,
    pub(crate) confirmed_at_ms: i64,
    pub(crate) roles: RoleEvidence,
}

impl InspectionPassageEvidence {
    pub(crate) fn commitment(&self) -> Result<PassageCommitment, Reason> {
        PassageCommitment::new(
            self.operation,
            self.revision,
            digest(&("inspection-passage-commitment-v1", self))?,
        )
        .ok_or(Reason::Evidence)
    }
}

pub(crate) struct MatchedPassages {
    review: ReviewKey,
    page_binding_digest: String,
    pub(crate) claim: PassageClaim,
    pub(crate) paragraphs: Vec<ComparedParagraph>,
}

fn digest(value: &impl Serialize) -> Result<String, Reason> {
    serde_json::to_vec(value)
        .map(|encoded| sha256(&encoded))
        .map_err(|_| Reason::Evidence)
}

impl OriginalObservation {
    pub(crate) fn required_passages(
        &self,
        owner_digest: String,
    ) -> Result<MatchedPassages, Reason> {
        let content = self.saved.content.as_ref().ok_or(Reason::Evidence)?;
        MatchedPassages::compare(
            self.version(),
            &content.bytes,
            &content.review,
            owner_digest,
        )
    }
}

const CLAIM_BINDING_DOMAIN: &str = "required-passages-binding-v1";

impl MatchedPassages {
    pub(crate) fn binds_saved(&self, saved: &VerifiedSavedVersion) -> bool {
        let binding = saved.binding();
        self.claim.file_version_id == binding.file_version_id
            && digest(&(CLAIM_BINDING_DOMAIN, binding))
                .is_ok_and(|value| value == self.claim.binding_digest)
            && digest(binding).is_ok_and(|value| value == self.page_binding_digest)
    }

    fn compare(
        saved: &VerifiedSavedVersion,
        bytes: &[u8],
        review: &RetainedReview,
        owner_digest: String,
    ) -> Result<Self, Reason> {
        if !valid_hash(&owner_digest) {
            return Err(Reason::Workspace);
        }
        let decoded = plain_content::compare(saved, bytes, review).map_err(|_| Reason::Evidence)?;
        let paragraphs: Vec<_> = decoded
            .into_iter()
            .zip(review.paragraphs())
            .map(|(actual, (source, expected))| ComparedParagraph {
                style: actual.style,
                equivalent: actual.text != expected.text,
                text: actual.text,
                source: source.clone(),
            })
            .collect();
        if !paragraphs.iter().any(eligible) {
            return Err(Reason::Evidence);
        }
        // Group boundaries matter even when the words and source IDs are identical.
        let groups: Vec<_> = review
            .groups
            .iter()
            .map(|group| {
                let expected: Vec<_> = group
                    .paragraphs
                    .iter()
                    .map(|p| (p.style, &p.text))
                    .collect();
                (&group.provenance, expected)
            })
            .collect();
        let claim = PassageClaim {
            file_version_id: saved.binding().file_version_id.clone(),
            binding_digest: digest(&(CLAIM_BINDING_DOMAIN, saved.binding()))?,
            comparison_digest: digest(&(
                "required-passages-content-v1",
                &review.key,
                groups,
                &paragraphs,
            ))?,
            owner_digest,
        };
        Ok(Self {
            review: review.key.clone(),
            page_binding_digest: digest(saved.binding())?,
            claim,
            paragraphs,
        })
    }

    pub(crate) fn current_inspection_evidence(
        &self,
        generation: Uuid,
        operation: Option<Uuid>,
        confirmation: Option<&PassageConfirmation>,
    ) -> Result<Option<InspectionPassageEvidence>, Reason> {
        if operation.is_some() {
            return Ok(None);
        }
        confirmation
            .map(|latest| {
                self.inspection_evidence(
                    &self.review,
                    generation,
                    &self.claim,
                    latest,
                    latest.operation,
                )
            })
            .transpose()
    }

    pub(crate) fn inspection_evidence(
        &self,
        review: &ReviewKey,
        generation: Uuid,
        claim: &PassageClaim,
        latest: &PassageConfirmation,
        expected_operation: Uuid,
    ) -> Result<InspectionPassageEvidence, Reason> {
        if review != &self.review
            || claim != &self.claim
            || generation.get_version_num() != 4
            || latest.operation.get_version_num() != 4
            || latest.operation != expected_operation
            || latest.revision == 0
            || latest.confirmed_at_ms <= 0
            || !self.accepts(&latest.positions)
        {
            return Err(Reason::Evidence);
        }
        let timestamp = i128::from(latest.confirmed_at_ms) * 1_000_000;
        let time = OffsetDateTime::from_unix_timestamp_nanos(timestamp)
            .map_err(|_| Reason::Evidence)?
            .format(&Rfc3339)
            .map_err(|_| Reason::Evidence)?;
        let map = |role, ordinal| {
            let from = usize::from(ordinal) - 1;
            RoleMapping {
                role,
                span: ApprovedSpan::Occurrences(from..from + 1),
            }
        };
        let positions = &latest.positions;
        let mut roles = vec![map(Role::ApprovedName, positions.name)];
        roles.extend(
            positions
                .contact
                .iter()
                .map(|&ordinal| map(Role::ApprovedContact, ordinal)),
        );
        roles.extend(positions.essential.iter().map(|&ordinal| {
            map(
                Role::EssentialSection(format!("saved-passage-{ordinal}")),
                ordinal,
            )
        }));
        Ok(InspectionPassageEvidence {
            claim: claim.clone(),
            page_binding_digest: self.page_binding_digest.clone(),
            generation,
            operation: latest.operation,
            revision: latest.revision,
            confirmed_at_ms: latest.confirmed_at_ms,
            roles: RoleEvidence {
                review: review.clone(),
                authority: RoleAuthority::ExplicitConfirmation(Reviewer {
                    name: claim.owner_digest.clone(),
                    time,
                }),
                roles,
            },
        })
    }

    pub(crate) fn accepts(&self, positions: &PassagePositions) -> bool {
        positions.valid()
            && std::iter::once(&positions.name)
                .chain(&positions.contact)
                .chain(&positions.essential)
                .all(|position| {
                    usize::from(*position)
                        .checked_sub(1)
                        .and_then(|index| self.paragraphs.get(index))
                        .is_some_and(eligible)
                })
    }
}

/// A line which the person can mark: their own words in the body, and their
/// contact details, whose name stands in the title style.
fn eligible(passage: &ComparedParagraph) -> bool {
    let markable = match passage.source {
        Provenance::Fact { .. } | Provenance::Narrative { .. } => passage.style == Style::Body,
        Provenance::ContactDetails => true,
        Provenance::Opportunity => false,
    };
    markable && !passage.text.trim().is_empty()
}
