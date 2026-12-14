use crate::{
    application_packet::evidence_digest,
    campaign_materials::{Draft, Operation, Provenance, docx},
    saved_cv_inspection::contract::sha256,
};
use serde::Deserialize;

use super::super::{DraftScope, ExportReceipt, FileOrigin};

const SHIFT_NOTE_A: &str = "27dc0a0a-42f3-4481-81bf-ccfc281d7922";
const SHIFT_NOTE_B: &str = "068458b4-7f6d-433f-b95e-ffdcaf425290";
const ORIGINAL_WORDS: &str = "I checked 12 deliveries on 8 March 2024.";
const AUTHORED_WORDS_DIGEST: &str =
    "91bb9068f18e452a2fcbc579c7b0db9428a0986cfd547792b295c16326720793";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CapturedReview {
    operation: Operation,
    draft: Draft,
    content_digest: String,
}

impl CapturedReview {
    fn read(json: &str) -> Self {
        let review: Self = serde_json::from_str(json).expect("historical native review fields");
        let bytes = docx(&review.draft).expect("plain CV DOCX");
        assert_eq!(sha256(&bytes), review.content_digest);
        assert_eq!(
            evidence_digest(&(&review.draft, &review.content_digest)).unwrap(),
            review.operation.review_digest
        );
        review
    }

    fn assert_occurrences(&self, sources: [&str; 4], edited: Option<usize>) {
        let paragraphs = &self.draft.paragraphs;
        assert_eq!(paragraphs.len(), 5);
        assert_eq!(paragraphs[0].text, "Synthetic warehouse role");
        assert_eq!(paragraphs[0].provenance, Provenance::Opportunity);
        for (index, (paragraph, expected_source)) in paragraphs[1..].iter().zip(sources).enumerate()
        {
            let Provenance::Fact { id, revision } = &paragraph.provenance else {
                panic!("expected a confirmed fact for occurrence {}", index + 1);
            };
            assert_eq!(id, expected_source);
            assert_eq!(revision, expected_source);
            if Some(index) == edited {
                assert_eq!(sha256(paragraph.text.as_bytes()), AUTHORED_WORDS_DIGEST);
            } else {
                assert_eq!(paragraph.text, ORIGINAL_WORDS);
            }
        }
    }
}

#[test]
fn historical_order_only_review_preserves_duplicate_occurrences_and_its_generated_file_receipt() {
    let review = CapturedReview::read(include_str!(
        "../../tests/fixtures/saved-cv-section-history/order-only-review.json"
    ));
    assert!(review.draft.authored_wording.is_none());
    review.assert_occurrences(
        [SHIFT_NOTE_B, SHIFT_NOTE_B, SHIFT_NOTE_A, SHIFT_NOTE_A],
        None,
    );

    let receipt: ExportReceipt = serde_json::from_str(include_str!(
        "../../tests/fixtures/saved-cv-section-history/order-only-file-receipt.json"
    ))
    .unwrap();
    let FileOrigin::Generated { review: origin } = receipt.origin;
    assert_eq!(origin, review.operation);
    assert_eq!(receipt.revision, review.operation);
    assert_eq!(
        receipt.binding.scope,
        DraftScope::from_material(&review.draft).unwrap()
    );
    assert_eq!(receipt.document.content_digest, review.content_digest);
    assert_eq!(receipt.document.byte_length, 3_406);
    assert_eq!(
        receipt.document.file_version_id,
        "94674a12-f316-46fb-b473-14e99fcc2a20"
    );
    assert_eq!(
        receipt.document.duplicate_of.as_deref(),
        Some("0a868cb4-0616-418a-857f-db36a7125feb")
    );
}

#[test]
fn historical_reordered_wording_rebuilds_only_the_rooted_second_occurrence() {
    let root = CapturedReview::read(include_str!(
        "../../tests/fixtures/saved-cv-section-history/wording-root-review.json"
    ));
    let reordered = CapturedReview::read(include_str!(
        "../../tests/fixtures/saved-cv-section-history/reordered-wording-review.json"
    ));
    root.assert_occurrences(
        [SHIFT_NOTE_A, SHIFT_NOTE_A, SHIFT_NOTE_B, SHIFT_NOTE_B],
        None,
    );
    reordered.assert_occurrences(
        [SHIFT_NOTE_B, SHIFT_NOTE_B, SHIFT_NOTE_A, SHIFT_NOTE_A],
        Some(3),
    );

    let wording = reordered
        .draft
        .authored_wording
        .as_ref()
        .expect("historical authored words");
    let (draft, original) = wording.binding();
    assert_eq!(draft.to_string(), "822b7117-c4bb-49e6-9786-c0e59f660e34");
    assert_eq!(original, &root.operation);
    assert_eq!(
        wording.rebuild(&root.draft, &reordered.draft).unwrap(),
        reordered.draft
    );
}
