//! Main-window entry to the native applicant Review.
mod owner;
#[cfg(target_os = "linux")]
mod writing_command;
pub(crate) use owner::{
    ApplicantReviewPresentation, ApplicantSetupReviews, ReviewAction, ReviewStatus,
};
#[cfg(target_os = "linux")]
pub(crate) use owner::{FreshWritingSetup, NamedRegistryPreparation};
use tauri::{Manager, Runtime, WebviewWindow};

// The command's worker and parser are shared with the isolated native
// caller. Ordinary command registration and window permission are separate.
#[cfg(target_os = "linux")]
#[allow(
    dead_code,
    reason = "The isolated command is checked before window registration"
)]
#[tauri::command]
pub(crate) async fn manage_writing_preference<R: Runtime>(
    window: WebviewWindow<R>,
    input: writing_command::WritingCommandInput,
) -> Option<writing_command::WritingCommandReply> {
    let owner = window.try_state::<ApplicantSetupReviews>()?.inner().clone();
    match writing_command::admit(window.label(), &owner, input)? {
        writing_command::WritingAdmission::Reply(reply) => Some(reply),
        writing_command::WritingAdmission::Work(work) => {
            let config = window.path().app_config_dir().ok();
            let workspace = window.path().app_local_data_dir().ok();
            tauri::async_runtime::spawn_blocking(move || {
                work.run(&owner, config.as_deref().zip(workspace.as_deref()), |_| {
                    Ok(())
                })
            })
            .await
            .ok()
        }
    }
}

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
        ReviewAction::ReviewDistinctNew { .. }
            | ReviewAction::ReviewNamedNew { .. }
            | ReviewAction::ReviewNamedNewForWriting { .. }
    ) {
        window.path().app_local_data_dir().ok()
    } else {
        None
    };
    let config = window.path().app_config_dir().ok();
    if matches!(
        input,
        ReviewAction::ReviewNamedNew { .. } | ReviewAction::ReviewNamedNewForWriting { .. }
    ) && config.is_none()
    {
        return ReviewStatus::Unavailable;
    }
    reviews.review_for_window(input, location.as_deref(), config.as_deref())
}
