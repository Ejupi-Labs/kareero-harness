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

mod ordered_visits;
use ordered_visits::visit_in_order;
mod report_changes;
pub(crate) use report_changes::*;
mod report_recovery;
pub(crate) use report_recovery::*;
#[cfg(target_os = "linux")]
mod report_responses;
#[cfg(target_os = "linux")]
pub(crate) use report_responses::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HistoryEntryInput {
    entry: Uuid,
    row: ShortlistRow,
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) use tests::compare_history_before_and_after_reassessment;

#[cfg(target_os = "linux")]
use super::{HeldApplicantSelection, VisitCheck};
#[cfg(target_os = "linux")]
use crate::{
    applicant_enrollment_bootstrap::linux::{
        Unconfirmed,
        anchor::{HeldWritingOwner, WritingAccess, report_store},
    },
    prior_application_history::{
        OriginalReportForm, PersonalReportReturnSummary, ReportAdmission, ReportRequest,
        ReportResult, ReportSettlementLease, begun_somewhere, initialize_original,
        read_admitted_original, read_personal_report_return, read_personal_reports,
    },
};

#[derive(Serialize)]
pub(crate) struct PersonalHistoryReturn {
    pub(crate) entry: Uuid,
    #[cfg(target_os = "linux")]
    pub(crate) summary: Option<PersonalReportReturnSummary>,
    #[cfg(not(target_os = "linux"))]
    pub(crate) summary: Option<()>,
}

type HistoryRouteResult<T> = Result<(T, Option<(Uuid, Route)>), Unavailable>;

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

    pub(crate) fn return_personal_application_history(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
    ) -> Result<PersonalHistoryReturn, Unavailable> {
        #[cfg(target_os = "linux")]
        {
            self.with_original_history_route(
                caller,
                child,
                issuer,
                read_personal_summary_for_return,
                |summary| {
                    let direct = Uuid::new_v4();
                    if direct == child {
                        return Err(Unavailable);
                    }
                    // A private read can fail while the original goal and
                    // applicant still authorize an ordinary return.
                    Ok((
                        PersonalHistoryReturn {
                            entry: direct,
                            summary: summary.ok(),
                        },
                        Some((direct, Route::Direct)),
                    ))
                },
            )
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.return_to_saved_goal(caller, child, issuer)
                .map(|entry| PersonalHistoryReturn {
                    entry,
                    summary: None,
                })
        }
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
        self.with_original_history_authority(caller, child, issuer, |held, posting, original, _| {
            use_original(held, posting, original)
        })
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn read_original_campaign_email(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
    ) -> Result<String, Unavailable> {
        self.with_original_history_authority(caller, child, issuer, |held, posting, _, selected| {
            with_report_owner(selected, WritingAccess::Read, |owner| {
                report_store::with_existing_scoped(owner, held, |pair, custody| {
                    crate::prior_application_history::read_campaign_email_page(
                        pair.as_ref().map(report_store::ReportPair::read),
                        custody,
                        held,
                        posting,
                    )
                    .map_err(|_| Unconfirmed)
                })
            })
        })
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn read_original_campaign_replies(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
    ) -> Result<String, Unavailable> {
        self.with_original_history_authority(caller, child, issuer, |held, posting, _, selected| {
            with_report_owner(selected, WritingAccess::Read, |owner| {
                report_store::with_existing_scoped(owner, held, |pair, custody| {
                    crate::prior_application_history::read_campaign_replies_page(
                        pair.as_ref().map(report_store::ReportPair::read),
                        custody,
                        held,
                        posting,
                    )
                    .map_err(|_| Unconfirmed)
                })
            })
        })
    }

    fn with_original_history_authority<T>(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        use_original: impl FnOnce(
            &HeldSavedGoal<'_>,
            &OwnedPosting,
            &OriginalPosting,
            &dyn super::HeldApplicantSelection,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        self.with_original_history_route(caller, child, issuer, use_original, |value| {
            value.map(|value| (value, None))
        })
    }

    fn with_original_history_route<T, U>(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        use_original: impl FnOnce(
            &HeldSavedGoal<'_>,
            &OwnedPosting,
            &OriginalPosting,
            &dyn super::HeldApplicantSelection,
        ) -> Result<T, Unavailable>,
        complete: impl FnOnce(Result<T, Unavailable>) -> HistoryRouteResult<U>,
    ) -> Result<U, Unavailable> {
        self.with_applicant_route_checks(
            caller,
            child,
            issuer,
            ApplicantPurpose::PriorApplicationHistory,
            |entry, applicant, goal, selection, check, held_goal, continuity| {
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
                    held_goal,
                    |posting, checks| {
                        use_original(
                            &HeldSavedGoal {
                                window_instance: entry.window_instance,
                                child_generation: child,
                                profile: &caller.profile,
                                original_profile: profile,
                                // The original goal and Campaign still hold their actual
                                // read transactions. Their full connection checks bracket
                                // this callback; nested report pager cuts use only the
                                // borrowed physical/selection witness.
                                checks,
                                goal,
                                applicant,
                                parent_generation: *parent_generation,
                                #[cfg(target_os = "linux")]
                                assessment_directory: None,
                                #[cfg(all(
                                    target_os = "linux",
                                    feature = "protected-employer-discovery"
                                ))]
                                discovery_selection: None,
                                #[cfg(all(
                                    target_os = "linux",
                                    feature = "protected-employer-discovery"
                                ))]
                                application_selection: None,
                                #[cfg(all(
                                    target_os = "linux",
                                    feature = "protected-employer-discovery"
                                ))]
                                publication_selection: None,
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
                            selection,
                        )
                    },
                );
                complete(value)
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
pub(crate) async fn read_prior_application_posting(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<PostingReference, Unavailable> {
    let child = handle(input)?;
    visit_in_order(
        &window,
        &state,
        move |visit| {
            visit.entries.with_application_history(
                &visit.caller,
                child,
                visit.issuer()?.as_ref(),
                |held, posting| Ok(posting.reference(held.goal)),
            )
        },
        |_| child,
    )
    .await
}

#[cfg(target_os = "linux")]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportFormOffer {
    request_id: Uuid,
    posting: PostingReference,
}

