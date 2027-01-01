//! Only the exact Direct company detail can lend a local draft review.
//! No choice in this flow authorizes contact or creates a listed vacancy.
use super::commands::opaque;
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::{
        Unconfirmed,
        anchor::{
            DraftWrite, HeldWritingOwner, ReviewedPageReader, WritingAccess,
            exclusion_store::transaction as decisions, forget_watch_shortage, short_of_watches,
        },
        company_shelf::{
            CompanyReader,
            open_application::{
                Answer, Append, Check, Document, Read, Request, valid_introduction,
            },
        },
    },
    career_documents::{DocumentStore, ListedDocumentOrigin},
    employer_exclusion::native_decisions::prepared::ReviewCoverage,
    store_file::Witness,
};
use serde_json::{Value, json};
use std::{cell::Cell, sync::Mutex};
use tauri::ipc::InvokeBody;
use time::OffsetDateTime;

mod compose;
mod unwritten;
use unwritten::Attempt;
#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Intent {
    #[serde(deserialize_with = "opaque")]
    entry: Uuid,
    #[serde(deserialize_with = "opaque")]
    evidence: Uuid,
    #[serde(deserialize_with = "opaque")]
    request_id: Uuid,
    #[serde(deserialize_with = "opaque")]
    file_version_id: Uuid,
    introduction: String,
}

impl Intent {
    fn matches(&self, frozen: &Request) -> bool {
        frozen.request == self.request_id
            && frozen.document.file_version_id == self.file_version_id
            && frozen.introduction == self.introduction
    }
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Action {
    Prepare {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        evidence: Uuid,
    },
    Save(Intent),
    Check(Intent),
    History {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        evidence: Uuid,
        before: Option<u32>,
    },
}

impl Action {
    fn target(&self) -> (Uuid, Uuid) {
        match self {
            Self::Prepare { entry, evidence }
            | Self::History {
                entry, evidence, ..
            } => (*entry, *evidence),
            Self::Save(input) | Self::Check(input) => (input.entry, input.evidence),
        }
    }
}

fn decode(window: &str, body: &InvokeBody) -> Result<Action, Unavailable> {
    let InvokeBody::Json(payload) = body else {
        return Err(Unavailable);
    };
    let object = payload
        .as_object()
        .filter(|v| window == "main" && v.len() == 1)
        .and_then(|v| v.get("request"))
        .and_then(Value::as_object)
        .ok_or(Unavailable)?;
    if object.len() > 6
        || object.iter().any(|(key, value)| {
            key.len() > 20
                || match value {
                    Value::String(s) => s.len() > if key == "introduction" { 4096 } else { 36 },
                    Value::Null | Value::Number(_) => false,
                    _ => true,
                }
        })
    {
        return Err(Unavailable);
    }
    let action =
        serde_json::from_value::<Action>(Value::Object(object.clone())).map_err(|_| Unavailable)?;
    match &action {
        Action::Save(intent) | Action::Check(intent)
            if !valid_introduction(&intent.introduction) =>
        {
            Err(Unavailable)
        }
        Action::History {
            before: Some(0 | 1),
            ..
        } => Err(Unavailable),
        _ => Ok(action),
    }
}

struct Offer {
    request: Uuid,
    head: u32,
    /// Released once it has ended, so that it holds no file watches. The
    /// offer remains and its save is answered as stale.
    review: Option<Arc<SavedEmployerReview>>,
    coverage: ReviewCoverage,
    original: Witness,
    documents: Vec<Document>,
}

/// Stored on the displayed detail. Selecting another row or leaving
/// the visit drops the review and the frozen input together.
#[derive(Default)]
pub(super) struct Session(Mutex<Stage>);

impl Session {
    pub(super) fn release_ended_review(&self) {
        if let Ok(mut stage) = self.0.try_lock()
            && let Stage::Offered(offer) = &mut *stage
        {
            offer.review.take_if(|review| review.ended());
        }
    }
}

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Offered(Box<Offer>),
    Submitted(Box<Request>),
}

struct Visit<'a> {
    caller: &'a Caller,
    entry: decisions::Entry,
    company: &'a CompanyVisit,
    detail: &'a SourceDetail,
    root: &'a CompanyWritingRoot<'a>,
    owner: &'a HeldWritingOwner<'a>,
    live: &'a dyn VisitCheck,
}

fn status(name: &'static str) -> Value {
    json!({"status":name})
}

