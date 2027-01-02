mod applicant_check_feedback;
mod applicant_enrollment_bootstrap;
mod applicant_enrollment_commands;
#[cfg(all(test, target_os = "linux", feature = "enrollment-custody-proof"))]
mod applicant_enrollment_custody;
mod applicant_enrollment_review;
mod application_actions;
mod application_commands;
mod application_followup;
mod application_followup_commands;
mod application_packet;
mod assessment_store;
pub mod browser_source_rule;
pub mod campaign;
mod campaign_document_packet;
mod campaign_document_packet_commands;
mod campaign_materials;
mod campaign_materials_commands;
#[cfg(target_os = "linux")]
mod campaign_word_copy_commands;
pub mod career_document_commands;
mod career_document_db;
mod career_document_picker;
pub mod career_documents;
pub mod career_history;
pub mod career_history_drafts;
mod companion_delivery_commands;
#[cfg(target_os = "linux")]
mod company_priorities;
mod contact_details;
mod controlled_portal;
mod cv_order_feedback;
#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
pub mod cv_workspace_request;
mod desktop_accessibility;
mod direction_comparison;
mod draft_commands;
mod employer_exclusion;
#[cfg(test)]
mod employer_exclusion_fixture;
#[cfg(test)]
mod followed_companies;
mod goal_agent;
#[cfg(target_os = "linux")]
pub mod mail_calibration;
pub mod mail_request_observer;
#[cfg(target_os = "linux")]
mod prior_application_history;
mod retained_entries;
mod saved_goal_entries;
pub use goal_agent::companion_delivery as reviewed_application;
pub mod goal_draft_store;
pub mod goal_drafts;
pub mod goal_search;
pub mod goal_search_store;
pub mod goal_search_types;
pub mod goal_store;
pub mod goals;
#[cfg(all(target_os = "linux", any(kareero_letter_model, test)))]
mod letter_model_test;

// Keep the inert protocol tests on Linux builders of any architecture.
// No command is registered for the unsupported desktop.
#[cfg(all(target_os = "linux", test, not(kareero_letter_model)))]
#[test]
fn the_foreground_test_rejects_raw_data_before_any_work() {
    let body = tauri::ipc::InvokeBody::Raw(Vec::new());
    assert_eq!(
        letter_model_test::request(std::path::PathBuf::new(), &body),
        Err("invalid_input")
    );
    letter_model_test::retire_view();
    let _: fn() -> Option<u8> = letter_model_test::model_test_helper;
}
pub mod listing_fixture;
mod listing_review;
mod local_search_sources;
#[cfg(test)]
mod lock_release;
mod manual_listing_commands;
mod manual_listings;
#[cfg(kareero_letter_model)]
pub use letter_model_test::model_test_helper;
mod data_folder;
mod model_commands;
#[cfg(test)]
mod model_proposal_tests;
mod model_proposals;
mod model_transport;
mod packet_commands;
mod packet_export;
mod packet_store;
mod pending_source_store;
mod portal_checkpoint;
pub mod portal_credentials;
pub mod profile_fact_store;
pub mod profile_facts;
mod provider_connection_actions;
mod provider_connection_commands;
mod recorded_object;
mod saved_cv_inspection;
mod schedule_commands;
mod search_schedule;
mod search_schedule_store;
mod secret_entry;
mod stopped_save;
pub mod vacancies;
mod vacancy_assessment;
mod vacancy_commands;
pub mod vacancy_service;
mod vacancy_source_trial;
#[cfg(test)]
#[path = "vacancy_source_trial/tests.rs"]
mod vacancy_source_trial_tests;
mod vacancy_store;
use ordinary_store::{sqlite_header, store_file};

// The native writers and the saved page reader share the original contract
// and state engine. Only the installed worker and tests need the Word order checks.
#[cfg(any(
    all(test, unix),
    all(target_os = "linux", feature = "cv-inspection-workspace")
))]
use saved_cv_inspection::contract;
#[cfg(any(
    all(test, unix),
    all(
        target_os = "linux",
        target_arch = "aarch64",
        feature = "cv-inspection-workspace"
    )
))]
use saved_cv_inspection::{plain_content, role_evidence};
#[cfg(all(test, unix))]
#[path = "saved_cv_inspection/tests/fault_controls.rs"]
mod fault_controls;
#[cfg(any(
    all(test, unix),
    all(
        target_os = "linux",
        target_arch = "aarch64",
        feature = "cv-inspection-workspace"
    )
))]
#[path = "saved_cv_inspection/ordered_content.rs"]
mod ordered_content;
#[cfg(any(
    all(test, unix),
    all(target_os = "linux", feature = "cv-inspection-workspace")
))]
#[path = "saved_cv_inspection/state.rs"]
mod state;

