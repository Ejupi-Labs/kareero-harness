//! Direct, existing-only company comparisons. The renderer never chooses the
//! applicant, goal, association, evidence identity, timestamp or result.
use super::{commands::opaque, *};
use crate::{
    applicant_enrollment_bootstrap::linux::{
        anchor::{HeldCompanyPrioritiesOwner, PriorityWrite, ReviewedPageReader, WritingAccess},
        company_shelf::priorities::{Append, Basis, Check, Request, Snapshot},
    },
    company_priorities::Change,
};
use serde_json::{Value, json};
use std::sync::Mutex;
use tauri::ipc::InvokeBody;
use time::OffsetDateTime;

#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(
    tag = "operation",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Input {
    Read {},
    Review {
        change: Value,
    },
    Save {
        #[serde(deserialize_with = "opaque")]
        request_id: Uuid,
    },
    Check {
        #[serde(deserialize_with = "opaque")]
        request_id: Uuid,
    },
    History {
        after: Option<u32>,
    },
}

#[derive(Deserialize)]
struct Handle {
    #[serde(deserialize_with = "opaque")]
    entry: Uuid,
    #[serde(deserialize_with = "opaque")]
    evidence: Uuid,
}

pub(super) struct Action {
    handle: Handle,
    input: Input,
}

fn bounded(value: &Value, depth: usize) -> bool {
    if depth > 5 {
        return false;
    }
    match value {
        Value::Array(values) => values.len() <= 12 && values.iter().all(|v| bounded(v, depth + 1)),
        Value::Object(object) => {
            object.len() <= 9
                && object
                    .iter()
                    .all(|(key, v)| key.len() <= 20 && bounded(v, depth + 1))
        }
        Value::String(s) => s.len() <= 8192,
        Value::Number(v) => v.is_u64(),
        Value::Null => true,
        Value::Bool(_) => false,
    }
}

fn change(value: &Value) -> Result<Change, Unavailable> {
    let raw = serde_json::to_string(value).map_err(|_| Unavailable)?;
    Change::decode(&raw).map_err(|_| Unavailable)
}

fn decode(window: &str, body: &InvokeBody) -> Result<Action, Unavailable> {
    let InvokeBody::Json(payload) = body else {
        return Err(Unavailable);
    };
    let raw = payload
        .as_object()
        .filter(|root| window == "main" && root.len() == 1)
        .and_then(|root| root.get("request"))
        .filter(|value| bounded(value, 0))
        .and_then(Value::as_object)
        .filter(|object| (3..=4).contains(&object.len()))
        .ok_or(Unavailable)?;
    let handle =
        serde_json::from_value::<Handle>(Value::Object(raw.clone())).map_err(|_| Unavailable)?;
    let mut fields = raw.clone();
    fields.remove("entry");
    fields.remove("evidence");
    let input = serde_json::from_value::<Input>(Value::Object(fields)).map_err(|_| Unavailable)?;
    match &input {
        Input::Review { change: value } => {
            change(value)?;
        }
        Input::History { after }
            if !raw.contains_key("after") || after.is_some_and(|p| !(1..=512).contains(&p)) =>
        {
            return Err(Unavailable);
        }
        _ => {}
    }
    Ok(Action { handle, input })
}

fn reply(value: &impl Serialize) -> Result<Value, Unavailable> {
    let data = serde_json::to_value(value).map_err(|_| Unavailable)?;
    if serde_json::to_vec(&data).map_err(|_| Unavailable)?.len() > 48 * 1024 * 1024 {
        return Err(Unavailable);
    }
    Ok(data)
}

#[derive(Default)]
pub(super) struct Session(Mutex<Progress>);

#[derive(Default)]
struct Progress {
    shown: Option<Basis>,
    offered: Option<Request>,
    submitted: Option<Request>,
    pending: bool,
}

struct Visit<'a> {
    goal: Uuid,
    detail: &'a SourceDetail,
    root: &'a CompanyWritingRoot<'a>,
    owner: &'a HeldCompanyPrioritiesOwner<'a>,
    held: &'a dyn VisitCheck,
}

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

