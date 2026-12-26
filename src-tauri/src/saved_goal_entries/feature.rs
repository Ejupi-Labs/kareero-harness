//! Applicant-scoped child routes. The enrollment owner supplies the authority guard.
use super::{Caller, Entries, Entry, EntryInput, OriginalGoal, Route, Unavailable, handle};
use crate::goals::Goal;
use std::{fs::File, path::Path, sync::Arc};
use tauri::{Manager, State, WebviewWindow};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct ApplicantSelection {
    pub(crate) applicant_id: Uuid,
    pub(crate) enrollment_generation: Uuid,
    pub(crate) selection_generation: Uuid,
}

/// The native enrollment owner holds the actual applicant, enrollment and active selection
/// against replacement until this guard drops. Loss of physical custody closes selection().
pub(crate) trait HeldApplicantSelection {
    fn original_profile(&self) -> &File;
    fn selection(&self) -> Result<ApplicantSelection, Unavailable>;
}

/// Issued only by the native enrollment owner for the caller's original workspace and goal.
/// An enrollment check receipt or a renderer-provided identity cannot implement this guard.
pub(crate) trait ApplicantAuthority: Send + Sync {
    fn hold(
        &self,
        profile: &Path,
        goal: Uuid,
    ) -> Result<Box<dyn HeldApplicantSelection + '_>, Unavailable>;
}

pub(crate) struct SavedGoalApplicantIssuer(pub(crate) Arc<dyn ApplicantAuthority>);

pub(super) fn applicant_issuer(window: &WebviewWindow) -> Option<Arc<dyn ApplicantAuthority>> {
    window
        .try_state::<SavedGoalApplicantIssuer>()
        .map(|issuer| Arc::clone(&issuer.0))
}

pub(super) fn checked_selection(
    held: &dyn HeldApplicantSelection,
    goal: &OriginalGoal,
) -> Result<ApplicantSelection, Unavailable> {
    goal.matches_profile(held.original_profile())?;
    let selection = held.selection()?;
    if selection.applicant_id.is_nil()
        || selection.enrollment_generation.is_nil()
        || selection.selection_generation.is_nil()
    {
        return Err(Unavailable);
    }
    Ok(selection)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SavedGoalFeature {
    VerifiedOpenings,
    FollowedCompanies,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FeatureParent {
    SavedGoal,
    PersonAgent { session: Uuid },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FeatureChild {
    feature: SavedGoalFeature,
    parent: FeatureParent,
    parent_generation: Uuid,
}

#[cfg_attr(
    not(target_os = "linux"),
    expect(
        dead_code,
        reason = "Only the original Linux readers consume the full held identity and file context"
    )
)]
pub(crate) struct HeldSavedGoal<'a> {
    pub(crate) window_instance: Uuid,
    pub(crate) child_generation: Uuid,
    pub(crate) profile: &'a Path,
    pub(crate) original_profile: &'a File,
    pub(super) recheck: &'a dyn Fn() -> Result<(), Unavailable>,
    pub(crate) goal: &'a Goal,
    pub(crate) applicant: ApplicantSelection,
    pub(crate) parent_generation: Uuid,
    #[cfg(test)]
    pub(crate) parent: FeatureParent,
}

impl HeldSavedGoal<'_> {
    /// Call inside the feature's own final admission, before its database commit
    /// or other authorized effect, while its original domain objects are held.
    pub(crate) fn check_current(&self) -> Result<(), Unavailable> {
        (self.recheck)()
    }
}

/// No serializer or public constructor. Only this process can return the original result.
#[cfg(target_os = "linux")]
pub(crate) struct PendingFeatureRead<T> {
    caller: Caller,
    feature: SavedGoalFeature,
    child: Uuid,
    value: T,
}

