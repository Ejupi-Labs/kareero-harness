//! Shared passive lookup for the confirmed saved CV and scoped History entries.
use super::section_membership::SectionMembership;
use super::*;
use crate::{
    campaign::{
        HistoricalAdoption, HistoricalAdoptionError,
        matching::historical_file::{self as campaign_file, CampaignAssessment, SavedCampaign},
        read_historical_adoption,
    },
    career_documents::{DocumentStore, GeneratedFileBinding, StoredDocument},
    profile_facts::ProfileFact,
    saved_cv_inspection::{
        contract::{
            OfficialObservation, Opportunity, OpportunityContext, ReviewKey, VerifiedSavedVersion,
        },
        plain_content::{Paragraph, Provenance, RetainedReview, ReviewGroup, Style},
        saved_file::{
            DraftFileReceipt, DraftRevision, FileClaim, GeneratedCv, SavedDraftEvidence,
            SavedFileEntry, SavedFileUnconfirmed, resolve_saved_draft_file,
        },
    },
};

#[derive(Clone, Copy)]
pub(crate) enum SavedCvEntry<'a> {
    Receipt(&'a ExportReceipt),
    History {
        anchor: &'a HistoryAnchor,
        document: &'a StoredDocument,
    },
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum HistoricalFileError {
    EntryMismatch,
    MaterialUnavailable,
    ClaimUnobserved,
    DocumentUnavailable,
    FileMismatch,
    Adoption(HistoricalAdoptionError),
    CampaignUnavailable,
    Binding(SavedFileUnconfirmed),
}

/// Direct Campaign selection has an assessment and frozen official source, not a
/// separate adoption request. Keep that proof distinct from a Panta adoption.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum HistoricalSelection {
    Campaign(CampaignAssessment),
    Panta(HistoricalAdoption),
}

pub(crate) struct HistoricalSavedCv {
    pub version: VerifiedSavedVersion,
    pub adoption: HistoricalSelection,
    pub(super) token: String,
    pub(super) content: Option<SavedContent>,
}

#[derive(Eq, PartialEq)]
pub(super) struct SavedContent {
    pub(super) bytes: Vec<u8>,
    pub(super) review: RetainedReview,
}

#[derive(Eq, PartialEq)]
pub(super) struct ClaimedDraft {
    pub(super) input: ExportInput,
    ancestry: Ancestry,
    pub(super) material: Stored,
}

pub(crate) fn read_historical_saved_cv(
    root: &Path,
    entry: SavedCvEntry<'_>,
) -> std::result::Result<HistoricalSavedCv, HistoricalFileError> {
    read_saved_cv(root, entry, false)
}

pub(super) fn read_saved_cv(
    root: &Path,
    entry: SavedCvEntry<'_>,
    include_content: bool,
) -> std::result::Result<HistoricalSavedCv, HistoricalFileError> {
    read_saved_cv_with_claim(root, entry, include_content).map(|(saved, _)| saved)
}

