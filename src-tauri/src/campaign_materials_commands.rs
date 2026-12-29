//! Command bodies only. Registration and capability belong to the app owner.
use crate::{
    campaign::Error,
    campaign_materials::{
        self, CataloguePage, NarrativePage, Operation, Origin, Request, Review, ReviewPage,
        Reviews,
        draft_order::{
            self, CheckInput as OrderCheckInput, DraftBinding, DraftView, ExportCheck, ExportInput,
            ExportReceipt, ExportReview, HistoryInput, OrderCheck, OrderSave, OrderSavePage,
            ReadInput, SaveInput as OrderSaveInput, StageInput, TakeOverInput, graphical_file,
            layout_preview, retained_photo, saved_binding, wording,
        },
        letter_draft, letter_input_check,
        local_letter_preparation::{Expected, Intent},
        prepared_letter,
        standalone_letter::{self, ActiveAnchor, HistoryAnchor, OriginalLetter},
    },
    career_documents::StoredDocument,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::{path::PathBuf, sync::Arc};
use tauri::{AppHandle, Manager, Runtime, State};
use uuid::Uuid;

fn root<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, Error> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| Error::StoreUnavailable)
}
/// A renderer cannot supply a profile path or confer access to a saved letter.
/// A missing configuration directory leaves ordinary source-only work available.
fn applicant_config<R: Runtime>(window: &tauri::WebviewWindow<R>) -> Option<PathBuf> {
    if window.label() != "main" {
        return None;
    }
    window.path().app_config_dir().ok()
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
    view: Option<ListView>,
    #[serde(default)]
    operation_id: Option<Uuid>,
    #[serde(default)]
    original_letter: Option<Operation>,
    #[serde(deserialize_with = "required_option")]
    before: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ListView {
    DocumentHistory,
}

impl ListInput {
    fn is_history_page(&self) -> Result<bool, Error> {
        match self.view {
            None => Ok(false),
            Some(ListView::DocumentHistory)
                if self.original_letter.is_none() && self.operation_id.is_none() =>
            {
                Ok(true)
            }
            Some(ListView::DocumentHistory) => Err(Error::ReviewUnavailable),
        }
    }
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
pub(crate) async fn read_campaign_material_origin<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    input: OriginInput,
) -> Result<Origin, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    local(move || {
        campaign_materials::document_origin_with_applicant(
            config.as_deref(),
            &path,
            &input.file_version_id,
            &input.content_digest,
        )
    })
    .await
}

/// Existing source arrangements stay valid and cannot silently opt into prose.
#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum MaterialInput {
    Source(Box<Request>),
    LetterInputs(letter_input_check::Input),
    Local(LocalAction),
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum LocalAction {
    CheckLocalLetter {
        request: Box<Request>,
    },
    #[serde(rename = "recover_local_letter")]
    RecoverPreparation {
        request: Box<Request>,
        intent: Intent,
    },
    PrepareLocalLetter {
        request: Box<Request>,
        intent: Intent,
    },
}

#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum MaterialReply {
    LetterInputs(letter_input_check::Reply),
    Review(Box<Review>),
    Expectation(Box<Expected>),
    Recovery(RecoveredLocalLetter),
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum RecoveredLocalLetter {
    Found { review: Box<Review> },
    Absent,
}

