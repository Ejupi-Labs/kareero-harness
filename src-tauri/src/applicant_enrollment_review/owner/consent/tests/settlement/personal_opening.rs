//! Ordinary first-selection enrollment joined with its personal opening service.
use super::*;
use crate::saved_goal_entries::{ApplicantSelection, assert_personal_opening_cycle};

#[test]
fn first_selected_person_saves_and_recovers_opening_assessments_under_both_goals() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    let old_item = location.join("old-saved-item");
    assert!(fs::read(&old_item).unwrap() == b"synthetic existing saved item");
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = reviews.confirm_named(&config, &location, original.review_id)
    else {
        panic!("expected a positively settled first applicant")
    };
    let selected = ApplicantSelection {
        applicant_id: receipt.applicant_id,
        enrollment_generation: receipt.enrollment_generation,
        selection_generation: receipt.selection_generation,
    };
    let settlement = config.join("applicant-enrollment").join(PUBLISHED);
    let completed = completed_body(&settlement).unwrap();
    let child =
        Uuid::parse_str(completed["enrollment"]["writing_child"].as_str().unwrap()).unwrap();
    let registry = reserved_child(&config, &location);
    let writing = registry.join(format!("applicant-writing-{}", child.simple()));
    let original_enrollment = || {
        (
            original_bytes(&config),
            fs::read(&settlement).unwrap(),
            fs::read(registry.join("applicant-registry.sqlite3")).unwrap(),
            fs::read(registry.join("applicant-registry.sqlite3-journal")).unwrap(),
        )
    };
    let before = original_enrollment();
    assert_personal_opening_cycle(&location, &config, &writing, selected);
    assert!(
        original_enrollment() == before,
        "original enrollment changed"
    );
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
    assert!(fs::read(&old_item).unwrap() == b"synthetic existing saved item");
    eprintln!("KAREERO_ACCOUNT_CHECK two-goals originals=4");
}
