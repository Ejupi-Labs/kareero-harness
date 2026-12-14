//! Main-window entry to the native applicant Review.
mod owner;
#[cfg(all(target_os = "linux", test))]
pub(crate) use owner::NamedRegistryPreparation;
pub(crate) use owner::{ApplicantSetupReviews, ReviewAction, ReviewStatus};
use tauri::{Manager, Runtime, WebviewWindow};

#[tauri::command]
pub(crate) fn review_local_applicant<R: Runtime>(
    window: WebviewWindow<R>,
    input: ReviewAction,
) -> ReviewStatus {
    if window.label() != "main" {
        return ReviewStatus::Unavailable;
    }
    let Some(reviews) = window.try_state::<ApplicantSetupReviews>() else {
        return ReviewStatus::Unavailable;
    };
    let location = if matches!(
        input,
        ReviewAction::ReviewDistinctNew { .. } | ReviewAction::ReviewNamedNew { .. }
    ) {
        window.path().app_local_data_dir().ok()
    } else {
        None
    };
    reviews.review(input, location.as_deref())
}