#[tauri::command]
pub(crate) async fn review_campaign_material<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: State<'_, Arc<Reviews>>,
    input: MaterialInput,
) -> Result<MaterialReply, Error> {
    let config = applicant_config(&window);
    let path = root(&app);
    let reviews = state.inner().clone();
    local(move || match input {
        MaterialInput::Source(request) => reviews
            .review(&path?, *request)
            .map(Box::new)
            .map(MaterialReply::Review),
        MaterialInput::LetterInputs(letter_input_check::Input {
            request,
            publication,
            ..
        }) => {
            let reply = match path {
                Ok(path) => {
                    letter_input_check::check(config.as_deref(), &path, &request, &publication)
                }
                Err(_) => letter_input_check::Reply::ApplicantUnavailable,
            };
            Ok(MaterialReply::LetterInputs(reply))
        }
        MaterialInput::Local(action) => {
            let path = path?;
            let config = config.as_deref().ok_or(Error::ReviewUnavailable)?;
            match action {
                LocalAction::CheckLocalLetter { request } => {
                    let expected = prepared_letter::expected(config, &path, &request)?;
                    Ok(MaterialReply::Expectation(Box::new(expected)))
                }
                LocalAction::RecoverPreparation { request, intent } => {
                    let result = match prepared_letter::recover(config, &path, &request, &intent)? {
                        Some(review) => RecoveredLocalLetter::Found {
                            review: Box::new(review),
                        },
                        None => RecoveredLocalLetter::Absent,
                    };
                    Ok(MaterialReply::Recovery(result))
                }
                LocalAction::PrepareLocalLetter { request, intent } => {
                    let review =
                        prepared_letter::prepare(&reviews, config, &path, &request, &intent)?;
                    Ok(MaterialReply::Review(Box::new(review)))
                }
            }
        }
    })
    .await
}

#[tauri::command]
pub(crate) async fn list_campaign_materials<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: State<'_, Arc<Reviews>>,
    input: ListInput,
) -> Result<CataloguePage, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let reviews = state.inner().clone();
    local(move || {
        if input.is_history_page()? {
            reviews.mixed_catalogue(config.as_deref(), &path, input.goal_id, input.before)
        } else if let Some(original) = input.original_letter {
            if input.before.is_some() || input.operation_id.is_some() {
                return Err(Error::ReviewUnavailable);
            }
            let anchor = HistoryAnchor {
                goal: input.goal_id,
                original,
            };
            let operation = anchor.original_operation().clone();
            let review =
                prepared_letter::with_original(config.as_deref(), &path, &operation, |access| {
                    standalone_letter::read_history_with_access(&path, anchor, access)
                })?;
            Ok(ReviewPage {
                reviews: vec![review],
                next_before: None,
            }
            .into())
        } else if input.operation_id.is_some() {
            reviews
                .list_goal_with_applicant(
                    config.as_deref(),
                    &path,
                    input.goal_id,
                    input.before,
                    input.operation_id,
                )
                .map(Into::into)
        } else {
            reviews.catalogue_with_applicant(config.as_deref(), &path, input.goal_id, input.before)
        }
    })
    .await
}

