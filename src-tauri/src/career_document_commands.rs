//! Read-only desktop bodies. Registration and capability belong to the app owner.
use crate::{
    career_documents::{DocumentStore, ListedDocument, ListedDocumentOrigin, StoredDocument},
    career_history::{HistoryBatch, HistoryKindOverride, HistoryMapping, map_saved_history},
    career_history_drafts::{
        HistoryDraftPage, HistoryDraftReceipt, HistoryDraftStore, HistoryKindPreview,
    },
    goal_agent::gmail_mandate::original_content_type,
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
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CareerDocumentPage {
    documents: Vec<CareerDocumentChoice>,
    next_before: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CareerDocumentChoice {
    #[serde(flatten)]
    entry: ListedDocument,
    gmail_original_eligible: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    personal_letter: bool,
    /// The record of this prepared file cannot be read.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    record_unreadable: bool,
    /// The record of a prepared file comes from a later version.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    record_later_version: bool,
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
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryDraftListInput {
    pub before: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryKindPreviewInput {
    pub base_draft_id: String,
    pub overrides: Vec<HistoryKindOverride>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryKindSaveInput {
    pub base_draft_id: String,
    pub overrides: Vec<HistoryKindOverride>,
    pub preview_digest: String,
    pub operation_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryKindCheckInput {
    pub operation_id: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryKindCheck {
    pub outcome: &'static str,
    pub receipt: Option<HistoryDraftReceipt>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryKindSaveResult {
    pub requested_operation_id: String,
    pub outcome: &'static str,
    pub receipt: HistoryDraftReceipt,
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
) -> Result<CareerDocumentPage, VacancyError> {
    let path = root(&app)?;
    local(move || {
        let page = DocumentStore::new(&path).list_documents(input.before.as_deref())?;
        Ok(CareerDocumentPage {
            documents: page
                .documents
                .into_iter()
                .map(|entry| {
                    let file = &entry.document;
                    let gmail_original_eligible =
                        matches!(entry.origin, ListedDocumentOrigin::Provided)
                            && file.interpretation == "document"
                            && matches!(file.format.as_str(), "pdf" | "docx")
                            && original_content_type(&file.filename).is_ok_and(|content_type| {
                                provider_connections::gmail::supports_attachments(
                                    0,
                                    std::iter::once((
                                        file.filename.as_str(),
                                        content_type,
                                        file.byte_length as usize,
                                    )),
                                )
                            });
                    let personal =
                        matches!(entry.origin, ListedDocumentOrigin::Generated).then(|| {
                            crate::campaign_materials::is_personal_letter_document(
                                &path,
                                &file.file_version_id,
                                &file.content_digest,
                            )
                        });
                    let later = matches!(personal, Some(Err(crate::campaign::Error::LaterVersion)));
                    CareerDocumentChoice {
                        personal_letter: matches!(personal, Some(Ok(true))),
                        record_unreadable: !later && matches!(personal, Some(Err(_))),
                        record_later_version: later,
                        entry,
                        gmail_original_eligible,
                    }
                })
                .collect(),
            next_before: page.next_before,
        })
    })
    .await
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

#[tauri::command]
pub async fn list_history_drafts(
    app: AppHandle,
    input: HistoryDraftListInput,
) -> Result<HistoryDraftPage, VacancyError> {
    let path = root(&app)?;
    local(move || HistoryDraftStore::new(&path).list(input.before.as_deref())).await
}

#[tauri::command]
pub async fn preview_history_kind_revision(
    app: AppHandle,
    input: HistoryKindPreviewInput,
) -> Result<HistoryKindPreview, VacancyError> {
    let path = root(&app)?;
    local(move || {
        HistoryDraftStore::new(&path).preview_kind_revision(&input.base_draft_id, input.overrides)
    })
    .await
}
#[tauri::command]
pub async fn save_history_kind_revision(
    app: AppHandle,
    input: HistoryKindSaveInput,
) -> Result<HistoryKindSaveResult, VacancyError> {
    let path = root(&app)?;
    local(move || {
        let requested = input.operation_id.clone();
        let receipt = HistoryDraftStore::new(&path).save_kind_revision(
            &input.base_draft_id,
            input.overrides,
            &input.preview_digest,
            input.operation_id,
        )?;
        Ok(HistoryKindSaveResult {
            outcome: if receipt.operation_id == requested {
                "saved"
            } else {
                "already_saved"
            },
            requested_operation_id: requested,
            receipt,
        })
    })
    .await
}
#[tauri::command]
pub async fn check_history_kind_revision(
    app: AppHandle,
    input: HistoryKindCheckInput,
) -> Result<HistoryKindCheck, VacancyError> {
    let path = root(&app)?;
    local(move || {
        let receipt = HistoryDraftStore::new(&path).get(&input.operation_id)?;
        Ok(HistoryKindCheck {
            outcome: if receipt.is_some() {
                "saved"
            } else {
                "not_observed"
            },
            receipt,
        })
    })
    .await
}