#[cfg(target_os = "linux")]
fn with_report_owner<T>(
    selected: &dyn HeldApplicantSelection,
    access: WritingAccess,
    visit: impl FnOnce(&HeldWritingOwner<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unavailable> {
    let mut visit = Some(visit);
    let mut output = None;
    selected.with_report_owner(access, &mut |owner| {
        output = Some(visit.take().ok_or(Unavailable)?(owner).map_err(|_| Unavailable)?);
        Ok(())
    })?;
    output.ok_or(Unavailable)
}

/// Run one personal-report operation of the History entry in view.
#[cfg(target_os = "linux")]
async fn from_current_history<R: tauri::Runtime>(
    window: &WebviewWindow<R>,
    state: &Arc<Entries>,
    child: Uuid,
    operate: impl FnOnce(
        &HeldSavedGoal<'_>,
        &OwnedPosting,
        &OriginalPosting,
        &dyn HeldApplicantSelection,
    ) -> Result<String, Unavailable>
    + Send
    + 'static,
) -> Result<tauri::ipc::Response, Unavailable> {
    visit_in_order(
        window,
        state,
        move |visit| {
            visit.entries.with_original_history_authority(
                &visit.caller,
                child,
                visit.issuer()?.as_ref(),
                operate,
            )
        },
        |_| child,
    )
    .await
    .map(tauri::ipc::Response::new)
}

#[cfg(target_os = "linux")]
fn serialized(value: impl Serialize) -> Result<String, Unconfirmed> {
    serde_json::to_string(&value).map_err(|_| Unconfirmed)
}

#[cfg(target_os = "linux")]
fn offer_personal_report(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    selected: &dyn HeldApplicantSelection,
) -> Result<String, Unavailable> {
    with_report_owner(selected, WritingAccess::Read, |owner| {
        report_store::with_existing_scoped(owner, held, |pair, custody| {
            let projection = read_personal_reports(
                pair.as_ref().map(report_store::ReportPair::read),
                custody,
                held,
                posting,
            )
            .map_err(|_| Unconfirmed)?;
            if !original
                .changes
                .settled(
                    pair.as_ref().map(report_store::ReportPair::read),
                    custody,
                    held,
                    posting,
                )
                .map_err(|_| Unconfirmed)?
            {
                return Err(Unconfirmed);
            }
            let request_id = original
                .form
                .offer_fresh(held, posting, &projection)
                .map_err(|_| Unconfirmed)?;
            serialized(ReportFormOffer {
                request_id,
                posting: posting.reference(held.goal),
            })
        })
    })
}

#[tauri::command]
pub(crate) async fn offer_prior_application_report(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        from_current_history(&window, &state, handle(input)?, offer_personal_report).await
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input);
        Err(Unavailable)
    }
}