pub(super) fn saved_draft(
    company: &SavedCompany,
    record: &crate::applicant_enrollment_bootstrap::linux::company_shelf::open_application::Draft,
) -> Value {
    json!({
        "revision":record.revision,
        "savedAt":record.saved_at,
        "introduction":record.introduction,
        "document":record.document,
        "source":preview(company.label(),&record.observation),
    })
}

fn saved(revision: u32, at: i64) -> Value {
    json!({"status":"saved","revision":revision,"savedAt":at})
}

impl Visit<'_> {
    fn read(&self, query: Read<'_>) -> Result<Answer, Unavailable> {
        let reader = ReviewedPageReader::new(self.owner, self.live);
        let pending = query.read(self.root, self.entry.goal, &reader)?;
        let result = query
            .release(pending, self.root, self.entry.goal, &reader)?
            .finish()?;
        reader.check()?;
        Ok(result)
    }

    fn history(&self, before: Option<u32>) -> Result<Value, Unavailable> {
        let company = self.detail.expected.saved();
        let Answer::History(page) = self.read(Read::History {
            saved: company,
            before,
        })?
        else {
            return Err(Unavailable);
        };
        let drafts = page
            .drafts
            .into_iter()
            .map(|record| saved_draft(company, &record))
            .collect::<Vec<_>>();
        let response = json!({"status":"history","drafts":drafts,"more":page.before});
        if serde_json::to_vec(&response)
            .map_err(|_| Unavailable)?
            .len()
            > 512 * 1024
        {
            return Ok(status("limit"));
        }
        Ok(response)
    }

    fn check(&self, intent: Intent) -> Result<Value, Unavailable> {
        let state = self.detail.draft.0.try_lock().map_err(|_| Unavailable)?;
        let Stage::Submitted(frozen) = &*state else {
            return Ok(status("unconfirmed"));
        };
        if !intent.matches(frozen) {
            return Ok(status("unconfirmed"));
        }
        let expected = &self.detail.expected;
        Ok(
            match self.read(Read::Check {
                saved: expected.saved(),
                expected,
                request: frozen,
            })? {
                Answer::Check(Check::Saved(draft)) => saved(draft.revision, draft.saved_at),
                Answer::Check(Check::Absent) => status("not_saved"),
                _ => return Err(Unavailable),
            },
        )
    }

    fn perform(
        &self,
        action: Action,
        review: Option<Arc<SavedEmployerReview>>,
        attempt: &Attempt,
    ) -> Result<Value, Unavailable> {
        match action {
            Action::Prepare { .. } => self.prepare(review),
            Action::Save(intent) => self.save(intent, attempt),
            Action::Check(intent) => self.check(intent),
            Action::History { before, .. } => self.history(before),
        }
    }
}

impl CompanyRecords {
    /// The draft review of exactly this shown detail, whatever its owners say.
    fn draft_session(&self, entry: Uuid, evidence: Uuid) -> Option<&Session> {
        let SourceSelection::Ready(key, detail) = &self.source else {
            return None;
        };
        (key.entry == entry && key.evidence == evidence).then_some(&detail.draft)
    }

    /// Check and History use the original association even after a successful
    /// write retired the displayed file watch. Its owner must still be live.
    pub(super) fn current_detail_for_local_review(
        &self,
        entry: Uuid,
        evidence: Uuid,
    ) -> Result<&SourceDetail, Unavailable> {
        let SourceSelection::Ready(key, detail) = &self.source else {
            return Err(Unavailable);
        };
        let row = self.handles.get(&key.company).ok_or(Unavailable)?;
        if key.entry != entry
            || key.evidence != evidence
            || row.child != entry
            || &row.saved != detail.expected.saved()
            || !detail.witness.owners_current()
        {
            return Err(Unavailable);
        }
        Ok(detail)
    }
}

