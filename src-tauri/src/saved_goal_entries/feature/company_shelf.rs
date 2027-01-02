//! Existing-only company projection in the original Direct saved-goal entry.
use super::*;
#[cfg(target_os = "linux")]
use crate::applicant_enrollment_bootstrap::linux::{
    Unconfirmed,
    anchor::{StoppedFollow, with_original_company_writer, with_original_source_writer},
};

/// The exact directory lent only during a company-purpose native visit.
#[cfg(target_os = "linux")]
pub(crate) struct CompanyWritingRoot<'a> {
    pub(crate) directory: &'a File,
    pub(crate) location: std::path::PathBuf,
    pub(crate) original: &'a crate::applicant_enrollment_bootstrap::linux::ObjectWitness,
    pub(crate) review_continuity: Arc<dyn ApplicantContinuity>,
    pub(crate) attestation:
        crate::applicant_enrollment_bootstrap::linux::company_lifecycle::ShelfAttestation,
}

#[cfg(target_os = "linux")]
impl CompanyWritingRoot<'_> {
    pub(super) fn check(&self) -> Result<(), Unavailable> {
        if !self.location.is_absolute() || self.original.rejoin(self.directory, true).is_err() {
            return Err(Unavailable);
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
struct PendingCompanyShelf {
    caller: Caller,
    child: Uuid,
    continuity: Continuity,
    domain: crate::applicant_enrollment_bootstrap::linux::company_shelf::PendingCompanyRead,
}

#[cfg(target_os = "linux")]
impl Entries {
    pub(super) fn current_company_child(
        &self,
        caller: &Caller,
        handle: Uuid,
    ) -> Result<(), Unavailable> {
        let current = self.get(caller, handle)?;
        (Self::is_direct_company_child(&current) && current.applicant.is_some())
            .then_some(())
            .ok_or(Unavailable)
    }

    pub(super) fn is_direct_company_child(entry: &Entry) -> bool {
        matches!(entry.route, Route::Feature(child)
            if child.feature == SavedGoalFeature::FollowedCompanies
                && child.parent == FeatureParent::SavedGoal)
    }

    pub(super) fn with_company_shelf_for<T>(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        action: impl FnOnce(
            &CompanyWritingRoot<'_>,
            Uuid,
            &dyn Fn() -> Result<(), Unavailable>,
            &Continuity,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        self.current_company_child(caller, child)?;
        let result = self.with_applicant_route_checks(
            caller,
            child,
            issuer,
            ApplicantPurpose::CompanyShelf,
            |entry, _, _, selection, check, held_check, continuity| {
                if !Self::is_direct_company_child(entry) {
                    return Err(Unavailable);
                }
                check()?;
                if continuity.is_none() {
                    return Err(Unavailable);
                }
                let root = selection.company_writing_root().ok_or(Unavailable)?;
                root.check()?;
                let value = action(root, entry.goal.id, held_check.full, &continuity)?;
                root.check()?;
                check()?;
                Ok((value, None))
            },
        );
        if result.is_err() {
            self.retire_company_child(caller, child)?;
        }
        result
    }

    pub(super) fn retire_company_child(
        &self,
        caller: &Caller,
        child: Uuid,
    ) -> Result<(), Unavailable> {
        if self.current_company_child(caller, child).is_ok() {
            self.retire_applicant(caller, child)?;
        }
        Ok(())
    }

    pub(super) fn company_issuer<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        caller: &Caller,
        child: Uuid,
    ) -> Result<Arc<dyn ApplicantAuthority>, Unavailable> {
        if let Some(issuer) = applicant_issuer(window, ApplicantPurpose::CompanyShelf) {
            return Ok(issuer);
        }
        self.retire_company_child(caller, child)?;
        Err(Unavailable)
    }

    fn compute_company_shelf_for(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
    ) -> Result<PendingCompanyShelf, Unavailable> {
        use crate::applicant_enrollment_bootstrap::linux::company_shelf::PendingCompanyRead;
        let (domain, continuity) =
            self.with_company_shelf_for(caller, child, issuer, |root, goal, check, continuity| {
                Ok((
                    PendingCompanyRead::read(root, goal, check),
                    continuity.clone(),
                ))
            })?;
        Ok(PendingCompanyShelf {
            caller: caller.clone(),
            child,
            continuity,
            domain,
        })
    }

    fn release_company_shelf_for(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        pending: PendingCompanyShelf,
    ) -> Result<FollowedCompanyShelf, Unavailable> {
        if caller != &pending.caller || child != pending.child {
            return Err(Unavailable);
        }
        if !remained_current(&pending.continuity) {
            self.retire_company_child(caller, child)?;
            return Err(Unavailable);
        }
        let result =
            self.with_company_shelf_for(caller, child, issuer, |root, goal, check, current| {
                if !remained_current(&pending.continuity) {
                    return Err(Unavailable);
                }
                let value = pending.domain.release(root, goal, check);
                remained_current(&pending.continuity)
                    .then_some((value, current.clone()))
                    .ok_or(Unavailable)
            });
        if !remained_current(&pending.continuity) {
            self.retire_company_child(caller, child)?;
            return Err(Unavailable);
        }
        let (released, current) = result?;
        self.publish_shelf(caller, child, &pending.continuity, &current, released)
    }
}

#[derive(Debug, Eq, PartialEq, serde::Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum FollowedCompanyShelf {
    #[cfg(target_os = "linux")]
    Unavailable,
    #[cfg(target_os = "linux")]
    FirstReview,
    #[cfg(target_os = "linux")]
    Empty,
    #[cfg(target_os = "linux")]
    Available { companies: Vec<CompanySummary> },
    #[cfg(target_os = "linux")]
    SetUpAgain {
        #[serde(rename = "newEntry")]
        new_entry: bool,
    },
    #[cfg(target_os = "linux")]
    UnfinishedFirstFollow,
    #[cfg(target_os = "linux")]
    UnfinishedSave,
    #[cfg(target_os = "linux")]
    Unusable,
}

#[cfg(target_os = "linux")]
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompanyLabel {
    pub(crate) name: String,
    pub(crate) official_domain: String,
    pub(crate) qualifier: Option<String>,
}

#[derive(Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FollowedCompanyShelfError {
    StaleParent,
    /// The turn of this command did not come, so it was not run.
    #[cfg(target_os = "linux")]
    Busy,
    #[cfg(target_os = "linux")]
    Unavailable,
}

