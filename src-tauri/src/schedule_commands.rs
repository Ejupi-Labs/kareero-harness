use crate::search_schedule::{
    self as schedule, Change, GrantInput, GrantReview, GrantReviews, ReviewedGrant, Selection, View,
};
use serde::Deserialize;
use std::{path::PathBuf, sync::mpsc, time::Duration};
use tauri::{Emitter, EventTarget, Manager};

fn dir(app: &tauri::AppHandle) -> Result<PathBuf, &'static str> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| "schedule_store_unavailable")
}
fn joined(_: tauri::Error) -> &'static str {
    "schedule_store_unavailable"
}

#[tauri::command]
pub async fn get_local_search_schedule(
    app: tauri::AppHandle,
    goal_id: String,
) -> Result<View, &'static str> {
    let dir = dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || schedule::view(&dir, &goal_id))
        .await
        .map_err(joined)?
}
#[tauri::command]
pub async fn prepare_local_search_grant(
    app: tauri::AppHandle,
    state: tauri::State<'_, GrantReviews>,
    input: GrantInput,
) -> Result<GrantReview, &'static str> {
    state.prepare(&dir(&app)?, input)
}
#[tauri::command]
pub fn dismiss_local_search_grant(
    state: tauri::State<'_, GrantReviews>,
    input: ReviewedGrant,
) -> bool {
    state.take(&input).is_ok()
}
#[tauri::command]
pub async fn grant_local_search(
    app: tauri::AppHandle,
    state: tauri::State<'_, GrantReviews>,
    input: ReviewedGrant,
) -> Result<(), &'static str> {
    state.confirm(&dir(&app)?, &input, schedule::now())
}
#[tauri::command]
pub async fn change_local_search_schedule(
    app: tauri::AppHandle,
    selection: Selection,
    change: Change,
) -> Result<(), &'static str> {
    let dir = dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        schedule::change(&dir, selection, change, schedule::now())
    })
    .await
    .map_err(joined)?
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Check {
    selection: Selection,
    request_id: String,
}
#[tauri::command]
pub async fn check_saved_listings(app: tauri::AppHandle, input: Check) -> Result<(), &'static str> {
    let dir = dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        schedule::manual(&dir, input.selection, &input.request_id)
    })
    .await
    .map_err(joined)?
}

pub fn worker(
    dir: PathBuf,
    cadence: Duration,
    updated: impl Fn(Vec<String>) + Send + 'static,
) -> mpsc::Sender<()> {
    let (stop, rx) = mpsc::channel();
    std::thread::spawn(move || {
        loop {
            if let Ok(goals) = schedule::tick(&dir, schedule::now())
                && !goals.is_empty()
            {
                updated(goals);
            }
            if !matches!(
                rx.recv_timeout(cadence),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                break;
            }
        }
    });
    stop
}

pub struct ScheduleLifetime(pub(crate) mpsc::Sender<()>);
impl Drop for ScheduleLifetime {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}
pub fn start<R: tauri::Runtime>(app: &tauri::App<R>) -> tauri::Result<()> {
    app.manage(GrantReviews::default());
    let dir = app.path().app_local_data_dir()?;
    let handle = app.handle().clone();
    app.manage(ScheduleLifetime(worker(
        dir,
        Duration::from_secs(10),
        move |goals| {
            for id in goals {
                let _ = handle.emit_to(
                    EventTarget::webview_window("main"),
                    "local-search-completed",
                    id,
                );
            }
        },
    )));
    Ok(())
}
