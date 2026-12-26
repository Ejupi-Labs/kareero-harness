//! Unregistered read-only destination recovery and explicit acknowledgement.
#![allow(
    dead_code,
    reason = "The internal recovery boundary is not registered for IPC"
)]
use super::{
    Caller, Entries, Unavailable,
    requests::{Object, request_id},
};
use crate::saved_goal_entries::{RetainedRowKind, RetainedRowStatus};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{State, WebviewWindow};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryInput {
    entry: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckInput {
    entry: String,
    operation: String,
}

impl CheckInput {
    fn ids(&self) -> Result<(Uuid, Uuid), Unavailable> {
        Ok((request_id(&self.entry)?, request_id(&self.operation)?))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AckInput {
    entry: String,
    operation: String,
    consent: String,
}

impl AckInput {
    fn ids(&self) -> Result<(Uuid, Uuid, Uuid), Unavailable> {
        Ok((
            request_id(&self.entry)?,
            request_id(&self.operation)?,
            request_id(&self.consent)?,
        ))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    SaveMatch,
    KeepSource,
}

#[derive(Serialize)]
struct Listed {
    operation: Uuid,
    kind: Kind,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Status {
    Saved,
    SourceKept,
    SourceAlreadyKept,
    SourceRemoved,
    Missing,
}

impl TryFrom<RetainedRowStatus> for Status {
    type Error = Unavailable;

    fn try_from(status: RetainedRowStatus) -> Result<Self, Unavailable> {
        Ok(match status {
            RetainedRowStatus::Saved => Self::Saved,
            RetainedRowStatus::SourceKept => Self::SourceKept,
            RetainedRowStatus::SourceAlreadyKept => Self::SourceAlreadyKept,
            RetainedRowStatus::SourceRemoved => Self::SourceRemoved,
            RetainedRowStatus::Missing => Self::Missing,
            RetainedRowStatus::SourceLimit | RetainedRowStatus::Uncertain => {
                return Err(Unavailable);
            }
        })
    }
}

#[derive(Serialize)]
struct Acknowledgement {
    operation: Uuid,
    consent: Uuid,
    status: Status,
}

fn recheck_caller(window: &WebviewWindow, caller: &Caller) -> Result<(), Unavailable> {
    if Caller::from_window(window)? != *caller {
        return Err(Unavailable);
    }
    Ok(())
}

#[tauri::command]
fn list_retained_destination_checks(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: Object<EntryInput>,
) -> Result<Vec<Listed>, Unavailable> {
    let caller = Caller::from_window(&window)?;
    let handle = request_id(&input.0.entry)?;
    let rows =
        state.list_retained_recovery_with(&caller, handle, || recheck_caller(&window, &caller))?;
    Ok(rows
        .into_iter()
        .map(|(operation, kind)| Listed {
            operation,
            kind: match kind {
                RetainedRowKind::SaveMatch => Kind::SaveMatch,
                RetainedRowKind::KeepSource => Kind::KeepSource,
            },
        })
        .collect())
}

#[tauri::command]
fn check_retained_destination(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: Object<CheckInput>,
) -> Result<Status, Unavailable> {
    let caller = Caller::from_window(&window)?;
    let (handle, operation) = input.0.ids()?;
    state
        .check_retained_recovery_with(
            &caller,
            handle,
            operation,
            || recheck_caller(&window, &caller),
            || (),
        )?
        .try_into()
}

#[tauri::command]
fn review_retained_destination_ack(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: Object<CheckInput>,
) -> Result<Acknowledgement, Unavailable> {
    let caller = Caller::from_window(&window)?;
    let (handle, operation) = input.0.ids()?;
    let (consent, status) =
        state.review_retained_recovery_ack_with(&caller, handle, operation, || {
            recheck_caller(&window, &caller)
        })?;
    Ok(Acknowledgement {
        operation,
        consent,
        status: status.try_into()?,
    })
}

#[tauri::command]
fn ack_retained_destination_check(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: Object<AckInput>,
) -> Result<(), Unavailable> {
    let caller = Caller::from_window(&window)?;
    let (handle, operation, consent) = input.0.ids()?;
    state.ack_retained_recovery_with(
        &caller,
        handle,
        operation,
        consent,
        || recheck_caller(&window, &caller),
        || (),
    )
}

#[tauri::command]
fn cancel_retained_destination_ack(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: Object<AckInput>,
) -> Result<(), Unavailable> {
    let caller = Caller::from_window(&window)?;
    let (handle, operation, consent) = input.0.ids()?;
    state.cancel_retained_recovery_ack_with(&caller, handle, operation, consent, || {
        recheck_caller(&window, &caller)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn recovery_wire_limits_inputs_and_serializes_only_content_free_status() {
        let entry = Uuid::new_v4();
        let operation = Uuid::new_v4();
        let consent = Uuid::new_v4();
        let request = serde_json::from_value::<Object<AckInput>>(json!({
            "entry": entry, "operation": operation, "consent": consent
        }))
        .unwrap();
        assert_eq!(request.0.ids().unwrap(), (entry, operation, consent));
        assert!(
            serde_json::from_value::<Object<AckInput>>(json!([entry, operation, consent])).is_err()
        );
        assert!(
            serde_json::from_value::<Object<CheckInput>>(json!({
                "entry": entry, "operation": operation, "listingId": "foreign"
            }))
            .is_err()
        );
        assert_eq!(
            serde_json::to_value(Acknowledgement {
                operation,
                consent,
                status: Status::SourceRemoved,
            })
            .unwrap(),
            json!({"operation": operation, "consent": consent, "status": "sourceRemoved"})
        );
        assert!(Status::try_from(RetainedRowStatus::Uncertain).is_err());
    }
}