/// Serde also accepts positional arrays for structs. These commands
/// require a named input object inside one named envelope.
pub(super) fn company_envelope<T: serde::de::DeserializeOwned>(
    window: &str,
    body: &tauri::ipc::InvokeBody,
) -> Result<T, FollowedCompanyShelfError> {
    use FollowedCompanyShelfError::StaleParent;
    let tauri::ipc::InvokeBody::Json(payload) = body else {
        return Err(StaleParent);
    };
    if window != "main" {
        return Err(StaleParent);
    }
    let input = payload
        .as_object()
        .filter(|envelope| envelope.len() == 1)
        .and_then(|envelope| envelope.get("input"))
        .filter(|input| input.is_object())
        .ok_or(StaleParent)?;
    serde_json::from_value(input.clone()).map_err(|_| StaleParent)
}

pub(super) fn company_shelf_input(
    window: &str,
    body: &tauri::ipc::InvokeBody,
) -> Result<Uuid, FollowedCompanyShelfError> {
    let request: EntryInput = company_envelope(window, body)?;
    let child =
        Uuid::parse_str(&request.entry).map_err(|_| FollowedCompanyShelfError::StaleParent)?;
    if child.is_nil() || child.to_string() != request.entry {
        return Err(FollowedCompanyShelfError::StaleParent);
    }
    Ok(child)
}

#[tauri::command]
pub(crate) async fn read_followed_companies_shelf<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: tauri::ipc::Request<'_>,
) -> Result<FollowedCompanyShelf, FollowedCompanyShelfError> {
    let child = company_shelf_input(window.label(), request.body())?;
    #[cfg(target_os = "linux")]
    {
        let stale = || FollowedCompanyShelfError::StaleParent;
        let caller = Caller::from_window(&window).map_err(|_| stale())?;
        let turn = state
            .company_turn()
            .await
            .map_err(|_| FollowedCompanyShelfError::Busy)?;
        let entries = Arc::clone(&state);
        tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            entries
                .current_company_child(&caller, child)
                .map_err(|_| stale())?;
            let issuer = entries
                .company_issuer(&window, &caller, child)
                .map_err(|_| stale())?;
            let pending = entries
                .compute_company_shelf_for(&caller, child, issuer.as_ref())
                .map_err(|_| stale())?;
            let current = Caller::from_window(&window).map_err(|_| stale())?;
            if caller != current {
                return Err(stale());
            }
            let issuer = entries
                .company_issuer(&window, &caller, child)
                .map_err(|_| stale())?;
            let shelf = entries
                .release_company_shelf_for(&caller, child, issuer.as_ref(), pending)
                .map_err(|_| stale())?;
            if shelf != FollowedCompanyShelf::Unavailable {
                return Ok(shelf);
            }
            // A list which cannot be read may be one whose first follow stopped.
            Ok(window
                .path()
                .app_config_dir()
                .ok()
                .and_then(|config| entries.stopped_followed_companies(&config, &caller, child))
                .unwrap_or(shelf))
        })
        .await
        .map_err(|_| stale())?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (state, child);
        Err(FollowedCompanyShelfError::StaleParent)
    }
}