/// The ordinary original proof retains the same Materials claim that the
/// generated-document and historical-selection checks used.
pub(super) fn read_saved_cv_with_claim(
    root: &Path,
    entry: SavedCvEntry<'_>,
    include_content: bool,
) -> std::result::Result<(HistoricalSavedCv, ClaimedDraft), HistoricalFileError> {
    use HistoricalFileError::*;

    let (review, document) = match entry {
        SavedCvEntry::Receipt(receipt) => {
            if !matches!(&receipt.origin, FileOrigin::Generated { review } if review == &receipt.revision)
            {
                return Err(EntryMismatch);
            }
            (&receipt.revision, &receipt.document)
        }
        SavedCvEntry::History { anchor, document } => {
            if !valid_id(anchor.goal_id) {
                return Err(EntryMismatch);
            }
            (&anchor.review, document)
        }
    };
    validate_operation(review).map_err(|_| EntryMismatch)?;
    let claimed = read(root, |db| {
        let draft = match entry {
            SavedCvEntry::Receipt(receipt) => {
                RetainedDraft::exact(db, &receipt.binding.scope, receipt.binding.draft_id)?
            }
            SavedCvEntry::History { anchor, .. } => {
                draft_for_history(db, anchor)?.ok_or(Error::ReviewUnavailable)?
            }
        };
        claimed_draft(db, &draft, review)
    })
    .map_err(|_| MaterialUnavailable)?
    .ok_or(MaterialUnavailable)?
    .ok_or(ClaimUnobserved)?;

    let key = review_key(review);
    let (actual, retained_bytes) = DocumentStore::new(root)
        .read_saved_campaign_cv(GeneratedFileBinding {
            operation: &key.operation_id,
            review_digest: &key.review_digest,
            token: &claimed.material.token,
            filename: super::super::filename(&Kind::Cv),
            content_digest: &claimed.material.digest,
            bytes: &claimed.material.bytes,
        })
        .map_err(|_| DocumentUnavailable)?;
    if &actual != document || retained_bytes != claimed.material.bytes {
        return Err(FileMismatch);
    }
    let scope = &claimed.input.scope;
    let selection = &scope.context.selection;
    let publication = &scope.publication;
    let (context, adoption) = match (scope.context.campaign_id, scope.context.panta_context_id) {
        (Some(campaign_id), None) => {
            let proof = campaign_file::read(
                root,
                SavedCampaign {
                    campaign_id,
                    assessment_id: scope.context.assessment_id,
                    selection,
                    publication,
                    eligibility: &claimed.material.draft.eligibility,
                    source: &claimed.material.draft.source,
                    facts: &claimed.ancestry.facts,
                },
            )
            .map_err(|_| CampaignUnavailable)?;
            (
                OpportunityContext::Campaign {
                    campaign_id: campaign_id.to_string(),
                },
                HistoricalSelection::Campaign(proof),
            )
        }
        (None, Some(context_id)) => {
            let proof = read_historical_adoption(
                root,
                context_id,
                scope.context.assessment_id,
                selection,
                publication,
                &claimed.material.draft.eligibility,
            )
            .map_err(Adoption)?;
            (
                OpportunityContext::Panta {
                    panta_context_id: context_id.to_string(),
                },
                HistoricalSelection::Panta(proof),
            )
        }
        _ => return Err(EntryMismatch),
    };
    let opportunity = Opportunity {
        goal_id: selection.goal_id.clone(),
        context,
        assessment_id: scope.context.assessment_id.to_string(),
        vacancy_id: selection.vacancy_id.clone(),
        posting_index: selection
            .posting_index
            .map(u32::try_from)
            .transpose()
            .map_err(|_| EntryMismatch)?,
        selection_revision: selection.revision.clone(),
        observation: OfficialObservation {
            authority: publication.identity.authority.clone(),
            tenant: publication.identity.tenant.clone(),
            posting_id: publication.identity.posting_id.clone(),
            verification_id: publication.verification_id.to_string(),
            response_sha256: publication.response_sha256.clone(),
            content_sha256: publication.content_sha256.clone(),
            text_sha256: publication.text_sha256.clone(),
        },
    };
    let receipt = DraftFileReceipt {
        opportunity,
        draft_id: claimed.input.draft_id.to_string(),
        revision: key.clone(),
        file: GeneratedCv {
            origin: key,
            version_id: actual.file_version_id,
            filename: actual.filename,
            byte_length: u64::from(actual.byte_length),
            digest: actual.content_digest,
        },
    };
    let entry = match entry {
        SavedCvEntry::Receipt(_) => SavedFileEntry::Receipt(&receipt),
        SavedCvEntry::History { .. } => SavedFileEntry::History {
            goal_id: &selection.goal_id,
            review: &receipt.revision,
            file: &receipt.file,
        },
    };
    let version = resolve_saved_draft_file(
        entry,
        SavedDraftEvidence {
            root: &claimed
                .ancestry
                .chain
                .first()
                .ok_or(MaterialUnavailable)?
                .review,
            revisions: &claimed.ancestry.chain,
            claim: FileClaim::Confirmed(&receipt),
            retained_opportunity: Some(&receipt.opportunity),
            review_content_digest: &claimed.material.digest,
            file: &receipt.file,
            file_bytes: &retained_bytes,
        },
    )
    .map_err(Binding)?;
    let content = include_content.then(|| SavedContent {
        bytes: retained_bytes,
        review: retained_review(claimed.material.draft.clone(), review),
    });
    Ok((
        HistoricalSavedCv {
            version,
            adoption,
            token: claimed.material.token.clone(),
            content,
        },
        claimed,
    ))
}

fn claimed_draft(
    db: &Connection,
    draft: &RetainedDraft,
    review: &Operation,
) -> Result<Option<ClaimedDraft>, Error> {
    let input = ExportInput {
        scope: draft.scope.clone(),
        draft_id: draft.id,
        revision: review.clone(),
    };
    let revision = draft.exact_revision(db, review)?;
    let material = ancestor_material(db, &revision)?;
    if !confirmed_file_claim(db, &input, &material)? {
        return Ok(None);
    }
    let ancestry = saved_ancestry(db, draft, revision, &material)?;
    Ok(Some(ClaimedDraft {
        input,
        ancestry,
        material,
    }))
}

#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn claimed_in_snapshot(
    db: &Connection,
    input: &ExportInput,
) -> Result<Option<ClaimedDraft>, Error> {
    let draft = RetainedDraft::exact(db, &input.scope, input.draft_id)?;
    claimed_draft(db, &draft, &input.revision)
}

