//! Exercise the real material operation under the original applicant's writing store.
use super::*;
use crate::applicant_enrollment_review::local_letter_test_owner as owner;
use crate::campaign_materials::{
    local_letter::{Applicability, Style},
    standalone_letter::tests::letter_fixture,
};

fn material_count(root: &Path) -> i64 {
    let store = store(root, false).unwrap().unwrap();
    store
        .db
        .query_row("SELECT COUNT(*) FROM material_reviews", [], |row| {
            row.get(0)
        })
        .unwrap()
}

fn claimed(root: &Path, operation: &Operation) -> (String, Vec<u8>) {
    let store = store(root, false).unwrap().unwrap();
    store
        .db
        .query_row(
            "SELECT record,docx FROM material_reviews WHERE operation=? AND review_digest=?",
            params![operation.operation_id.to_string(), operation.review_digest],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
}

fn application(root: &Path) -> Request {
    let mut request = tauri::async_runtime::block_on(letter_fixture(root, false)).request;
    request.operation_id = Some(Uuid::new_v4());
    request.language = "it".into();
    request
}

#[test]
fn the_same_letter_and_word_file_survive_a_direction_change_and_a_new_review_session() {
    let Some(applicant) = owner::initialized() else {
        return;
    };
    let (config, root) = (&applicant.config, &applicant.root);
    let mut request = application(root);
    let original = owner::save_short(&applicant);
    let prior = material_count(root);
    let initial = expected(config, root, &request).unwrap();
    assert!(matches!(initial.direction, PublicDirection::Applied { .. }));
    assert_eq!(material_count(root), prior);
    let reviews = Reviews::default();
    let review = prepare(&reviews, config, root, &request, &initial.intent).unwrap();
    let operation = &review.operation;
    assert_eq!(operation.operation_id, request.operation_id.unwrap());
    let local = review.local_letter.as_deref().unwrap();
    assert_eq!(local.direction, initial.direction);
    assert_eq!(local.letter.style, Style::ShortSentences);
    let snapshot = serde_json::to_value(&review).unwrap();
    assert!(snapshot.get("localLetter").is_some());
    let public = snapshot.to_string();
    for secret in [
        "Use short sentences.",
        "applicantId",
        "ownerScope",
        "expected",
        "directionEvidence",
    ] {
        assert!(!public.contains(secret));
    }
    let frozen = claimed(root, operation);
    assert!(frozen.0.contains("Use short sentences."));
    assert_eq!(frozen.1, original_bytes(&local.letter).unwrap());
    let document = String::from_utf8_lossy(&frozen.1);
    for text in [
        &request.facts[0].wording,
        &request.narrative.as_ref().unwrap().excerpt,
    ] {
        assert_eq!(document.matches(text.as_str()).count(), 1);
    }
    assert_eq!(material_count(root), prior + 1);
    assert!(reviews.review(root, request.clone()).is_err());
    assert!(reviews.present(root, operation).is_err());
    assert!(reviews.save(root, operation).is_err());
    owner::withdraw(&applicant, &original, Uuid::new_v4()).unwrap();
    let reopened = Reviews::default();
    let recovered = prepare(&reopened, config, root, &request, &initial.intent).unwrap();
    assert_eq!(serde_json::to_value(&recovered).unwrap(), snapshot);
    assert!(save(&reopened, config, root, operation).is_err());
    let presented = present(&reopened, config, root, operation).unwrap();
    assert_eq!(serde_json::to_value(&presented).unwrap(), snapshot);
    let stored = save(&reopened, config, root, operation).unwrap();
    assert_eq!(stored.content_digest, review.content_digest);
    assert_eq!(
        check(config, root, operation).unwrap(),
        Some(stored.clone())
    );
    assert_eq!(
        save(&Reviews::default(), config, root, operation).unwrap(),
        stored
    );
    assert_eq!(claimed(root, operation), frozen);
    let another = Uuid::new_v4();
    request.operation_id = Some(another);
    assert!(prepare(&reopened, config, root, &request, &initial.intent).is_err());
    let later = expected(config, root, &request).unwrap();
    assert!(matches!(later.direction, PublicDirection::Withdrawn { .. }));
    let regular = prepare(&reopened, config, root, &request, &later.intent).unwrap();
    let current = regular.local_letter.unwrap();
    assert_eq!(current.letter.style, Style::Regular);
    assert_eq!(current.letter.applicability, Applicability::Withdrawn);
    assert_ne!(regular.content_digest, review.content_digest);
    assert_eq!(material_count(root), prior + 2);
    owner::retire(&applicant);
    assert!(present(&reopened, config, root, operation).is_err());
    assert!(check(config, root, operation).is_err());
    assert!(save(&reopened, config, root, operation).is_err());
    assert_eq!(claimed(root, operation), frozen);
}

#[test]
fn a_changed_direction_precedes_the_material_operation_and_does_not_claim_a_result() {
    let Some(applicant) = owner::initialized() else {
        return;
    };
    let (config, root) = (&applicant.config, &applicant.root);
    let request = application(root);
    let reviews = Reviews::default();
    let prior = material_count(root);
    let empty = expected(config, root, &request).unwrap();
    assert_eq!(empty.direction, PublicDirection::VerifiedEmpty);
    let revision = owner::save_short(&applicant);
    assert!(prepare(&reviews, config, root, &request, &empty.intent).is_err());
    let initial = expected(config, root, &request).unwrap();
    let mut changed = request.clone();
    changed.language = "fr-CH".into();
    assert!(prepare(&reviews, config, root, &changed, &initial.intent).is_err());
    changed.kind = Kind::Cv;
    assert!(expected(config, root, &changed).is_err());
    owner::withdraw(&applicant, &revision, Uuid::new_v4()).unwrap();
    assert!(prepare(&reviews, config, root, &request, &initial.intent).is_err());
    assert_eq!(material_count(root), prior);
    let older = reviews.review(root, request.clone()).unwrap();
    assert!(older.local_letter.is_none());
    assert!(
        serde_json::to_value(older)
            .unwrap()
            .get("localLetter")
            .is_none()
    );
    assert!(prepare(&reviews, config, root, &request, &initial.intent).is_err());
    assert_eq!(material_count(root), prior + 1);
}
