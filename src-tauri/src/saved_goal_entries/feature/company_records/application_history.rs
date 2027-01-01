//! A person's account of an application made elsewhere belongs to one
//! retained introduction. This command has no delivery or Agent capability.
use super::{commands::opaque, *};
use crate::applicant_enrollment_bootstrap::linux::{
    anchor::{ApplicationHistoryWrite, HeldWritingOwner, ReviewedPageReader, WritingAccess},
    company_shelf::{
        CompanyReader,
        application_history::{
            Answer, Append, Check, Event, EventKind, History, Read, Request, valid_history_date,
        },
    },
};
use serde_json::{Value, json};
use std::sync::Mutex;
use tauri::ipc::InvokeBody;
use time::OffsetDateTime;

#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Intent {
    #[serde(deserialize_with = "opaque")]
    entry: Uuid,
    #[serde(deserialize_with = "opaque")]
    evidence: Uuid,
    #[serde(deserialize_with = "opaque")]
    request_id: Uuid,
    kind: EventKind,
    report: u32,
    date: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Read {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        evidence: Uuid,
        draft: Value,
    },
    Save(Intent),
    Check(Intent),
}

impl Action {
    fn target(&self) -> (Uuid, Uuid) {
        match self {
            Self::Read {
                entry, evidence, ..
            } => (*entry, *evidence),
            Self::Save(input) | Self::Check(input) => (input.entry, input.evidence),
        }
    }
}

fn bounded(value: &Value, depth: usize, left: &mut usize) -> bool {
    if depth > 7 || *left == 0 {
        return false;
    }
    *left -= 1;
    match value {
        Value::Object(map) => {
            map.len() <= 40
                && map
                    .iter()
                    .all(|(k, v)| k.len() <= 64 && bounded(v, depth + 1, left))
        }
        Value::Array(values) => {
            values.len() <= 32 && values.iter().all(|v| bounded(v, depth + 1, left))
        }
        Value::String(s) => s.len() <= 16384,
        Value::Number(n) => n.is_u64(),
        Value::Bool(_) | Value::Null => true,
    }
}

fn decode(window: &str, body: &InvokeBody) -> Result<Action, Unavailable> {
    let InvokeBody::Json(payload) = body else {
        return Err(Unavailable);
    };
    let raw = payload
        .as_object()
        .filter(|v| window == "main" && v.len() == 1)
        .and_then(|v| v.get("request"))
        .and_then(Value::as_object)
        .ok_or(Unavailable)?;
    let input = &payload["request"];
    let mut budget = 192;
    if !bounded(input, 0, &mut budget)
        || serde_json::to_vec(input).map_err(|_| Unavailable)?.len() > 512 * 1024
    {
        return Err(Unavailable);
    }
    let action = serde_json::from_value::<Action>(input.clone()).map_err(|_| Unavailable)?;
    match &action {
        Action::Read { draft, .. } => {
            let Some(object) = draft.as_object() else {
                return Err(Unavailable);
            };
            if object.len()!=5
                || !matches!(draft["revision"].as_u64(),Some(1..=512))
                || !draft["savedAt"].is_u64()
                || !draft["document"].is_object()
                || !draft["source"].is_object()
                || !draft["introduction"].as_str().is_some_and(crate::applicant_enrollment_bootstrap::linux::company_shelf::open_application::valid_introduction)
            { return Err(Unavailable); }
        }
        Action::Save(intent) | Action::Check(intent) => {
            if !raw.contains_key("date")
                || !(1..=64).contains(&intent.report)
                || intent.date.as_deref().is_some_and(|date| {
                    intent.kind == EventKind::Withdrawn || !valid_history_date(date)
                })
            {
                return Err(Unavailable);
            }
        }
    }
    Ok(action)
}

#[derive(Default)]
pub(super) struct Session(Mutex<Stage>);

#[derive(Default)]
struct Stage {
    offered: Option<Offer>,
    submitted: Option<Submission>,
}

struct Offer {
    request_id: Uuid,
    original: Box<History>,
}

struct Submission {
    report: u32,
    request: Box<Request>,
    unresolved: bool,
}

fn status(name: &'static str) -> Value {
    json!({"status":name})
}

fn event_value(event: &Event) -> Value {
    json!({"position":event.position,"report":event.report,"kind":event.kind,
        "date":event.date,"recordedAt":event.recorded_at})
}

fn saved(event: &Event) -> Value {
    json!({"status":"saved","requestId":event.request,"event":event_value(event)})
}

struct Visit<'a> {
    detail: &'a SourceDetail,
    goal: Uuid,
    root: &'a CompanyWritingRoot<'a>,
    owner: &'a HeldWritingOwner<'a>,
    live: &'a dyn VisitCheck,
}

