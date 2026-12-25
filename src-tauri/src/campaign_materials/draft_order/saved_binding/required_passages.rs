//! Reconstruct the words for an explicit, workspace-owned passage confirmation.
//! Only the structural commitments and positions enter the inspection ledger.
use super::{ComparedParagraph, OriginalObservation, Reason};
use crate::saved_cv_inspection::{
    contract::{VerifiedSavedVersion, sha256, valid_hash},
    native_custody::{PassageClaim, PassagePositions},
    plain_content::{self, Provenance, RetainedReview, Style},
};
use serde::Serialize;

#[cfg(test)]
#[path = "required_passages/tests.rs"]
mod tests;

pub(crate) struct MatchedPassages {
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

impl MatchedPassages {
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
            binding_digest: digest(&("required-passages-binding-v1", saved.binding()))?,
            comparison_digest: digest(&(
                "required-passages-content-v1",
                &review.key,
                groups,
                &paragraphs,
            ))?,
            owner_digest,
        };
        Ok(Self { claim, paragraphs })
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

fn eligible(passage: &ComparedParagraph) -> bool {
    passage.style == Style::Body
        && matches!(
            passage.source,
            Provenance::Fact { .. } | Provenance::Narrative { .. }
        )
        && !passage.text.trim().is_empty()
}