use goal_search::SearchService;
use goal_search_types::{
    GetSearchInput, PrepareInput, SearchError, SearchErrorCode, SearchResult, StartInput,
    WithdrawInput, Withdrawal,
};
use goal_store::GoalStore;
use goals::{
    CreateGoalInput, ErrorCode, GetGoalInput, Goal, GoalError, ListSavedGoalsInput, SavedGoalPage,
    Today, normalize_input, validate_id,
};
use profile_fact_store::ProfileFactStore;
use profile_facts::{
    ConfirmationInput, ConfirmationResult, GetProfileFactInput, ProfileError, ProfileErrorCode,
    ProfileField, ProfileGet, ProfileList, normalize, validate_uuid,
};
use std::sync::Arc;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

#[tauri::command]
async fn list_profile_facts(app: tauri::AppHandle) -> Result<ProfileList, ProfileError> {
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| ProfileError::code(ProfileErrorCode::StoreUnavailable))?;
    tauri::async_runtime::spawn_blocking(move || {
        ProfileFactStore::new(path)
            .list()
            .map(|facts| ProfileList { facts })
    })
    .await
    .map_err(|_| ProfileError::code(ProfileErrorCode::StoreUnavailable))?
}

#[tauri::command]
async fn get_profile_fact(
    app: tauri::AppHandle,
    input: serde_json::Value,
) -> Result<ProfileGet, ProfileError> {
    let input: GetProfileFactInput = serde_json::from_value(input)
        .map_err(|_| ProfileError::code(ProfileErrorCode::Validation))?;
    validate_uuid(&input.fact_id, ProfileField::FactId)?;
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| ProfileError::code(ProfileErrorCode::StoreUnavailable))?;
    tauri::async_runtime::spawn_blocking(move || {
        ProfileFactStore::new(path)
            .get(&input.fact_id)
            .map(|fact| ProfileGet { fact })
    })
    .await
    .map_err(|_| ProfileError::code(ProfileErrorCode::StoreUnavailable))?
}

#[tauri::command]
async fn confirm_profile_fact(
    app: tauri::AppHandle,
    input: serde_json::Value,
) -> Result<ConfirmationResult, ProfileError> {
    let input: ConfirmationInput = serde_json::from_value(input)
        .map_err(|_| ProfileError::code(ProfileErrorCode::Validation))?;
    let input = normalize(input)?;
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| ProfileError::code(ProfileErrorCode::SaveNotWritten))?;
    let request_id = input.request_id.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || ProfileFactStore::new(path).confirm(input))
            .await
            .map_err(|_| ProfileError::code(ProfileErrorCode::SaveOutcomeUnknown))?;
    result.map_err(|error| error.settled(&request_id))
}

#[tauri::command]
async fn check_profile_confirmation(
    app: tauri::AppHandle,
    input: serde_json::Value,
) -> Result<ConfirmationResult, ProfileError> {
    let input: ConfirmationInput = serde_json::from_value(input)
        .map_err(|_| ProfileError::code(ProfileErrorCode::Validation))?;
    let input = normalize(input)?;
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| ProfileError::code(ProfileErrorCode::StoreUnavailable))?;
    tauri::async_runtime::spawn_blocking(move || ProfileFactStore::new(path).check(input))
        .await
        .map_err(|_| ProfileError::code(ProfileErrorCode::StoreUnavailable))?
}

#[tauri::command]
async fn get_today(app: tauri::AppHandle) -> Result<Today, GoalError> {
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?;
    tauri::async_runtime::spawn_blocking(move || GoalStore::new(path).get_today())
        .await
        .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?
}

#[tauri::command]
async fn get_goal(app: tauri::AppHandle, input: GetGoalInput) -> Result<Goal, GoalError> {
    validate_id(&input.id)?;
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?;
    tauri::async_runtime::spawn_blocking(move || GoalStore::new(path).get_goal(&input.id))
        .await
        .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?
}

#[tauri::command]
async fn create_goal(app: tauri::AppHandle, input: CreateGoalInput) -> Result<Goal, GoalError> {
    let input = normalize_input(input)?;
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| GoalError::code(ErrorCode::SaveNotWritten))?;
    tauri::async_runtime::spawn_blocking(move || GoalStore::new(path).create_goal(input))
        .await
        .map_err(|_| GoalError::code(ErrorCode::SaveOutcomeUnknown))?
}

