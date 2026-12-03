use crate::{
    application_packet::{
        self, PacketContext, PacketDraft, PacketOperation, PacketPreview, PacketReviews,
        PacketVersion, VersionId,
    },
    packet_export::{self, ExportedFiles},
    vacancies::{GetInput, VacancyError},
    vacancy_commands::local,
};
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
fn dir(app: &AppHandle) -> Result<std::path::PathBuf, VacancyError> {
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
