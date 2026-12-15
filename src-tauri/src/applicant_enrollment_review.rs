//! Main-window entry to the native applicant Review.
mod owner;
#[cfg(target_os = "linux")]
pub(crate) use owner::NamedRegistryPreparation;
pub(crate) use owner::{
    ApplicantReviewPresentation, ApplicantSetupReviews, ReviewAction, ReviewStatus,
};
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
    let config = window.path().app_config_dir().ok();
    if matches!(input, ReviewAction::ReviewNamedNew { .. }) && config.is_none() {
        return ReviewStatus::Unavailable;
    }
    reviews.review_for_window(input, location.as_deref(), config.as_deref())
}
