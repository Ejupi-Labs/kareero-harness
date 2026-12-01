pub mod goal_search;
pub mod goal_search_store;
pub mod goal_search_types;
pub mod goal_store;
pub mod goals;
pub mod listing_fixture;
pub mod profile_fact_store;
pub mod profile_facts;
#[cfg(unix)]
mod sqlite_header;
#[cfg_attr(unix, path = "store_file_unix.rs")]
mod store_file;

use goal_search::SearchService;
use goal_search_types::{
    GetSearchInput, PrepareInput, SearchError, SearchErrorCode, SearchResult, StartInput,
    WithdrawInput, Withdrawal,
};
use goal_store::GoalStore;
use goals::{
    CreateGoalInput, ErrorCode, GetGoalInput, Goal, GoalError, ListSavedGoalsInput, SavedGoalPage,
    Today, normalize_input, validate_id,
};
use profile_fact_store::ProfileFactStore;
use profile_facts::{
    ConfirmationInput, ConfirmationResult, GetProfileFactInput, ProfileError, ProfileErrorCode,
    ProfileField, ProfileGet, ProfileList, normalize, validate_uuid,
};
use std::sync::Arc;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

#[tauri::command]
async fn list_profile_facts(app: tauri::AppHandle) -> Result<ProfileList, ProfileError> {
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| ProfileError::code(ProfileErrorCode::StoreUnavailable))?;
    tauri::async_runtime::spawn_blocking(move || {
        ProfileFactStore::new(path)
            .list()
            .map(|facts| ProfileList { facts })
    })
    .await
    .map_err(|_| ProfileError::code(ProfileErrorCode::StoreUnavailable))?
}

#[tauri::command]
async fn get_profile_fact(
    app: tauri::AppHandle,
    input: serde_json::Value,
) -> Result<ProfileGet, ProfileError> {
    let input: GetProfileFactInput = serde_json::from_value(input)
        .map_err(|_| ProfileError::code(ProfileErrorCode::Validation))?;
    validate_uuid(&input.fact_id, ProfileField::FactId)?;
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| ProfileError::code(ProfileErrorCode::StoreUnavailable))?;
    tauri::async_runtime::spawn_blocking(move || {
        ProfileFactStore::new(path)
            .get(&input.fact_id)
            .map(|fact| ProfileGet { fact })
    })
    .await
    .map_err(|_| ProfileError::code(ProfileErrorCode::StoreUnavailable))?
}

#[tauri::command]
async fn confirm_profile_fact(
    app: tauri::AppHandle,
    input: serde_json::Value,
) -> Result<ConfirmationResult, ProfileError> {
    let input: ConfirmationInput = serde_json::from_value(input)
        .map_err(|_| ProfileError::code(ProfileErrorCode::Validation))?;
    let input = normalize(input)?;
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| ProfileError::code(ProfileErrorCode::SaveNotWritten))?;
    let request_id = input.request_id.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || ProfileFactStore::new(path).confirm(input))
            .await
            .map_err(|_| ProfileError::code(ProfileErrorCode::SaveOutcomeUnknown))?;
    result.map_err(|error| error.settled(&request_id))
}

#[tauri::command]
async fn check_profile_confirmation(
    app: tauri::AppHandle,
    input: serde_json::Value,
) -> Result<ConfirmationResult, ProfileError> {
    let input: ConfirmationInput = serde_json::from_value(input)
        .map_err(|_| ProfileError::code(ProfileErrorCode::Validation))?;
    let input = normalize(input)?;
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| ProfileError::code(ProfileErrorCode::StoreUnavailable))?;
    tauri::async_runtime::spawn_blocking(move || ProfileFactStore::new(path).check(input))
        .await
        .map_err(|_| ProfileError::code(ProfileErrorCode::StoreUnavailable))?
}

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

#[tauri::command]
async fn list_saved_goals(
    app: tauri::AppHandle,
    input: ListSavedGoalsInput,
) -> Result<SavedGoalPage, GoalError> {
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?;
    tauri::async_runtime::spawn_blocking(move || {
        GoalStore::new(path).list_saved_goals(input.after_goal_id.as_deref())
    })
    .await
    .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?
}
#[tauri::command]
async fn prepare_goal_search(
    state: tauri::State<'_, Arc<SearchService>>,
    input: PrepareInput,
) -> Result<goal_search::Preparation, SearchError> {
    let service = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || service.prepare(input))
        .await
        .map_err(|_| SearchError::new(SearchErrorCode::StoreUnavailable))?
}
#[tauri::command]
async fn withdraw_goal_search_review(
    state: tauri::State<'_, Arc<SearchService>>,
    input: WithdrawInput,
) -> Result<Withdrawal, SearchError> {
    let service = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || service.withdraw(input))
        .await
        .map_err(|_| SearchError::new(SearchErrorCode::StoreUnavailable))?
}
#[tauri::command]
async fn start_goal_search(
    state: tauri::State<'_, Arc<SearchService>>,
    input: StartInput,
) -> Result<SearchResult, SearchError> {
    let service = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || service.start(input))
        .await
        .map_err(|_| SearchError::new(SearchErrorCode::StoreUnavailable))?
}
#[tauri::command]
async fn get_goal_search(
    state: tauri::State<'_, Arc<SearchService>>,
    input: GetSearchInput,
) -> Result<SearchResult, SearchError> {
    let service = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || service.get(input))
        .await
        .map_err(|_| SearchError::new(SearchErrorCode::StoreUnavailable))?
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            app.manage(Arc::new(SearchService::new(
                app.path().app_local_data_dir()?,
            )));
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
        .invoke_handler(tauri::generate_handler![
            get_today,
            get_goal,
            create_goal,
            list_saved_goals,
            prepare_goal_search,
            withdraw_goal_search_review,
            start_goal_search,
            get_goal_search,
            list_profile_facts,
            get_profile_fact,
            confirm_profile_fact,
            check_profile_confirmation
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Kareero");
}