#[tauri::command]
async fn list_saved_goals(
    app: tauri::AppHandle,
    input: ListSavedGoalsInput,
) -> Result<SavedGoalPage, GoalError> {
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?;
    tauri::async_runtime::spawn_blocking(move || {
        GoalStore::new(path).list_saved_goals(input.after_goal_id.as_deref())
    })
    .await
    .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?
}
#[tauri::command]
async fn prepare_goal_search(
    state: tauri::State<'_, Arc<SearchService>>,
    input: PrepareInput,
    checkpoint: Option<goal_search_store::returning::Revision>,
) -> Result<goal_search::Preparation, SearchError> {
    let service = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || match checkpoint {
        Some(version) => service.prepare_version(input, Some(version)),
        None => service.prepare(input),
    })
    .await
    .map_err(|_| SearchError::new(SearchErrorCode::StoreUnavailable))?
}
#[tauri::command]
async fn return_to_goal_search(
    state: tauri::State<'_, Arc<SearchService>>,
    goal_id: String,
    command: goal_search::ReturnCommand,
) -> Result<goal_search_store::returning::ReturnState, SearchError> {
    let service = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || service.return_to(&goal_id, command))
        .await
        .map_err(|_| SearchError::new(SearchErrorCode::StoreUnavailable))?
}
#[tauri::command]
async fn withdraw_goal_search_review(
    state: tauri::State<'_, Arc<SearchService>>,
    input: WithdrawInput,
) -> Result<Withdrawal, SearchError> {
    let service = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || service.withdraw(input))
        .await
        .map_err(|_| SearchError::new(SearchErrorCode::StoreUnavailable))?
}
#[tauri::command]
async fn start_goal_search(
    state: tauri::State<'_, Arc<SearchService>>,
    input: StartInput,
) -> Result<SearchResult, SearchError> {
    let service = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || service.start(input))
        .await
        .map_err(|_| SearchError::new(SearchErrorCode::StoreUnavailable))?
}
#[tauri::command]
async fn get_goal_search(
    state: tauri::State<'_, Arc<SearchService>>,
    input: GetSearchInput,
) -> Result<SearchResult, SearchError> {
    let service = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || service.get(input))
        .await
        .map_err(|_| SearchError::new(SearchErrorCode::StoreUnavailable))?
}

/// A package diagnostic for the compiled counter without opening a model.
#[cfg(target_os = "linux")]
pub fn local_letter_counter_link_available() -> bool {
    campaign_materials::local_letter_disclosure::native_counter::link_available()
}

#[cfg(target_os = "linux")]
#[test]
fn packaging_names_only_the_compiled_linux_variant() {
    assert_eq!(linux_package_variant(false, false), Some("default"));
    assert_eq!(linux_package_variant(true, false), Some("counter"));
    assert_eq!(
        linux_package_variant(false, true),
        Some("cv-inspection-workspace")
    );
    assert_eq!(linux_package_variant(true, true), None);
}

#[cfg(target_os = "linux")]
#[test]
fn verifying_the_package_cannot_request_workspace_creation() {
    let identity = std::ffi::OsString::from("--check-linux-package");
    let launch = std::ffi::OsString::from("--prepare-cv-inspection-workspace");
    assert_eq!(
        linux_package_diagnostic([launch.clone()].into_iter(), None),
        None
    );
    assert_eq!(
        linux_package_diagnostic([identity.clone(), launch].into_iter(), None),
        Some(2)
    );
    let disagree: fn() -> bool = || !cfg!(kareero_local_letter_counter);
    assert_eq!(
        linux_package_diagnostic([identity].into_iter(), Some(disagree)),
        Some(1)
    );
}

#[cfg(target_os = "linux")]
fn linux_package_variant(counter: bool, cv_workspace: bool) -> Option<&'static str> {
    match (counter, cv_workspace) {
        (false, false) => Some("default"),
        (true, false) => Some("counter"),
        (false, true) => Some("cv-inspection-workspace"),
        (true, true) => None,
    }
}

/// Report the native build identity used by the Linux distribution builder.
#[cfg(target_os = "linux")]
pub fn linux_package_diagnostic(
    mut arguments: impl Iterator<Item = std::ffi::OsString>,
    check_counter_link: Option<fn() -> bool>,
) -> Option<u8> {
    if arguments.next().as_deref() != Some(std::ffi::OsStr::new("--check-linux-package")) {
        return None;
    }
    if arguments.next().is_some() {
        return Some(2);
    }
    let enabled = cfg!(kareero_local_letter_counter);
    if check_counter_link.is_some_and(|check| check() != enabled) {
        return Some(1);
    }
    let revision = option_env!("KAREERO_LINUX_PACKAGE_REVISION").unwrap_or("unpackaged");
    let Some(variant) = linux_package_variant(enabled, cfg!(feature = "cv-inspection-workspace"))
    else {
        return Some(1);
    };
    println!("{revision} {variant}");
    Some(0)
}

/// End a save of the Agent session and application history which a stopped process left
/// unfinished. A process calls this when it starts; a worker's mail turn also asks for it
/// after two turns which could not read the history.
pub fn recover_stopped_application_history(root: &std::path::Path) {
    goal_agent::end_stopped_history_save(root);
}