impl Entries {
    pub(super) fn with_applicant_route<T>(
        &self,
        caller: &Caller,
        handle: Uuid,
        issuer: &dyn ApplicantAuthority,
        action: impl FnOnce(
            &Entry,
            ApplicantSelection,
            &Goal,
            &File,
            &dyn Fn() -> Result<(), Unavailable>,
        ) -> Result<(T, Option<(Uuid, Route)>), Unavailable>,
    ) -> Result<T, Unavailable> {
        let original = self.get(caller, handle)?;
        let selected = original.applicant.ok_or(Unavailable)?;
        let held = issuer.hold(&caller.profile, original.goal.id)?;
        let current = || {
            checked_selection(held.as_ref(), &original.goal).is_ok_and(|actual| actual == selected)
        };
        if !current() {
            return Err(Unavailable);
        }
        // Enrollment selection, navigation, then original goal. The consumer obtains its
        // own storage guards inside this scope. Publish a route change only after all checks.
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = state
            .entry
            .as_mut()
            .filter(|entry| entry.handle == handle && entry.caller == *caller)
            .ok_or(Unavailable)?;
        let (value, change) = original
            .goal
            .read_with_file_check(current, |goal, check_file| {
                if goal != original.opened {
                    return Err(Unavailable);
                }
                let recheck = || {
                    if !current() {
                        return Err(Unavailable);
                    }
                    check_file()
                };
                recheck()?;
                action(entry, selected, &goal, held.original_profile(), &recheck)
            })?;
        if !current() {
            return Err(Unavailable);
        }
        if let Some((handle, route)) = change {
            entry.handle = handle;
            entry.route = route;
            state.clear_retained();
        }
        Ok(value)
    }

    fn change_feature(
        &self,
        caller: &Caller,
        handle: Uuid,
        feature: SavedGoalFeature,
        returning: bool,
        issuer: &dyn ApplicantAuthority,
    ) -> Result<Uuid, Unavailable> {
        self.with_applicant_route(caller, handle, issuer, |entry, _, _, _, _| {
            let route = if returning {
                let Route::Feature(child) = entry.route else {
                    return Err(Unavailable);
                };
                if child.feature != feature {
                    return Err(Unavailable);
                }
                match child.parent {
                    FeatureParent::SavedGoal => Route::Direct,
                    FeatureParent::PersonAgent { session } => Route::Agent { session },
                }
            } else {
                let parent = match (&entry.route, feature) {
                    (Route::Direct, _) => FeatureParent::SavedGoal,
                    (Route::Agent { session }, SavedGoalFeature::VerifiedOpenings) => {
                        FeatureParent::PersonAgent { session: *session }
                    }
                    _ => return Err(Unavailable),
                };
                Route::Feature(FeatureChild {
                    feature,
                    parent,
                    parent_generation: handle,
                })
            };
            let handle = Uuid::new_v4();
            Ok((handle, Some((handle, route))))
        })
    }
}

#[cfg(target_os = "linux")]
impl Entries {
    fn with_feature_for<T>(
        &self,
        caller: &Caller,
        handle: Uuid,
        feature: SavedGoalFeature,
        issuer: &dyn ApplicantAuthority,
        action: impl FnOnce(&HeldSavedGoal<'_>) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        self.with_applicant_route(
            caller,
            handle,
            issuer,
            |entry, applicant, goal, original_profile, recheck| {
                let Route::Feature(child) = entry.route else {
                    return Err(Unavailable);
                };
                if child.feature != feature {
                    return Err(Unavailable);
                }
                action(&HeldSavedGoal {
                    window_instance: entry.window_instance,
                    child_generation: entry.handle,
                    profile: &entry.caller.profile,
                    original_profile,
                    recheck,
                    goal,
                    applicant,
                    parent_generation: child.parent_generation,
                    #[cfg(test)]
                    parent: child.parent,
                })
                .map(|value| (value, None))
            },
        )
    }