#[tauri::command]
pub(crate) async fn read_campaign_standalone_letter<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    input: ActiveAnchor,
) -> Result<OriginalLetter, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let operation = input.original_operation().clone();
    local(move || {
        prepared_letter::with_original(config.as_deref(), &path, &operation, |access| {
            standalone_letter::read_active_with_access(&path, input, access)
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_campaign_letter_draft<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    input: letter_draft::SaveInput,
) -> Result<letter_draft::SaveResult, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let operation = input.original_operation().clone();
    local(move || {
        prepared_letter::with_original(config.as_deref(), &path, &operation, |access| {
            letter_draft::save_with_access(&path, input, access)
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn read_campaign_letter_draft_saves<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    input: letter_draft::recovery::History,
) -> Result<letter_draft::recovery::Page, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let operation = input.original_operation().clone();
    local(move || {
        prepared_letter::with_original(config.as_deref(), &path, &operation, |access| {
            letter_draft::recovery::history_with_access(&path, input, access)
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn check_campaign_letter_draft_save<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    input: letter_draft::recovery::Request,
) -> Result<letter_draft::recovery::Reply, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let operation = input.original_operation().clone();
    local(move || {
        prepared_letter::with_original(config.as_deref(), &path, &operation, |access| {
            letter_draft::recovery::check_with_access(&path, input, access)
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn continue_campaign_letter_draft_save<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    input: letter_draft::recovery::Request,
) -> Result<letter_draft::recovery::Reply, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let operation = input.original_operation().clone();
    local(move || {
        prepared_letter::with_original(config.as_deref(), &path, &operation, |access| {
            letter_draft::recovery::continue_save_with_access(&path, input, access)
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn read_campaign_letter_file_view<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: State<'_, Arc<Reviews>>,
) -> Result<Option<Uuid>, Error> {
    let path = root(&app)?;
    let reviews = state.inner().clone();
    let label = window.label().to_owned();
    #[cfg(target_os = "linux")]
    {
        use crate::applicant_enrollment_bootstrap::linux::anchor::{
            WritingAccess, with_protected_writing,
        };
        let config = applicant_config(&window);
        // Snapshot the document before scheduling work. Loading another page
        // retires that generation even while the owner lookup is in flight.
        let page = reviews.letter_files.page()?;
        local(move || {
            let views = &reviews.letter_files;
            if let Some(config) = config
                && let Ok(issued) =
                    with_protected_writing(&config, &path, WritingAccess::Read, |owner| {
                        Ok(views.applicant_generation(&path, &label, page, owner))
                    })
            {
                return issued;
            }
            views.invalidate_owner(page)?;
            // No native-bound view is returned by this legacy reader.
            views.generation(&path, &label)
        })
        .await
    }
    #[cfg(not(target_os = "linux"))]
    reviews.letter_files.generation(&path, &label)
}

#[tauri::command]
pub(crate) async fn retire_campaign_letter_file_review<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    state: State<'_, Arc<Reviews>>,
    review_id: Uuid,
) -> Result<(), Error> {
    let reviews = state.inner().clone();
    let page = reviews.letter_files.page()?;
    local(move || {
        reviews
            .letter_files
            .retire_for_page(window.label(), page, review_id)
    })
    .await
}

#[tauri::command]
pub(crate) async fn review_campaign_letter_file<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: State<'_, Arc<Reviews>>,
    input: letter_draft::file::ReviewInput,
    view_generation: Option<Uuid>,
    review_id: Option<Uuid>,
) -> Result<letter_draft::file::ReviewResult, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let reviews = state.inner().clone();
    let operation = input.original_operation().clone();
    local(move || {
        prepared_letter::with_original(config.as_deref(), &path, &operation, |access| {
            reviews.letter_files.review_with_access(
                &path,
                window.label(),
                view_generation,
                review_id,
                input,
                access,
            )
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_campaign_letter_file<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: State<'_, Arc<Reviews>>,
    input: letter_draft::file::FileSaveInput,
    presentation: Option<Uuid>,
) -> Result<letter_draft::file::FileReply, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let reviews = state.inner().clone();
    let operation = input.original_operation().clone();
    local(move || {
        prepared_letter::with_original(config.as_deref(), &path, &operation, |access| {
            letter_draft::file::save_presented_with_access(
                &path,
                &reviews.letter_files,
                window.label(),
                presentation,
                input,
                false,
                access,
            )
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn continue_campaign_letter_file_save<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: State<'_, Arc<Reviews>>,
    input: letter_draft::file::FileSaveInput,
    presentation: Option<Uuid>,
) -> Result<letter_draft::file::FileReply, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let reviews = state.inner().clone();
    let operation = input.original_operation().clone();
    local(move || {
        prepared_letter::with_original(config.as_deref(), &path, &operation, |access| {
            letter_draft::file::save_presented_with_access(
                &path,
                &reviews.letter_files,
                window.label(),
                presentation,
                input,
                true,
                access,
            )
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn check_campaign_letter_file_save<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    input: letter_draft::file::FileSaveInput,
) -> Result<letter_draft::file::FileReply, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let operation = input.original_operation().clone();
    local(move || {
        prepared_letter::with_original(config.as_deref(), &path, &operation, |access| {
            letter_draft::file::check_with_access(&path, input, access)
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn finish_campaign_letter_file_save<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    input: letter_draft::file::FileSaveInput,
) -> Result<letter_draft::file::FileReply, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let operation = input.original_operation().clone();
    local(move || {
        prepared_letter::with_original(config.as_deref(), &path, &operation, |access| {
            letter_draft::file::finish_with_access(&path, input, access)
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn present_campaign_material<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: State<'_, Arc<Reviews>>,
    input: OperationInput,
) -> Result<Review, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let reviews = state.inner().clone();
    local(move || {
        if prepared_letter::is_local_original(&path, &input.operation)? {
            prepared_letter::present(
                &reviews,
                config.as_deref().ok_or(Error::ReviewUnavailable)?,
                &path,
                &input.operation,
            )
        } else {
            reviews.present(&path, &input.operation)
        }
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_campaign_material<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: State<'_, Arc<Reviews>>,
    input: OperationInput,
) -> Result<Saved, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let reviews = state.inner().clone();
    local(move || {
        let document = if prepared_letter::is_local_original(&path, &input.operation)? {
            prepared_letter::save(
                &reviews,
                config.as_deref().ok_or(Error::ReviewUnavailable)?,
                &path,
                &input.operation,
            )
        } else {
            reviews.save(&path, &input.operation)
        }?;
        Ok(Saved {
            operation: input.operation,
            document,
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn check_campaign_material<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: State<'_, Arc<Reviews>>,
    input: OperationInput,
) -> Result<Check, Error> {
    let path = root(&app)?;
    let config = applicant_config(&window);
    let reviews = state.inner().clone();
    local(move || {
        let document = if prepared_letter::is_local_original(&path, &input.operation)? {
            prepared_letter::check(
                config.as_deref().ok_or(Error::ReviewUnavailable)?,
                &path,
                &input.operation,
            )
        } else {
            reviews.check(&path, &input.operation)
        }?;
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

// Inspect the whole envelope so a second anchor outside input cannot be ignored.
#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
#[path = "saved_cv_inspection_commands.rs"]
pub(crate) mod inspection;

fn saved_cv_reference_input(body: &tauri::ipc::InvokeBody) -> Option<&serde_json::Value> {
    let tauri::ipc::InvokeBody::Json(payload) = body else {
        return None;
    };
    let envelope = payload.as_object()?;
    if envelope.len() != 1 {
        return None;
    }
    envelope.get("input")
}

#[tauri::command]
pub(crate) async fn read_saved_campaign_cv_binding<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    request: tauri::ipc::Request<'_>,
) -> Result<saved_binding::Readback, Error> {
    use saved_binding::{Readback::Unconfirmed, Reason};
    let Some(input) = saved_cv_reference_input(request.body()) else {
        return Ok(Unconfirmed {
            reason: Reason::Reference,
        });
    };
    let lookup = match saved_binding::Lookup::parse(window.label(), input) {
        Ok(lookup) => lookup,
        Err(reason) => return Ok(Unconfirmed { reason }),
    };
    let unavailable = Unconfirmed {
        reason: Reason::Workspace,
    };
    let Ok(path) = root(window.app_handle()) else {
        return Ok(unavailable);
    };
    Ok(
        tauri::async_runtime::spawn_blocking(move || lookup.read(&path))
            .await
            .unwrap_or(unavailable),
    )
}

#[tauri::command]
pub(crate) async fn compare_saved_campaign_cv_text<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    request: tauri::ipc::Request<'_>,
) -> Result<saved_binding::Comparison, Error> {
    use saved_binding::{Comparison, Reason};
    let Some(input) = saved_cv_reference_input(request.body()) else {
        return Ok(Comparison::unavailable(Reason::Reference));
    };
    let lookup = match saved_binding::Lookup::parse(window.label(), input) {
        Ok(lookup) => lookup,
        Err(reason) => return Ok(Comparison::unavailable(reason)),
    };
    let unavailable = Comparison::unavailable(Reason::Workspace);
    let Ok(path) = root(window.app_handle()) else {
        return Ok(unavailable);
    };
    Ok(
        tauri::async_runtime::spawn_blocking(move || lookup.compare(&path))
            .await
            .unwrap_or(unavailable),
    )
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

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum WordingInput {
    Review { request: wording::ReviewInput },
    Stage { request: wording::StageInput },
    Check { request: wording::ReceiptInput },
    Commit { request: wording::ReceiptInput },
    Latest { binding: DraftBinding },
}

#[tauri::command]
pub(crate) async fn campaign_cv_wording(
    app: AppHandle,
    input: WordingInput,
) -> Result<serde_json::Value, Error> {
    let path = root(&app)?;
    local(move || {
        match input {
            WordingInput::Review { request } => {
                serde_json::to_value(wording::review(&path, request)?)
            }
            WordingInput::Stage { request } => {
                serde_json::to_value(wording::stage(&path, request)?)
            }
            WordingInput::Check { request } => {
                serde_json::to_value(wording::check(&path, &request)?)
            }
            WordingInput::Commit { request } => {
                serde_json::to_value(wording::commit(&path, request)?)
            }
            WordingInput::Latest { binding } => {
                serde_json::to_value(wording::latest(&path, binding)?)
            }
        }
        .map_err(|_| Error::StoreUnavailable)
    })
    .await
}

#[tauri::command]
pub(crate) async fn preview_campaign_cv_layout<R: Runtime>(
    app: AppHandle<R>,
    request: tauri::ipc::Request<'_>,
) -> Result<layout_preview::Preview, Error> {
    let value = saved_cv_reference_input(request.body()).ok_or(Error::InvalidRequest)?;
    let input = layout_preview::Input::parse(value)?;
    let path = root(&app)?;
    local(move || layout_preview::preview(&path, input)).await
}

/// Only an explicit Choose request can open a native window. A late dialog
/// result is usable solely by its original live editor and saved parent.
#[tauri::command]
pub(crate) async fn campaign_cv_photo(
    window: tauri::WebviewWindow,
    state: State<'_, Arc<Reviews>>,
    picker: State<'_, Arc<crate::career_document_picker::SelectionOwner>>,
    request: tauri::ipc::Request<'_>,
) -> Result<serde_json::Value, Error> {
    if window.label() != "main" {
        return Err(Error::InvalidRequest);
    }
    let page = state.photo_editor.page();
    let input = retained_photo::Input::parse(
        saved_cv_reference_input(request.body()).ok_or(Error::InvalidRequest)?,
    )?;
    let path = root(window.app_handle())?;
    let reviews = state.inner().clone();
    let task = input.clone();
    let result = if input.chooses_file() {
        let parent = reviews.clone();
        let initial = path.clone();
        let ticket =
            local(move || retained_photo::begin_choice(&parent, &initial, task, page)).await?;
        let current = reviews.clone();
        let selected = path.clone();
        let attempt = ticket.clone();
        let outcome = crate::career_document_picker::choose_cv_photo(
            window,
            picker.inner().clone(),
            move || attempt.current(&current, &selected),
        )
        .await;
        local(move || {
            let failed = outcome.is_err();
            let reply =
                retained_photo::finish_choice(&reviews, &path, ticket, outcome.ok().flatten())?;
            if failed {
                return Err(Error::ReviewUnavailable);
            }
            Ok(reply)
        })
        .await?
    } else {
        local(move || retained_photo::handle(&reviews, &path, task, page)).await?
    };
    state.photo_editor.require_page(page)?;
    Ok(input.reply(result))
}

#[tauri::command]
pub(crate) async fn campaign_graphical_cv_file<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, Arc<Reviews>>,
    request: tauri::ipc::Request<'_>,
) -> Result<Option<graphical_file::Response>, Error> {
    let value = saved_cv_reference_input(request.body()).ok_or(Error::InvalidRequest)?;
    let input = graphical_file::Input::parse(value)?;
    // Bind before the blocking job is queued. A successor page cannot lend
    // this invocation a newer stamp while the worker is waiting.
    let page = input.capture_page(&state.graphical_presented)?;
    let path = root(&app)?;
    let reviews = state.inner().clone();
    local(move || graphical_file::handle_on_page(&reviews, &path, input, page)).await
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
    local(move || {
        #[cfg(all(target_os = "linux", feature = "cv-inspection-workspace"))]
        {
            draft_order::save_file_with_published_owner(&reviews, &path, input)
        }
        #[cfg(not(all(target_os = "linux", feature = "cv-inspection-workspace")))]
        {
            draft_order::save_file(&reviews, &path, input)
        }
    })
    .await
}

#[tauri::command]
pub(crate) async fn check_campaign_cv_draft_export(
    app: AppHandle,
    input: ExportInput,
) -> Result<ExportCheck, Error> {
    let path = root(&app)?;
    local(move || draft_order::check_file(&path, input)).await
}

#[test]
fn mixed_history_is_an_explicit_page_read_without_a_second_operation() {
    use serde_json::json;
    let goal = Uuid::new_v4();
    let page = json!({"view":"document_history","goalId":goal,"before":null});
    let input = serde_json::from_value::<ListInput>(page.clone()).unwrap();
    assert!(input.is_history_page().unwrap());
    let strict = serde_json::from_value::<ListInput>(json!({"goalId":goal,"before":null})).unwrap();
    assert!(!strict.is_history_page().unwrap());
    let mut crossed = page.clone();
    crossed["operationId"] = json!(Uuid::new_v4());
    let exact = serde_json::from_value::<ListInput>(crossed).unwrap();
    assert_eq!(exact.is_history_page(), Err(Error::ReviewUnavailable));
    let mut unknown = page;
    unknown["view"] = json!("other");
    assert!(serde_json::from_value::<ListInput>(unknown).is_err());
}

#[test]
fn saved_cv_binding_accepts_only_the_input_envelope() {
    use serde_json::json;
    use tauri::ipc::InvokeBody;
    let input = json!({"kind": "history"});
    let ordinary = InvokeBody::Json(json!({"input": input}));
    assert_eq!(saved_cv_reference_input(&ordinary), Some(&input));
    for payload in [
        InvokeBody::Raw(vec![1]),
        InvokeBody::Json(json!({"input": input, "path": "other"})),
        InvokeBody::Json(json!({"input": input, "receipt": {}})),
        InvokeBody::Json(input),
    ] {
        assert!(saved_cv_reference_input(&payload).is_none());
    }
}

#[cfg(test)]
#[test]
fn the_local_letter_choice_cannot_be_inferred_or_supply_an_owner() {
    use serde_json::{from_value, json};
    let request = json!({
        "operationId": Uuid::new_v4(),
        "campaignId": Uuid::new_v4(),
        "assessmentId": Uuid::new_v4(),
        "selection": {
            "goalId": Uuid::new_v4(),
            "vacancyId": "reviewed-job",
            "postingIndex": 0,
            "revision": "retained"
        },
        "kind": "letter",
        "language": "it",
        "facts": [],
        "narrative": null
    });
    let intent = json!({"version":"v1", "expected":"a".repeat(64)});
    let check = json!({"action":"check_local_letter", "request":request});
    let prepare = json!({"action":"prepare_local_letter", "request":request, "intent":intent});
    assert!(matches!(
        from_value(request.clone()),
        Ok(MaterialInput::Source(_))
    ));
    assert!(matches!(
        from_value(check.clone()),
        Ok(MaterialInput::Local(LocalAction::CheckLocalLetter { .. }))
    ));
    assert!(matches!(
        from_value(prepare.clone()),
        Ok(MaterialInput::Local(LocalAction::PrepareLocalLetter { .. }))
    ));
    let recover = json!({"action":"recover_local_letter", "request":request, "intent":intent});
    for mut body in [recover.clone(), prepare.clone()] {
        for version in ["v1", "v2"] {
            body["intent"]["version"] = json!(version);
            assert!(matches!(
                from_value(body.clone()),
                Ok(MaterialInput::Local(_))
            ));
        }
        body["intent"]["version"] = json!("v3");
        assert!(from_value::<MaterialInput>(body).is_err());
    }
    for mut body in [request.clone(), check.clone(), prepare.clone(), recover] {
        body["applicantId"] = json!(Uuid::new_v4());
        assert!(from_value::<MaterialInput>(body).is_err());
    }
    let mut implicit = request.clone();
    implicit["intent"] = intent.clone();
    let mut extra = prepare.clone();
    extra["intent"]["instruction"] = json!("Shorter");
    let mut ambiguous = check.clone();
    ambiguous["intent"] = intent;
    for invalid in [
        implicit,
        extra,
        ambiguous,
        json!({"action":"prepare_local_letter", "request":request}),
        json!({"action":"recover_local_letter", "request":request}),
        json!({"action":"recover_local_letter", "request":request, "intent":{"version":"v2","expected":"not a digest"}}),
        json!({"action":"prepare_local_letter", "request":request, "intent":{"version":"v1","expected":"not a digest"}}),
        json!({"action":"write_letter", "request":request}),
    ] {
        assert!(from_value::<MaterialInput>(invalid).is_err());
    }
}
