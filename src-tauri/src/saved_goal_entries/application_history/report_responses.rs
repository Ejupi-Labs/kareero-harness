//! A personal response is scoped to the current Direct History child and the
//! admitted report within its original posting. Reading and Check stay passive.
use super::{
    report_changes::{child, original, recording_settled, revision, with_reviewed_pair},
    *,
};
use crate::prior_application_history::{
    ReportIdentity, ReportResponseRequest, begun_somewhere, check_report_response,
    read_report_responses,
};
use serde::{Deserializer, de::Error};

fn after_sequence<'de, D: Deserializer<'de>>(input: D) -> Result<Option<i64>, D::Error> {
    let invalid = || D::Error::custom("Invalid response cursor");
    let after = Option::<i64>::deserialize(input).map_err(|_| invalid())?;
    if after.is_some_and(|sequence| !(1..=512).contains(&sequence)) {
        return Err(invalid());
    }
    Ok(after)
}

fn requested_response<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<ReportResponseRequest, D::Error> {
    let invalid = || D::Error::custom("Invalid personal application response");
    let request = ReportResponseRequest::deserialize(input).map_err(|_| invalid())?;
    request.validate_input().map_err(|_| invalid())?;
    Ok(request)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReadReportResponsesInput {
    #[serde(deserialize_with = "child")]
    child: Uuid,
    #[serde(deserialize_with = "original")]
    identity: ReportIdentity,
    #[serde(deserialize_with = "after_sequence")]
    after_sequence: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReportResponseOfferInput {
    #[serde(deserialize_with = "child")]
    child: Uuid,
    #[serde(deserialize_with = "original")]
    identity: ReportIdentity,
    #[serde(deserialize_with = "revision")]
    expected_revision: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReportResponseSubmitInput {
    #[serde(deserialize_with = "child")]
    child: Uuid,
    #[serde(deserialize_with = "requested_response")]
    request: ReportResponseRequest,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReportResponseOffer {
    posting: PostingReference,
    identity: ReportIdentity,
    expected_revision: i64,
    expected_sequence: i64,
    request_id: Uuid,
}

fn response_admission_clear(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    pair: &report_store::ReportPair<'_>,
    custody: &report_store::ReportCustody<'_>,
) -> Result<bool, Unconfirmed> {
    Ok(recording_settled(held, posting, original, pair, custody)?
        && original
            .changes
            .settled(Some(pair.read()), custody, held, posting)
            .map_err(|_| Unconfirmed)?)
}

pub(super) fn read_responses(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    selected: &dyn HeldApplicantSelection,
    input: &ReadReportResponsesInput,
) -> Result<String, Unavailable> {
    with_reviewed_pair(held, selected, WritingAccess::Read, |pair, custody| {
        serialized(
            read_report_responses(
                pair.read(),
                custody,
                held,
                posting,
                &input.identity,
                input.after_sequence,
            )
            .map_err(|_| Unconfirmed)?,
        )
    })
}

pub(super) fn offer_response(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    selected: &dyn HeldApplicantSelection,
    input: &ReportResponseOfferInput,
) -> Result<String, Unavailable> {
    with_reviewed_pair(held, selected, WritingAccess::Read, |pair, custody| {
        if !response_admission_clear(held, posting, original, &pair, custody)? {
            return Err(Unconfirmed);
        }
        let (request_id, expected_sequence) = original
            .changes
            .responses
            .offer(
                pair.read(),
                custody,
                held,
                posting,
                &input.identity,
                input.expected_revision,
            )
            .map_err(|_| Unconfirmed)?;
        serialized(ReportResponseOffer {
            posting: posting.reference(held.goal),
            identity: input.identity,
            expected_revision: input.expected_revision,
            expected_sequence,
            request_id,
        })
    })
}

pub(super) fn check_response(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    selected: &dyn HeldApplicantSelection,
    request: &ReportResponseRequest,
) -> Result<String, Unavailable> {
    with_reviewed_pair(held, selected, WritingAccess::Read, |pair, custody| {
        serialized(check_report_response(
            pair.read(),
            custody,
            held,
            posting,
            request,
        ))
    })
}

pub(super) fn save_response(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &OriginalPosting,
    selected: &dyn HeldApplicantSelection,
    request: &ReportResponseRequest,
) -> Result<String, Unavailable> {
    if !begun_somewhere(request.received_on()) {
        return Err(Unavailable);
    }
    with_reviewed_pair(held, selected, WritingAccess::Write, |pair, custody| {
        // An unresolved original Save or correction cannot admit an append.
        // The exact receipt can still be checked in the original pair.
        if !response_admission_clear(held, posting, original, &pair, custody)? {
            return serialized(check_report_response(
                pair.read(),
                custody,
                held,
                posting,
                request,
            ));
        }
        let at_cut = |_| held.current_between_routes();
        let settlement =
            ReportSettlementLease::hold(held, posting, &at_cut).map_err(|_| Unconfirmed)?;
        serialized(original.changes.responses.save(
            request,
            custody,
            &settlement,
            pair.write()?,
            pair.read(),
        ))
    })
}

#[tauri::command]
pub(crate) async fn read_prior_application_report_responses(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: ReadReportResponsesInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    from_current_history(
        &window,
        &state,
        input.child,
        move |held, posting, _, selected| read_responses(held, posting, selected, &input),
    )
    .await
}

#[tauri::command]
pub(crate) async fn offer_prior_application_report_response(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: ReportResponseOfferInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    from_current_history(
        &window,
        &state,
        input.child,
        move |held, posting, original, selected| {
            offer_response(held, posting, original, selected, &input)
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn save_prior_application_report_response(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: ReportResponseSubmitInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    from_current_history(
        &window,
        &state,
        input.child,
        move |held, posting, original, selected| {
            save_response(held, posting, original, selected, &input.request)
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn check_prior_application_report_response(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: ReportResponseSubmitInput,
) -> Result<tauri::ipc::Response, Unavailable> {
    from_current_history(
        &window,
        &state,
        input.child,
        move |held, posting, _, selected| check_response(held, posting, selected, &input.request),
    )
    .await
}
