use crate::{
    application_actions::{
        self as actions, ActionState, ApplicationForm, ApplicationPreview, ApplicationSummary,
        PacketMaterial, ReviewedAction,
    },
    application_packet::{self, VersionId},
    controlled_portal::ControlledPortal,
    goal_agent::application_ways::{self, ApplicationWays, SavedPacket},
    packet_export,
    portal_checkpoint::{self, Action, Failure, View},
};
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Manager, State};

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Default)]
pub(crate) struct Reviews(Mutex<Option<ReviewedAction>>);
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Prepare {
    version: VersionId,
    form: ApplicationForm,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Attempt {
    attempt_id: String,
    preview_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Approval {
    attempt_id: String,
    preview_id: String,
    payload_sha256: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Retry {
    attempt_id: String,
    preview_id: String,
    generation: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Checkpoint {
    attempt_id: String,
    preview_id: String,
    action: Action,
}

fn directory(app: &AppHandle) -> Result<PathBuf> {
    app.path().app_local_data_dir().map_err(|_| "unavailable")
}

pub(crate) fn review_packet(
    dir: &Path,
    version: VersionId,
    form: ApplicationForm,
) -> Result<ReviewedAction> {
    application_packet::require_delivery_packet(dir, &version).map_err(|e| e.code)?;
    let d = packet_export::version_documents(dir, &version).map_err(|e| e.code)?;
    application_packet::validate_delivery_packet_identity(&version, &d.version)
        .map_err(|e| e.code)?;
    let portal = ControlledPortal::open(dir)?;
    let reviewed = d.version.reviewed;
    let evidence = reviewed.source;
    let source = evidence
        .browser_observation
        .as_ref()
        .map(|b| b.payload.source.original_url.clone())
        .or_else(|| evidence.source.and_then(|s| s.source_url.or(s.source_name)))
        .unwrap_or(evidence.provider);
    let text = [reviewed.documents.cv, reviewed.documents.letter]
        .map(|p| p.into_iter().map(|line| line.text).collect());
    actions::build_review(
        PacketMaterial {
            goal_title: evidence.goal_title,
            version_number: d.version.version,
            goal_id: version.goal_id,
            vacancy_id: version.vacancy_id,
            packet_version: version.operation_id,
            role: evidence.listing_title,
            source,
            observed_at: evidence.observed_at,
            bytes: [d.cv, d.letter],
            text,
        },
        form,
        &portal,
    )
}

#[tauri::command]
pub(crate) async fn prepare_application_review(
    app: AppHandle,
    state: State<'_, Reviews>,
    input: Prepare,
) -> Result<ApplicationPreview> {
    let dir = directory(&app)?;
    let v = tauri::async_runtime::spawn_blocking(move || {
        review_packet(&dir, input.version, input.form)
    })
    .await
    .map_err(|_| "unavailable")??;
    let preview = v.preview.clone();
    *state.0.lock().map_err(|_| "unavailable")? = Some(v);
    Ok(preview)
}

#[tauri::command]
pub(crate) fn dismiss_application_review(state: State<'_, Reviews>, input: Attempt) -> Result<()> {
    let mut slot = state.0.lock().map_err(|_| "unavailable")?;
    if slot.as_ref().is_some_and(|r| {
        r.preview.attempt_id == input.attempt_id && r.preview.preview_id == input.preview_id
    }) {
        *slot = None;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn approve_application_review(
    app: AppHandle,
    state: State<'_, Reviews>,
    input: Approval,
) -> Result<ApplicationSummary> {
    let dir = directory(&app)?;
    let review = {
        let mut slot = state.0.lock().map_err(|_| "unavailable")?;
        if !slot.as_ref().is_some_and(|r| {
            r.preview.attempt_id == input.attempt_id
                && r.preview.preview_id == input.preview_id
                && r.preview.payload_sha256 == input.payload_sha256
        }) {
            return Err("stale_review");
        }
        let packet =
            actions::require_reviewed_packet(&dir, &slot.as_ref().ok_or("stale_review")?.preview)?;
        application_packet::validate_delivery_source(&dir, &packet).map_err(|error| error.code)?;
        // Before the review is spent, so that an answer can still use it.
        crate::goal_agent::employer_exclusions::check_saved(&dir, &packet.reviewed.source)
            .map_err(|error| error.code)?;
        slot.take().ok_or("stale_review")?
    };
    let portal = ControlledPortal::open(&dir)?;
    if portal.destination_id() != review.preview.destination_id
        || portal.destination() != review.preview.destination
    {
        return Err("portal_changed");
    }
    let item = actions::approve(&dir, &review)?;
    if item.state != ActionState::Approved || portal.requires_checkpoint() {
        return Ok(item);
    }
    let authority = actions::approved(&dir, &item.attempt_id, &item.preview_id)?;
    actions::dispatch(&dir, &authority, &portal).await
}

#[tauri::command]
pub(crate) async fn resume_application_send(
    app: AppHandle,
    input: Approval,
) -> Result<ApplicationSummary> {
    let dir = directory(&app)?;
    let action = actions::approved(&dir, &input.attempt_id, &input.preview_id)?;
    if action.payload_sha256() != input.payload_sha256 {
        return Err("stale_review");
    }
    let packet = actions::require_approved_packet(&dir, &action)?;
    application_packet::validate_delivery_source(&dir, &packet).map_err(|error| error.code)?;
    let portal = ControlledPortal::open(&dir)?;
    actions::dispatch(&dir, &action, &portal).await
}
#[tauri::command]
pub(crate) async fn check_application_send(
    app: AppHandle,
    input: Attempt,
) -> Result<ApplicationSummary> {
    actions::reconcile(&directory(&app)?, &input.attempt_id, &input.preview_id).await
}
#[tauri::command]
pub(crate) async fn stop_application_send(
    app: AppHandle,
    input: Attempt,
) -> Result<ApplicationSummary> {
    actions::stop(&directory(&app)?, &input.attempt_id, &input.preview_id)
}
#[tauri::command]
pub(crate) async fn fence_application_send(
    app: AppHandle,
    input: Attempt,
) -> Result<ApplicationSummary> {
    actions::fence(&directory(&app)?, &input.attempt_id, &input.preview_id).await
}
#[tauri::command]
pub(crate) async fn retry_application_send(
    app: AppHandle,
    input: Retry,
) -> Result<ApplicationSummary> {
    let dir = directory(&app)?;
    let row = actions::stored_review(&dir, &input.attempt_id, &input.preview_id)?;
    actions::require_retry_packet(&dir, &input.attempt_id, &input.preview_id, input.generation)?;
    let portal = ControlledPortal::open(&dir)?;
    if row.destination_id != portal.destination_id() || row.destination != portal.destination() {
        return Err("portal_changed");
    }
    let item = actions::allow_retry(&dir, &input.attempt_id, &input.preview_id, input.generation)?;
    let action = actions::approved(&dir, &item.attempt_id, &item.preview_id)?;
    actions::dispatch(&dir, &action, &portal).await
}
#[tauri::command]
pub(crate) async fn list_application_history(app: AppHandle) -> Result<Vec<ApplicationSummary>> {
    actions::application_history(&directory(&app)?)
}
#[tauri::command]
pub(crate) async fn read_approved_application(
    app: AppHandle,
    input: Attempt,
) -> Result<ApplicationPreview> {
    actions::stored_review(&directory(&app)?, &input.attempt_id, &input.preview_id)
}
#[tauri::command]
pub(crate) async fn describe_application_ways(
    app: AppHandle,
    input: SavedPacket,
) -> Result<ApplicationWays> {
    let dir = directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        application_ways::describe(&dir, &input, crate::companion_delivery_commands::browser)
            .map_err(|error| error.code)
    })
    .await
    .map_err(|_| "unavailable")?
}

#[tauri::command]
pub(crate) async fn open_application_posting(app: AppHandle, input: SavedPacket) -> Result<()> {
    let dir = directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        application_ways::open_posting(&dir, &input, webbrowser::open).map_err(|error| error.code)
    })
    .await
    .map_err(|_| "unavailable")?
}

#[tauri::command]
pub(crate) async fn review_portal_checkpoint(
    app: AppHandle,
    input: Checkpoint,
) -> std::result::Result<View, Failure> {
    let dir = directory(&app).map_err(|_| Failure::StatusUnavailable)?;
    let approval = actions::approved(&dir, &input.attempt_id, &input.preview_id)
        .map_err(|_| Failure::ApprovalMismatch)?;
    let packet =
        actions::require_approved_packet(&dir, &approval).map_err(|_| Failure::ApprovalMismatch)?;
    application_packet::validate_delivery_source(&dir, &packet)
        .map_err(|_| Failure::ApprovalMismatch)?;
    let portal = ControlledPortal::open(&dir).map_err(|_| Failure::StatusUnavailable)?;
    portal_checkpoint::approved_portal_checkpoint(&dir, &approval, &portal, input.action).await
}
