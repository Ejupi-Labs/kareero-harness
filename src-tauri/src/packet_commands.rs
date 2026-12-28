use crate::{
    application_packet::{
        self, ClosePacketSave, PacketContext, PacketDraft, PacketOperation, PacketPreview,
        PacketReviews, PacketVersion, VersionId,
    },
    packet_export::{self, ExportedFiles},
    vacancies::{GetInput, VacancyError},
    vacancy_commands::local,
};
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime, State};
fn dir<R: Runtime>(app: &AppHandle<R>) -> Result<std::path::PathBuf, VacancyError> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| VacancyError::store())
}
#[tauri::command]
pub async fn get_packet_context(
    app: AppHandle,
    input: GetInput,
) -> Result<PacketContext, VacancyError> {
    let root = dir(&app)?;
    local(move || application_packet::context(&root, input)).await
}
#[tauri::command]
pub async fn preview_application_packet(
    app: AppHandle,
    state: State<'_, Arc<PacketReviews>>,
    input: PacketDraft,
) -> Result<PacketPreview, VacancyError> {
    let root = dir(&app)?;
    let reviews = state.inner().clone();
    local(move || reviews.preview(&root, input)).await
}
#[tauri::command]
pub async fn save_application_packet(
    app: AppHandle,
    state: State<'_, Arc<PacketReviews>>,
    input: PacketOperation,
) -> Result<PacketVersion, VacancyError> {
    let root = dir(&app)?;
    let reviews = state.inner().clone();
    local(move || reviews.save(&root, input)).await
}
#[tauri::command]
pub async fn check_application_packet_save(
    app: AppHandle,
    input: PacketOperation,
) -> Result<Option<PacketVersion>, VacancyError> {
    let root = dir(&app)?;
    local(move || application_packet::check(&root, &input)).await
}
#[tauri::command]
pub async fn close_unfinished_packet_save<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    request: tauri::ipc::Request<'_>,
) -> Result<ClosePacketSave, VacancyError> {
    let invalid = VacancyError::new("invalid_packet");
    if window.label() != "main" {
        return Err(invalid);
    }
    let tauri::ipc::InvokeBody::Json(body) = request.body() else {
        return Err(invalid);
    };
    // Validate the entire envelope, including any extra outer anchors.
    let envelope = body
        .as_object()
        .filter(|map| map.len() == 1)
        .ok_or(invalid)?;
    let input: PacketOperation =
        serde_json::from_value(envelope.get("input").ok_or(invalid)?.clone())
            .map_err(|_| invalid)?;
    let root = dir(window.app_handle())?;
    local(move || application_packet::close_unfinished_save(&root, input)).await
}
#[tauri::command]
pub async fn get_application_packet(
    app: AppHandle,
    input: VersionId,
) -> Result<Option<PacketVersion>, VacancyError> {
    let root = dir(&app)?;
    local(move || application_packet::get(&root, &input)).await
}
#[tauri::command]
pub async fn export_application_packet(
    app: AppHandle,
    input: VersionId,
) -> Result<ExportedFiles, VacancyError> {
    let root = dir(&app)?;
    local(move || packet_export::export(&root, &input)).await
}
