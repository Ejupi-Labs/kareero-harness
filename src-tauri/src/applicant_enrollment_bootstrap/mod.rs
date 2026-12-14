//! Prepare a specifically reviewed new applicant's registry objects. This
//! command cannot enroll or select an applicant and never issues a receipt.
use serde::{Deserialize, Serialize};
use tauri::{Runtime, WebviewWindow};
use uuid::Uuid;

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "linux")]
pub(crate) struct ApplicantPreparationOwner(pub std::sync::Arc<dyn linux::PreparationOwner>);

#[derive(Clone, Copy, Deserialize)]
enum RequestedAction {
    #[serde(rename = "check_original_preparation")]
    Check,
    #[serde(rename = "confirm_reviewed_preparation")]
    Confirm,
    #[serde(rename = "continue_original_preparation")]
    Continue,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PreparationInput {
    version: u8,
    #[cfg_attr(
        not(target_os = "linux"),
        expect(
            dead_code,
            reason = "Every valid action stays held without a native preparation owner"
        )
    )]
    action: RequestedAction,
    operation_id: Uuid,
    context_id: Uuid,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum PreparationReply {
    #[cfg(target_os = "linux")]
    Provisional {
        state: linux::PreparationStatus,
    },
    Held,
}

#[tauri::command]
pub(crate) async fn prepare_applicant_registry<R: Runtime>(
    window: WebviewWindow<R>,
    input: PreparationInput,
) -> PreparationReply {
    if window.label() != "main"
        || input.version != 1
        || input.operation_id.is_nil()
        || input.context_id.is_nil()
    {
        return PreparationReply::Held;
    }
    #[cfg(target_os = "linux")]
    {
        use tauri::Manager;
        let owner: std::sync::Arc<dyn linux::PreparationOwner> = if let Some(owner) =
            window.try_state::<ApplicantPreparationOwner>()
        {
            std::sync::Arc::clone(&owner.0)
        } else if let Some(reviews) = window.try_state::<linux::anchor::NativeApplicantReviews>() {
            let Ok(app_config) = window.path().app_config_dir() else {
                return PreparationReply::Held;
            };
            std::sync::Arc::new(linux::anchor::AccountControlOwner {
                app_config,
                reviews: std::sync::Arc::clone(&reviews.0),
            })
        } else {
            return PreparationReply::Held;
        };
        let Ok(workspace) = window.path().app_local_data_dir() else {
            return PreparationReply::Held;
        };
        if !workspace.is_absolute() {
            return PreparationReply::Held;
        }
        let action = match input.action {
            RequestedAction::Check => linux::Action::Check,
            RequestedAction::Confirm => linux::Action::Confirm,
            RequestedAction::Continue => linux::Action::Continue,
        };
        match tauri::async_runtime::spawn_blocking(move || {
            linux::apply(
                owner.as_ref(),
                &workspace,
                *input.operation_id.as_bytes(),
                *input.context_id.as_bytes(),
                action,
            )
        })
        .await
        {
            Ok(linux::PreparationStatus::Unconfirmed) | Err(_) => PreparationReply::Held,
            Ok(state) => PreparationReply::Provisional { state },
        }
    }
    #[cfg(not(target_os = "linux"))]
    PreparationReply::Held
}
