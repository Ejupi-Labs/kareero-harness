//! A deliberate edit targets one admitted report in the original Direct History
//! child. Existing-only custody prevents an inspection or Check from creating
//! the personal store. Only the exact Save can enter the writer.
use super::*;

#[cfg(target_os = "linux")]
use crate::prior_application_history::{
    ReportChangeKind, ReportChangeRequest, ReportIdentity, begun_somewhere, check_report_change,
    read_report_changes,
};

#[cfg(target_os = "linux")]
mod input {
    use super::*;
    use serde::{Deserializer, de::Error};

    pub(in super::super) fn child<'de, D: Deserializer<'de>>(data: D) -> Result<Uuid, D::Error> {
        let id = Uuid::deserialize(data)?;
        if id.is_nil() {
            return Err(D::Error::custom("Missing History entry"));
        }
        Ok(id)
    }

    pub(in super::super) fn original<'de, D: Deserializer<'de>>(
        data: D,
    ) -> Result<ReportIdentity, D::Error> {
        let id = ReportIdentity::deserialize(data)?;
        id.validate()
            .map_err(|_| D::Error::custom("Missing original application"))?;
        Ok(id)
    }

    pub(in super::super) fn revision<'de, D: Deserializer<'de>>(data: D) -> Result<i64, D::Error> {
        let value = i64::deserialize(data)?;
        if !(1..=9_007_199_254_740_991).contains(&value) {
            return Err(D::Error::custom("Invalid application revision"));
        }
        Ok(value)
    }

    // Only an explicit null requests the first page.
    fn after<'de, D: Deserializer<'de>>(data: D) -> Result<Option<i64>, D::Error> {
        let value = Option::<i64>::deserialize(data)?;
        if value.is_some_and(|n| !(1..=9_007_199_254_740_991).contains(&n)) {
            return Err(D::Error::custom("Invalid application cursor"));
        }
        Ok(value)
    }