fn retained_review(draft: super::super::Draft, review: &Operation) -> RetainedReview {
    let mut groups: Vec<ReviewGroup> = Vec::new();
    for paragraph in draft.paragraphs {
        let (provenance, style) = match paragraph.provenance {
            super::super::Provenance::Opportunity => (Provenance::Opportunity, Style::Title),
            super::super::Provenance::Fact { id, revision } => {
                (Provenance::Fact { id, revision }, Style::Body)
            }
            super::super::Provenance::Narrative {
                file_version_id,
                content_digest,
            } => (
                Provenance::Narrative {
                    file_version_id,
                    content_digest,
                },
                Style::Body,
            ),
        };
        let paragraph = Paragraph {
            style,
            text: paragraph.text,
        };
        if let Some(group) = groups
            .last_mut()
            .filter(|group| group.provenance == provenance)
        {
            group.paragraphs.push(paragraph);
        } else {
            groups.push(ReviewGroup {
                provenance,
                paragraphs: vec![paragraph],
            });
        }
    }
    RetainedReview {
        key: review_key(review),
        groups,
    }
}

fn review_key(review: &Operation) -> ReviewKey {
    ReviewKey {
        operation_id: review.operation_id.to_string(),
        review_digest: review.review_digest.clone(),
    }
}

#[derive(Eq, PartialEq)]
struct Ancestry {
    chain: Vec<DraftRevision>,
    /// The exported revision can deliberately omit a fact used for the assessment.
    facts: Vec<ProfileFact>,
}

fn saved_ancestry(
    db: &Connection,
    draft: &RetainedDraft,
    mut revision: Revision,
    exported: &Stored,
) -> Result<Ancestry, Error> {
    let root = draft
        .revision(db, draft.root)?
        .ok_or(Error::StoreUnavailable)?;
    let original = (revision.ordinal > 1)
        .then(|| ancestor_material(db, &root))
        .transpose()?;
    let original = original.as_ref().unwrap_or(exported);
    SectionMembership::verify_original(draft, &root, original)?;

    // Keep the original, exported material and a moving pair in this read snapshot.
    // Only compact links survive between steps, and no work is sized from an ordinal.
    let mut chain = Vec::new();
    let mut ancestor: Option<Stored> = None;
    loop {
        chain.push(ancestry_link(&revision));
        let Some(parent) = &revision.parent else {
            break;
        };
        let material = ancestor.as_ref().unwrap_or(exported);
        let membership = material.draft.section_membership.as_ref();
        if let Some(membership) = membership {
            membership.verify_revision(
                db,
                draft,
                &root.operation,
                &original.draft,
                &revision,
                material,
            )?;
        } else if let Some(wording) = &material.draft.authored_wording {
            check_authored_revision(db, draft, &revision, material, wording)?;
            verify_authored_contents(db, draft, &revision, material, wording, (&root, original))?;
        } else {
            SectionMembership::verify_unauthored_parent(
                db,
                draft,
                (&root.operation, &original.draft),
                &revision,
                material,
            )?;
        }

        let previous = draft.exact_revision(db, parent)?;
        let previous_material = (previous.ordinal > 1)
            .then(|| ancestor_material(db, &previous))
            .transpose()?;
        if let Some(membership) = membership {
            membership.verify_predecessor(
                db,
                draft,
                (&root.operation, &original.draft),
                (&revision, material),
                (&previous, previous_material.as_ref().unwrap_or(original)),
            )?;
        }
        let Some(previous_material) = previous_material else {
            chain.push(ancestry_link(&root));
            break;
        };
        revision = previous;
        ancestor = Some(previous_material);
    }
    chain.reverse();
    Ok(Ancestry {
        chain,
        facts: original.draft.facts.clone(),
    })
}

fn ancestor_material(db: &Connection, revision: &Revision) -> Result<Stored, Error> {
    super::super::lookup_review_row(db, &revision.operation)?.ok_or(Error::StoreUnavailable)
}

fn ancestry_link(revision: &Revision) -> DraftRevision {
    DraftRevision {
        review: review_key(&revision.operation),
        parent: revision.parent.as_ref().map(review_key),
        ordinal: revision.ordinal,
    }
}

#[cfg(all(test, unix))]
pub(in crate::campaign_materials) mod row_reads {
    use std::cell::Cell;

    #[derive(Clone, Copy, Debug, Default)]
    pub(crate) struct Counts {
        pub(crate) material: usize,
        pub(crate) revisions: usize,
    }

    thread_local! {
        static READS: Cell<Option<Counts>> = const { Cell::new(None) };
    }

    pub(crate) fn material() {
        READS.with(|reads| {
            if let Some(mut count) = reads.get() {
                count.material += 1;
                reads.set(Some(count));
            }
        });
    }

    pub(crate) fn revision() {
        READS.with(|reads| {
            if let Some(mut count) = reads.get() {
                count.revisions += 1;
                reads.set(Some(count));
            }
        });
    }

    pub(crate) fn measure<T>(read: impl FnOnce() -> T) -> (T, Counts) {
        READS.with(|reads| assert!(reads.replace(Some(Counts::default())).is_none()));
        let output = read();
        let counts = READS.with(|reads| reads.take().unwrap());
        (output, counts)
    }
}
