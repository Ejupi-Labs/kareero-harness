//! A person opens History from one retained Campaign row in the Direct saved goal.
use super::{
    ApplicantAuthority, ApplicantPurpose, Caller, Entries, EntryInput, HeldSavedGoal, Route,
    Unavailable, applicant_issuer, handle,
};
use crate::campaign::prior_application_history::{
    OriginalPosting, OwnedPosting, PostingReference, ShortlistRow,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{State, WebviewWindow};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HistoryEntryInput {
    entry: Uuid,
    row: ShortlistRow,
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) use tests::compare_history_before_and_after_reassessment;

impl Entries {
    fn open_application_history(
        &self,
        caller: &Caller,
        parent: Uuid,
        row: ShortlistRow,
        issuer: &dyn ApplicantAuthority,
    ) -> Result<Uuid, Unavailable> {
        self.with_applicant_route(
            caller,
            parent,
            issuer,
            ApplicantPurpose::PriorApplicationHistory,
            |entry, _, _, selection, check, _| {
                let profile = selection.original_profile();
                if !matches!(entry.route, Route::Direct) {
                    return Err(Unavailable);
                }
                let original =
                    OriginalPosting::open(&caller.profile, profile, entry.goal.id, row, check)?;
                let child = Uuid::new_v4();
                Ok((
                    child,
                    Some((
                        child,
                        Route::PriorApplicationHistory {
                            parent_generation: parent,
                            original: Arc::new(original),
                        },
                    )),
                ))
            },
        )
    }

    fn return_to_saved_goal(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
    ) -> Result<Uuid, Unavailable> {
        self.with_applicant_route(
            caller,
            child,
            issuer,
            ApplicantPurpose::PriorApplicationHistory,
            |entry, _, _, _, _, _| {
                if !matches!(entry.route, Route::PriorApplicationHistory { .. }) {
                    return Err(Unavailable);
                }
                let direct = Uuid::new_v4();
                Ok((direct, Some((direct, Route::Direct))))
            },
        )
    }

    pub(crate) fn with_application_history<T>(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        use_posting: impl FnOnce(&HeldSavedGoal<'_>, &OwnedPosting) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        self.with_original_application_history(caller, child, issuer, |held, posting, _| {
            use_posting(held, posting)
        })
    }

    pub(crate) fn with_original_application_history<T>(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        use_original: impl FnOnce(
            &HeldSavedGoal<'_>,
            &OwnedPosting,
            &OriginalPosting,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        self.with_applicant_route(
            caller,
            child,
            issuer,
            ApplicantPurpose::PriorApplicationHistory,
            |entry, applicant, goal, selection, check, continuity| {
                let profile = selection.original_profile();
                let Route::PriorApplicationHistory {
                    original,
                    parent_generation,
                } = &entry.route
                else {
                    return Err(Unavailable);
                };
                let value = original.with_current(
                    &caller.profile,
                    profile,
                    entry.goal.id,
                    check,
                    |posting, recheck| {
                        use_original(
                            &HeldSavedGoal {
                                window_instance: entry.window_instance,
                                child_generation: child,
                                profile: &caller.profile,
                                original_profile: profile,
                                recheck,
                                goal,
                                applicant,
                                parent_generation: *parent_generation,
                                #[cfg(target_os = "linux")]
                                assessment_directory: None,
                                #[cfg(target_os = "linux")]
                                assessment_facts_allowed: false,
                                assessment_history_allowed: issuer
                                    .permits(ApplicantPurpose::AssessmentHistory),
                                continuity,
                                #[cfg(test)]
                                parent: super::FeatureParent::SavedGoal,
                            },
                            posting,
                            original,
                        )
                    },
                )?;
                Ok((value, None))
            },
        )
    }
}

#[tauri::command]
pub(crate) async fn enter_prior_application_history(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: HistoryEntryInput,
) -> Result<String, Unavailable> {
    let caller = Caller::from_window(&window)?;
    let worker_caller = caller.clone();
    let issuer =
        applicant_issuer(&window, ApplicantPurpose::PriorApplicationHistory).ok_or(Unavailable)?;
    let worker = Arc::clone(&state);
    let next = tauri::async_runtime::spawn_blocking(move || {
        worker.open_application_history(&worker_caller, input.entry, input.row, issuer.as_ref())
    })
    .await
    .map_err(|_| Unavailable)??;
    let release = || {
        if Caller::from_window(&window)? != caller {
            return Err(Unavailable);
        }
        let issuer = applicant_issuer(&window, ApplicantPurpose::PriorApplicationHistory)
            .ok_or(Unavailable)?;
        state.with_application_history(&caller, next, issuer.as_ref(), |held, _| {
            held.check_current()?;
            Ok(next.to_string())
        })
    };
    let result = release();
    if result.is_err() {
        state.leave(&caller, next)?;
    }
    result
}

#[tauri::command]
pub(crate) fn read_prior_application_posting(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<PostingReference, Unavailable> {
    let issuer =
        applicant_issuer(&window, ApplicantPurpose::PriorApplicationHistory).ok_or(Unavailable)?;
    state.with_application_history(
        &Caller::from_window(&window)?,
        handle(input)?,
        issuer.as_ref(),
        |held, posting| Ok(posting.reference(held.goal)),
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportFormOffer {
    request_id: Uuid,
    posting: PostingReference,
}

#[tauri::command]
pub(crate) fn offer_prior_application_report(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<ReportFormOffer, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        let issuer = applicant_issuer(&window, ApplicantPurpose::PriorApplicationHistory)
            .ok_or(Unavailable)?;
        state.with_original_application_history(
            &Caller::from_window(&window)?,
            handle(input)?,
            issuer.as_ref(),
            |held, posting, original| {
                let request_id = original.form.offer(held, posting)?;
                Ok(ReportFormOffer {
                    request_id,
                    posting: posting.reference(held.goal),
                })
            },
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input);
        Err(Unavailable)
    }
}

#[cfg_attr(
    not(target_os = "linux"),
    expect(
        dead_code,
        reason = "Keep the typed History request even when this reader is unavailable"
    )
)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReadApplicationHistoryInput {
    entry: Uuid,
    after: Option<String>,
}

#[tauri::command]
pub(crate) fn read_prior_application_history(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: ReadApplicationHistoryInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        use crate::prior_application_history::{
            OriginalAttemptHistoryReader, ReportHistoryReader, read_application_history_page,
        };
        use tauri::Manager;
        let caller = Caller::from_window(&window)?;
        let issuer = applicant_issuer(&window, ApplicantPurpose::PriorApplicationHistory)
            .ok_or(Unavailable)?;
        let reports = window
            .try_state::<ReportHistoryReader>()
            .ok_or(Unavailable)?;
        let attempts = window
            .try_state::<OriginalAttemptHistoryReader>()
            .ok_or(Unavailable)?;
        state.with_original_application_history(
            &caller,
            input.entry,
            issuer.as_ref(),
            |held, posting, original| {
                read_application_history_page(
                    held,
                    posting,
                    &original.pages,
                    input.after.as_deref(),
                    reports.0.as_ref(),
                    attempts.0.as_ref(),
                )
                .map(tauri::ipc::Response::new)
            },
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input);
        Err(Unavailable)
    }
}

#[tauri::command]
pub(crate) fn read_previous_application_report_saves(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        use crate::prior_application_history::{
            ReportHistoryReader, publish_previous_report_saves,
        };
        use tauri::Manager;
        let caller = Caller::from_window(&window)?;
        let issuer = applicant_issuer(&window, ApplicantPurpose::PriorApplicationHistory)
            .ok_or(Unavailable)?;
        let reports = window
            .try_state::<ReportHistoryReader>()
            .ok_or(Unavailable)?;
        state.with_application_history(&caller, handle(input)?, issuer.as_ref(), |held, posting| {
            publish_previous_report_saves(held, posting, reports.0.as_ref())
                .map(tauri::ipc::Response::new)
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input);
        Err(Unavailable)
    }
}

#[tauri::command]
pub(crate) fn return_from_prior_application_history(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<String, Unavailable> {
    let issuer =
        applicant_issuer(&window, ApplicantPurpose::PriorApplicationHistory).ok_or(Unavailable)?;
    state
        .return_to_saved_goal(
            &Caller::from_window(&window)?,
            handle(input)?,
            issuer.as_ref(),
        )
        .map(|handle| handle.to_string())
}

#[cfg(all(test, target_os = "linux"))]
pub(super) mod tests;