    fn requested_change<'de, D: Deserializer<'de>>(
        data: D,
    ) -> Result<ReportChangeRequest, D::Error> {
        let request = ReportChangeRequest::deserialize(data)?;
        request
            .validate_input()
            .map_err(|_| D::Error::custom("Invalid application change"))?;
        Ok(request)
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub(crate) struct ReadChangesInput {
        #[serde(deserialize_with = "child")]
        pub(super) entry: Uuid,
        #[serde(deserialize_with = "original")]
        pub(super) identity: ReportIdentity,
        #[serde(deserialize_with = "after")]
        pub(super) after_revision: Option<i64>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub(crate) struct ChangeOfferInput {
        #[serde(deserialize_with = "child")]
        pub(super) entry: Uuid,
        #[serde(deserialize_with = "original")]
        pub(super) identity: ReportIdentity,
        #[serde(deserialize_with = "revision")]
        pub(super) expected_revision: i64,
        pub(super) action: ReportChangeKind,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub(crate) struct ChangeRequestInput {
        #[serde(deserialize_with = "child")]
        pub(super) entry: Uuid,
        #[serde(deserialize_with = "requested_change")]
        pub(super) request: ReportChangeRequest,
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub(super) struct ChangeOffer {
        pub(super) posting: PostingReference,
        pub(super) identity: ReportIdentity,
        pub(super) expected_revision: i64,
        pub(super) action: ReportChangeKind,
        pub(super) request_id: Uuid,
    }
}

#[cfg(target_os = "linux")]
pub(crate) use input::{ChangeOfferInput, ChangeRequestInput, ReadChangesInput};
#[cfg(target_os = "linux")]
pub(super) use input::{child, original, revision};

#[cfg(not(target_os = "linux"))]
pub(crate) type ReadChangesInput = serde_json::Value;
#[cfg(not(target_os = "linux"))]
pub(crate) type ChangeOfferInput = serde_json::Value;
#[cfg(not(target_os = "linux"))]
pub(crate) type ChangeRequestInput = serde_json::Value;

#[cfg(target_os = "linux")]
pub(super) fn with_reviewed_pair(
    held: &HeldSavedGoal<'_>,
    selected: &dyn HeldApplicantSelection,
    access: WritingAccess,
    inspect: impl FnOnce(
        report_store::ReportPair<'_>,
        &report_store::ReportCustody<'_>,
    ) -> Result<String, Unconfirmed>,
) -> Result<String, Unavailable> {
    with_report_owner(selected, access, |owner| {
        report_store::with_existing_scoped(
            owner,
            &|| held.check_current().is_ok(),
            |pair, custody| inspect(pair.ok_or(Unconfirmed)?, custody),
        )
    })
}

#[cfg(target_os = "linux")]
pub(super) fn recording_settled(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    pair: &report_store::ReportPair<'_>,
    custody: &report_store::ReportCustody<'_>,
) -> Result<bool, Unconfirmed> {
    let reports = read_personal_reports(Some(pair.read()), custody, held, posting)
        .map_err(|_| Unconfirmed)?;
    original
        .form
        .settled(held, posting, &reports)
        .map_err(|_| Unconfirmed)
}

#[cfg(target_os = "linux")]
pub(super) fn review_changes(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    selected: &dyn HeldApplicantSelection,
    input: &ReadChangesInput,
) -> Result<String, Unavailable> {
    with_reviewed_pair(held, selected, WritingAccess::Read, |pair, custody| {
        let mut history = read_report_changes(
            pair.read(),
            custody,
            held,
            posting,
            &input.identity,
            input.after_revision,
        )
        .map_err(|_| Unconfirmed)?;
        if !recording_settled(held, posting, original, &pair, custody)?
            || !original
                .changes
                .settled(Some(pair.read()), custody, held, posting)
                .map_err(|_| Unconfirmed)?
        {
            history.withhold_changes();
        }
        serialized(history)
    })
}

#[cfg(target_os = "linux")]
pub(super) fn offer_change(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    selected: &dyn HeldApplicantSelection,
    input: &ChangeOfferInput,
) -> Result<String, Unavailable> {
    with_reviewed_pair(held, selected, WritingAccess::Read, |pair, custody| {
        if !recording_settled(held, posting, original, &pair, custody)? {
            return Err(Unconfirmed);
        }
        let request_id = original
            .changes
            .offer(
                pair.read(),
                custody,
                held,
                posting,
                &input.identity,
                input.expected_revision,
                input.action,
            )
            .map_err(|_| Unconfirmed)?;
        serialized(input::ChangeOffer {
            request_id,
            posting: posting.reference(held.goal),
            identity: input.identity,
            expected_revision: input.expected_revision,
            action: input.action,
        })
    })
}

#[cfg(target_os = "linux")]
pub(super) fn check_change(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    selected: &dyn HeldApplicantSelection,
    request: &ReportChangeRequest,
) -> Result<String, Unavailable> {
    with_reviewed_pair(held, selected, WritingAccess::Read, |pair, custody| {
        serialized(check_report_change(
            pair.read(),
            custody,
            held,
            posting,
            request,
        ))
    })
}

#[cfg(target_os = "linux")]
pub(super) fn save_change(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    selected: &dyn HeldApplicantSelection,
    request: &ReportChangeRequest,
) -> Result<String, Unavailable> {
    if !begun_somewhere(request.application_date()) {
        return Err(Unavailable);
    }
    with_reviewed_pair(held, selected, WritingAccess::Write, |pair, custody| {
        // An older receipt is still recoverable when an unrelated Save is
        // unresolved. In this case only the exact passive lookup is allowed.
        if !recording_settled(held, posting, original, &pair, custody)? {
            return serialized(check_report_change(
                pair.read(),
                custody,
                held,
                posting,
                request,
            ));
        }
        let current = |_| held.check_current().is_ok();
        let settlement =
            ReportSettlementLease::hold(held, posting, &current).map_err(|_| Unconfirmed)?;
        serialized(
            original
                .changes
                .save(request, custody, &settlement, pair.write()?, pair.read()),
        )
    })
}

#[cfg(target_os = "linux")]
pub(super) fn from_current_history(
    window: &WebviewWindow,
    entries: &Entries,
    child: Uuid,
    visit: impl FnOnce(
        &HeldSavedGoal<'_>,
        &OwnedPosting,
        &OriginalPosting,
        &dyn HeldApplicantSelection,
    ) -> Result<String, Unavailable>,
) -> Result<tauri::ipc::Response, Unavailable> {
    let issuer =
        applicant_issuer(window, ApplicantPurpose::PriorApplicationHistory).ok_or(Unavailable)?;
    entries
        .with_original_history_authority(
            &Caller::from_window(window)?,
            child,
            issuer.as_ref(),
            visit,
        )
        .map(tauri::ipc::Response::new)
}

#[tauri::command]
pub(crate) fn read_prior_application_report_changes(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: ReadChangesInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        from_current_history(
            &window,
            &state,
            input.entry,
            |held, posting, original, selected| {
                review_changes(held, posting, original, selected, &input)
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
pub(crate) fn offer_prior_application_report_change(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: ChangeOfferInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        from_current_history(
            &window,
            &state,
            input.entry,
            |held, posting, original, selected| {
                offer_change(held, posting, original, selected, &input)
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
pub(crate) fn save_prior_application_report_change(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: ChangeRequestInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        from_current_history(
            &window,
            &state,
            input.entry,
            |held, posting, original, selected| {
                save_change(held, posting, original, selected, &input.request)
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
pub(crate) fn check_prior_application_report_change(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: ChangeRequestInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        from_current_history(
            &window,
            &state,
            input.entry,
            |held, posting, _, selected| check_change(held, posting, selected, &input.request),
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input);
        Err(Unavailable)
    }
}
