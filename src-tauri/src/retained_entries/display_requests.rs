//! Deliberate first-page display and its local actions. These handlers are unregistered.
#![allow(
    dead_code,
    reason = "The deliberate retained actions have no registered invocation"
)]

use super::{Caller, Entries, Unavailable, command_bridge::on_worker};
use crate::saved_goal_entries::{RetainedRowKind, RetainedRowStatus};
use panta_source::{AccessError, RetainedForgetStatus};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::{State, WebviewWindow, ipc::Request};
use uuid::Uuid;

// A derived struct also accepts a sequence. Only a named JSON map is a wire input.
macro_rules! object_input {
    ($name:ident { $($field:ident: $type:ty),+ $(,)? }) => {
        pub(super) struct $name { $($field: $type),+ }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase", deny_unknown_fields)]
                struct Wire { $($field: $type),+ }

                struct Object;
                impl<'de> serde::de::Visitor<'de> for Object {
                    type Value = $name;
                    fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        out.write_str("a retained request object")
                    }

                    fn visit_map<M: serde::de::MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                        let wire = Wire::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
                        Ok($name { $($field: wire.$field),+ })
                    }
                }
                deserializer.deserialize_map(Object)
            }
        }
    };
}

#[derive(Deserialize)]
#[serde(try_from = "String")]
struct RowKind(RetainedRowKind);

impl TryFrom<String> for RowKind {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "saveMatch" => Ok(Self(RetainedRowKind::SaveMatch)),
            "keepSource" => Ok(Self(RetainedRowKind::KeepSource)),
            _ => Err("unrecognized retained row action"),
        }
    }
}

object_input!(DisplayFirstInput {
    entry: String,
    collection: String,
    original_read: String
});
object_input!(DisplayInput {
    entry: String,
    display: String
});
object_input!(RowInput {
    entry: String,
    display: String,
    operation: String,
    kind: RowKind
});
object_input!(ForgetInput {
    entry: String,
    display: String,
    operation: String
});
object_input!(ForgetCheckInput {
    entry: String,
    collection: String,
    original_read: String,
    operation: String
});

fn check_caller(
    caller: &Caller,
    returning: impl FnOnce() -> Result<Caller, Unavailable>,
) -> Result<(), AccessError> {
    if returning().as_ref().is_ok_and(|current| current == caller) {
        Ok(())
    } else {
        Err(AccessError::NoCurrentReview)
    }
}

fn recheck_entry(
    entries: &Entries,
    caller: &Caller,
    entry: Uuid,
    returning: impl FnOnce() -> Result<Caller, Unavailable>,
) -> Result<(), Unavailable> {
    check_caller(caller, returning).map_err(|_| Unavailable)?;
    entries.get(caller, entry).map(|_| ())
}

fn id(value: &str) -> Result<Uuid, Unavailable> {
    let parsed = Uuid::parse_str(value).map_err(|_| Unavailable)?;
    if parsed.get_version_num() == 4
        && parsed.get_variant() == uuid::Variant::RFC4122
        && parsed.hyphenated().to_string() == value
    {
        Ok(parsed)
    } else {
        Err(Unavailable)
    }
}

fn kind_tag(kind: RetainedRowKind) -> &'static str {
    match kind {
        RetainedRowKind::SaveMatch => "saveMatch",
        RetainedRowKind::KeepSource => "keepSource",
    }
}

pub(super) fn display_first(
    entries: &Entries,
    caller: &Caller,
    returning: impl FnOnce() -> Result<Caller, Unavailable>,
    input: DisplayFirstInput,
) -> Result<Value, Unavailable> {
    let entry = id(&input.entry)?;
    let selection = (id(&input.collection)?, id(&input.original_read)?);
    let computed = entries.compute_first_result(caller, entry, selection)?;
    let (reply, _, _) = entries.release_first_encoded(
        caller,
        entry,
        selection,
        computed,
        |mut reply, display, rows, can_forget| {
            check_caller(caller, returning)?;
            let value = reply
                .as_object_mut()
                .ok_or(AccessError::LocalStateUnavailable)?;
            let actions: Vec<_> = rows.iter().map(|row| json!({
                "operation": row.operation, "kind": kind_tag(row.kind), "listingId": row.listing,
            })).collect();
            value.insert("display".into(), json!(display));
            value.insert("canForget".into(), json!(can_forget));
            value.insert("actions".into(), json!(actions));
            Ok(reply)
        },
    )?;
    Ok(reply)
}

pub(super) fn dismiss_display(
    entries: &Entries,
    caller: &Caller,
    returning: impl FnOnce() -> Result<Caller, Unavailable>,
    input: DisplayInput,
) -> Result<(), Unavailable> {
    let entry = id(&input.entry)?;
    entries.dismiss_retained_display(caller, entry, id(&input.display)?)?;
    recheck_entry(entries, caller, entry, returning)
}

