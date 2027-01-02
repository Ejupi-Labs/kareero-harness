//! What a refused or unanswered confirmation leaves, and what Check then says.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::{
    WritingAccess, watch_shortage,
    writing_store::{MissingStorage, missing_storage},
};
use crate::applicant_enrollment_commands::SetupRefusal;
use std::os::unix::fs::DirBuilderExt;

fn begin_for_writing(
    reviews: &ApplicantSetupReviews,
    location: &Path,
    config: &Path,
) -> (Request, Uuid) {
    let ReviewStatus::Generation { generation } =
        reviews.review(ReviewAction::ReadGeneration, None)
    else {
        panic!("review generation")
    };
    let request = Request {
        predecessor: generation,
        request_id: Uuid::new_v4(),
    };
    let ReviewStatus::NamedProposal { presentation } = reviews.review_for_window(
        ReviewAction::ReviewNamedNewForWriting {
            request,
            display_name: "Synthetic applicant".into(),
        },
        Some(location),
        Some(config),
    ) else {
        panic!("eligible original named Review")
    };
    (request, presentation.review_id)
}

fn private_directory(path: &Path) {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .unwrap();
}

/// Hold the lock which another operation would hold before the first write.
fn hold_lock(directory: &Path) -> fs::File {
    let held = fs::File::open(directory).unwrap();
    assert_eq!(
        unsafe { libc::flock(held.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
    held
}

fn refused(result: NamedEnrollmentResult, expected: SetupRefusal) -> bool {
    matches!(result, NamedEnrollmentResult::NotSetUp { cause, .. } if cause == expected)
}

/// Nothing is stored and a confirmation of the same review succeeds, with the
/// same preparation of writing storage as a first one.
fn assert_confirms(reviews: &ApplicantSetupReviews, location: &Path, config: &Path, id: Uuid) {
    let (result, prepared) = reviews.confirm_named_with_writing(config, location, id);
    assert!(
        matches!(
            result,
            NamedEnrollmentResult::Confirmed {
                review_id,
                restart_verified: true,
                ..
            } if review_id == id
        ),
        "the second confirmation was not verified"
    );
    assert_eq!(prepared, Some(true));
    assert_eq!(original_settlement_counts(config, location), [1, 1, 1, 1]);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_refused_file_watch_stores_nothing_and_the_same_review_can_be_confirmed() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, id) = begin_for_writing(&reviews, &location, &config);
    watch_shortage::refuse_after(0);
    let (first, prepared) = reviews.confirm_named_with_writing(&config, &location, id);
    watch_shortage::lift();
    assert!(refused(first, SetupRefusal::WatchLimit) && prepared.is_none());
    assert!(!config.exists());
    assert!(refused(
        reviews.check_named(&config, &location, id),
        SetupRefusal::WatchLimit
    ));
    assert!(matches!(
        reviews.first_use_status(&config, &location),
        NamedEnrollmentResult::Ready
    ));
    // Still short, first for the review and then for the confirmation itself.
    for allowed in [0, 1] {
        watch_shortage::refuse_after(allowed);
        let (again, _) = reviews.confirm_named_with_writing(&config, &location, id);
        watch_shortage::lift();
        assert!(
            refused(again, SetupRefusal::WatchLimit),
            "{allowed} watches"
        );
        assert!(!config.exists());
    }
    assert_confirms(&reviews, &location, &config, id);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_held_lock_stores_nothing_and_the_review_can_be_confirmed_or_replaced() {
    let (location, config) = isolated_application_paths();
    private_directory(&config);
    let reviews = ApplicantSetupReviews::default();
    let (_, id) = begin_for_writing(&reviews, &location, &config);
    let busy = hold_lock(&config);
    for _ in 0..2 {
        let (result, _) = reviews.confirm_named_with_writing(&config, &location, id);
        assert!(refused(result, SetupRefusal::Busy));
        assert_eq!(fs::read_dir(&config).unwrap().count(), 0);
    }
    // The person may change the name instead.
    let (_, replaced) = begin_for_writing(&reviews, &location, &config);
    drop(busy);
    assert!(matches!(
        reviews.confirm_named_with_writing(&config, &location, id).0,
        NamedEnrollmentResult::Held
    ));
    assert_confirms(&reviews, &location, &config, replaced);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_repeated_confirmation_refuses_another_workspace() {
    let (location, config) = isolated_application_paths();
    private_directory(&config);
    let reviews = ApplicantSetupReviews::default();
    let (_, id) = begin_for_writing(&reviews, &location, &config);
    let busy = hold_lock(&config);
    assert!(refused(
        reviews.confirm_named_with_writing(&config, &location, id).0,
        SetupRefusal::Busy
    ));
    drop(busy);
    let reviewed = location.with_file_name("reviewed-workspace");
    fs::rename(&location, &reviewed).unwrap();
    private_directory(&location);
    assert!(matches!(
        reviews.confirm_named_with_writing(&config, &location, id).0,
        NamedEnrollmentResult::NotSetUp { .. }
    ));
    assert_eq!(fs::read_dir(&config).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&location).unwrap().count(), 0);
    // The saved item of this account is expected where it was.
    fs::remove_dir(&location).unwrap();
    fs::rename(&reviewed, &location).unwrap();
}

#[test]
#[ignore = "needs an isolated account"]
fn check_finds_nothing_stored_after_only_the_application_folder_was_made() {
    let (location, config) = isolated_application_paths();
    assert!(!config.exists());
    let reviews = ApplicantSetupReviews::default();
    let (_, id) = begin_for_writing(&reviews, &location, &config);
    let mut busy = None;
    let (first, _) = reviews.confirm_named_with_fresh_proof(&config, &location, id, true, |cut| {
        if cut == Cut::BeforeControlDirectory {
            busy = Some(hold_lock(&config));
        }
    });
    drop(busy);
    // A folder was written, so the first answer claims nothing.
    assert!(matches!(first, NamedEnrollmentResult::Pending { .. }));
    assert!(config.is_dir());
    assert!(refused(
        reviews.check_named(&config, &location, id),
        SetupRefusal::Busy
    ));
    assert_confirms(&reviews, &location, &config, id);
}

#[test]
#[ignore = "needs an isolated account"]
fn check_says_unfinished_after_a_refusal_which_followed_the_first_write() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, id) = begin_for_writing(&reviews, &location, &config);
    watch_shortage::refuse_after(2);
    let (first, _) = reviews.confirm_named_with_writing(&config, &location, id);
    watch_shortage::lift();
    assert!(matches!(first, NamedEnrollmentResult::Pending { .. }));
    assert!(config.join("applicant-enrollment").is_dir());
    let stored = original_events(&config).len();
    assert!(matches!(
        reviews.check_named(&config, &location, id),
        NamedEnrollmentResult::Unfinished { review_id } if review_id == id
    ));
    // A second confirmation is only a Check, and a new review is refused.
    assert!(matches!(
        reviews.confirm_named_with_writing(&config, &location, id).0,
        NamedEnrollmentResult::Unfinished { .. }
    ));
    assert!(matches!(
        reviews.first_use_status(&config, &location),
        NamedEnrollmentResult::Original { review_id } if review_id == id
    ));
    assert_eq!(original_events(&config).len(), stored);
}

#[test]
#[ignore = "needs an isolated account"]
fn check_confirms_an_unanswered_enrollment_without_preparing_writing_storage() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, id) = begin_for_writing(&reviews, &location, &config);
    // The writer completes, and then the answer cannot be verified.
    let (first, setup) =
        reviews.confirm_named_with_fresh_proof(&config, &location, id, true, |cut| {
            if cut == Cut::SettlementComplete {
                watch_shortage::refuse_after(0);
            }
        });
    watch_shortage::lift();
    assert!(matches!(first, NamedEnrollmentResult::Pending { .. }) && setup.is_none());
    assert!(matches!(
        reviews.check_named(&config, &location, id),
        NamedEnrollmentResult::Confirmed {
            restart_verified: true,
            ..
        }
    ));
    let visit = reviews
        .enter_writing_visit(reviews.writing_document().unwrap())
        .unwrap();
    let mut found = None;
    drop(
        reviews.use_protected_writing(&config, &location, visit, WritingAccess::Read, |held| {
            found = missing_storage(held).ok();
            Ok(())
        }),
    );
    assert_eq!(found, Some(MissingStorage::NotSetUp));
}
