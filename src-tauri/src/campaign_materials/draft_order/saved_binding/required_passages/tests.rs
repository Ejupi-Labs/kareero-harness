use super::*;
use crate::{
    fault_controls::{binding, original_bytes, verified},
    ordered_content::tests::review,
    saved_cv_inspection::{
        native_custody::PassageConfirmation,
        plain_content::{Provenance, Style},
    },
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

fn confirmation(positions: PassagePositions) -> PassageConfirmation {
    PassageConfirmation {
        operation: uuid::Uuid::new_v4(),
        predecessor: None,
        revision: 1,
        positions,
        confirmed_at_ms: 1_700_000_000_123,
    }
}

#[test]
fn inspection_roles_keep_original_word_occurrences_and_confirmation_identity() {
    use crate::ordered_content::{ApprovedSpan, Role, RoleAuthority};

    let source = verified(&binding());
    let mut retained = review();
    retained.groups[2].paragraphs[0].text = "Filed cafe\u{301} receipts & tags.".to_owned();
    let matched =
        MatchedPassages::compare(&source, original_bytes(), &retained, "1".repeat(64)).unwrap();
    let current = confirmation(PassagePositions {
        name: 2,
        contact: vec![2, 3],
        essential: vec![4, 5],
    });
    let generation = uuid::Uuid::new_v4();
    let mapped = matched
        .inspection_evidence(
            &retained.key,
            generation,
            &matched.claim,
            &current,
            current.operation,
        )
        .unwrap();
    assert_eq!(mapped.claim, matched.claim);
    let page_binding = sha256(&serde_json::to_vec(source.binding()).unwrap());
    assert_eq!(mapped.page_binding_digest, page_binding);
    assert_ne!(mapped.page_binding_digest, mapped.claim.binding_digest);
    assert_eq!(mapped.generation, generation);
    assert_eq!(mapped.operation, current.operation);
    assert_eq!(mapped.revision, current.revision);
    assert_eq!(mapped.confirmed_at_ms, current.confirmed_at_ms);
    assert_eq!(mapped.roles.review, retained.key);
    let RoleAuthority::ExplicitConfirmation(reviewer) = &mapped.roles.authority else {
        panic!("inspection must carry the original explicit confirmation");
    };
    assert_eq!(reviewer.name, matched.claim.owner_digest);
    assert_eq!(reviewer.time, "2023-11-14T22:13:20.123Z");

    let roles = &mapped.roles.roles;
    assert_eq!(roles.len(), 5);
    assert_eq!(roles[0].role, Role::ApprovedName);
    assert_eq!(roles[1].role, Role::ApprovedContact);
    assert_eq!(roles[2].role, Role::ApprovedContact);
    assert!(matches!(roles[3].role, Role::EssentialSection(_)));
    assert!(matches!(roles[4].role, Role::EssentialSection(_)));
    assert_ne!(roles[3].role, roles[4].role);
    for (role, occurrence) in roles.iter().zip([1, 1, 2, 3, 4]) {
        assert_eq!(
            role.span,
            ApprovedSpan::Occurrences(occurrence..occurrence + 1)
        );
    }
    assert_eq!(matched.paragraphs[0].style, Style::Title);
    assert_eq!(matched.paragraphs[3].text, "Filed café receipts & tags.");
    assert_eq!(matched.paragraphs[3].text, matched.paragraphs[4].text);
    assert!(matched.paragraphs[3].equivalent);
    assert!(!matched.paragraphs[4].equivalent);

    let successor = PassageConfirmation {
        operation: uuid::Uuid::new_v4(),
        predecessor: Some(current.operation),
        revision: 2,
        ..current.clone()
    };
    assert!(
        matched
            .inspection_evidence(
                &retained.key,
                generation,
                &matched.claim,
                &successor,
                current.operation,
            )
            .is_err()
    );
    let renewed = matched
        .inspection_evidence(
            &retained.key,
            generation,
            &matched.claim,
            &successor,
            successor.operation,
        )
        .unwrap();
    assert_eq!(renewed.roles, mapped.roles);
    assert_eq!(renewed.operation, successor.operation);
    assert_eq!(renewed.revision, 2);
}

#[test]
fn inspection_roles_refuse_foreign_claims_and_invalid_occurrences() {
    let source = verified(&binding());
    let retained = review();
    let compare = |file, owner: &str| {
        MatchedPassages::compare(file, original_bytes(), &retained, owner.repeat(64)).unwrap()
    };
    let matched = compare(&source, "1");
    let mut sibling = binding();
    sibling.file_version_id = "separate-version".to_owned();
    let verified_sibling = verified(&sibling);
    let sibling = compare(&verified_sibling, "1");
    let different_owner = compare(&source, "2");
    let generation = uuid::Uuid::new_v4();
    let current = confirmation(choices());
    for claim in [&sibling.claim, &different_owner.claim] {
        assert!(
            matched
                .inspection_evidence(
                    &retained.key,
                    generation,
                    claim,
                    &current,
                    current.operation,
                )
                .is_err()
        );
    }
    for positions in [
        PassagePositions {
            name: 1,
            ..choices()
        },
        PassagePositions {
            contact: vec![7],
            ..choices()
        },
        PassagePositions {
            contact: vec![],
            ..choices()
        },
        PassagePositions {
            essential: vec![4, 4],
            ..choices()
        },
        PassagePositions {
            essential: vec![5, 4],
            ..choices()
        },
    ] {
        let invalid = confirmation(positions);
        assert!(
            matched
                .inspection_evidence(
                    &retained.key,
                    generation,
                    &matched.claim,
                    &invalid,
                    invalid.operation,
                )
                .is_err()
        );
    }
}

#[test]
fn inspection_roles_are_passive_current_evidence_only() {
    let source = verified(&binding());
    let retained = review();
    let matched =
        MatchedPassages::compare(&source, original_bytes(), &retained, "1".repeat(64)).unwrap();
    let historical = confirmation(choices());
    let current = PassageConfirmation {
        operation: uuid::Uuid::new_v4(),
        predecessor: Some(historical.operation),
        revision: 2,
        ..historical.clone()
    };
    let generation = uuid::Uuid::new_v4();

    let latest = matched
        .current_inspection_evidence(generation, None, Some(&current))
        .unwrap()
        .unwrap();
    assert_eq!(latest.operation, current.operation);
    assert_eq!(latest.revision, current.revision);
    for explicit in [&historical, &current] {
        assert!(
            matched
                .current_inspection_evidence(generation, Some(explicit.operation), Some(explicit))
                .unwrap()
                .is_none()
        );
    }
    assert!(
        matched
            .current_inspection_evidence(generation, None, None)
            .unwrap()
            .is_none()
    );
}