/// The personal reports of this posting or, when they cannot be read because a
/// save stopped, what the page may say and offer. Nothing is written.
#[cfg(target_os = "linux")]
fn read_personal_report(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    selected: &dyn HeldApplicantSelection,
) -> Result<String, Unavailable> {
    read_reports_of(held, posting, original, selected).or_else(|unreadable| {
        with_report_owner(selected, WritingAccess::Read, |owner| {
            use report_store::stopped_first_save::Stopped;
            let state = match report_store::stopped(owner)?.ok_or(Unconfirmed)? {
                Stopped::SetUpAgain => "set-up-again",
                Stopped::FinishSave => "finish-save",
                Stopped::NoStorage => "no-storage",
                Stopped::CannotUse => "cannot-use",
            };
            serialized(serde_json::json!({ "kind": "stopped", "state": state }))
        })
        .map_err(|_| unreadable)
    })
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum RecoveryAction {
    SetUp,
    Finish,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReportRecoveryInput {
    entry: Uuid,
    #[cfg(target_os = "linux")]
    action: RecoveryAction,
    #[cfg(not(target_os = "linux"))]
    action: serde_json::Value,
}

/// The person's one set up or finish. It records no report. The answer is what
/// the reports read as afterwards, whether or not the action got through.
#[cfg(target_os = "linux")]
fn recover_personal_reports(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    selected: &dyn HeldApplicantSelection,
    action: RecoveryAction,
) -> Result<String, Unavailable> {
    let done = with_report_owner(selected, WritingAccess::Write, |owner| match action {
        RecoveryAction::SetUp => report_store::complete_first_then(owner, held, |pair, custody| {
            matches!(
                initialize_original(pair.write()?, custody, held, posting),
                private_sqlite::PreparedPairResult::CommittedCandidate(())
            )
            .then_some(())
            .ok_or(Unconfirmed)
        }),
        RecoveryAction::Finish => report_store::finish_save(owner, held),
    });
    if done.is_ok() {
        original.form.forget_offer().map_err(|_| Unavailable)?;
    }
    read_personal_report(held, posting, original, selected)
}

#[tauri::command]
pub(crate) async fn recover_stopped_application_reports<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    input: ReportRecoveryInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        from_current_history(
            &window,
            &state,
            input.entry,
            move |held, posting, original, selected| {
                recover_personal_reports(held, posting, original, selected, input.action)
            },
        )
        .await
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input.entry, input.action);
        Err(Unavailable)
    }
}

#[cfg(target_os = "linux")]
fn read_reports_of(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    selected: &dyn HeldApplicantSelection,
) -> Result<String, Unavailable> {
    with_report_owner(selected, WritingAccess::Read, |owner| {
        report_store::with_existing_scoped(owner, held, |pair, custody| {
            let mut projection = read_personal_reports(
                pair.as_ref().map(report_store::ReportPair::read),
                custody,
                held,
                posting,
            )
            .map_err(|_| Unconfirmed)?;
            original
                .form
                .limit_offer_to_current(held, posting, &mut projection)
                .map_err(|_| Unconfirmed)?;
            if !original
                .changes
                .settled(
                    pair.as_ref().map(report_store::ReportPair::read),
                    custody,
                    held,
                    posting,
                )
                .map_err(|_| Unconfirmed)?
            {
                projection.withhold_new_report();
            }
            serialized(projection)
        })
    })
}

