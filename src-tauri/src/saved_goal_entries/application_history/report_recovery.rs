//! A separate deliberate action resolves one retained Save. Only a second
//! deliberate action under the same native History child may record it.
use super::*;

#[cfg(target_os = "linux")]
use super::report_changes::with_reviewed_pair;
#[cfg(target_os = "linux")]
use crate::prior_application_history::{
    ReportRetryPreparation, prepare_report_retry, retry_report,
};

#[cfg(target_os = "linux")]
mod input {
    use super::*;
    use serde::{Deserializer, de::Error};

    fn identity<'de, D: Deserializer<'de>>(data: D) -> Result<Uuid, D::Error> {
        let wire = String::deserialize(data)?;
        let value =
            Uuid::parse_str(&wire).map_err(|_| D::Error::custom("Invalid report identity"))?;
        if value.is_nil() || value.to_string() != wire {
            return Err(D::Error::custom("Invalid report identity"));
        }
        Ok(value)
    }

    fn number<'de, D: Deserializer<'de>>(data: D) -> Result<i64, D::Error> {
        let value = i64::deserialize(data)?;
        if !(1..=9_007_199_254_740_991).contains(&value) {
            return Err(D::Error::custom("Invalid original save number"));
        }
        Ok(value)
    }

    fn frozen<'de, D: Deserializer<'de>>(data: D) -> Result<ReportRequest, D::Error> {
        // Require an explicit date or null. Do not silently fill a missing
        // field or accept an alternate spelling of a retained request.
        let wire = serde_json::Value::deserialize(data)?;
        let request: ReportRequest = serde_json::from_value(wire.clone())
            .map_err(|_| D::Error::custom("Invalid original report"))?;
        if wire
            .get("requestId")
            .and_then(serde_json::Value::as_str)
            .and_then(|id| Uuid::parse_str(id).ok())
            .is_none_or(|id| id.is_nil())
            || serde_json::to_value(&request).map_err(D::Error::custom)? != wire
        {
            return Err(D::Error::custom("Invalid original report"));
        }
        Ok(request)
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub(crate) struct PrepareReportRetryInput {
        #[serde(deserialize_with = "identity")]
        pub(super) entry: Uuid,
        #[serde(deserialize_with = "frozen")]
        pub(super) request: ReportRequest,
        #[serde(deserialize_with = "number")]
        pub(super) save_number: i64,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub(crate) struct RetryReportInput {
        #[serde(deserialize_with = "identity")]
        pub(super) entry: Uuid,
        #[serde(deserialize_with = "frozen")]
        pub(super) request: ReportRequest,
        #[serde(deserialize_with = "number")]
        pub(super) save_number: i64,
        #[serde(deserialize_with = "identity")]
        pub(super) consent_id: Uuid,
    }
}

#[cfg(target_os = "linux")]
pub(crate) use input::{PrepareReportRetryInput, RetryReportInput};
#[cfg(not(target_os = "linux"))]
pub(crate) type PrepareReportRetryInput = serde_json::Value;
#[cfg(not(target_os = "linux"))]
pub(crate) type RetryReportInput = serde_json::Value;

#[cfg(target_os = "linux")]
pub(super) enum ReportRecovery {
    Prepare(PrepareReportRetryInput),
    Retry(RetryReportInput),
}

#[cfg(target_os = "linux")]
pub(super) fn recover_original(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    selected: &dyn HeldApplicantSelection,
    action: &ReportRecovery,
) -> Result<String, Unavailable> {
    let (entry, request, number) = match action {
        ReportRecovery::Prepare(input) => (input.entry, &input.request, input.save_number),
        ReportRecovery::Retry(input) => (input.entry, &input.request, input.save_number),
    };
    if entry != held.child_generation {
        return Err(Unavailable);
    }
    request.validate_for(held, posting)?;
    with_reviewed_pair(held, selected, WritingAccess::Write, |pair, custody| {
        if !original
            .changes
            .settled(Some(pair.read()), custody, held, posting)
            .map_err(|_| Unconfirmed)?
        {
            return Err(Unconfirmed);
        }
        let at_cut = |_| held.current_between_routes();
        let lease = ReportSettlementLease::hold(held, posting, &at_cut).map_err(|_| Unconfirmed)?;
        match action {
            ReportRecovery::Prepare(_) => {
                let outcome: ReportRetryPreparation = prepare_report_retry(
                    custody,
                    &lease,
                    &original.form,
                    pair.write()?,
                    pair.read(),
                    request,
                    number,
                );
                serialized(outcome)
            }
            ReportRecovery::Retry(input) => serialized(retry_report(
                custody,
                &lease,
                &original.form,
                pair.write()?,
                pair.read(),
                request,
                number,
                input.consent_id,
            )),
        }
    })
}

#[tauri::command]
pub(crate) async fn prepare_prior_application_report_retry(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: PrepareReportRetryInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        from_current_history(
            &window,
            &state,
            input.entry,
            move |held, posting, original, selected| {
                recover_original(
                    held,
                    posting,
                    original,
                    selected,
                    &ReportRecovery::Prepare(input),
                )
            },
        )
        .await
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input);
        Err(Unavailable)
    }
}

#[tauri::command]
pub(crate) async fn retry_prior_application_report(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: RetryReportInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    #[cfg(target_os = "linux")]
    {
        from_current_history(
            &window,
            &state,
            input.entry,
            move |held, posting, original, selected| {
                recover_original(
                    held,
                    posting,
                    original,
                    selected,
                    &ReportRecovery::Retry(input),
                )
            },
        )
        .await
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, state, input);
        Err(Unavailable)
    }
}
