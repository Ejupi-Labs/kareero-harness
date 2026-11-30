pub mod goal_store;
pub mod goals;

use goal_store::GoalStore;
use goals::{
    CreateGoalInput, ErrorCode, GetGoalInput, Goal, GoalError, Today, normalize_input, validate_id,
};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

#[tauri::command]
async fn get_today(app: tauri::AppHandle) -> Result<Today, GoalError> {
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?;
    tauri::async_runtime::spawn_blocking(move || GoalStore::new(path).get_today())
        .await
        .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?
}

#[tauri::command]
async fn get_goal(app: tauri::AppHandle, input: GetGoalInput) -> Result<Goal, GoalError> {
    validate_id(&input.id)?;
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?;
    tauri::async_runtime::spawn_blocking(move || GoalStore::new(path).get_goal(&input.id))
        .await
        .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?
}

#[tauri::command]
async fn create_goal(app: tauri::AppHandle, input: CreateGoalInput) -> Result<Goal, GoalError> {
    let input = normalize_input(input)?;
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| GoalError::code(ErrorCode::SaveNotWritten))?;
    tauri::async_runtime::spawn_blocking(move || GoalStore::new(path).create_goal(input))
        .await
        .map_err(|_| GoalError::code(ErrorCode::SaveOutcomeUnknown))?
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Kareero")
                .inner_size(960.0, 700.0)
                .min_inner_size(600.0, 480.0)
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .on_navigation(|url| {
                    let bundled = (url.scheme() == "tauri" && url.host_str() == Some("localhost"))
                        || (matches!(url.scheme(), "http" | "https")
                            && url.host_str() == Some("tauri.localhost")
                            && url.port().is_none());
                    let development = cfg!(debug_assertions)
                        && url.scheme() == "http"
                        && url.host_str() == Some("127.0.0.1")
                        && url.port() == Some(1420);
                    bundled || development
                })
                .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_today, get_goal, create_goal])
        .run(tauri::generate_context!())
        .expect("failed to run Kareero");
}
