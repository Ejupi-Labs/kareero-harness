use crate::contract::{OpportunityContext, ReviewKey, SavedLineage};
use crate::fault_controls::{binding, original_bytes};
use crate::saved_file::*;

struct Fixture {
    receipt: DraftFileReceipt,
    chain: [DraftRevision; 3],
}

impl Fixture {
    fn new() -> Self {
        let binding = binding();
        let root = ReviewKey {
            operation_id: "draft-root".into(),
            review_digest: "1".repeat(64),
        };
        let parent = ReviewKey {
            operation_id: "earlier-draft-edit".into(),
            review_digest: "2".repeat(64),
        };
        let mut opportunity = binding.opportunity;
        opportunity.context = OpportunityContext::Panta {
            panta_context_id: "retained-context".into(),
        };
        Self {
            chain: [
                DraftRevision {
                    review: root.clone(),
                    parent: None,
                    ordinal: 1,
                },
                DraftRevision {
                    review: parent.clone(),
                    parent: Some(root),
                    ordinal: 2,
                },
                DraftRevision {
                    review: binding.review.clone(),
                    parent: Some(parent),
                    ordinal: 3,
                },
            ],
            receipt: DraftFileReceipt {
                draft_id: "retained-draft".into(),
                opportunity,
                revision: binding.review.clone(),
                file: GeneratedCv {
                    origin: binding.review,
                    version_id: binding.file_version_id,
                    filename: binding.filename,
                    byte_length: original_bytes().len() as u64,
                    digest: binding.content_digest,
                },
            },
        }
    }

    fn evidence(&self) -> SavedDraftEvidence<'_> {
        SavedDraftEvidence {
            root: &self.chain[0].review,
            revisions: &self.chain,
            claim: FileClaim::Confirmed(&self.receipt),
            retained_opportunity: Some(&self.receipt.opportunity),
            review_content_digest: &self.receipt.file.digest,
            file: &self.receipt.file,
            file_bytes: original_bytes(),
        }
    }

    fn entries(&self) -> [SavedFileEntry<'_>; 2] {
        [
            SavedFileEntry::Receipt(&self.receipt),
            SavedFileEntry::History {
                goal_id: &self.receipt.opportunity.goal_id,
                review: &self.receipt.revision,
                file: &self.receipt.file,
            },
        ]
    }
}

#[test]
fn receipt_and_history_resolve_the_same_complete_saved_draft_chain() {
    let fixture = Fixture::new();
    let [receipt, history] = fixture
        .entries()
        .map(|entry| resolve_saved_draft_file(entry, fixture.evidence()).unwrap());
    assert_eq!(receipt.binding(), history.binding());
    assert_eq!(receipt.binding().review, fixture.chain[2].review);
    assert_eq!(
        receipt.binding().file_version_id,
        fixture.receipt.file.version_id
    );
    assert_eq!(
        receipt.binding().lineage,
        SavedLineage::Draft {
            claim_id: fixture.receipt.revision.operation_id.clone(),
            draft_id: fixture.receipt.draft_id.clone(),
            revision_id: fixture.chain[2].review.operation_id.clone(),
            exported_review: fixture.chain[2].review.clone(),
            root: fixture.chain[0].review.clone(),
            parent_revision_id: Some(fixture.chain[1].review.operation_id.clone()),
        }
    );
}

#[test]
fn equal_bytes_cannot_substitute_a_different_generated_operation() {
    let fixture = Fixture::new();
    let mut other = fixture.receipt.file.clone();
    other.origin = fixture.chain[1].review.clone();
    other.version_id = "earlier-file-version".into();
    for entry in fixture.entries() {
        let evidence = SavedDraftEvidence {
            file: &other,
            ..fixture.evidence()
        };
        assert_eq!(
            resolve_saved_draft_file(entry, evidence).unwrap_err(),
            SavedFileUnconfirmed::FileMismatch
        );
    }
}

#[test]
fn readable_entries_require_a_matching_confirmed_draft_claim() {
    use SavedFileUnconfirmed::*;
    let fixture = Fixture::new();
    let mut other = fixture.receipt.clone();
    other.revision = fixture.chain[1].review.clone();
    for (claim, expected) in [
        (FileClaim::Unobserved, ClaimUnobserved),
        (FileClaim::Unavailable, ClaimUnavailable),
        (FileClaim::Confirmed(&other), EntryMismatch),
    ] {
        for entry in fixture.entries() {
            let evidence = SavedDraftEvidence {
                claim,
                ..fixture.evidence()
            };
            assert_eq!(
                resolve_saved_draft_file(entry, evidence).unwrap_err(),
                expected
            );
        }
    }
}

#[test]
fn a_saved_file_requires_the_retained_scope_every_parent_and_rehashed_bytes() {
    use SavedFileUnconfirmed::*;
    let fixture = Fixture::new();
    let mut wrong_opportunity = fixture.receipt.opportunity.clone();
    wrong_opportunity.observation.text_sha256 = "4".repeat(64);
    let mut broken = fixture.chain.clone();
    broken[1].parent.as_mut().unwrap().review_digest = "5".repeat(64);
    for entry in fixture.entries() {
        for (evidence, expected) in [
            (
                SavedDraftEvidence {
                    retained_opportunity: None,
                    ..fixture.evidence()
                },
                OpportunityUnavailable,
            ),
            (
                SavedDraftEvidence {
                    retained_opportunity: Some(&wrong_opportunity),
                    ..fixture.evidence()
                },
                OpportunityMismatch,
            ),
            (
                SavedDraftEvidence {
                    revisions: &broken,
                    ..fixture.evidence()
                },
                LineageMismatch,
            ),
            (
                SavedDraftEvidence {
                    file_bytes: b"different saved file",
                    ..fixture.evidence()
                },
                FileMismatch,
            ),
        ] {
            assert_eq!(
                resolve_saved_draft_file(entry, evidence).unwrap_err(),
                expected
            );
        }
    }
}
