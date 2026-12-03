use crate::{
    goal_draft_store::GoalDraftStore,
    goal_drafts::{ConfirmDraft, DraftCode, DraftError, DraftReceipt, SelectedDraft},
};
use tauri::Manager;

async fn access<T: Send + 'static>(
    app: tauri::AppHandle,
    operation: impl FnOnce(GoalDraftStore) -> Result<T, DraftError> + Send + 'static,
) -> Result<T, DraftError> {
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| DraftCode::Unavailable)?;
    tauri::async_runtime::spawn_blocking(move || operation(GoalDraftStore::new(path)))
        .await
        .map_err(|_| DraftCode::Unavailable)?
}

#[tauri::command]
pub async fn read_pending_goal_draft(
    app: tauri::AppHandle,
) -> Result<Option<DraftReceipt>, DraftError> {
    access(app, |store| store.pending()).await
}

#[tauri::command]
pub async fn check_goal_draft(
    app: tauri::AppHandle,
    request_id: String,
) -> Result<Option<DraftReceipt>, DraftError> {
    access(app, move |store| store.lookup(&request_id)).await
}

#[tauri::command]
pub async fn confirm_goal_draft(
    app: tauri::AppHandle,
    input: ConfirmDraft,
) -> Result<DraftReceipt, DraftError> {
    access(app, move |store| store.confirm(input)).await
}

#[tauri::command]
pub async fn decline_goal_draft(
    app: tauri::AppHandle,
    input: SelectedDraft,
) -> Result<DraftReceipt, DraftError> {
    access(app, move |store| store.decline(input)).await
}
