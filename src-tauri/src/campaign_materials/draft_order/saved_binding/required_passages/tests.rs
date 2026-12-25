use super::*;
use crate::{
    fault_controls::{binding, original_bytes, verified},
    ordered_content::tests::review,
    saved_cv_inspection::plain_content::{Provenance, Style},
};

fn choices() -> PassagePositions {
    PassagePositions {
        name: 2,
        contact: vec![3],
        essential: vec![4, 5, 6],
    }
}

#[test]
fn the_whole_saved_occurrence_is_available_only_in_the_correct_body() {
    let source = verified(&binding());
    let saved =
        MatchedPassages::compare(&source, original_bytes(), &review(), "1".repeat(64)).unwrap();
    assert_eq!(saved.paragraphs.len(), 6);
    assert_eq!(saved.paragraphs[0].style, Style::Title);
    assert_eq!(saved.paragraphs[3].text, saved.paragraphs[4].text);
    assert_eq!(saved.paragraphs[5].text, "Last check: shelf 7.");
    assert!(saved.accepts(&choices()));
    let mut required = choices();
    required.contact = vec![2, 3];
    assert!(saved.accepts(&required));
    required.essential.swap(0, 1);
    assert!(!saved.accepts(&required));
    for position in [0, 1, 7, 64, u8::MAX] {
        assert!(!saved.accepts(&PassagePositions {
            name: position,
            ..choices()
        }));
        assert!(!saved.accepts(&PassagePositions {
            contact: vec![position],
            ..choices()
        }));
        assert!(!saved.accepts(&PassagePositions {
            essential: vec![position],
            ..choices()
        }));
    }
    let mut altered = review();
    altered.groups[1].provenance = Provenance::Opportunity;
    let changed =
        MatchedPassages::compare(&source, original_bytes(), &altered, "1".repeat(64)).unwrap();
    assert!(!changed.accepts(&choices()));
    assert_ne!(
        saved.claim.comparison_digest,
        changed.claim.comparison_digest
    );
}

#[test]
fn confirmation_scope_includes_the_original_review_file_owner_and_ordered_sources() {
    let b = binding();
    let source = verified(&b);
    let sample = |version: &VerifiedSavedVersion, passages: &RetainedReview, owner: &str| {
        MatchedPassages::compare(version, original_bytes(), passages, owner.repeat(64))
            .unwrap()
            .claim
    };
    let original = sample(&source, &review(), "1");
    assert_eq!(original.owner_digest, "1".repeat(64));
    let mut sibling = b;
    sibling.file_version_id = "separate-version".to_owned();
    assert_ne!(
        original.binding_digest,
        sample(&verified(&sibling), &review(), "1").binding_digest
    );
    assert_ne!(
        original.owner_digest,
        sample(&source, &review(), "2").owner_digest
    );
    let mut split = review();
    let mut tail = split.groups[2].clone();
    tail.paragraphs = split.groups[2].paragraphs.split_off(1);
    split.groups.push(tail);
    assert_ne!(
        original.comparison_digest,
        sample(&source, &split, "1").comparison_digest
    );
    let mut accent = review();
    accent.groups[2].paragraphs[0].text = "Filed cafe\u{301} receipts & tags.".to_owned();
    let actual =
        MatchedPassages::compare(&source, original_bytes(), &accent, "1".repeat(64)).unwrap();
    assert!(actual.paragraphs[3].equivalent);
    assert_ne!(original.comparison_digest, actual.claim.comparison_digest);
    let mut changed = review();
    changed.groups[2].paragraphs[0].text.push('!');
    assert!(MatchedPassages::compare(&source, original_bytes(), &changed, "1".repeat(64)).is_err());
    assert!(MatchedPassages::compare(&source, &[], &review(), "1".repeat(64)).is_err());
    assert!(MatchedPassages::compare(&source, original_bytes(), &review(), String::new()).is_err());
}
