//! Passive Panta provider policy for Direct goal and person-operated Agent search routes.
#[cfg(target_os = "linux")]
mod first_result;
#[cfg(target_os = "linux")]
pub(crate) mod recovery_requests;
#[cfg(target_os = "linux")]
pub(crate) mod requests;

#[cfg(target_os = "linux")]
mod command_bridge;
#[cfg(target_os = "linux")]
pub(crate) mod display_requests;

use crate::saved_goal_entries::{
    Caller, Entries, Entry, EntryInput, Move, Route, Unavailable, handle, transition,
};
#[cfg(target_os = "linux")]
use panta_source::RetainedEligibility;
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

#[cfg(target_os = "linux")]
#[allow(
    dead_code,
    reason = "The internal eligibility probe is not registered for IPC"
)]
struct ComputedEligibility {
    owner: Entry,
    handle: Uuid,
    origin: RetainedShelfOrigin,
    kind: RetainedEligibility,
}

#[cfg(target_os = "linux")]
#[allow(
    dead_code,
    reason = "The internal eligibility probe is not registered for IPC"
)]
impl Entries {
    fn compute_retained_eligibility(
        &self,
        caller: &Caller,
        handle: Uuid,
    ) -> Result<ComputedEligibility, Unavailable> {
        let owner = self.get(caller, handle)?;
        let current = || self.get(caller, handle).is_ok();
        let (origin, kind) = owner.with_original_retained(current, |active| {
            let origin = active.pin_shelf()?;
            let kind = active.retained_eligibility(&origin)?;
            Ok((origin, kind))
        })?;
        self.get(caller, handle)?;
        Ok(ComputedEligibility {
            owner,
            handle,
            origin,
            kind,
        })
    }

    fn release_retained_eligibility(
        &self,
        caller: &Caller,
        handle: Uuid,
        pending: ComputedEligibility,
    ) -> Result<RetainedEligibility, Unavailable> {
        if &pending.owner.caller != caller || pending.handle != handle {
            return Err(Unavailable);
        }
        self.with_locked_entry(caller, handle, |entry| {
            if !Arc::ptr_eq(&entry.goal, &pending.owner.goal) {
                return Err(Unavailable);
            }
            entry.with_original_retained(
                || true,
                |active| {
                    let kind = active.retained_eligibility(&pending.origin)?;
                    if kind != pending.kind {
                        return Err(AccessError::NoCurrentReview);
                    }
                    Ok(kind)
                },
            )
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