impl Entries {
    fn open_application_for(
        &self,
        caller: &Caller,
        issuer: &dyn ApplicantAuthority,
        action: Action,
        review: Option<Arc<SavedEmployerReview>>,
        attempt: &Attempt,
    ) -> Result<Value, Unavailable> {
        let (handle, evidence) = action.target();
        let access = if matches!(action, Action::Save(_)) {
            WritingAccess::Write
        } else {
            WritingAccess::Read
        };
        self.with_applicant_route_checks(
            caller,
            handle,
            issuer,
            ApplicantPurpose::OpenApplication,
            |entry, applicant, _goal, held, check, held_check, continuity| {
                if continuity.is_none() || !Self::is_direct_company_child(entry) {
                    return Err(Unavailable);
                }
                check()?;
                let root = held.company_writing_root().ok_or(Unavailable)?;
                root.check()?;
                let company = entry.company_visit.lock().map_err(|_| Unavailable)?;
                let detail = company
                    .records
                    .current_detail_for_local_review(handle, evidence)?;
                let mut answer = None;
                let mut work = Some((action, review));
                held.with_open_application_owner(access, &mut |owner| {
                    let shown = || {
                        owner.discovery_current()
                            && root.review_continuity.current()
                            && detail.witness.owners_current()
                    };
                    let live = VisitParts {
                        full: || (held_check.full)().is_ok() && shown(),
                        between_routes: || (held_check.between_routes)().is_ok() && shown(),
                    };
                    if !live.current()
                        || !owner.current()
                        || owner.original != root.original
                        || owner.receipt.applicant_id != applicant.applicant_id
                        || owner.receipt.enrollment_generation != applicant.enrollment_generation
                        || owner.receipt.selection_generation != applicant.selection_generation
                    {
                        return Err(Unavailable);
                    }
                    let (action, review) = work.take().ok_or(Unavailable)?;
                    let visit = Visit {
                        caller,
                        entry: decisions::Entry {
                            entry: handle,
                            goal: entry.goal.id,
                        },
                        company: &company,
                        detail,
                        root,
                        owner,
                        live: &live,
                    };
                    answer = Some(visit.perform(action, review, attempt)?);
                    (live.current() && owner.current())
                        .then_some(())
                        .ok_or(Unavailable)
                })?;
                check()?;
                Ok((answer.ok_or(Unavailable)?, None))
            },
        )
    }
}

#[tauri::command]
pub(crate) async fn visit_open_application<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: tauri::ipc::Request<'_>,
) -> Result<Value, FollowedCompanyShelfError> {
    use FollowedCompanyShelfError::{Busy, Unavailable as Held};
    let (caller, action) = accept_draft_command(&window, request.body())?;
    let turn = state.company_turn().await.map_err(|_| Busy)?;
    let entries = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        answer_draft_command(&window, &entries, &caller, action)
    })
    .await
    .unwrap_or(Err(Held))
}

/// Admit the caller and its one command before it waits for its turn.
pub(super) fn accept_draft_command<R: tauri::Runtime>(
    window: &WebviewWindow<R>,
    body: &InvokeBody,
) -> Result<(Caller, Action), FollowedCompanyShelfError> {
    use FollowedCompanyShelfError::{StaleParent, Unavailable as Held};
    let caller = Caller::from_window(window).map_err(|_| StaleParent)?;
    let action = decode(window.label(), body).map_err(|_| Held)?;
    Ok((caller, action))
}

/// The work of the command, which stays on one thread.
pub(super) fn answer_draft_command<R: tauri::Runtime>(
    window: &WebviewWindow<R>,
    state: &Entries,
    caller: &Caller,
    action: Action,
) -> Result<Value, FollowedCompanyShelfError> {
    use FollowedCompanyShelfError::{StaleParent, Unavailable as Held};
    let (entry, evidence) = action.target();
    forget_watch_shortage();
    let review = matches!(action, Action::Prepare { .. })
        .then(|| state.shared_review(window, entry, evidence).ok())
        .flatten();
    let issuer = applicant_issuer(window, ApplicantPurpose::OpenApplication).ok_or(StaleParent)?;
    if Caller::from_window(window).map_err(|_| StaleParent)? != *caller {
        return Err(StaleParent);
    }
    let subject = state.subject(caller, &action);
    let attempt = Attempt::default();
    let result = state.open_application_for(caller, issuer.as_ref(), action, review, &attempt);
    let result = subject.name_unwritten(&attempt, result);
    if Caller::from_window(window).map_err(|_| StaleParent)? != *caller {
        return Err(StaleParent);
    }
    let closed = state.current_company_child(caller, entry).is_err();
    // A shortage can close the visit. Saying so shows nothing private, and
    // the words which the person typed stay on the page.
    if result.as_ref().is_ok_and(unwritten::is_shortage) {
        return Ok(status(if closed {
            "watch_limit_closed"
        } else {
            "watch_limit"
        }));
    }
    if closed {
        return Err(StaleParent);
    }
    result.map_err(|_| Held)
}