impl Visit<'_> {
    fn snapshot(&self, progress: &Progress) -> Result<Snapshot, Unavailable> {
        Snapshot::read(
            self.root,
            self.goal,
            &self.detail.expected,
            progress.shown.as_ref(),
            &ReviewedPageReader::of_priorities(self.owner, self.held),
        )
    }

    fn show(&self, progress: &mut Progress) -> Result<Value, Unavailable> {
        let view = self.snapshot(progress)?;
        let pending = progress
            .submitted
            .as_ref()
            .filter(|_| progress.pending)
            .map(Request::id);
        let value = reply(&view.current(now(), pending).map_err(|_| Unavailable)?)?;
        progress.shown = Some(view.basis);
        progress.offered = None;
        Ok(value)
    }

    fn check(&self, progress: &mut Progress, id: Uuid) -> Result<Value, Unavailable> {
        let Some(request) = progress.submitted.as_ref().filter(|r| r.id() == id) else {
            return Ok(json!({"kind":"unresolved"}));
        };
        let snapshot = self.snapshot(progress)?;
        let outcome = match snapshot.check(request).map_err(|_| Unavailable)? {
            Check::Saved => {
                let current = reply(&snapshot.current(now(), None).map_err(|_| Unavailable)?)?;
                progress.shown = Some(snapshot.basis);
                json!({"kind":"saved","view":current})
            }
            // A different request can occupy the next revision. Absence
            // confirms only this attempt and presents no replacement view.
            Check::Absent => json!({"kind":"absent"}),
        };
        progress.pending = false;
        progress.offered = None;
        Ok(outcome)
    }

    fn save(&self, progress: &mut Progress, id: Uuid) -> Result<Value, Unavailable> {
        if progress.pending
            || progress
                .offered
                .as_ref()
                .is_none_or(|offer| offer.id() != id)
        {
            return Ok(json!({"kind":"stale"}));
        }
        // Consume once before opening a journal. Every uncertain outcome,
        // including a lost reply after commit, checks the same immutable intent.
        progress.submitted = progress.offered.take();
        progress.pending = true;
        let result = PriorityWrite {
            root: self.root,
            expected: &self.detail.expected,
            request: progress.submitted.as_ref().ok_or(Unavailable)?,
        }
        .append(self.owner, self.held);
        match result {
            Ok(Append::Stale) => {
                progress.pending = false;
                Ok(json!({"kind":"stale"}))
            }
            Ok(Append::Saved) => self.check(progress, id),
            Err(_) => Ok(json!({"kind":"unresolved"})),
        }
    }

    fn perform(&self, input: Input) -> Result<Value, Unavailable> {
        let mut state = self
            .detail
            .priorities
            .0
            .try_lock()
            .map_err(|_| Unavailable)?;
        match input {
            Input::Read {} => self.show(&mut state),
            Input::History { after } => {
                let snapshot = self.snapshot(&state)?;
                if state.shown.as_ref() != Some(&snapshot.basis) {
                    return Err(Unavailable);
                }
                reply(&snapshot.history(after).map_err(|_| Unavailable)?)
            }
            Input::Review { change: value } => {
                if state.pending {
                    return Err(Unavailable);
                }
                state.offered = None;
                let shown = state.shown.as_ref().ok_or(Unavailable)?;
                let (request, review) = self
                    .snapshot(&state)?
                    .review(shown, change(&value)?, now())
                    .map_err(|_| Unavailable)?;
                let response = reply(&review)?;
                state.offered = Some(request);
                Ok(response)
            }
            Input::Save { request_id } => self.save(&mut state, request_id),
            Input::Check { request_id } => self.check(&mut state, request_id),
        }
    }
}

impl Entries {
    fn priorities_for(
        &self,
        caller: &Caller,
        issuer: &dyn ApplicantAuthority,
        action: Action,
    ) -> Result<Value, Unavailable> {
        let Action {
            handle: Handle {
                entry: handle,
                evidence,
            },
            input,
        } = action;
        let access = if matches!(input, Input::Save { .. }) {
            WritingAccess::Write
        } else {
            WritingAccess::Read
        };
        self.with_applicant_route_checks(
            caller,
            handle,
            issuer,
            ApplicantPurpose::CompanyPriorities,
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
                let mut once = Some(input);
                held.with_company_priorities_owner(access, &mut |owner| {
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
                        || !owner.matches(
                            root,
                            applicant.applicant_id,
                            applicant.enrollment_generation,
                            applicant.selection_generation,
                        )
                    {
                        return Err(Unavailable);
                    }
                    let visit = Visit {
                        goal: entry.goal.id,
                        detail,
                        root,
                        owner,
                        held: &live,
                    };
                    answer = Some(visit.perform(once.take().ok_or(Unavailable)?)?);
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
pub(crate) async fn visit_company_priorities<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: tauri::ipc::Request<'_>,
) -> Result<Value, FollowedCompanyShelfError> {
    use FollowedCompanyShelfError::{Busy, Unavailable as Held};
    let (caller, action) = accept_priorities_command(&window, request.body())?;
    let turn = state.company_turn().await.map_err(|_| Busy)?;
    let entries = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _turn = turn;
        answer_priorities_command(&window, &entries, &caller, action)
    })
    .await
    .unwrap_or(Err(Held))
}

/// Admit the caller and its one command before it waits for its turn.
pub(super) fn accept_priorities_command<R: tauri::Runtime>(
    window: &WebviewWindow<R>,
    body: &InvokeBody,
) -> Result<(Caller, Action), FollowedCompanyShelfError> {
    use FollowedCompanyShelfError::{StaleParent, Unavailable as Held};
    let caller = Caller::from_window(window).map_err(|_| StaleParent)?;
    let action = decode(window.label(), body).map_err(|_| Held)?;
    Ok((caller, action))
}

/// The work of the command, which stays on one thread.
pub(super) fn answer_priorities_command<R: tauri::Runtime>(
    window: &WebviewWindow<R>,
    state: &Entries,
    caller: &Caller,
    action: Action,
) -> Result<Value, FollowedCompanyShelfError> {
    use FollowedCompanyShelfError::{StaleParent, Unavailable as Held};
    let handle = action.handle.entry;
    let issuer =
        applicant_issuer(window, ApplicantPurpose::CompanyPriorities).ok_or(StaleParent)?;
    if Caller::from_window(window).map_err(|_| StaleParent)? != *caller {
        return Err(StaleParent);
    }
    let result = state.priorities_for(caller, issuer.as_ref(), action);
    if Caller::from_window(window).map_err(|_| StaleParent)? != *caller
        || state.current_company_child(caller, handle).is_err()
    {
        return Err(StaleParent);
    }
    result.map_err(|_| Held)
}
