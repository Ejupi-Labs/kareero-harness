//! Command bodies only. Registration and capability belong to the app owner.
use crate::{
    campaign::Error,
    campaign_materials::{
        self, NarrativePage, Operation, Origin, Request, Review, ReviewPage, Reviews,
        draft_order::{
            self, CheckInput as OrderCheckInput, DraftView, ExportCheck, ExportInput,
            ExportReceipt, ExportReview, HistoryInput, OrderCheck, OrderSave, OrderSavePage,
            ReadInput, SaveInput as OrderSaveInput, StageInput, TakeOverInput,
        },
    },
    career_documents::StoredDocument,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

fn root(app: &AppHandle) -> Result<PathBuf, Error> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| Error::StoreUnavailable)
}
async fn local<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| Error::StoreUnavailable)?
}

fn required_option<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(deserializer)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct NarrativeInput {
    file_version_id: String,
    content_digest: String,
    offset: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OriginInput {
    file_version_id: String,
    content_digest: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ListInput {
    goal_id: Uuid,
    #[serde(default)]
    operation_id: Option<Uuid>,
    #[serde(deserialize_with = "required_option")]
    before: Option<Uuid>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OperationInput {
    operation: Operation,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Check {
    operation: Operation,
    outcome: &'static str,
    document: Option<StoredDocument>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Saved {
    operation: Operation,
    document: StoredDocument,
}

#[tauri::command]
pub(crate) async fn read_campaign_narrative(
    app: AppHandle,
    input: NarrativeInput,
) -> Result<NarrativePage, Error> {
    let path = root(&app)?;
    local(move || {
        campaign_materials::narrative_page(
            &path,
            &input.file_version_id,
            &input.content_digest,
            input.offset,
        )
    })
    .await
}

#[tauri::command]
pub(crate) async fn read_campaign_material_origin(
    app: AppHandle,
    input: OriginInput,
) -> Result<Origin, Error> {
    let path = root(&app)?;
    local(move || {
        campaign_materials::document_origin(&path, &input.file_version_id, &input.content_digest)
    })
    .await
}

#[tauri::command]
pub(crate) async fn review_campaign_material(
    app: AppHandle,
    state: State<'_, Arc<Reviews>>,
    input: Request,
) -> Result<PresentedReview, Error> {
    let path = root(&app)?;
    let reviews = state.inner().clone();
    local(move || present_review(&path, reviews.review(&path, input)?)).await
}

#[tauri::command]
pub(crate) async fn list_campaign_materials(
    app: AppHandle,
    state: State<'_, Arc<Reviews>>,
    input: ListInput,
) -> Result<ReviewPage, Error> {
    let path = root(&app)?;
    let reviews = state.inner().clone();
    local(move || reviews.list_goal(&path, input.goal_id, input.before, input.operation_id)).await
}

#[tauri::command]
pub(crate) async fn present_campaign_material(
    app: AppHandle,
    state: State<'_, Arc<Reviews>>,
    input: OperationInput,
) -> Result<PresentedReview, Error> {
    let path = root(&app)?;
    let reviews = state.inner().clone();
    local(move || present_review(&path, reviews.present(&path, &input.operation)?)).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PresentedReview {
    #[serde(flatten)]
    review: Review,
    draft_owned: bool,
}

fn present_review(root: &Path, review: Review) -> Result<PresentedReview, Error> {
    let draft_owned = draft_order::review_is_draft_member(root, &review)?;
    Ok(PresentedReview {
        review,
        draft_owned,
    })
}

#[tauri::command]
pub(crate) async fn save_campaign_material(
    app: AppHandle,
    state: State<'_, Arc<Reviews>>,
    input: OperationInput,
) -> Result<Saved, Error> {
    let path = root(&app)?;
    let reviews = state.inner().clone();
    local(move || {
        let document = reviews.save(&path, &input.operation)?;
        Ok(Saved {
            operation: input.operation,
            document,
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn check_campaign_material(
    app: AppHandle,
    state: State<'_, Arc<Reviews>>,
    input: OperationInput,
) -> Result<Check, Error> {
    let path = root(&app)?;
    let reviews = state.inner().clone();
    local(move || {
        let document = reviews.check(&path, &input.operation)?;
        Ok(Check {
            operation: input.operation,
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
pub(crate) async fn read_campaign_cv_draft(
    app: AppHandle,
    input: ReadInput,
) -> Result<Option<DraftView>, Error> {
    let path = root(&app)?;
    local(move || draft_order::read_draft(&path, input)).await
}

#[tauri::command]
pub(crate) async fn take_over_campaign_cv_draft(
    app: AppHandle,
    input: TakeOverInput,
) -> Result<DraftView, Error> {
    let path = root(&app)?;
    local(move || draft_order::take_over(&path, input)).await
}

#[tauri::command]
pub(crate) async fn read_campaign_cv_save_recovery(
    app: AppHandle,
    input: HistoryInput,
) -> Result<OrderSavePage, Error> {
    let path = root(&app)?;
    local(move || draft_order::history(&path, input)).await
}

#[tauri::command]
pub(crate) async fn stage_campaign_cv_order_save(
    app: AppHandle,
    input: StageInput,
) -> Result<OrderSave, Error> {
    let path = root(&app)?;
    local(move || draft_order::stage(&path, input)).await
}

#[tauri::command]
pub(crate) async fn save_campaign_cv_order(
    app: AppHandle,
    input: OrderSaveInput,
) -> Result<OrderSave, Error> {
    let path = root(&app)?;
    local(move || draft_order::save(&path, input)).await
}

#[tauri::command]
pub(crate) async fn check_campaign_cv_order_save(
    app: AppHandle,
    input: OrderCheckInput,
) -> Result<OrderCheck, Error> {
    let path = root(&app)?;
    local(move || draft_order::check(&path, input)).await
}

#[tauri::command]
pub(crate) async fn present_campaign_cv_draft_export(
    app: AppHandle,
    state: State<'_, Arc<Reviews>>,
    input: ExportInput,
) -> Result<ExportReview, Error> {
    let path = root(&app)?;
    let reviews = state.inner().clone();
    local(move || draft_order::present_file(&reviews, &path, input)).await
}

#[tauri::command]
pub(crate) async fn save_campaign_cv_draft_export(
    app: AppHandle,
    state: State<'_, Arc<Reviews>>,
    input: ExportInput,
) -> Result<ExportReceipt, Error> {
    let path = root(&app)?;
    let reviews = state.inner().clone();
    local(move || draft_order::save_file(&reviews, &path, input)).await
}

#[tauri::command]
pub(crate) async fn check_campaign_cv_draft_export(
    app: AppHandle,
    input: ExportInput,
) -> Result<ExportCheck, Error> {
    let path = root(&app)?;
    local(move || draft_order::check_file(&path, input)).await
}