    pub(crate) fn compute_feature<T>(
        &self,
        window: &WebviewWindow,
        child: Uuid,
        feature: SavedGoalFeature,
        compute: impl FnOnce(&HeldSavedGoal<'_>) -> Result<T, Unavailable>,
    ) -> Result<PendingFeatureRead<T>, Unavailable> {
        let caller = Caller::from_window(window)?;
        self.compute_for(
            caller,
            child,
            feature,
            applicant_issuer(window).as_deref().ok_or(Unavailable)?,
            compute,
        )
    }

    fn compute_for<T>(
        &self,
        caller: Caller,
        child: Uuid,
        feature: SavedGoalFeature,
        issuer: &dyn ApplicantAuthority,
        compute: impl FnOnce(&HeldSavedGoal<'_>) -> Result<T, Unavailable>,
    ) -> Result<PendingFeatureRead<T>, Unavailable> {
        let value = self.with_feature_for(&caller, child, feature, issuer, compute)?;
        Ok(PendingFeatureRead {
            caller,
            feature,
            child,
            value,
        })
    }

    pub(crate) fn release_feature<T, R>(
        &self,
        window: &WebviewWindow,
        feature: SavedGoalFeature,
        pending: PendingFeatureRead<T>,
        release: impl FnOnce(&HeldSavedGoal<'_>, T) -> Result<R, Unavailable>,
    ) -> Result<R, Unavailable> {
        self.release_for(
            &Caller::from_window(window)?,
            feature,
            pending,
            applicant_issuer(window).as_deref().ok_or(Unavailable)?,
            release,
        )
    }

    fn release_for<T, R>(
        &self,
        caller: &Caller,
        feature: SavedGoalFeature,
        pending: PendingFeatureRead<T>,
        issuer: &dyn ApplicantAuthority,
        release: impl FnOnce(&HeldSavedGoal<'_>, T) -> Result<R, Unavailable>,
    ) -> Result<R, Unavailable> {
        if caller != &pending.caller || feature != pending.feature {
            return Err(Unavailable);
        }
        self.with_feature_for(caller, pending.child, feature, issuer, |held| {
            release(held, pending.value)
        })
    }
}

async fn navigate(
    window: WebviewWindow,
    entries: &Arc<Entries>,
    input: EntryInput,
    feature: SavedGoalFeature,
    returning: bool,
) -> Result<String, Unavailable> {
    let caller = Caller::from_window(&window)?;
    let parent = handle(input)?;
    let issuer = applicant_issuer(&window).ok_or(Unavailable)?;
    let entries = Arc::clone(entries);
    let worker = Arc::clone(&entries);
    let worker_caller = caller.clone();
    let next = tauri::async_runtime::spawn_blocking(move || {
        worker.change_feature(&worker_caller, parent, feature, returning, issuer.as_ref())
    })
    .await
    .map_err(|_| Unavailable)??;
    let release = || {
        let returning_caller = Caller::from_window(&window)?;
        if caller != returning_caller {
            return Err(Unavailable);
        }
        // A replacement may have won while the native transition was off-thread.
        let issuer = applicant_issuer(&window).ok_or(Unavailable)?;
        entries.with_applicant_route(&returning_caller, next, issuer.as_ref(), |_, _, _, _, _| {
            Ok((next.to_string(), None))
        })
    };
    let result = release();
    if result.is_err() {
        entries.leave(&caller, next)?;
    }
    result
}

#[tauri::command]
pub(crate) async fn enter_verified_openings(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<String, Unavailable> {
    navigate(
        window,
        &state,
        input,
        SavedGoalFeature::VerifiedOpenings,
        false,
    )
    .await
}
#[tauri::command]
pub(crate) async fn return_from_verified_openings(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<String, Unavailable> {
    navigate(
        window,
        &state,
        input,
        SavedGoalFeature::VerifiedOpenings,
        true,
    )
    .await
}
#[tauri::command]
pub(crate) async fn enter_followed_companies(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<String, Unavailable> {
    navigate(
        window,
        &state,
        input,
        SavedGoalFeature::FollowedCompanies,
        false,
    )
    .await
}
#[tauri::command]
pub(crate) async fn return_from_followed_companies(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<String, Unavailable> {
    navigate(
        window,
        &state,
        input,
        SavedGoalFeature::FollowedCompanies,
        true,
    )
    .await
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