/// End a save of the application follow-up, the portal passwords or the browser
/// inbox which a stopped process left unfinished. Their pages only read until the
/// person or the browser saves, and offer nothing to save when the read fails. A
/// process calls this once, when it starts.
pub fn recover_stopped_page_saves(root: &std::path::Path) {
    application_followup::end_stopped_save(root);
    portal_credentials::end_stopped_save(root);
    listing_inbox::Inbox::new(root).end_stopped_save();
}

/// What the desktop does once, before the person can use it.
fn set_up<R: tauri::Runtime>(app: &mut tauri::App<R>) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    app.manage(campaign_word_copy_commands::CommandOwner::default());
    // Before the scheduler and the window, which would otherwise create the data folder
    // with permissions that the stores refuse.
    data_folder::prepare(&app.path().app_local_data_dir()?);
    // Before anything reads the history, which a save left unfinished keeps closed.
    recover_stopped_application_history(&app.path().app_local_data_dir()?);
    // Likewise the saved connections, which the pages read without writing.
    provider_connections::end_stopped_saves(&app.path().app_local_data_dir()?);
    // And the stores whose pages cannot end a save themselves.
    recover_stopped_page_saves(&app.path().app_local_data_dir()?);
    // In the background, so that a slow password store does not hold the window.
    let folder = app.path().app_local_data_dir()?;
    std::thread::spawn(move || provider_connections::remove_unused_entries(&folder));
    schedule_commands::start(app)?;
    // Before any page can read them, end saves which a stop interrupted.
    #[cfg(target_os = "linux")]
    if let (Ok(config), Ok(profile)) =
        (app.path().app_config_dir(), app.path().app_local_data_dir())
    {
        applicant_enrollment_bootstrap::linux::anchor::restore_stopped_saves(&config, &profile);
    }
    app.manage(Arc::new(SearchService::new(
        app.path().app_local_data_dir()?,
    )));
    let main = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()));
    #[cfg(target_os = "linux")]
    let main = {
        let development = cfg!(debug_assertions)
            && tauri::is_dev()
            && app.config().build.dev_url.as_ref().is_some_and(|url| {
                url.scheme() == "http"
                    && url.host_str() == Some("127.0.0.1")
                    && url.port() == Some(1420)
            });
        // These display markers advertise the adapter version. Native authority governs invokes.
        main.initialization_script(format!(
            r#"
            if (window === window.top
                && ((window.location.protocol === "tauri:" && window.location.host === "localhost")
                    || ({development} && window.location.origin === "http://127.0.0.1:1420"))) {{
                if ({arm} && window.location.protocol === "tauri:" && window.location.host === "localhost") {{
                    Object.defineProperty(window, "__KAREERO_LETTER_MODEL_TEST__", {{
                        value: 1, writable: false, configurable: false
                    }});
                }}
                for (const name of ["__KAREERO_SAVED_MODEL_CHECK__", "__KAREERO_SAVED_PANTA_CRITERIA__",
                    "__KAREERO_COMPANY_SOURCE_CHECK__", "__KAREERO_COMPANY_WEBSITE__",
                    "__KAREERO_CAMPAIGN_EMAIL_HISTORY__", "__KAREERO_WRITING_PREFERENCES__",
                    "__KAREERO_COMPANY_PRIORITIES__", "__KAREERO_OPEN_APPLICATION__",
                    "__KAREERO_PRIVATE_COMPANY_NOTE__", "__KAREERO_APPLICANT_RECORDS__"]) {{
                    Object.defineProperty(window, name, {{
                        value: 1,
                        writable: false,
                        configurable: false
                    }});
                }}
            }}
            "#,
            arm = cfg!(kareero_letter_model)
        ))
    };
    #[cfg(target_os = "linux")]
    let main = main.initialization_script(
        "Object.defineProperty(window,'__KAREERO_CAMPAIGN_WORD_COPY__',{value:true});",
    );
    #[cfg(all(target_os = "linux", feature = "cv-inspection-workspace"))]
    let main = main.initialization_script(
        "Object.defineProperty(window,'__KAREERO_CV_INSPECTION_RECORDS__',{value:true});",
    );
    main.title("Kareero")
        .inner_size(960.0, 700.0)
        .min_inner_size(600.0, 480.0)
        .on_page_load(|window, page| {
            if matches!(page.event(), tauri::webview::PageLoadEvent::Started) {
                if let Some(reviews) =
                    window.try_state::<applicant_enrollment_review::ApplicantSetupReviews>()
                {
                    reviews.page_replaced();
                }
                if let Some(reviews) = window.try_state::<Arc<campaign_materials::Reviews>>() {
                    reviews.letter_files.page_replaced();
                }
            }
        })
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .on_navigation(|url| {
            let bundled = (url.scheme() == "tauri" && url.host_str() == Some("localhost"))
                || (matches!(url.scheme(), "http" | "https")
                    && url.host_str() == Some("tauri.localhost")
                    && url.port().is_none());
            let development = cfg!(debug_assertions)
                && url.scheme() == "http"
                && url.host_str() == Some("127.0.0.1")
                && url.port() == Some(1420);
            bundled || development
        })
        .build()?;
    // Beside the open window, delete the CV photos which earlier versions left behind.
    if let Some(reviews) = app.try_state::<Arc<campaign_materials::Reviews>>() {
        let reviews = reviews.inner().clone();
        let folder = app.path().app_local_data_dir()?;
        std::thread::spawn(move || {
            campaign_materials::draft_order::retained_photo::clear_leftovers(&reviews, &folder)
        });
    }
    Ok(())
}

