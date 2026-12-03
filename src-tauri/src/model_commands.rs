use crate::{
    model_proposals::{self as proposals, LocalModel, ModelReviews, Proposal, Result, Review},
    model_transport::ModelServer,
};
use std::path::PathBuf;
use tauri::{Manager, State};

fn directory(app: &tauri::AppHandle) -> Result<PathBuf> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| "store_unavailable")
}
#[tauri::command]
pub async fn get_goal_model(app: tauri::AppHandle, goal_id: String) -> Result<Option<LocalModel>> {
    let dir = directory(&app)?;
    proposals::goal(&dir, &goal_id)?;
    proposals::preference(&dir, &goal_id)
}
#[tauri::command]
pub async fn inspect_goal_model(
    app: tauri::AppHandle,
    goal_id: String,
    port: u16,
) -> Result<LocalModel> {
    proposals::goal(&directory(&app)?, &goal_id)?;
    ModelServer::new(port)?.inspect().await
}
#[tauri::command]
pub async fn select_goal_model(
    app: tauri::AppHandle,
    goal_id: String,
    model: LocalModel,
) -> Result<()> {
    let dir = directory(&app)?;
    proposals::goal(&dir, &goal_id)?;
    let actual = ModelServer::new(model.port)?.inspect().await?;
    if actual != model {
        return Err("model_changed");
    }
    proposals::store_choice(&dir, &goal_id, actual)
}
#[tauri::command]
pub async fn review_goal_proposal(
    app: tauri::AppHandle,
    state: State<'_, ModelReviews>,
    goal_id: String,
    include_aim: bool,
) -> Result<Review> {
    state.prepare(&directory(&app)?, &goal_id, include_aim)
}
#[tauri::command]
pub fn dismiss_goal_proposal(
    state: State<'_, ModelReviews>,
    goal_id: String,
    review_id: String,
) -> bool {
    state.take(&goal_id, &review_id).is_ok()
}
#[tauri::command]
pub async fn generate_goal_proposal(
    app: tauri::AppHandle,
    state: State<'_, ModelReviews>,
    goal_id: String,
    review_id: String,
) -> Result<Proposal> {
    crate::model_transport::generate(&directory(&app)?, &state, &goal_id, &review_id).await
}
