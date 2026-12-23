//! Local form choices for a person's currently open saved goal.
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;
use tauri::{State, WebviewWindow};

use super::Entries;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CriteriaError {
    #[cfg(target_os = "linux")]
    Validation,
    #[cfg(target_os = "linux")]
    Stale,
    Unavailable,
    #[cfg(target_os = "linux")]
    Unknown,
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(all(test, target_os = "linux"))]
pub(super) use linux::Receipt;

#[tauri::command]
pub(crate) async fn read_panta_search_criteria(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: Value,
) -> Result<tauri::ipc::Response, CriteriaError> {
    #[cfg(target_os = "linux")]
    {
        let caller = super::Caller::from_window(&window)?;
        let worker_caller = caller.clone();
        let entries = Arc::clone(&state);
        let receipt = tauri::async_runtime::spawn_blocking(move || {
            entries.read_criteria(&worker_caller, input)
        })
        .await
        .map_err(|_| CriteriaError::Unavailable)??;
        let returning = super::Caller::from_window(&window)?;
        if caller != returning {
            return Err(CriteriaError::Unavailable);
        }
        state.release_criteria(&returning, &receipt)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input);
        Err(CriteriaError::Unavailable)
    }
}

#[tauri::command]
pub(crate) async fn change_panta_search_criteria(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: Value,
) -> Result<tauri::ipc::Response, CriteriaError> {
    #[cfg(target_os = "linux")]
    {
        let caller = super::Caller::from_window(&window)?;
        let worker_caller = caller.clone();
        let entries = Arc::clone(&state);
        let receipt = tauri::async_runtime::spawn_blocking(move || {
            entries.change_criteria(&worker_caller, input)
        })
        .await
        .map_err(|_| CriteriaError::Unknown)??;
        let returning = super::Caller::from_window(&window)?;
        if caller != returning {
            return Err(CriteriaError::Unavailable);
        }
        state.release_criteria(&returning, &receipt)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input);
        Err(CriteriaError::Unavailable)
    }
}
