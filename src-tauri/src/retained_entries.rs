//! Passive Panta provider policy for Direct goal and person-operated Agent search routes.
#[cfg(target_os = "linux")]
mod first_result;

use crate::saved_goal_entries::{
    Caller, Entries, Entry, EntryInput, Move, Route, Unavailable, handle, transition,
};
use panta_source::{
    AccessError, CurrentRetainedGoal, RetainedSearchHeader, RetainedSearches, RetainedShelfOrigin,
};
use serde::Serialize;
use std::sync::Arc;
use tauri::{State, WebviewWindow};
use uuid::Uuid;

#[derive(Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CollectionHeader {
    collection: String,
    original_read: String,
    brief_id: String,
    brief: panta_source::ReviewedBrief,
    created: i64,
}

struct ComputedShelf {
    origin: RetainedShelfOrigin,
    rows: Vec<CollectionHeader>,
}

fn collection_headers(records: Vec<RetainedSearchHeader>) -> Vec<CollectionHeader> {
    records
        .into_iter()
        .map(|record| CollectionHeader {
            collection: record.collection.to_string(),
            original_read: record.start_consent.to_string(),
            brief_id: record.brief_id.to_string(),
            brief: record.brief,
            created: record.created,
        })
        .collect()
}

impl Entries {
    fn list(
        &self,
        caller: &Caller,
        handle: Uuid,
        before_return: impl FnOnce(),
    ) -> Result<ComputedShelf, Unavailable> {
        let entry = self.get(caller, handle)?;
        if !matches!(entry.route, Route::Direct | Route::AgentSearch { .. }) {
            return Err(Unavailable);
        }
        let current = || self.get(caller, handle).is_ok();
        let result = entry.goal.read(current, |saved| {
            if saved != entry.opened {
                return Err(Unavailable);
            }
            let computed = entry.with_current(current, |active| {
                let origin = active.pin_shelf()?;
                let rows = active
                    .with_original_list(&origin, |records| Ok(collection_headers(records)))?;
                Ok(ComputedShelf { origin, rows })
            })?;
            before_return();
            Ok(computed)
        })?;
        self.get(caller, handle)?;
        Ok(result)
    }

    /// Reopen the original goal under held owner state. Only the exact still-visible
    /// projection is encoded for IPC, inside this final native reply boundary.
    fn release_list(
        &self,
        caller: &Caller,
        handle: Uuid,
        computed: ComputedShelf,
    ) -> Result<tauri::ipc::Response, Unavailable> {
        self.with_locked_entry(caller, handle, |entry| {
            if !matches!(entry.route, Route::Direct | Route::AgentSearch { .. }) {
                return Err(Unavailable);
            }
            let response = entry.goal.read(
                || true,
                |saved| {
                    if saved != entry.opened {
                        return Err(Unavailable);
                    }
                    entry.with_current(
                        || true,
                        |active| {
                            active.with_original_list(&computed.origin, |records| {
                                let current = collection_headers(records);
                                if current != computed.rows {
                                    return Err(AccessError::NoCurrentReview);
                                }
                                serde_json::to_string(&current)
                                    .map(tauri::ipc::Response::new)
                                    .map_err(|_| AccessError::LocalStateUnavailable)
                            })
                        },
                    )
                },
            )?;
            entry.with_current(
                || true,
                |active| active.verify_shelf_origin(&computed.origin),
            )?;
            Ok(response)
        })
    }
}

impl Entry {
    fn with_current<T>(
        &self,
        current: impl Fn() -> bool,
        action: impl FnOnce(&mut CurrentRetainedGoal<'_>) -> Result<T, AccessError>,
    ) -> Result<T, Unavailable> {
        RetainedSearches::new(&self.caller.profile)
            .with_current_goal(
                self.goal.id,
                |profile, goal| {
                    if profile == self.caller.profile && goal == self.goal.id && current() {
                        Ok(())
                    } else {
                        Err(panta_source::AccessError::NoCurrentReview)
                    }
                },
                action,
            )
            .map_err(|_| Unavailable)
    }
}

#[tauri::command]
pub(crate) async fn enter_agent_panta_search(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<String, Unavailable> {
    transition(window, &state, input, Move::OpenSearch).await
}
#[tauri::command]
pub(crate) async fn list_retained_panta_collections(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    let caller = Caller::from_window(&window)?;
    let handle = handle(input)?;
    let entries = Arc::clone(&state);
    let worker_caller = caller.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || entries.list(&worker_caller, handle, || ()))
            .await
            .map_err(|_| Unavailable)??;
    let returning_caller = Caller::from_window(&window)?;
    if caller != returning_caller {
        return Err(Unavailable);
    }
    state.release_list(&returning_caller, handle, result)
}

#[cfg(all(test, target_os = "linux"))]
mod tests;

// Test-first comparison using the existing shelf boundary without classification.
#[cfg(all(test, target_os = "linux"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RetainedEligibility {
    Fresh,
    Protected,
    Ordinary,
}

#[cfg(all(test, target_os = "linux"))]
impl Entries {
    fn compute_retained_eligibility(
        &self,
        caller: &Caller,
        handle: Uuid,
    ) -> Result<ComputedShelf, Unavailable> {
        self.list(caller, handle, || ())
    }

    fn release_retained_eligibility(
        &self,
        caller: &Caller,
        handle: Uuid,
        pending: ComputedShelf,
    ) -> Result<RetainedEligibility, Unavailable> {
        self.release_list(caller, handle, pending)?;
        Ok(RetainedEligibility::Ordinary)
    }
}