/// Borrow the original personal history selection for this read alone.
/// The combined History command keeps its independent all-channel checks.
#[cfg(target_os = "linux")]
#[tauri::command]
pub(crate) async fn read_prior_campaign_email(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    let child = handle(input)?;
    visit_in_order(
        &window,
        &state,
        move |visit| {
            visit.entries.read_original_campaign_email(
                &visit.caller,
                child,
                visit.issuer()?.as_ref(),
            )
        },
        |_| child,
    )
    .await
    .map(tauri::ipc::Response::new)
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub(crate) async fn read_prior_campaign_replies(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    let child = handle(input)?;
    visit_in_order(
        &window,
        &state,
        move |visit| {
            visit.entries.read_original_campaign_replies(
                &visit.caller,
                child,
                visit.issuer()?.as_ref(),
            )
        },
        |_| child,
    )
    .await
    .map(tauri::ipc::Response::new)
}

/// The ordinary personal section is available independently from the existing
/// all-attempt reader. No empty result is inferred from that reader's failure.
#[tauri::command]
pub(crate) async fn read_personal_application_reports(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        from_current_history(&window, &state, handle(input)?, read_personal_report).await
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input);
        Err(Unavailable)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PersonalReportInput {
    entry: Uuid,
    #[cfg(target_os = "linux")]
    request: ReportRequest,
    #[cfg(not(target_os = "linux"))]
    request: serde_json::Value,
}

#[cfg(target_os = "linux")]
fn check_personal_report(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    selected: &dyn HeldApplicantSelection,
    request: &ReportRequest,
) -> Result<String, Unavailable> {
    request.validate_for(held, posting)?;
    with_report_owner(selected, WritingAccess::Read, |owner| {
        report_store::with_existing_scoped(owner, held, |pair, custody| {
            let result = match pair {
                Some(pair) => read_admitted_original(pair.read(), custody, held, posting, request),
                None => ReportResult::Unconfirmed,
            };
            serialized(result)
        })
    })
}

#[cfg(target_os = "linux")]
fn save_to_pair(
    pair: report_store::ReportPair<'_>,
    custody: &report_store::ReportCustody<'_>,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    form: &OriginalReportForm,
    request: &ReportRequest,
) -> Result<String, Unconfirmed> {
    if !read_personal_reports(Some(pair.read()), custody, held, posting)
        .map_err(|_| Unconfirmed)?
        .new_report_offered()
    {
        return serialized(ReportResult::Unavailable);
    }
    let admission = form
        .claim(held, posting, custody, &pair.read(), request)
        .map_err(|_| Unconfirmed)?;
    let at_cut = |_| held.current_between_routes();
    let settlement =
        ReportSettlementLease::hold(held, posting, &at_cut).map_err(|_| Unconfirmed)?;
    let result = match admission {
        ReportAdmission::First(admitted) => {
            admitted.record(custody, &settlement, pair.write()?, pair.read())
        }
        ReportAdmission::ReadOriginal => {
            read_admitted_original(pair.read(), custody, held, posting, request)
        }
    };
    serialized(result)
}

#[cfg(target_os = "linux")]
fn save_personal_report(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    selected: &dyn HeldApplicantSelection,
    request: &ReportRequest,
) -> Result<String, Unavailable> {
    if !begun_somewhere(request.application_date()) {
        return Err(Unavailable);
    }
    // Navigation holds the entry throughout this visit. A previous original
    // offer must not become a new write while a change remains unconfirmed.
    // Do this before consuming the offer. An exact older receipt may still
    // be checked. The initial recording needs no additional owner visit.
    if original.changes.has_prepared_change()? {
        let settled = with_report_owner(selected, WritingAccess::Read, |owner| {
            report_store::with_existing_scoped(owner, held, |pair, custody| {
                original
                    .changes
                    .settled(
                        pair.as_ref().map(report_store::ReportPair::read),
                        custody,
                        held,
                        posting,
                    )
                    .map_err(|_| Unconfirmed)
            })
        })?;
        if !settled {
            return check_personal_report(held, posting, selected, request);
        }
    }
    // Freeze the deliberate request at the original child before obtaining
    // any first-use authority. Another matching invocation can only Check.
    if !original.form.validate_save(held, posting, request)? {
        return check_personal_report(held, posting, selected, request);
    }
    with_report_owner(selected, WritingAccess::Write, |owner| {
        let existing = report_store::with_existing_scoped(owner, held, |pair, custody| {
            if let Some(pair) = pair {
                return save_to_pair(pair, custody, held, posting, &original.form, request)
                    .map(Some);
            }
            // Even the first-use path must establish current affirmative
            // empty storage and report admission before consuming the witness.
            let empty =
                read_personal_reports(None, custody, held, posting).map_err(|_| Unconfirmed)?;
            if !empty.new_report_offered() {
                return Err(Unconfirmed);
            }
            Ok(None)
        })?;
        if let Some(response) = existing {
            return Ok(response);
        }
        report_store::prepare_first_then(owner, held, |pair, custody| {
            if !matches!(
                initialize_original(pair.write()?, custody, held, posting),
                private_sqlite::PreparedPairResult::CommittedCandidate(())
            ) {
                return serialized(ReportResult::Unconfirmed);
            }
            save_to_pair(pair, custody, held, posting, &original.form, request)
        })
    })
}

#[tauri::command]
pub(crate) async fn save_prior_application_report<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    input: PersonalReportInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        from_current_history(
            &window,
            &state,
            input.entry,
            move |held, posting, original, selected| {
                save_personal_report(held, posting, original, selected, &input.request)
            },
        )
        .await
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input.entry, input.request);
        Err(Unavailable)
    }
}

