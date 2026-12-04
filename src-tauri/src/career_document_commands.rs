//! Read-only desktop bodies. Registration and capability belong to the app owner.
use crate::{
    career_documents::{DocumentList, DocumentStore, StoredDocument},
    career_history::{HistoryBatch, HistoryMapping, map_saved_history},
    vacancies::VacancyError,
    vacancy_commands::local,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

fn root(app: &AppHandle) -> Result<std::path::PathBuf, VacancyError> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| VacancyError::store())
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentListInput {
    pub before: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentCheckInput {
    pub operation_id: String,
    pub token: String,
    pub content_digest: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryPreviewInput {
    pub file_version_id: String,
    pub content_digest: String,
    pub mapping: HistoryMapping,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentCheck {
    pub outcome: &'static str,
    pub document: Option<StoredDocument>,
}

#[tauri::command]
pub async fn list_career_documents(
    app: AppHandle,
    input: DocumentListInput,
) -> Result<DocumentList, VacancyError> {
    let path = root(&app)?;
    local(move || DocumentStore::new(&path).list_documents(input.before.as_deref())).await
}
#[tauri::command]
pub async fn check_career_document_import(
    app: AppHandle,
    input: DocumentCheckInput,
) -> Result<DocumentCheck, VacancyError> {
    let path = root(&app)?;
    local(move || {
        let document = DocumentStore::new(&path).check_import(
            &input.operation_id,
            &input.token,
            &input.content_digest,
        )?;
        Ok(DocumentCheck {
            outcome: if document.is_some() {
                "saved"
            } else {
                "not_observed"
            },
            document,
        })
    })
    .await
}
#[tauri::command]
pub async fn preview_career_history(
    app: AppHandle,
    input: HistoryPreviewInput,
) -> Result<HistoryBatch, VacancyError> {
    let path = root(&app)?;
    local(move || {
        map_saved_history(
            &DocumentStore::new(&path),
            &input.file_version_id,
            &input.content_digest,
            &input.mapping,
        )
    })
    .await
}
