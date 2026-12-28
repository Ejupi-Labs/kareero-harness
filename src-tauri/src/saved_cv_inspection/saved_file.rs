//! Passive binding of a modern draft file to its exact historical review.
use super::contract::{
    FileFormat, FileInterpretation, Hash, Id, Opportunity, ReviewKey, SavedBinding, SavedLineage,
    VerifiedSavedVersion, valid_id,
};
use std::collections::HashSet;

/// A confirmed native Generated document for the requested CV review.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct GeneratedCv {
    pub origin: ReviewKey,
    pub version_id: Id,
    pub filename: String,
    pub byte_length: u64,
    pub digest: Hash,
}

/// Construct after checking the exact draft export, its marker and its confirmed DOCX.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DraftFileReceipt {
    pub opportunity: Opportunity,
    pub draft_id: Id,
    pub revision: ReviewKey,
    pub file: GeneratedCv,
}

#[derive(Clone, Copy)]
pub(crate) enum SavedFileEntry<'a> {
    Receipt(&'a DraftFileReceipt),
    History {
        goal_id: &'a str,
        review: &'a ReviewKey,
        file: &'a GeneratedCv,
    },
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct DraftRevision {
    pub review: ReviewKey,
    pub parent: Option<ReviewKey>,
    pub ordinal: u32,
}

#[derive(Clone, Copy)]
pub(crate) enum FileClaim<'a> {
    Confirmed(&'a DraftFileReceipt),
    // The production reader reaches this seam only after confirming the file.
    #[cfg(test)]
    Unobserved,
    #[cfg(test)]
    Unavailable,
}

/// Evidence from the existing native guards. The revision list runs from the declared root to the
/// exact saved revision, with each review checked against the same draft and frozen scope.
pub(crate) struct SavedDraftEvidence<'a> {
    pub root: &'a ReviewKey,
    pub revisions: &'a [DraftRevision],
    pub claim: FileClaim<'a>,
    /// Present after independently verifying the retained Selection and full publication and
    /// matching them to the frozen draft scope before projecting their inspection identity.
    pub retained_opportunity: Option<&'a Opportunity>,
    /// Digest independently recomputed by the reviewed-material guard.
    pub review_content_digest: &'a str,
    /// Exact native document membership read for this version, including its Generated origin.
    pub file: &'a GeneratedCv,
    pub file_bytes: &'a [u8],
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum SavedFileUnconfirmed {
    EntryMismatch,
    #[cfg(test)]
    ClaimUnobserved,
    #[cfg(test)]
    ClaimUnavailable,
    OpportunityUnavailable,
    OpportunityMismatch,
    LineageMismatch,
    FileMismatch,
}

pub(crate) fn resolve_saved_draft_file(
    entry: SavedFileEntry<'_>,
    evidence: SavedDraftEvidence<'_>,
) -> Result<VerifiedSavedVersion, SavedFileUnconfirmed> {
    use SavedFileUnconfirmed::*;

    #[cfg(not(test))]
    let FileClaim::Confirmed(claim) = evidence.claim;
    #[cfg(test)]
    let claim = match evidence.claim {
        FileClaim::Confirmed(claim) => claim,
        FileClaim::Unobserved => return Err(ClaimUnobserved),
        FileClaim::Unavailable => return Err(ClaimUnavailable),
    };
    let matches_entry = match entry {
        SavedFileEntry::Receipt(receipt) => receipt == claim,
        SavedFileEntry::History {
            goal_id,
            review,
            file,
        } => {
            goal_id == claim.opportunity.goal_id && review == &claim.revision && file == &claim.file
        }
    };
    if !matches_entry {
        return Err(EntryMismatch);
    }
    let Some((first, rest)) = evidence.revisions.split_first() else {
        return Err(LineageMismatch);
    };
    let last = rest.last().unwrap_or(first);
    if &first.review != evidence.root || last.review != claim.revision || !valid_id(&claim.draft_id)
    {
        return Err(LineageMismatch);
    }
    let mut previous: Option<&DraftRevision> = None;
    let mut operations = HashSet::new();
    for revision in evidence.revisions {
        if !revision.review.valid()
            || !operations.insert(&revision.review.operation_id)
            || revision.parent.as_ref() != previous.map(|node| &node.review)
            || previous.map_or(Some(1), |node| node.ordinal.checked_add(1))
                != Some(revision.ordinal)
        {
            return Err(LineageMismatch);
        }
        previous = Some(revision);
    }

    let file = evidence.file;
    if file != &claim.file || file.origin != claim.revision {
        return Err(FileMismatch);
    }
    let opportunity = evidence
        .retained_opportunity
        .ok_or(OpportunityUnavailable)?;
    if opportunity != &claim.opportunity {
        return Err(OpportunityMismatch);
    }
    let binding = SavedBinding {
        opportunity: opportunity.clone(),
        review: claim.revision.clone(),
        generated_origin: file.origin.clone(),
        file_version_id: file.version_id.clone(),
        filename: file.filename.clone(),
        format: FileFormat::Docx,
        interpretation: FileInterpretation::Document,
        byte_length: file.byte_length,
        content_digest: file.digest.clone(),
        lineage: SavedLineage::Draft {
            // The native claim is keyed by the exported material operation.
            claim_id: claim.revision.operation_id.clone(),
            draft_id: claim.draft_id.clone(),
            root: evidence.root.clone(),
            revision_id: last.review.operation_id.clone(),
            parent_revision_id: last.parent.as_ref().map(|key| key.operation_id.clone()),
            exported_review: claim.revision.clone(),
        },
    };
    VerifiedSavedVersion::from_guarded_review_digest(
        binding,
        evidence.file_bytes,
        evidence.review_content_digest,
    )
    .ok_or(FileMismatch)
}

#[cfg(test)]
mod tests {
    use super::super::contract::{OfficialObservation, OpportunityContext, sha256};
    use super::*;

    #[test]
    fn a_matching_saved_file_does_not_replace_an_unconfirmed_claim() {
        let bytes = b"retained document";
        let digest = sha256(bytes);
        let review = ReviewKey {
            operation_id: "saved-review".into(),
            review_digest: digest.clone(),
        };
        let revisions = [DraftRevision {
            review: review.clone(),
            parent: None,
            ordinal: 1,
        }];
        let receipt = DraftFileReceipt {
            opportunity: Opportunity {
                goal_id: "saved-goal".into(),
                context: OpportunityContext::Campaign {
                    campaign_id: "campaign".into(),
                },
                assessment_id: "assessment".into(),
                vacancy_id: "vacancy".into(),
                posting_index: Some(0),
                selection_revision: digest.clone(),
                observation: OfficialObservation {
                    authority: "greenhouse".into(),
                    tenant: "example".into(),
                    posting_id: "12".into(),
                    verification_id: "verification".into(),
                    response_sha256: digest.clone(),
                    content_sha256: digest.clone(),
                    text_sha256: digest.clone(),
                },
            },
            draft_id: "draft".into(),
            revision: review.clone(),
            file: GeneratedCv {
                origin: review.clone(),
                version_id: "saved-version".into(),
                filename: "CV variant.docx".into(),
                byte_length: bytes.len() as u64,
                digest: digest.clone(),
            },
        };
        let evidence = |claim| SavedDraftEvidence {
            root: &review,
            revisions: &revisions,
            claim,
            retained_opportunity: Some(&receipt.opportunity),
            review_content_digest: &digest,
            file: &receipt.file,
            file_bytes: bytes,
        };

        for entry in [
            SavedFileEntry::Receipt(&receipt),
            SavedFileEntry::History {
                goal_id: &receipt.opportunity.goal_id,
                review: &review,
                file: &receipt.file,
            },
        ] {
            assert!(
                resolve_saved_draft_file(entry, evidence(FileClaim::Confirmed(&receipt))).is_ok()
            );
            assert_eq!(
                resolve_saved_draft_file(entry, evidence(FileClaim::Unobserved)).unwrap_err(),
                SavedFileUnconfirmed::ClaimUnobserved
            );
            assert_eq!(
                resolve_saved_draft_file(entry, evidence(FileClaim::Unavailable)).unwrap_err(),
                SavedFileUnconfirmed::ClaimUnavailable
            );
        }
    }
}
