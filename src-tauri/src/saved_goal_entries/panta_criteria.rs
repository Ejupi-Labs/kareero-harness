//! Local form choices for a person's currently open saved goal.
use serde::Serialize;
#[cfg(target_os = "linux")]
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
    /// A later version of Kareero wrote the saved record.
    #[cfg(target_os = "linux")]
    Later,
    /// The saved record is damaged, unsafe or another goal's, and stays as it is.
    #[cfg(target_os = "linux")]
    Unreadable,
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(all(test, target_os = "linux"))]
pub(super) use linux::Receipt;

/// Inspect the whole invoke envelope so a second anchor outside `input`
/// cannot be ignored. Tauri supplies the original parsed JSON body.
#[cfg(target_os = "linux")]
pub(super) fn criteria_input(body: &tauri::ipc::InvokeBody) -> Option<&Value> {
    let tauri::ipc::InvokeBody::Json(payload) = body else {
        return None;
    };
    let envelope = payload.as_object().filter(|map| map.len() == 1)?;
    envelope.get("input").filter(|input| input.is_object())
}

#[tauri::command]
pub(crate) async fn read_panta_search_criteria(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: tauri::ipc::Request<'_>,
) -> Result<tauri::ipc::Response, CriteriaError> {
    #[cfg(target_os = "linux")]
    {
        let caller = super::Caller::from_window(&window)?;
        let input = criteria_input(request.body())
            .cloned()
            .ok_or(CriteriaError::Unavailable)?;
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
        let _ = (window, state, request);
        Err(CriteriaError::Unavailable)
    }
}

#[tauri::command]
pub(crate) async fn change_panta_search_criteria(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: tauri::ipc::Request<'_>,
) -> Result<tauri::ipc::Response, CriteriaError> {
    #[cfg(target_os = "linux")]
    {
        let caller = super::Caller::from_window(&window)?;
        let input = criteria_input(request.body())
            .cloned()
            .ok_or(CriteriaError::Validation)?;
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
        let _ = (window, state, request);
        Err(CriteriaError::Unavailable)
    }
}
