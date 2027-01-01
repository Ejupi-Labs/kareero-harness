//! One in-process owner of person-operated saved-goal and Agent navigation.
#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(crate) use crate::applicant_enrollment_bootstrap::linux::anchor::exclusion_store::transaction::discovery::{
    ApplicationDecision, ApplicationPolicy, ApplicationStamp, ProposalEmployer,
};
mod feature;
pub(crate) use feature::*;
mod application_history;
mod company_turn;
mod goal;
pub(crate) mod panta_criteria;
use crate::{
    goal_store::GoalStore,
    goals::{ErrorCode, GetGoalInput, Goal, GoalError},
};
#[cfg(all(test, target_os = "linux"))]
pub(crate) use application_history::tests::{
    AcceptedCampaignMailEvidence, OrdinaryReportEvidence,
    accept_company_extension_in_report_fixture, change_ordinary_reports,
    read_accepted_campaign_mail, read_ordinary_reports,
    read_the_recovered_personal_report_after_restart, refuse_each_fact_of_a_first_report_save,
    resolve_the_interrupted_personal_report_after_restart, retain_the_interrupted_personal_report,
    retry_the_verified_personal_report_after_restart, verify_ordinary_report_changes,
    with_fixture_history_child, with_fixture_navigation_during_save, with_fixture_reopened_history,
    with_fixture_report_form, with_fixture_selected_posting, write_accepted_campaign_mail,
    write_ordinary_reports,
};
pub(crate) use application_history::*;
use goal::OriginalGoal;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::{Manager, State, WebviewWindow};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Serialize)]
pub(crate) struct Unavailable;

