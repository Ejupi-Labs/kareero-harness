//! Deliberate first-page display and its local actions. These handlers are unregistered.
#![allow(
    dead_code,
    reason = "The deliberate retained actions have no registered invocation"
)]

use super::{Caller, Entries, Unavailable};
use crate::saved_goal_entries::{RetainedRowKind, RetainedRowStatus};
use panta_source::{AccessError, RetainedForgetStatus};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DisplayFirstInput {
    entry: String,
    collection: String,
    original_read: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DisplayInput {
    entry: String,
    display: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum RowKind {
    SaveMatch,
    KeepSource,
}

impl From<RowKind> for RetainedRowKind {
    fn from(value: RowKind) -> Self {
        match value {
            RowKind::SaveMatch => Self::SaveMatch,
            RowKind::KeepSource => Self::KeepSource,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RowInput {
    entry: String,
    display: String,
    operation: String,
    kind: RowKind,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ForgetInput {
    entry: String,
    display: String,
    operation: String,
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
        |mut reply, display, rows| {
            let value = reply
                .as_object_mut()
                .ok_or(AccessError::LocalStateUnavailable)?;
            let actions: Vec<_> = rows.iter().map(|row| json!({
                "operation": row.operation, "kind": kind_tag(row.kind), "listingId": row.listing,
            })).collect();
            value.insert("display".into(), json!(display));
            value.insert("actions".into(), json!(actions));
            Ok(reply)
        },
    )?;
    Ok(reply)
}

pub(super) fn dismiss_display(
    entries: &Entries,
    caller: &Caller,
    input: DisplayInput,
) -> Result<(), Unavailable> {
    entries.dismiss_retained_display(caller, id(&input.entry)?, id(&input.display)?)
}

pub(super) fn keep_row(
    entries: &Entries,
    caller: &Caller,
    input: RowInput,
) -> Result<&'static str, Unavailable> {
    let entry = id(&input.entry)?;
    let display = id(&input.display)?;
    let reference = entries.retained_row_reference(
        caller,
        entry,
        display,
        id(&input.operation)?,
        input.kind.into(),
    )?;
    // The effect path rechecks the exact reference and consumes it under the owner lock.
    let result = entries.keep_retained_row(caller, entry, display, &reference)?;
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
    input: DisplayInput,
) -> Result<Value, Unavailable> {
    let proposal =
        entries.review_retained_forget(caller, id(&input.entry)?, id(&input.display)?)?;
    Ok(json!({
        "operation": proposal.reference.operation, "goalTitle": proposal.goal_title, "brief": proposal.brief,
    }))
}

pub(super) fn cancel_forget(
    entries: &Entries,
    caller: &Caller,
    input: ForgetInput,
) -> Result<(), Unavailable> {
    let entry = id(&input.entry)?;
    let display = id(&input.display)?;
    let reference =
        entries.retained_removal_reference(caller, entry, display, id(&input.operation)?)?;
    entries.cancel_retained_forget(caller, entry, display, reference)
}

pub(super) fn confirm_forget(
    entries: &Entries,
    caller: &Caller,
    input: ForgetInput,
) -> Result<&'static str, Unavailable> {
    let entry = id(&input.entry)?;
    let display = id(&input.display)?;
    let reference =
        entries.retained_removal_reference(caller, entry, display, id(&input.operation)?)?;
    let result = entries.confirm_retained_forget(caller, entry, display, reference)?;
    Ok(match result {
        RetainedForgetStatus::Confirmed => "confirmed",
        RetainedForgetStatus::Uncertain => "uncertain",
    })
}
