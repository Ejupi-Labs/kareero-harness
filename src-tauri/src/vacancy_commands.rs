use crate::{
    assessment_store::{self, PostingChoice},
    vacancy_assessment::{Assessment, AssessmentDraft, Preview, SaveAssessment},
};
use crate::{vacancies::*, vacancy_service::VacancyService};
use std::sync::{Arc, Mutex};
use tauri::{Manager, State};
#[derive(Default)]
pub struct VacancyCommands {
    service: Mutex<Option<Arc<VacancyService>>>,
}
impl VacancyCommands {
    fn service(&self, app: &tauri::AppHandle) -> Result<Arc<VacancyService>, VacancyError> {
        let mut current = self.service.lock().map_err(|_| VacancyError::store())?;
        if let Some(service) = &*current {
            return Ok(service.clone());
        }
        let dir = app
            .path()
            .app_local_data_dir()
            .map_err(|_| VacancyError::store())?;
        let service = Arc::new(VacancyService::new(dir));
        *current = Some(service.clone());
        Ok(service)
    }
}
pub(crate) async fn local<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, VacancyError> + Send + 'static,
) -> Result<T, VacancyError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| VacancyError::store())?
}
#[tauri::command]
pub async fn prepare_vacancy_read(
    app: tauri::AppHandle,
    state: State<'_, VacancyCommands>,
    input: PrepareInput,
) -> Result<VacancyReview, VacancyError> {
    let service = state.service(&app)?;
    local(move || service.prepare(input)).await
}
#[tauri::command]
pub async fn dismiss_vacancy_read(
    app: tauri::AppHandle,
    state: State<'_, VacancyCommands>,
    input: ReviewInput,
) -> Result<bool, VacancyError> {
    let service = state.service(&app)?;
    local(move || service.dismiss(input)).await
}
#[tauri::command]
pub async fn confirm_vacancy_read(
    app: tauri::AppHandle,
    state: State<'_, VacancyCommands>,
    input: ReviewInput,
) -> Result<ReadOutcome, VacancyError> {
    let service = state.service(&app)?;
    local(move || tauri::async_runtime::block_on(service.confirm(input))).await
}
#[tauri::command]
pub async fn keep_goal_vacancy(
    app: tauri::AppHandle,
    state: State<'_, VacancyCommands>,
    input: KeepInput,
) -> Result<SavedVacancy, VacancyError> {
    let service = state.service(&app)?;
    local(move || service.keep(input)).await
}
#[tauri::command]
pub async fn list_goal_vacancies(
    app: tauri::AppHandle,
    state: State<'_, VacancyCommands>,
    input: ListInput,
) -> Result<VacancyList, VacancyError> {
    let service = state.service(&app)?;
    local(move || service.list(input)).await
}
#[tauri::command]
pub async fn keep_pending_vacancy_source(
    app: tauri::AppHandle,
    state: State<'_, VacancyCommands>,
    input: KeepPendingInput,
) -> Result<crate::pending_source_store::PendingSource, VacancyError> {
    let service = state.service(&app)?;
    local(move || service.keep_pending_source(input)).await
}
#[tauri::command]
pub async fn list_pending_vacancy_sources(
    app: tauri::AppHandle,
    state: State<'_, VacancyCommands>,
    input: ListInput,
) -> Result<Vec<crate::pending_source_store::PendingSource>, VacancyError> {
    let service = state.service(&app)?;
    local(move || service.list_pending_sources(input)).await
}
#[tauri::command]
pub async fn remove_pending_vacancy_source(
    app: tauri::AppHandle,
    state: State<'_, VacancyCommands>,
    input: PendingSourceInput,
) -> Result<bool, VacancyError> {
    let service = state.service(&app)?;
    local(move || service.remove_pending_source(input)).await
}
#[tauri::command]
pub async fn get_goal_vacancy(
    app: tauri::AppHandle,
    state: State<'_, VacancyCommands>,
    input: GetInput,
) -> Result<Option<SavedVacancy>, VacancyError> {
    let service = state.service(&app)?;
    local(move || service.get(input)).await
}

#[tauri::command]
pub async fn open_vacancy_source(
    app: tauri::AppHandle,
    state: State<'_, VacancyCommands>,
    input: OpenInput,
) -> Result<bool, VacancyError> {
    let service = state.service(&app)?;
    local(move || service.open_source_with(input, webbrowser::open)).await
}

fn data_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, VacancyError> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| VacancyError::store())
}
#[tauri::command]
pub async fn list_assessment_postings(
    app: tauri::AppHandle,
    input: GetInput,
) -> Result<Vec<PostingChoice>, VacancyError> {
    let dir = data_dir(&app)?;
    local(move || assessment_store::choices(&dir, input)).await
}
#[tauri::command]
pub async fn preview_vacancy_assessment(
    app: tauri::AppHandle,
    input: AssessmentDraft,
) -> Result<Preview, VacancyError> {
    let dir = data_dir(&app)?;
    local(move || assessment_store::preview(&dir, input)).await
}
#[tauri::command]
pub async fn save_vacancy_assessment(
    app: tauri::AppHandle,
    input: SaveAssessment,
) -> Result<Assessment, VacancyError> {
    let dir = data_dir(&app)?;
    local(move || assessment_store::save(&dir, input)).await
}
#[tauri::command]
pub async fn check_vacancy_assessment(
    app: tauri::AppHandle,
    input: SaveAssessment,
) -> Result<Option<Assessment>, VacancyError> {
    let dir = data_dir(&app)?;
    local(move || assessment_store::check(&dir, input)).await
}
#[tauri::command]
pub async fn list_vacancy_assessments(
    app: tauri::AppHandle,
    input: GetInput,
) -> Result<Vec<Assessment>, VacancyError> {
    let dir = data_dir(&app)?;
    local(move || assessment_store::history(&dir, input)).await
}