pub fn run() {
    let applicant_reviews = applicant_enrollment_review::ApplicantSetupReviews::default();
    let builder = tauri::Builder::default().manage(applicant_reviews.clone());
    #[cfg(target_os = "linux")]
    let builder = builder.manage(
        applicant_enrollment_bootstrap::linux::anchor::NativeApplicantReviews(Arc::new(
            applicant_reviews,
        )),
    );
    #[cfg(all(target_os = "linux", feature = "cv-inspection-workspace"))]
    let builder = builder.manage(Arc::new(
        campaign_materials_commands::inspection::Offers::default(),
    ));
    builder
        .manage(Arc::new(saved_goal_entries::Entries::default()))
        .on_page_load(|view, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Started {
                #[cfg(kareero_letter_model)]
                if view.label() == "main" {
                    letter_model_test::retire_view();
                }
                view.state::<Arc<saved_goal_entries::Entries>>()
                    .teardown(view.label());
                if view.label() == "main"
                    && let Some(reviews) = view.try_state::<Arc<campaign_materials::Reviews>>()
                {
                    reviews.graphical_presented.page_replaced();
                    reviews.photo_editor.page_replaced();
                }
                #[cfg(target_os = "linux")]
                if view.label() == "main" {
                    campaign_word_copy_commands::retire(view.app_handle());
                }
                #[cfg(all(target_os = "linux", feature = "cv-inspection-workspace"))]
                if view.label() == "main" {
                    view.state::<Arc<campaign_materials_commands::inspection::Offers>>()
                        .retire();
                }
            }
        })
        .on_window_event(|window, event| {
            #[cfg(target_os = "linux")]
            if window.label() == "main"
                && matches!(
                    event,
                    tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
                )
            {
                campaign_word_copy_commands::retire(window.app_handle());
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                #[cfg(kareero_letter_model)]
                if window.label() == "main" {
                    letter_model_test::retire_view();
                }
                window
                    .state::<Arc<saved_goal_entries::Entries>>()
                    .teardown(window.label());
                #[cfg(all(target_os = "linux", feature = "cv-inspection-workspace"))]
                if window.label() == "main" {
                    window
                        .state::<Arc<campaign_materials_commands::inspection::Offers>>()
                        .retire();
                }
                if window.label() == "main"
                    && let Some(reviews) = window.try_state::<Arc<campaign_materials::Reviews>>()
                {
                    reviews.graphical_presented.page_replaced();
                    reviews.photo_editor.page_replaced();
                    reviews.letter_files.page_replaced();
                }
                if window.label() == "main"
                    && let Some(reviews) =
                        window.try_state::<applicant_enrollment_review::ApplicantSetupReviews>()
                {
                    reviews.page_replaced();
                }
            }
        })
        .manage(goal_agent::LiveOperations::default())
        .manage(Arc::new(
            companion_delivery_commands::LiveApplication::default(),
        ))
        .manage(model_proposals::ModelReviews::default())
        .manage(vacancy_commands::VacancyCommands::default())
        .manage(application_commands::Reviews::default())
        .manage(portal_credentials::PreparationReviews::default())
        .manage(Arc::new(application_packet::PacketReviews::default()))
        .manage(Arc::new(campaign_document_packet::Reviews::default()))
        .manage(Arc::new(campaign_materials::Reviews::default()))
        .manage(Arc::new(career_document_picker::SelectionOwner::default()))
        .setup(|app| set_up(app))
        .invoke_handler(tauri::generate_handler![
            campaign::goal_campaign_search,
            campaign::packet_picker::manage_goal_packet_candidate,
            campaign::worker::list_goal_campaign_controls,
            campaign::activity::read_campaign_activity,
            campaign::worker::update_goal_campaign_control,
            campaign::worker::manage_installed_campaign_worker,
            goal_agent::gmail_mandate::manage_goal_gmail_mandate,
            goal_agent::employer_exclusions::manage_employer_exclusions,
            career_document_commands::list_career_documents,
            career_document_commands::check_career_document_import,
            career_document_picker::choose_career_document,
            career_document_picker::import_career_document,
            career_document_picker::abandon_career_document_selection,
            career_document_commands::preview_career_history,
            career_document_commands::list_history_drafts,
            goal_agent::history::manage_history_draft,
            vacancy_source_trial::preview_vacancy_source,
            vacancy_source_trial::library::visit_saved_vacancy_sources,
            career_document_commands::preview_history_kind_revision,
            career_document_commands::save_history_kind_revision,
            career_document_commands::check_history_kind_revision,
            campaign_document_packet_commands::review_campaign_document_packet,
            campaign_document_packet_commands::list_campaign_document_packets,
            campaign_document_packet_commands::present_campaign_document_packet,
            campaign_document_packet_commands::save_campaign_document_packet,
            campaign_document_packet_commands::check_campaign_document_packet,
            campaign_document_packet_commands::read_saved_campaign_packet_cv,
            campaign_document_packet_commands::read_saved_campaign_packet_letters,
            campaign_document_packet_commands::compare_saved_campaign_packet_cv_text,
            #[cfg(target_os = "linux")]
            campaign_word_copy_commands::review_campaign_word_copy,
            #[cfg(target_os = "linux")]
            campaign_word_copy_commands::choose_campaign_word_copy_folder,
            #[cfg(target_os = "linux")]
            campaign_word_copy_commands::finish_campaign_word_copy,
            campaign_materials_commands::read_campaign_narrative,
            campaign_materials_commands::read_campaign_material_origin,
            campaign_materials_commands::review_campaign_material,
            campaign_materials_commands::list_campaign_materials,
            campaign_materials_commands::read_campaign_standalone_letter,
            campaign_materials_commands::save_campaign_letter_draft,
            campaign_materials_commands::read_campaign_letter_draft_saves,
            campaign_materials_commands::check_campaign_letter_draft_save,
            campaign_materials_commands::continue_campaign_letter_draft_save,
            campaign_materials_commands::read_campaign_letter_file_view,
            campaign_materials_commands::retire_campaign_letter_file_review,
            campaign_materials_commands::review_campaign_letter_file,
            campaign_materials_commands::save_campaign_letter_file,
            campaign_materials_commands::continue_campaign_letter_file_save,
            campaign_materials_commands::check_campaign_letter_file_save,
            campaign_materials_commands::finish_campaign_letter_file_save,
            campaign_materials_commands::present_campaign_material,
            campaign_materials_commands::save_campaign_material,
            campaign_materials_commands::check_campaign_material,
            campaign_materials_commands::read_campaign_cv_draft,
            campaign_materials_commands::read_saved_campaign_cv_binding,
            campaign_materials_commands::compare_saved_campaign_cv_text,
            #[cfg(all(target_os = "linux", feature = "cv-inspection-workspace"))]
            campaign_materials_commands::inspection::check_saved_campaign_cv_inspection,
            #[cfg(all(target_os = "linux", feature = "cv-inspection-workspace"))]
            campaign_materials_commands::inspection::setup_saved_campaign_cv_inspection,
            #[cfg(all(target_os = "linux", feature = "cv-inspection-workspace"))]
            campaign_materials_commands::inspection::saved_campaign_cv_passages,
            #[cfg(all(target_os = "linux", feature = "cv-inspection-workspace"))]
            campaign_materials_commands::inspection::read_saved_campaign_cv_pages,
            campaign_materials_commands::take_over_campaign_cv_draft,
            campaign_materials_commands::read_campaign_cv_save_recovery,
            campaign_materials_commands::stage_campaign_cv_order_save,
            campaign_materials_commands::save_campaign_cv_order,
            campaign_materials_commands::check_campaign_cv_order_save,
            cv_order_feedback::announce_cv_order_outcome,
            applicant_check_feedback::announce_applicant_check_outcome,
            campaign_materials_commands::campaign_cv_wording,
            campaign_materials_commands::preview_campaign_cv_layout,
            campaign_materials_commands::campaign_cv_photo,
            campaign_materials_commands::campaign_graphical_cv_file,
            campaign_materials_commands::present_campaign_cv_draft_export,
            campaign_materials_commands::save_campaign_cv_draft_export,
            campaign_materials_commands::check_campaign_cv_draft_export,
            portal_credentials::portal_credentials_list,
            portal_credentials::portal_credentials_check,
            portal_credentials::portal_credentials_add,
            portal_credentials::portal_credentials_replace,
            portal_credentials::portal_credentials_set_enabled,
            portal_credentials::portal_credentials_set_policy,
            portal_credentials::portal_credentials_remove,
            portal_credentials::portal_credentials_review_preparation,
            portal_credentials::portal_credentials_stage_registration,
            provider_connection_commands::list_provider_connections,
            provider_connection_commands::get_provider_catalog_state,
            provider_connection_commands::has_unused_password_entry,
            provider_connection_actions::configure_provider_connection,
            provider_connection_actions::connect_gmail_account,
            provider_connection_actions::stop_gmail_sign_in,
            secret_entry::get_secret_entry,
            provider_connection_actions::disconnect_provider_connection,
            provider_connection_actions::revoke_google_grant,
            provider_connection_actions::prepare_provider_legacy_reconnection,
            provider_connection_actions::read_provider_connection_action,
            provider_connection_actions::acknowledge_provider_connection_action,
            provider_connection_actions::list_provider_models,
            provider_connection_actions::check_saved_local_model,
            #[cfg(kareero_letter_model)]
            provider_connection_actions::test_local_letter_model,
            employer_exclusion::get_employer_exclusion_access,
            goal_agent::get_goal_agent_session,
            goal_agent::get_captured_packet_attachments,
            goal_agent::captured_export::export_captured_packet_attachments,
            goal_agent::get_goal_agent_choices,
            goal_agent::update_goal_agent_session,
            goal_agent::run_goal_agent_turn,
            goal_agent::control_goal_agent_turn,
            goal_agent::send_goal_agent_application,
            goal_agent::reconcile_goal_agent_application,
            goal_agent::authorize_and_send_goal_agent_applications,
            goal_agent::stop_goal_agent_application_batch,
            schedule_commands::get_local_search_schedule,
            schedule_commands::prepare_local_search_grant,
            schedule_commands::dismiss_local_search_grant,
            schedule_commands::grant_local_search,
            schedule_commands::change_local_search_schedule,
            schedule_commands::check_saved_listings,
            direction_comparison::list_direction_comparisons,
            direction_comparison::save_direction_choice,
            direction_comparison::check_direction_choice,
            model_commands::get_goal_model,
            model_commands::inspect_goal_model,
            model_commands::select_goal_model,
            model_commands::review_goal_proposal,
            model_commands::dismiss_goal_proposal,
            model_commands::generate_goal_proposal,
            get_today,
            draft_commands::read_pending_goal_draft,
            draft_commands::check_goal_draft,
            draft_commands::confirm_goal_draft,
            draft_commands::decline_goal_draft,
            saved_goal_entries::open_saved_goal_entry,
            #[cfg(all(target_os = "linux", feature = "cv-inspection-workspace"))]
            saved_goal_entries::move_saved_materials_entry,
            saved_goal_entries::suspend_person_agent_view,
            saved_goal_entries::enter_person_agent,
            retained_entries::enter_agent_panta_search,
            saved_goal_entries::leave_saved_goal_entry,
            saved_goal_entries::enter_verified_openings,
            saved_goal_entries::return_from_verified_openings,
            saved_goal_entries::enter_prior_application_history,
            saved_goal_entries::read_prior_application_posting,
            saved_goal_entries::read_prior_application_history,
            #[cfg(target_os = "linux")]
            saved_goal_entries::read_prior_campaign_email,
            #[cfg(target_os = "linux")]
            saved_goal_entries::read_prior_campaign_replies,
            saved_goal_entries::read_previous_application_report_saves,
            saved_goal_entries::offer_prior_application_report,
            saved_goal_entries::read_personal_application_reports,
            saved_goal_entries::save_prior_application_report,
            #[cfg(target_os = "linux")]
            saved_goal_entries::recover_stopped_application_reports,
            saved_goal_entries::check_prior_application_report,
            saved_goal_entries::prepare_prior_application_report_retry,
            saved_goal_entries::retry_prior_application_report,
            saved_goal_entries::read_prior_application_report_changes,
            saved_goal_entries::offer_prior_application_report_change,
            saved_goal_entries::save_prior_application_report_change,
            saved_goal_entries::check_prior_application_report_change,
            #[cfg(target_os = "linux")]
            saved_goal_entries::read_prior_application_report_responses,
            #[cfg(target_os = "linux")]
            saved_goal_entries::offer_prior_application_report_response,
            #[cfg(target_os = "linux")]
            saved_goal_entries::save_prior_application_report_response,
            #[cfg(target_os = "linux")]
            saved_goal_entries::check_prior_application_report_response,
            saved_goal_entries::return_from_personal_application_history,
            saved_goal_entries::return_from_prior_application_history,
            saved_goal_entries::enter_followed_companies,
            saved_goal_entries::read_followed_companies_shelf,
            #[cfg(target_os = "linux")]
            saved_goal_entries::set_up_followed_companies_again,
            #[cfg(target_os = "linux")]
            saved_goal_entries::finish_followed_companies_save,
            #[cfg(target_os = "linux")]
            saved_goal_entries::read_followed_company,
            #[cfg(target_os = "linux")]
            saved_goal_entries::read_followed_company_history,
            #[cfg(target_os = "linux")]
            saved_goal_entries::check_saved_company_follow,
            #[cfg(target_os = "linux")]
            saved_goal_entries::check_company_follow,
            #[cfg(target_os = "linux")]
            saved_goal_entries::review_company_source,
            #[cfg(target_os = "linux")]
            saved_goal_entries::retire_company_review,
            #[cfg(target_os = "linux")]
            saved_goal_entries::submit_company_follow,
            #[cfg(target_os = "linux")]
            saved_goal_entries::check_company_official_source,
            #[cfg(target_os = "linux")]
            saved_goal_entries::open_company_source_website,
            #[cfg(target_os = "linux")]
            saved_goal_entries::retire_company_evidence,
            #[cfg(target_os = "linux")]
            saved_goal_entries::visit_open_application,
            #[cfg(target_os = "linux")]
            saved_goal_entries::visit_my_application_history,
            #[cfg(target_os = "linux")]
            saved_goal_entries::visit_company_priorities,
            #[cfg(target_os = "linux")]
            saved_goal_entries::visit_company_note,
            saved_goal_entries::return_from_followed_companies,
            retained_entries::list_retained_panta_collections,
            saved_goal_entries::panta_criteria::read_panta_search_criteria,
            saved_goal_entries::panta_criteria::change_panta_search_criteria,
            get_goal,
            create_goal,
            list_saved_goals,
            prepare_goal_search,
            return_to_goal_search,
            withdraw_goal_search_review,
            start_goal_search,
            get_goal_search,
            applicant_enrollment_commands::check_applicant_enrollment,
            applicant_enrollment_commands::confirm_local_applicant,
            applicant_enrollment_commands::check_local_applicant,
            applicant_enrollment_commands::read_applicant_profile_state,
            applicant_enrollment_review::review_local_applicant,
            #[cfg(target_os = "linux")]
            applicant_enrollment_review::manage_writing_preference,
            applicant_enrollment_bootstrap::prepare_applicant_registry,
            contact_details::read_contact_details,
            contact_details::save_contact_details,
            list_profile_facts,
            get_profile_fact,
            confirm_profile_fact,
            check_profile_confirmation,
            vacancy_commands::prepare_vacancy_read,
            vacancy_commands::dismiss_vacancy_read,
            vacancy_commands::confirm_vacancy_read,
            vacancy_commands::keep_goal_vacancy,
            vacancy_commands::keep_pending_vacancy_source,
            vacancy_commands::list_pending_vacancy_sources,
            vacancy_commands::remove_pending_vacancy_source,
            vacancy_commands::list_goal_vacancies,
            vacancy_commands::get_goal_vacancy,
            vacancy_commands::open_vacancy_source,
            companion_delivery_commands::get_companion_application_status,
            companion_delivery_commands::get_companion_application_context,
            companion_delivery_commands::manage_companion_connection,
            companion_delivery_commands::manage_companion_application,
            companion_delivery_commands::stop_companion_application,
            companion_delivery_commands::get_companion_application_session,
            vacancy_commands::list_assessment_postings,
            vacancy_commands::preview_vacancy_assessment,
            vacancy_commands::save_vacancy_assessment,
            vacancy_commands::check_vacancy_assessment,
            vacancy_commands::list_vacancy_assessments,
            campaign::matching::shortlist::list_goal_campaign_shortlist,
            campaign::source_check::read_vacancy_check,
            campaign::source_check::check_vacancy_again,
            application_commands::prepare_application_review,
            application_commands::dismiss_application_review,
            application_commands::approve_application_review,
            application_commands::resume_application_send,
            application_commands::check_application_send,
            application_commands::stop_application_send,
            application_commands::fence_application_send,
            application_commands::retry_application_send,
            application_commands::list_application_history,
            application_commands::describe_application_ways,
            application_commands::open_application_posting,
            application_followup_commands::list_application_followup_history,
            application_followup_commands::get_application_followup,
            application_followup_commands::save_application_followup,
            application_followup_commands::check_application_followup,
            application_commands::read_approved_application,
            application_commands::review_portal_checkpoint,
            packet_commands::get_packet_context,
            packet_commands::preview_application_packet,
            packet_commands::save_application_packet,
            packet_commands::check_application_packet_save,
            packet_commands::close_unfinished_packet_save,
            packet_commands::get_application_packet,
            packet_commands::export_application_packet,
            listing_review::get_pending_browser_listing,
            listing_review::assign_browser_listing,
            listing_review::get_goal_browser_listings,
            manual_listing_commands::save_manual_listing,
            manual_listing_commands::get_manual_listing,
            manual_listing_commands::get_goal_manual_listing,
            manual_listing_commands::list_unassigned_manual_listings,
            manual_listing_commands::list_goal_manual_listings,
            manual_listing_commands::link_manual_listing
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Kareero");
}