impl Visit<'_> {
    fn read(&self, query: Read<'_>) -> Result<Answer, Unavailable> {
        let reader = ReviewedPageReader::new(self.owner, self.live);
        reader.check()?;
        let pending = query.read(self.root, self.goal, &reader)?;
        let result = query
            .release(pending, self.root, self.goal, &reader)?
            .finish()?;
        reader.check()?;
        Ok(result)
    }

    fn history(&self, draft: Value, stage: &mut Stage) -> Result<Value, Unavailable> {
        // A late or invalid read must never consume the pending Check.
        stage.offered = None;
        let expected = &self.detail.expected;
        let revision = draft["revision"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or(Unavailable)?;
        let Answer::History(history) = self.read(Read::History { expected, revision })? else {
            return Err(Unavailable);
        };
        // Resolve the original from storage first. A stale copy of any saved
        // word, source detail or CV fails even when the revision still exists.
        if draft != super::open_application::saved_draft(expected.saved(), &history.draft) {
            return Err(Unavailable);
        }
        let request_id = Uuid::new_v4();
        let events = history.events.iter().map(event_value).collect::<Vec<_>>();
        let output = json!({"status":"history","requestId":request_id,"events":events});
        stage.offered = Some(Offer {
            request_id,
            original: Box::new(history),
        });
        Ok(output)
    }

    fn check(&self, input: Intent, stage: &mut Stage) -> Result<Value, Unavailable> {
        let Some(Submission {
            report,
            request,
            unresolved,
        }) = &mut stage.submitted
        else {
            return Ok(status("unconfirmed"));
        };
        if *report != input.report
            || input.request_id != request.request
            || input.kind != request.kind
            || input.date != request.date
        {
            return Ok(status("unconfirmed"));
        }
        let result = match self.read(Read::Check {
            expected: &self.detail.expected,
            request,
        })? {
            Answer::Check(Check::Saved(event)) => saved(&event),
            Answer::Check(Check::Absent) => status("not_saved"),
            _ => return Err(Unavailable),
        };
        *unresolved = false;
        Ok(result)
    }

    fn save(&self, input: Intent, stage: &mut Stage) -> Result<Value, Unavailable> {
        if stage
            .submitted
            .as_ref()
            .is_some_and(|prior| prior.unresolved)
        {
            return Ok(status("stale"));
        }
        let Some(Offer {
            request_id,
            original,
        }) = &stage.offered
        else {
            return Ok(status("unconfirmed"));
        };
        if *request_id != input.request_id {
            return Ok(status("unconfirmed"));
        }
        let now = OffsetDateTime::now_utc();
        let latest = now.date().next_day().ok_or(Unavailable)?.to_string();
        if input.date.as_ref().is_some_and(|date| date > &latest) {
            return Err(Unavailable);
        }
        let report = if input.kind == EventKind::Applied {
            if input.report as usize != original.events.len() + 1 {
                return Err(Unavailable);
            }
            None
        } else {
            let last = original.events.last().ok_or(Unavailable)?;
            if input.report != last.report || last.kind == EventKind::Withdrawn {
                return Err(Unavailable);
            }
            Some(input.report)
        };
        let Some(Offer { original, .. }) = stage.offered.take() else {
            return Err(Unavailable);
        };
        let request = Box::new(Request {
            request: input.request_id,
            draft: original.draft,
            expected_head: original.head,
            report,
            kind: input.kind,
            date: input.date,
        });
        // Retain the exact request even if the worker loses the write reply.
        let submitted = stage.submitted.insert(Submission {
            report: input.report,
            request,
            unresolved: true,
        });
        let outcome = ApplicationHistoryWrite {
            root: self.root,
            expected: &self.detail.expected,
            goal: self.goal,
            request: &submitted.request,
            recorded_at: now.unix_timestamp(),
            latest_date: &latest,
        }
        .append(self.owner, self.live);
        submitted.unresolved = outcome.is_err();
        Ok(match outcome {
            Ok(Append::Saved(event)) => saved(&event),
            Ok(Append::Stale) => status("stale"),
            Ok(Append::Limit) => status("limit"),
            Err(_) => status("unconfirmed"),
        })
    }

    fn perform(&self, action: Action) -> Result<Value, Unavailable> {
        let mut stage = self
            .detail
            .personal_history
            .0
            .try_lock()
            .map_err(|_| Unavailable)?;
        match action {
            Action::Read { draft, .. } => self.history(draft, &mut stage),
            Action::Save(input) => self.save(input, &mut stage),
            Action::Check(input) => self.check(input, &mut stage),
        }
    }
}

impl Entries {
    fn personal_application_for(
        &self,
        caller: &Caller,
        issuer: &dyn ApplicantAuthority,
        action: Action,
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
                let mut work = Some(action);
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
                    let action = work.take().ok_or(Unavailable)?;
                    let visit = Visit {
                        detail,
                        goal: entry.goal.id,
                        root,
                        owner,
                        live: &live,
                    };
                    answer = Some(visit.perform(action)?);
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
pub(crate) async fn visit_my_application_history<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: tauri::ipc::Request<'_>,
) -> Result<Value, FollowedCompanyShelfError> {
    use FollowedCompanyShelfError::{StaleParent, Unavailable as Held};
    let caller = Caller::from_window(&window).map_err(|_| StaleParent)?;
    let action = decode(window.label(), request.body()).map_err(|_| Held)?;
    let (entry, _) = action.target();
    let turn = state
        .company_turn()
        .await
        .map_err(|_| FollowedCompanyShelfError::Busy)?;
    let entries = Arc::clone(&state);
    let worker_window = window.clone();
    let worker_caller = caller.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        if Caller::from_window(&worker_window)? != worker_caller {
            return Err(Unavailable);
        }
        let issuer = applicant_issuer(&worker_window, ApplicantPurpose::OpenApplication)
            .ok_or(Unavailable)?;
        if Caller::from_window(&worker_window)? != worker_caller {
            return Err(Unavailable);
        }
        entries.personal_application_for(&worker_caller, issuer.as_ref(), action)
    })
    .await
    .unwrap_or(Err(Unavailable));
    if Caller::from_window(&window).map_err(|_| StaleParent)? != caller
        || state.current_company_child(&caller, entry).is_err()
    {
        return Err(StaleParent);
    }
    result.map_err(|_| Held)
}