#[cfg(target_os = "linux")]
impl From<private_sqlite::PrivateStoreUnavailable> for Unavailable {
    fn from(_: private_sqlite::PrivateStoreUnavailable) -> Self {
        Self
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Caller {
    pub(crate) window: String,
    pub(crate) profile: PathBuf,
}

impl Caller {
    pub(crate) fn from_window<R: tauri::Runtime>(
        window: &WebviewWindow<R>,
    ) -> Result<Self, Unavailable> {
        if window.label() != "main" {
            return Err(Unavailable);
        }
        Ok(Self {
            window: window.label().to_owned(),
            profile: window
                .path()
                .app_local_data_dir()
                .map_err(|_| Unavailable)?,
        })
    }
}

#[derive(Clone)]
pub(crate) enum Route {
    Direct,
    Feature(FeatureChild),
    PriorApplicationHistory {
        parent_generation: Uuid,
        original: Arc<crate::campaign::prior_application_history::OriginalPosting>,
    },
    Agent {
        session: Uuid,
    },
    AgentSearch {
        parent: Uuid,
    },
    AwayFromAgent {
        parent: Uuid,
    },
    #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
    MaterialsHistory,
    #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
    MaterialsDiscovery {
        session: Uuid,
    },
    #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
    MaterialsDocuments {
        session: Uuid,
        discovery: bool,
    },
}
#[derive(Clone, Copy)]
pub(crate) enum Move {
    OpenAgent,
    OpenSearch,
    LeaveAgentView,
}
#[derive(Clone)]
pub(crate) struct Entry {
    handle: Uuid,
    window_instance: Uuid,
    pub(crate) caller: Caller,
    pub(crate) goal: Arc<OriginalGoal>,
    pub(crate) opened: Goal,
    applicant: Option<ApplicantSelection>,
    #[cfg(target_os = "linux")]
    company_visit: Arc<Mutex<CompanyVisit>>,
    pub(crate) route: Route,
}
struct Current {
    window_instance: Uuid,
    opening: Option<Uuid>,
    entry: Option<Entry>,
}
impl Default for Current {
    fn default() -> Self {
        Self {
            window_instance: Uuid::new_v4(),
            opening: None,
            entry: None,
        }
    }
}
#[derive(Default)]
pub(crate) struct Entries(Mutex<Current>, HistoryTurn, company_turn::CompanyTurn);

/// Held by one Application history visit at a time.
type HistoryTurn = Arc<tauri::async_runtime::Mutex<()>>;

#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
mod inspection_scope {
    use super::*;

    /// A navigation identity, never an applicant credential or a path from the renderer.
    #[derive(Clone, PartialEq, Eq)]
    pub(crate) struct InspectionOwner {
        caller: Caller,
        handle: Uuid,
        window_instance: Uuid,
        goal: Uuid,
    }

    impl Entries {
        pub(crate) fn inspection_owner(
            &self,
            caller: &Caller,
            goal: Uuid,
        ) -> Option<InspectionOwner> {
            let state = self.0.lock().ok()?;
            let entry = state.entry.as_ref()?;
            if caller.window != "main"
                || &entry.caller != caller
                || entry.goal.id != goal
                || entry.window_instance != state.window_instance
                || !matches!(
                    entry.route,
                    Route::Direct | Route::MaterialsHistory | Route::MaterialsDocuments { .. }
                )
            {
                return None;
            }
            Some(InspectionOwner {
                caller: caller.clone(),
                handle: entry.handle,
                window_instance: entry.window_instance,
                goal,
            })
        }
    }

    impl InspectionOwner {
        pub(crate) fn current(&self, entries: &Entries) -> bool {
            entries.inspection_owner(&self.caller, self.goal).as_ref() == Some(self)
        }

        pub(crate) fn verified(&self, entries: &Entries) -> bool {
            let Ok(entry) = entries.get(&self.caller, self.handle) else {
                return false;
            };
            entry
                .goal
                .read(
                    || self.current(entries),
                    |actual| (actual == entry.opened).then_some(()).ok_or(Unavailable),
                )
                .is_ok()
                && self.current(entries)
        }
    }
}

#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
pub(crate) use inspection_scope::InspectionOwner;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenedGoal {
    pub(crate) goal: Goal,
    pub(crate) entry: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EntryInput {
    entry: String,
}

impl Entry {
    fn retire_entry_reviews(&self) {
        #[cfg(target_os = "linux")]
        if let Ok(mut visit) = self.company_visit.lock() {
            *visit = CompanyVisit::default();
        }
        if matches!(&self.route, Route::Feature(child) if child.is_verified_opening()) {
            crate::campaign::retire_personal_opening_reviews(self.handle);
        }
    }
}

impl Entries {
    pub(crate) fn begin_open(&self) -> Result<Uuid, Unavailable> {
        let handle = Uuid::new_v4();
        let mut current = self.0.lock().map_err(|_| Unavailable)?;
        current.opening = Some(handle);
        if let Some(entry) = current.entry.take() {
            entry.retire_entry_reviews();
        }
        Ok(handle)
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn accept_goal(
        &self,
        caller: &Caller,
        handle: Uuid,
        requested: Uuid,
    ) -> Result<OpenedGoal, Unavailable> {
        self.accept_goal_with_applicant(caller, handle, requested, None)
    }

    fn accept_goal_with_applicant(
        &self,
        caller: &Caller,
        handle: Uuid,
        requested: Uuid,
        issuer: Option<&dyn ApplicantAuthority>,
    ) -> Result<OpenedGoal, Unavailable> {
        let open = |held: Option<&dyn HeldApplicantSelection>| {
            // Hold navigation before obtaining and reading the original goal.
            let mut current = self.0.lock().map_err(|_| Unavailable)?;
            if current.opening != Some(handle) {
                return Err(Unavailable);
            }
            let goal = Arc::new(OriginalGoal::open(&caller.profile, requested)?);
            let applicant = held.and_then(|owner| checked_selection(owner, &goal).ok());
            let result = goal.read(|| true, Ok)?;
            current.opening = None;
            current.entry = Some(Entry {
                handle,
                window_instance: current.window_instance,
                caller: caller.clone(),
                goal: Arc::clone(&goal),
                opened: result.clone(),
                applicant: applicant.filter(|selection| {
                    held.and_then(|owner| checked_selection(owner, &goal).ok()) == Some(*selection)
                }),
                #[cfg(target_os = "linux")]
                company_visit: Arc::new(Mutex::new(CompanyVisit::default())),
                route: Route::Direct,
            });
            Ok(OpenedGoal {
                goal: result,
                entry: Some(handle.to_string()),
            })
        };
        if let Some(issuer) = issuer {
            if let Ok(result) = with_held_selection(
                issuer,
                ApplicantPurpose::Capture,
                &caller.profile,
                requested,
                |held| open(Some(held)),
            ) {
                return Ok(result);
            }
            // If the final physical release check failed after capturing an entry,
            // retain ordinary navigation but revoke the optional applicant proof.
            let mut current = self.0.lock().map_err(|_| Unavailable)?;
            if let Some(entry) = current
                .entry
                .as_mut()
                .filter(|entry| entry.handle == handle)
            {
                entry.retire_entry_reviews();
                entry.applicant = None;
                return Ok(OpenedGoal {
                    goal: entry.opened.clone(),
                    entry: Some(handle.to_string()),
                });
            }
        }
        open(None)
    }

    pub(crate) fn get(&self, caller: &Caller, handle: Uuid) -> Result<Entry, Unavailable> {
        self.0
            .lock()
            .map_err(|_| Unavailable)?
            .entry
            .as_ref()
            .filter(|e| e.caller == *caller && e.handle == handle)
            .cloned()
            .ok_or(Unavailable)
    }

    pub(crate) fn transition(
        &self,
        caller: &Caller,
        handle: Uuid,
        movement: Move,
        check_session: impl FnOnce(&Path, Uuid) -> Result<(), Unavailable>,
    ) -> Result<String, Unavailable> {
        let original = self.get(caller, handle)?;
        let next_handle = Uuid::new_v4();
        let next = match (original.route, movement) {
            (Route::Direct, Move::OpenAgent) => Route::Agent {
                session: next_handle,
            },
            (Route::AgentSearch { parent } | Route::AwayFromAgent { parent }, Move::OpenAgent) => {
                Route::Agent { session: parent }
            }
            #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
            (
                Route::MaterialsDocuments { session, .. } | Route::MaterialsDiscovery { session },
                Move::OpenAgent,
            ) => Route::Agent { session },
            #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
            (
                Route::MaterialsDocuments { session, .. } | Route::MaterialsDiscovery { session },
                Move::LeaveAgentView,
            ) => Route::AwayFromAgent { parent: session },
            (Route::Agent { session }, Move::OpenSearch) => Route::AgentSearch { parent: session },
            (Route::Agent { session }, Move::LeaveAgentView) => {
                Route::AwayFromAgent { parent: session }
            }
            (
                Route::AgentSearch { parent } | Route::AwayFromAgent { parent },
                Move::LeaveAgentView,
            ) => Route::AwayFromAgent { parent },
            _ => return Err(Unavailable),
        };
        original.goal.read(
            || self.get(caller, handle).is_ok(),
            |_| {
                if matches!(movement, Move::OpenAgent) {
                    check_session(&caller.profile, original.goal.id)?;
                }
                Ok(())
            },
        )?;
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = state
            .entry
            .as_mut()
            .filter(|e| e.handle == handle && e.caller == *caller)
            .ok_or(Unavailable)?;
        entry.retire_entry_reviews();
        entry.handle = next_handle;
        entry.route = next;
        Ok(entry.handle.to_string())
    }

    #[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
    pub(crate) fn move_materials(
        &self,
        caller: &Caller,
        handle: Uuid,
        step: MaterialsStep,
    ) -> Result<String, Unavailable> {
        if caller.window != "main" {
            return Err(Unavailable);
        }
        let original = self.get(caller, handle)?;
        let session = matches!(
            original.route,
            Route::Agent { .. }
                | Route::MaterialsDiscovery { .. }
                | Route::MaterialsDocuments { .. }
        );
        let next = match (original.route.clone(), step) {
            (Route::Direct | Route::MaterialsDocuments { .. }, MaterialsStep::OpenHistory) => {
                Route::MaterialsHistory
            }
            (Route::MaterialsHistory, MaterialsStep::ReturnToGoal) => Route::Direct,
            (Route::Agent { session }, MaterialsStep::OpenDiscovery) => {
                Route::MaterialsDiscovery { session }
            }
            (Route::Agent { session }, MaterialsStep::OpenDocuments) => Route::MaterialsDocuments {
                session,
                discovery: false,
            },
            (Route::MaterialsDiscovery { session }, MaterialsStep::OpenDocuments) => {
                Route::MaterialsDocuments {
                    session,
                    discovery: true,
                }
            }
            (
                Route::MaterialsDocuments {
                    session,
                    discovery: true,
                },
                MaterialsStep::ReturnToDiscovery,
            ) => Route::MaterialsDiscovery { session },
            _ => return Err(Unavailable),
        };
        original.goal.read(
            || self.get(caller, handle).is_ok(),
            |actual| {
                if actual != original.opened {
                    return Err(Unavailable);
                }
                if session {
                    crate::goal_agent::original_person_session(
                        &caller.profile,
                        &original.goal.id.to_string(),
                    )
                    .map_err(|_| Unavailable)?;
                }
                Ok(())
            },
        )?;
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = state
            .entry
            .as_mut()
            .filter(|entry| entry.handle == handle && entry.caller == *caller)
            .ok_or(Unavailable)?;
        entry.handle = Uuid::new_v4();
        entry.route = next;
        Ok(entry.handle.to_string())
    }

    fn open_person_agent(
        &self,
        caller: &Caller,
        handle: Uuid,
        issuer: Option<&dyn ApplicantAuthority>,
        read_session: impl FnOnce(&Path, Uuid) -> Result<crate::goal_agent::PersonSession, Unavailable>,
    ) -> Result<(String, crate::goal_agent::PersonSession), Unavailable> {
        let original = self.get(caller, handle)?;
        if matches!(original.route, Route::Direct) && original.applicant.is_some() {
            // A Direct return carrying applicant authority cannot fall back
            // to an ordinary Agent open after a failed owner check.
            let issuer = issuer.ok_or(Unavailable)?;
            let next = Uuid::new_v4();
            let snapshot = self.with_applicant_route(
                caller,
                handle,
                issuer,
                ApplicantPurpose::Capture,
                |entry, _, _, _, _, _| {
                    if !matches!(entry.route, Route::Direct) {
                        return Err(Unavailable);
                    }
                    let snapshot = read_session(&entry.caller.profile, entry.goal.id)?;
                    Ok((snapshot, Some((next, Route::Agent { session: next }))))
                },
            )?;
            return Ok((next.to_string(), snapshot));
        }

        let mut session = None;
        let entry = self.transition(caller, handle, Move::OpenAgent, |root, goal| {
            session = Some(read_session(root, goal)?);
            Ok(())
        })?;
        Ok((entry, session.ok_or(Unavailable)?))
    }

    pub(crate) fn leave(&self, caller: &Caller, handle: Uuid) -> Result<(), Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        if let Some(entry) = state
            .entry
            .take_if(|e| e.caller == *caller && e.handle == handle)
        {
            entry.retire_entry_reviews();
        }
        Ok(())
    }

    pub(crate) fn teardown(&self, window: &str) {
        if window == "main"
            && let Ok(mut state) = self.0.lock()
        {
            if let Some(entry) = state.entry.take() {
                entry.retire_entry_reviews();
            }
            *state = Current::default();
        }
    }

    pub(crate) fn with_locked_entry<T>(
        &self,
        caller: &Caller,
        handle: Uuid,
        action: impl FnOnce(&Entry) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        let state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = state
            .entry
            .as_ref()
            .filter(|e| e.caller == *caller && e.handle == handle)
            .ok_or(Unavailable)?;
        action(entry)
    }
}

pub(crate) fn handle(input: EntryInput) -> Result<Uuid, Unavailable> {
    Uuid::parse_str(&input.entry).map_err(|_| Unavailable)
}

#[tauri::command]
pub(crate) async fn open_saved_goal_entry(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: GetGoalInput,
) -> Result<OpenedGoal, GoalError> {
    let unavailable = || GoalError::code(ErrorCode::StoreUnavailable);
    let caller = Caller::from_window(&window).map_err(|_| unavailable())?;
    let entries = Arc::clone(&state);
    let issuer = applicant_issuer(&window, ApplicantPurpose::Capture);
    let opening = {
        // Opening a goal retires the entry in view, so an earlier save ends first.
        let _turn = state.1.lock().await;
        entries.begin_open().map_err(|_| unavailable())?
    };
    tauri::async_runtime::spawn_blocking(move || {
        crate::goals::validate_id(&input.id)?;
        if let Ok(id) = Uuid::parse_str(&input.id)
            && let Ok(opened) =
                entries.accept_goal_with_applicant(&caller, opening, id, issuer.as_deref())
        {
            return Ok(opened);
        }
        // The ordinary saved goal remains available on profiles without a qualified retained reader.
        GoalStore::new(&caller.profile)
            .get_existing_goal(&input.id)
            .map(|goal| OpenedGoal { goal, entry: None })
    })
    .await
    .map_err(|_| unavailable())?
}

pub(crate) async fn transition(
    window: WebviewWindow,
    state: &Arc<Entries>,
    input: EntryInput,
    movement: Move,
) -> Result<String, Unavailable> {
    let caller = Caller::from_window(&window)?;
    let handle = handle(input)?;
    let entries = Arc::clone(state);
    tauri::async_runtime::spawn_blocking(move || {
        entries.transition(&caller, handle, movement, |_, _| Err(Unavailable))
    })
    .await
    .map_err(|_| Unavailable)?
}

#[derive(Serialize)]
pub(crate) struct OpenedPersonAgent {
    entry: String,
    session: crate::goal_agent::PersonSession,
}

#[tauri::command]
pub(crate) async fn enter_person_agent(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    live: State<'_, crate::goal_agent::LiveOperations>,
    input: EntryInput,
) -> Result<OpenedPersonAgent, Unavailable> {
    let caller = Caller::from_window(&window)?;
    let handle = handle(input)?;
    let issuer = applicant_issuer(&window, ApplicantPurpose::Capture);
    let worker_caller = caller.clone();
    let entries = Arc::clone(&state);
    // A send which ends while the session is read must still count as running.
    let held = live.keys();
    let (entry, session) = tauri::async_runtime::spawn_blocking(move || {
        entries.open_person_agent(&worker_caller, handle, issuer.as_deref(), |root, goal| {
            crate::goal_agent::original_person_session(root, &goal.to_string())
                .map_err(|_| Unavailable)
        })
    })
    .await
    .map_err(|_| Unavailable)??;
    let session = crate::goal_agent::present_person_session(session, &caller.profile, &live, &held);
    state.get(&caller, Uuid::parse_str(&entry).map_err(|_| Unavailable)?)?;
    Ok(OpenedPersonAgent { entry, session })
}
#[tauri::command]
pub(crate) async fn suspend_person_agent_view(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<String, Unavailable> {
    transition(window, &state, input, Move::LeaveAgentView).await
}
#[tauri::command]
pub(crate) async fn leave_saved_goal_entry<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<(), Unavailable> {
    let caller = Caller::from_window(&window)?;
    let handle = handle(input)?;
    // A save which was pressed before this keeps its entry until it has ended.
    let _turn = state.1.lock().await;
    state.leave(&caller, handle)
}

#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MaterialsStep {
    OpenHistory,
    ReturnToGoal,
    OpenDocuments,
    OpenDiscovery,
    ReturnToDiscovery,
}

#[cfg(all(target_os = "linux", any(test, feature = "cv-inspection-workspace")))]
fn materials_step(body: &tauri::ipc::InvokeBody) -> Result<(Uuid, MaterialsStep), Unavailable> {
    let tauri::ipc::InvokeBody::Json(payload) = body else {
        return Err(Unavailable);
    };
    let request = payload
        .as_object()
        .filter(|map| map.len() == 1)
        .ok_or(Unavailable)?;
    let input = request
        .get("input")
        .and_then(|v| v.as_object())
        .filter(|map| map.len() == 2)
        .ok_or(Unavailable)?;
    let entry = input
        .get("entry")
        .and_then(|v| v.as_str())
        .filter(|s| s.len() == 36)
        .ok_or(Unavailable)?;
    let id = Uuid::parse_str(entry).map_err(|_| Unavailable)?;
    if id.get_version_num() != 4
        || id.get_variant() != uuid::Variant::RFC4122
        || entry != id.to_string()
    {
        return Err(Unavailable);
    }
    let step = input
        .get("step")
        .filter(|v| v.is_string())
        .ok_or(Unavailable)?;
    Ok((
        id,
        MaterialsStep::deserialize(step).map_err(|_| Unavailable)?,
    ))
}

#[cfg(all(target_os = "linux", feature = "cv-inspection-workspace"))]
#[tauri::command]
pub(crate) async fn move_saved_materials_entry(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: tauri::ipc::Request<'_>,
) -> Result<String, Unavailable> {
    let caller = Caller::from_window(&window)?;
    let (handle, step) = materials_step(request.body())?;
    let entries = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || entries.move_materials(&caller, handle, step))
        .await
        .map_err(|_| Unavailable)?
}

#[cfg(all(test, target_os = "linux"))]
mod panta_criteria_tests;