pub(super) fn keep_row(
    entries: &Entries,
    caller: &Caller,
    returning: impl FnOnce() -> Result<Caller, Unavailable>,
    input: RowInput,
) -> Result<&'static str, Unavailable> {
    let entry = id(&input.entry)?;
    let display = id(&input.display)?;
    let reference = entries.retained_row_reference(
        caller,
        entry,
        display,
        id(&input.operation)?,
        input.kind.0,
    )?;
    // The effect path rechecks the exact reference and consumes it under the owner lock.
    let result = entries.keep_retained_row(caller, entry, display, &reference)?;
    recheck_entry(entries, caller, entry, returning)?;
    Ok(match result {
        RetainedRowStatus::Saved => "saved",
        RetainedRowStatus::SourceKept => "sourceKept",
        RetainedRowStatus::SourceAlreadyKept => "sourceAlreadyKept",
        RetainedRowStatus::SourceRemoved => "sourceRemoved",
        RetainedRowStatus::SourceLimit => "sourceLimit",
        RetainedRowStatus::Missing => "missing",
        RetainedRowStatus::Uncertain => "uncertain",
    })
}

pub(super) fn review_forget(
    entries: &Entries,
    caller: &Caller,
    returning: impl FnOnce() -> Result<Caller, Unavailable>,
    input: DisplayInput,
) -> Result<Value, Unavailable> {
    entries.review_retained_forget_with(
        caller,
        id(&input.entry)?,
        id(&input.display)?,
        |proposal| {
            check_caller(caller, returning)?;
            Ok(json!({
                "operation": proposal.reference.operation,
                "goalTitle": proposal.goal_title,
                "brief": proposal.brief,
                "scope": {
                    "collection": proposal.reference.collection,
                    "originalRead": proposal.reference.consent,
                    "pages": 1,
                },
            }))
        },
    )
}

pub(super) fn cancel_forget(
    entries: &Entries,
    caller: &Caller,
    returning: impl FnOnce() -> Result<Caller, Unavailable>,
    input: ForgetInput,
) -> Result<(), Unavailable> {
    let entry = id(&input.entry)?;
    let display = id(&input.display)?;
    let reference =
        entries.retained_removal_reference(caller, entry, display, id(&input.operation)?)?;
    entries.cancel_retained_forget(caller, entry, display, reference)?;
    recheck_entry(entries, caller, entry, returning)
}

pub(super) fn confirm_forget(
    entries: &Entries,
    caller: &Caller,
    returning: impl FnOnce() -> Result<Caller, Unavailable>,
    input: ForgetInput,
) -> Result<&'static str, Unavailable> {
    let entry = id(&input.entry)?;
    let display = id(&input.display)?;
    let reference =
        entries.retained_removal_reference(caller, entry, display, id(&input.operation)?)?;
    let result = entries.confirm_retained_forget(caller, entry, display, reference)?;
    recheck_entry(entries, caller, entry, returning)?;
    Ok(removal_status(result))
}

pub(super) fn check_forget(
    entries: &Entries,
    caller: &Caller,
    returning: impl FnOnce() -> Result<Caller, Unavailable>,
    input: ForgetCheckInput,
) -> Result<&'static str, Unavailable> {
    let entry = id(&input.entry)?;
    let selection = (id(&input.collection)?, id(&input.original_read)?);
    let status = entries.check_retained_forget_selection(
        caller,
        entry,
        selection,
        id(&input.operation)?,
        || check_caller(caller, returning),
    )?;
    Ok(removal_status(status))
}

fn removal_status(result: RetainedForgetStatus) -> &'static str {
    match result {
        RetainedForgetStatus::Confirmed => "confirmed",
        RetainedForgetStatus::Uncertain => "uncertain",
    }
}

// Only the isolated qualification package may install these commands.
#[tauri::command]
pub(crate) async fn display_retained_panta_first(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<Value, Unavailable> {
    on_worker(
        window,
        state,
        request,
        |entries, caller, window, input: DisplayFirstInput| {
            display_first(entries, caller, || Caller::from_window(window), input)
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn dismiss_retained_panta_display(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<(), Unavailable> {
    on_worker(
        window,
        state,
        request,
        |entries, caller, window, input: DisplayInput| {
            dismiss_display(entries, caller, || Caller::from_window(window), input)
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn keep_retained_panta_row(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<&'static str, Unavailable> {
    on_worker(
        window,
        state,
        request,
        |entries, caller, window, input: RowInput| {
            keep_row(entries, caller, || Caller::from_window(window), input)
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn review_retained_panta_forget(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<Value, Unavailable> {
    on_worker(
        window,
        state,
        request,
        |entries, caller, window, input: DisplayInput| {
            review_forget(entries, caller, || Caller::from_window(window), input)
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn cancel_retained_panta_forget(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<(), Unavailable> {
    on_worker(
        window,
        state,
        request,
        |entries, caller, window, input: ForgetInput| {
            cancel_forget(entries, caller, || Caller::from_window(window), input)
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn confirm_retained_panta_forget(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<&'static str, Unavailable> {
    on_worker(
        window,
        state,
        request,
        |entries, caller, window, input: ForgetInput| {
            confirm_forget(entries, caller, || Caller::from_window(window), input)
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn check_retained_panta_forget(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
) -> Result<&'static str, Unavailable> {
    on_worker(
        window,
        state,
        request,
        |entries, caller, window, input: ForgetCheckInput| {
            check_forget(entries, caller, || Caller::from_window(window), input)
        },
    )
    .await
}