/// The person's one action on a list whose save stopped.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy)]
enum StoppedAction {
    SetUp,
    Finish,
}

#[cfg(target_os = "linux")]
impl Entries {
    /// What the page may offer, or `None` when that cannot be established now
    /// or there is nothing to offer. Nothing is written.
    fn stopped_followed_companies(
        &self,
        config: &std::path::Path,
        caller: &Caller,
        child: Uuid,
    ) -> Option<FollowedCompanyShelf> {
        with_original_source_writer(config, &caller.profile, |writer| {
            let selected = writer.selection();
            let profile = writer.original_profile()?;
            self.with_locked_entry(caller, child, |entry| {
                if !Self::is_direct_company_child(entry) || entry.applicant != Some(selected) {
                    return Err(Unavailable);
                }
                entry.goal.matches_profile(profile)
            })
            .map_err(|_| Unconfirmed)?;
            writer.stopped_follow()
        })
        .ok()
        .flatten()
        .map(|found| match found {
            StoppedFollow::SetUpAgain { new_entry } => {
                FollowedCompanyShelf::SetUpAgain { new_entry }
            }
            StoppedFollow::FinishFirstFollow => FollowedCompanyShelf::UnfinishedFirstFollow,
            StoppedFollow::FinishSave => FollowedCompanyShelf::UnfinishedSave,
            StoppedFollow::Unusable => FollowedCompanyShelf::Unusable,
        })
    }

    fn change_stopped_followed_companies(
        &self,
        config: &std::path::Path,
        caller: &Caller,
        child: Uuid,
        action: StoppedAction,
    ) -> Result<(), Unavailable> {
        with_original_company_writer(config, &caller.profile, |writer| {
            self.with_locked_entry(caller, child, |entry| {
                let selected = writer.selection();
                if !Self::is_direct_company_child(entry) || entry.applicant != Some(selected) {
                    return Err(Unavailable);
                }
                entry
                    .goal
                    .matches_profile(writer.original_profile().map_err(|_| Unavailable)?)?;
                let original = entry.goal.observe_continuity()?;
                let current = || original.current();
                match action {
                    StoppedAction::SetUp => writer.set_up_followed_companies(&current),
                    StoppedAction::Finish => writer.finish_followed_companies(&current),
                }
                .map_err(|_| Unavailable)
            })
            .map_err(|_| Unconfirmed)
        })
        .map_err(|_| Unavailable)
    }
}

#[cfg(target_os = "linux")]
async fn act_on_stopped_followed_companies<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    entries: Arc<Entries>,
    child: Uuid,
    action: StoppedAction,
) -> Result<(), FollowedCompanyShelfError> {
    use FollowedCompanyShelfError::{Busy, StaleParent};
    let failed = || FollowedCompanyShelfError::Unavailable;
    let caller = Caller::from_window(&window).map_err(|_| StaleParent)?;
    let turn = entries.company_turn().await.map_err(|_| Busy)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        entries
            .current_company_child(&caller, child)
            .map_err(|_| StaleParent)?;
        let config = window.path().app_config_dir().map_err(|_| failed())?;
        entries
            .change_stopped_followed_companies(&config, &caller, child, action)
            .map_err(|_| failed())
    })
    .await
    .map_err(|_| failed())?
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub(crate) async fn set_up_followed_companies_again<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: tauri::ipc::Request<'_>,
) -> Result<(), FollowedCompanyShelfError> {
    let child = company_shelf_input(window.label(), request.body())?;
    let entries = Arc::clone(&state);
    act_on_stopped_followed_companies(window, entries, child, StoppedAction::SetUp).await
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub(crate) async fn finish_followed_companies_save<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: tauri::ipc::Request<'_>,
) -> Result<(), FollowedCompanyShelfError> {
    let child = company_shelf_input(window.label(), request.body())?;
    let entries = Arc::clone(&state);
    act_on_stopped_followed_companies(window, entries, child, StoppedAction::Finish).await
}
