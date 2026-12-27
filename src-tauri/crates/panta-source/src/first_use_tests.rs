//! First-use regressions against the current Linux provider entry points.
use super::*;
use crate::{RetainedSearchHeader, RetainedSearches};
use std::{
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use tempfile::tempdir;

#[path = "first_use_client_fixture.rs"]
mod fixture;
use fixture::{
    Cut, WHEN, compare_protected_publication_at_legacy_cut, compare_unmodified_client,
    confirm_fixture_only,
};

const DIRECTORY: &str = "swiss-listing-access";
const PROTECTED: &str = "request-budget-v3.sqlite3";
const JOURNAL: &str = "request-budget-v3.sqlite3-journal";

fn now() -> i64 {
    WHEN * 1000
}

fn brief() -> ReviewedBrief {
    ReviewedBrief::new("research", Some("ZH"), None, false).unwrap()
}

fn members(profile: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(profile.join(DIRECTORY))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

async fn ordinary_client(
    profile: std::path::PathBuf,
    seen: Arc<AtomicUsize>,
    cut: Option<Cut>,
) -> Result<ReadReceipt, AccessError> {
    let mut access = PantaAccess::for_review(&profile)?;
    if let Some(publish) = cut {
        let pending = Mutex::new(Some(publish));
        access.before_first_budget_open(move || pending.lock().unwrap().take().unwrap()());
    }
    confirm_fixture_only(access, seen).await
}

#[tokio::test]
async fn ordinary_service_charges_an_eligible_legacy_budget_and_rejects_an_unrecognized_pair() {
    compare_unmodified_client(ordinary_client).await;
}

#[tokio::test]
async fn ordinary_service_refuses_an_unrecognized_pair_published_after_review() {
    compare_protected_publication_at_legacy_cut(ordinary_client).await;
}

#[tokio::test]
async fn first_retained_confirmation_creates_one_protected_charge_and_cold_header() {
    let profile = tempdir().unwrap();
    let goal = Uuid::new_v4();
    let mut retained = RetainedSearches::new(profile.path());
    let review = retained
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                assert!(current.list()?.is_empty());
                Ok(current.review_start(brief(), true, now())?.unwrap())
            },
        )
        .unwrap();
    assert!(!profile.path().join(DIRECTORY).exists());
    let charged = retained
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| current.reserve_start(review.consent, now()),
        )
        .expect("deliberate Linux first-use confirmation");
    assert_eq!(
        (
            charged.goal,
            charged.collection,
            charged.brief_id,
            charged.consent
        ),
        (goal, review.collection, review.brief_id, review.consent)
    );
    assert_eq!(members(profile.path()), [PROTECTED, JOURNAL]);
    assert!(matches!(
        retained.with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| current.reserve_start(review.consent, now() + 1)
        ),
        Err(AccessError::NoCurrentReview)
    ));
    drop(retained);
    let protected = fixture::material(profile.path());
    let mut cold = RetainedSearches::new(profile.path());
    let headers = cold
        .with_current_goal(goal, |_, _| Ok(()), |current| current.list())
        .unwrap();
    let [
        RetainedSearchHeader {
            collection,
            goal: observed_goal,
            brief_id,
            start_consent,
            created,
            brief: restored,
        },
    ] = headers.as_slice()
    else {
        panic!("expected one cold header from the original charge");
    };
    assert_eq!(
        (
            *collection,
            *observed_goal,
            *brief_id,
            *start_consent,
            *created
        ),
        (
            review.collection,
            goal,
            review.brief_id,
            review.consent,
            now()
        )
    );
    assert_eq!(restored, &review.brief);
    assert!(
        cold.with_current_goal(Uuid::new_v4(), |_, _| Ok(()), |current| current.list())
            .unwrap()
            .is_empty()
    );
    let original_shelf = cold
        .with_current_goal(goal, |_, _| Ok(()), |current| current.pin_shelf())
        .unwrap();
    let foreign_profile = tempdir().unwrap();
    let mut foreign = RetainedSearches::new(foreign_profile.path());
    assert_eq!(
        foreign.with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                current.with_original_list(&original_shelf, |_| -> Result<(), AccessError> {
                    panic!("another profile received the original protected shelf")
                })
            }
        ),
        Err(AccessError::LocalStateUnavailable),
    );
    assert!(!foreign_profile.path().join(DIRECTORY).exists());
    drop(cold);
    assert_eq!(fixture::material(profile.path()), protected);

    let ordinary = PantaAccess::for_review(profile.path())
        .expect("recognize protected allowance for ordinary review");
    let reviewed = ordinary
        .review(&ReadOperation::first(brief()), AttemptKind::Initial)
        .unwrap();
    let seen = Arc::new(AtomicUsize::new(0));
    let handoff = Arc::clone(&seen);
    assert!(matches!(
        ordinary
            .confirm_with(
                reviewed.consent_id,
                move |_| async move {
                    handoff.fetch_add(1, Ordering::SeqCst);
                    panic!("ordinary search bypassed the original live retained charge")
                },
                || OffsetDateTime::from_unix_timestamp(WHEN).unwrap()
            )
            .await,
        Err(AccessError::UnsettledAttempt)
    ));
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    drop(ordinary);
    assert_eq!(members(profile.path()), [PROTECTED, JOURNAL]);
    assert_eq!(fixture::material(profile.path()), protected);
}

#[tokio::test]
async fn retained_review_loses_to_the_actual_ordinary_first_confirmation() {
    let profile = tempdir().unwrap();
    let goal = Uuid::new_v4();
    let mut retained = RetainedSearches::new(profile.path());
    let review = retained
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| Ok(current.review_start(brief(), true, now())?.unwrap()),
        )
        .unwrap();
    assert!(!profile.path().join(DIRECTORY).exists());
    let ordinary = PantaAccess::for_review(profile.path()).unwrap();
    let seen = std::sync::Arc::new(AtomicUsize::new(0));
    confirm_fixture_only(ordinary, seen.clone()).await.unwrap();
    assert_eq!(seen.load(Ordering::SeqCst), 1);
    let path = crate::budget_file::path(profile.path());
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        retained.with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| current.reserve_start(review.consent, now() + 1)
        ),
        Err(AccessError::LocalStateUnavailable)
    ));
    assert!(matches!(
        retained.with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| current.reserve_start(review.consent, now() + 2)
        ),
        Err(AccessError::NoCurrentReview)
    ));
    assert_eq!(members(profile.path()), ["request-budget.sqlite3"]);
    assert_eq!(fs::read(path).unwrap(), before);
}