#[tauri::command]
pub(crate) async fn check_prior_application_report(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: PersonalReportInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        from_current_history(
            &window,
            &state,
            input.entry,
            move |held, posting, _, selected| {
                check_personal_report(held, posting, selected, &input.request)
            },
        )
        .await
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input.entry, input.request);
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
pub(crate) async fn read_prior_application_history(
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
        let child = input.entry;
        visit_in_order(
            &window,
            &state,
            move |visit| {
                let reports = visit
                    .window
                    .try_state::<ReportHistoryReader>()
                    .ok_or(Unavailable)?;
                let attempts = visit
                    .window
                    .try_state::<OriginalAttemptHistoryReader>()
                    .ok_or(Unavailable)?;
                visit.entries.with_original_application_history(
                    &visit.caller,
                    child,
                    visit.issuer()?.as_ref(),
                    |held, posting, original| {
                        read_application_history_page(
                            held,
                            posting,
                            &original.pages,
                            input.after.as_deref(),
                            reports.0.as_ref(),
                            attempts.0.as_ref(),
                        )
                    },
                )
            },
            |_| child,
        )
        .await
        .map(tauri::ipc::Response::new)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input);
        Err(Unavailable)
    }
}

#[tauri::command]
pub(crate) async fn read_previous_application_report_saves(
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
        let child = handle(input)?;
        visit_in_order(
            &window,
            &state,
            move |visit| {
                let reports = visit
                    .window
                    .try_state::<ReportHistoryReader>()
                    .ok_or(Unavailable)?;
                visit.entries.with_application_history(
                    &visit.caller,
                    child,
                    visit.issuer()?.as_ref(),
                    |held, posting| {
                        publish_previous_report_saves(held, posting, reports.0.as_ref())
                    },
                )
            },
            |_| child,
        )
        .await
        .map(tauri::ipc::Response::new)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input);
        Err(Unavailable)
    }
}

#[cfg(target_os = "linux")]
fn read_personal_summary_for_return(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    selected: &dyn HeldApplicantSelection,
) -> Result<PersonalReportReturnSummary, Unavailable> {
    with_report_owner(selected, WritingAccess::Read, |owner| {
        report_store::with_existing_scoped(owner, held, |pair, custody| {
            read_personal_report_return(
                pair.as_ref().map(report_store::ReportPair::read),
                custody,
                held,
                posting,
                &original.form,
                &original.changes,
            )
            .map_err(|_| Unconfirmed)
        })
    })
}

#[tauri::command]
pub(crate) async fn return_from_personal_application_history(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<PersonalHistoryReturn, Unavailable> {
    let child = handle(input)?;
    visit_in_order(
        &window,
        &state,
        move |visit| {
            visit.entries.return_personal_application_history(
                &visit.caller,
                child,
                visit.issuer()?.as_ref(),
            )
        },
        |returned| returned.entry,
    )
    .await
}

#[tauri::command]
pub(crate) async fn return_from_prior_application_history(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<String, Unavailable> {
    let child = handle(input)?;
    visit_in_order(
        &window,
        &state,
        move |visit| {
            visit
                .entries
                .return_to_saved_goal(&visit.caller, child, visit.issuer()?.as_ref())
        },
        |direct| *direct,
    )
    .await
    .map(|handle| handle.to_string())
}

#[cfg(all(test, target_os = "linux"))]
pub(super) mod tests;
