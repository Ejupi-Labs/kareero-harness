//! A local note is independent from following, excluding and reinstating.
//! The live editor retains a selector and revisions, never the applicant's words.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::report_store::experience_store::{
    self as notes, Change, CommitOutcome, Current, Stopped,
};
use request::opaque;
use selectors::NoteRowKey;
use serde::Deserialize;
use std::{collections::VecDeque, sync::Arc, time::Duration};

const MAX_EDITORS: usize = 16;
const EDITOR_LIFETIME: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Copy, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Location {
    Company,
    History,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum NoteAction {
    OpenCompany {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        evidence: Uuid,
    },
    OpenHistory {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        note: NoteRowKey,
    },
    Save {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        editor: Uuid,
        location: Location,
        text: String,
    },
    Remove {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        editor: Uuid,
        location: Location,
    },
    Check {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        editor: Uuid,
        location: Location,
    },
    /// Complete a first save which stopped, then read the note again.
    SetUp {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        evidence: Uuid,
    },
    /// Undo a later save which stopped, then read the note again.
    FinishSave {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        evidence: Uuid,
    },
}

impl NoteAction {
    pub(super) fn entry(&self) -> Uuid {
        match self {
            Self::OpenCompany { entry, .. }
            | Self::OpenHistory { entry, .. }
            | Self::Save { entry, .. }
            | Self::Remove { entry, .. }
            | Self::Check { entry, .. }
            | Self::SetUp { entry, .. }
            | Self::FinishSave { entry, .. } => *entry,
        }
    }

    fn location(&self) -> Location {
        match self {
            Self::OpenCompany { .. } | Self::SetUp { .. } | Self::FinishSave { .. } => {
                Location::Company
            }
            Self::OpenHistory { .. } => Location::History,
            Self::Save { location, .. }
            | Self::Remove { location, .. }
            | Self::Check { location, .. } => *location,
        }
    }

    pub(super) fn purpose(&self) -> ApplicantPurpose {
        match self.location() {
            Location::Company => ApplicantPurpose::SavedEmployerDecision,
            Location::History => ApplicantPurpose::EmployerDecisionHistory,
        }
    }

    pub(super) fn access(&self) -> WritingAccess {
        match self {
            Self::Save { .. }
            | Self::Remove { .. }
            | Self::SetUp { .. }
            | Self::FinishSave { .. } => WritingAccess::Write,
            _ => WritingAccess::Read,
        }
    }

    /// The company and current source whose review this request needs.
    fn company_source(&self) -> Option<(Uuid, Uuid)> {
        match self {
            Self::OpenCompany { entry, evidence }
            | Self::SetUp { entry, evidence }
            | Self::FinishSave { entry, evidence } => Some((*entry, *evidence)),
            _ => None,
        }
    }
}

enum Target {
    /// Editors and the open application of the same shown detail share one
    /// review and its file watchers.
    Company(Arc<SavedEmployerReview>),
    History(NoteRowKey),
    /// Its time ran out. It holds nothing and only waits to be answered.
    Ended(Location),
}

impl Target {
    fn location(&self) -> Location {
        match self {
            Self::Company(_) => Location::Company,
            Self::History(_) => Location::History,
            Self::Ended(location) => *location,
        }
    }
}

struct Pending {
    editor: Uuid,
    intended: Uuid,
    removed: bool,
}

struct Editing {
    key: Uuid,
    revision: Option<Uuid>,
    populated: bool,
    previous: Option<Pending>,
}

struct Editor {
    target: Target,
    expires: Instant,
    editing: Editing,
}

#[derive(Default)]
pub(super) struct Editors(VecDeque<Editor>);

impl Editors {
    /// A change whose editor ran out of time is refused while its key is still
    /// unused, so it is known that nothing was written. The editor is dropped
    /// with that answer.
    fn answer_lapsed(&mut self, action: &NoteAction, now: Instant) -> bool {
        let (NoteAction::Save { editor, .. } | NoteAction::Remove { editor, .. }) = action else {
            return false;
        };
        let lapsed = self.0.iter().position(|held| {
            held.expires <= now
                && held.editing.key == *editor
                && held.target.location() == action.location()
        });
        lapsed.and_then(|at| self.0.remove(at)).is_some()
    }

    /// Release what an editor whose time ran out holds, and keep its key.
    fn end_lapsed(&mut self, now: Instant) {
        for held in self.0.iter_mut().filter(|held| held.expires <= now) {
            held.target = Target::Ended(held.target.location());
        }
    }

    /// Release what can no longer be used: ended editors keep only their key,
    /// and editors whose company is no longer shown are dropped.
    pub(super) fn release(&mut self, shown: impl Fn(&SavedEmployerReview) -> bool) {
        self.end_lapsed(Instant::now());
        self.0.retain(|held| match &held.target {
            Target::Company(review) => shown(review),
            Target::History(_) | Target::Ended(_) => true,
        });
    }

    #[cfg(test)]
    pub(super) fn lapse(&mut self) {
        let now = Instant::now();
        self.0.iter_mut().for_each(|held| held.expires = now);
    }
}

fn ready(editor: Uuid, current: Current) -> Value {
    json!({"status":"ready","editor":editor,"text":current.text})
}

enum Opened {
    Note(Current),
    Stopped(Stopped),
}

/// A state in which no note can be read, without an editor.
fn stopped(state: Stopped) -> Value {
    json!({"status": match state {
        Stopped::SetUpAgain => "set-up-again",
        Stopped::FinishSave => "finish-save",
        Stopped::NoStorage => "no-storage",
        Stopped::CannotUse => "cannot-use",
    }})
}

/// The time at which an editor in use is compared with its end.
fn editor_time() -> Instant {
    let now = Instant::now();
    #[cfg(test)]
    let now = now + test_clock::ahead();
    now
}

/// Lets a test reach the end of an editor while one answer is given.
#[cfg(test)]
pub(crate) mod test_clock {
    use std::{cell::Cell, time::Duration};

    thread_local! {
        static AHEAD: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    }

    pub(super) fn ahead() -> Duration {
        AHEAD.with(Cell::get)
    }

    pub(crate) fn run_ahead(by: Duration) {
        AHEAD.with(|ahead| ahead.set(by));
    }
}

pub(super) struct NoteVisit<'a> {
    pub owner: &'a HeldWritingOwner<'a>,
    pub entry: store::Entry,
    pub live: &'a dyn VisitCheck,
    pub views: &'a DecisionViews,
    pub selected: Option<Selection<'a>>,
}

impl NoteVisit<'_> {
    /// A closed decision can identify the original company for private history.
    /// Its old evidence grants neither reinstatement nor a new public action.
    fn historical_employer(&self, key: NoteRowKey) -> Result<Uuid, Unavailable> {
        let account =
            store::selected_account(self.owner, self.entry, self.live).map_err(|_| Unavailable)?;
        let row = self
            .views
            .0
            .try_borrow()
            .map_err(|_| Unavailable)?
            .note_row(account, key, Instant::now())?;
        let original = row.decision.original_request();
        let facts = prepared::inspect_original(original, account).map_err(|_| Unavailable)?;
        let CheckOutcome::Recorded {
            receipt, employer, ..
        } = store::check(self.owner, self.entry, self.live, original).map_err(|_| Unavailable)?
        else {
            return Err(Unavailable);
        };
        let observed = &receipt.decision;
        if facts.closing
            || receipt.outcome != decisions::ReceiptOutcome::Excluded
            || employer != row.employer
            || observed.original_request() != original
            || observed.cue != row.decision.cue
            || observed.excluded_at != row.decision.excluded_at
            || observed.scope != row.decision.scope
            || observed.closure_request() != row.decision.closure_request()
        {
            return Err(Unavailable);
        }
        Ok(facts.company)
    }

    fn admitted<T>(
        &self,
        target: &Target,
        expires: Instant,
        run: impl FnOnce(Uuid, &dyn VisitCheck) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        let live = VisitParts {
            full: || editor_time() < expires && self.live.current(),
            between_routes: || editor_time() < expires && self.live.current_between_routes(),
        };
        if !live.current() {
            return Err(Unavailable);
        }
        let result = match target {
            Target::Company(review) => self
                .selected
                .as_ref()
                .ok_or(Unavailable)?
                .verify(review, |current| {
                    run(review.evidence().company, &BothVisits(&live, current))
                })?,
            Target::History(key) => run(self.historical_employer(*key)?, &live)?,
            Target::Ended(_) => return Err(Unavailable),
        };
        live.current().then_some(result).ok_or(Unavailable)
    }

    /// The current note, or why a company note cannot be read. History keeps
    /// its one unavailable answer.
    fn read(
        &self,
        target: &Target,
        company: Uuid,
        live: &dyn VisitCheck,
    ) -> Result<Opened, Unavailable> {
        match notes::read(self.owner, company, live) {
            Ok(current) => Ok(Opened::Note(current)),
            Err(_) if target.location() == Location::Company => notes::stopped(self.owner)
                .ok()
                .flatten()
                .map(Opened::Stopped)
                .ok_or(Unavailable),
            Err(_) => Err(Unavailable),
        }
    }

    /// One deliberate action on a stopped save, then the note as it now reads.
    /// An action which did not finish leaves its state to be read and shown.
    fn repair(
        &self,
        editors: &mut VecDeque<Editor>,
        target: Target,
        finishing: bool,
    ) -> Result<Value, Unavailable> {
        let expires = Instant::now() + EDITOR_LIFETIME;
        self.admitted(&target, expires, |_, live| {
            let done = if finishing {
                notes::finish_save(self.owner, live)
            } else {
                notes::set_up_again(self.owner, live)
            };
            drop(done);
            Ok(())
        })?;
        self.open(editors, target)
    }

    fn open(&self, editors: &mut VecDeque<Editor>, target: Target) -> Result<Value, Unavailable> {
        let expires = Instant::now() + EDITOR_LIFETIME;
        let current = match self.admitted(&target, expires, |company, live| {
            self.read(&target, company, live)
        })? {
            Opened::Note(current) => current,
            Opened::Stopped(state) => return Ok(stopped(state)),
        };
        let key = Uuid::new_v4();
        if editors.len() == MAX_EDITORS {
            editors.pop_front();
        }
        editors.push_back(Editor {
            target,
            expires,
            editing: Editing {
                key,
                revision: current.revision,
                populated: current.text.is_some(),
                previous: None,
            },
        });
        Ok(ready(key, current))
    }

    pub(super) fn perform(
        &self,
        action: NoteAction,
        review: Option<Arc<SavedEmployerReview>>,
    ) -> Result<Value, Unavailable> {
        let mut state = self.views.1.try_borrow_mut().map_err(|_| Unavailable)?;
        let now = Instant::now();
        let lapsed = state.answer_lapsed(&action, now);
        state.end_lapsed(now);
        if lapsed {
            return Ok(json!({"status":"expired"}));
        }
        let editors = &mut state.0;
        let location = action.location();
        let key = match action {
            NoteAction::OpenCompany { .. } => {
                return self.open(editors, Target::Company(review.ok_or(Unavailable)?));
            }
            NoteAction::OpenHistory { note, .. } => {
                return self.open(editors, Target::History(note));
            }
            NoteAction::SetUp { .. } => {
                let review = Target::Company(review.ok_or(Unavailable)?);
                return self.repair(editors, review, false);
            }
            NoteAction::FinishSave { .. } => {
                let review = Target::Company(review.ok_or(Unavailable)?);
                return self.repair(editors, review, true);
            }
            NoteAction::Save { editor, .. }
            | NoteAction::Remove { editor, .. }
            | NoteAction::Check { editor, .. } => editor,
        };
        let removing = matches!(action, NoteAction::Remove { .. });
        let checking = matches!(action, NoteAction::Check { .. });
        let editor = editors
            .iter_mut()
            .find(|editor| {
                let state = &editor.editing;
                editor.target.location() == location
                    && if checking {
                        state
                            .previous
                            .as_ref()
                            .is_some_and(|pending| pending.editor == key)
                    } else {
                        state.key == key
                    }
            })
            .ok_or(Unavailable)?;
        let editing = &mut editor.editing;
        self.admitted(&editor.target, editor.expires, |company, live| {
            let change = match action {
                NoteAction::Check { .. } => {
                    let intended = editing.previous.as_ref().ok_or(Unavailable)?;
                    let current = match self.read(&editor.target, company, live)? {
                        Opened::Note(current) => current,
                        Opened::Stopped(state) => return Ok(stopped(state)),
                    };
                    if current.revision != Some(intended.intended)
                        || current.text.is_none() != intended.removed
                    {
                        return Ok(json!({"status":"conflict"}));
                    }
                    editing.revision = current.revision;
                    editing.populated = current.text.is_some();
                    return Ok(ready(editing.key, current));
                }
                NoteAction::Save { text, .. } => {
                    let Ok(change) = Change::save(editing.revision, text) else {
                        return Ok(json!({"status":"invalid"}));
                    };
                    change
                }
                NoteAction::Remove { .. } if editing.populated => {
                    Change::remove(editing.revision.ok_or(Unavailable)?)
                }
                _ => return Err(Unavailable),
            };
            // Consume only this editor before entering the writer. A lost
            // response can recover its intended revision with a passive read.
            editing.previous = Some(Pending {
                editor: key,
                intended: change.revision(),
                removed: removing,
            });
            editing.key = Uuid::new_v4();
            match notes::commit(self.owner, company, live, &change) {
                Ok(CommitOutcome::Recorded(current)) if change.confirms(&current) => {
                    editing.revision = current.revision;
                    editing.populated = current.text.is_some();
                    Ok(json!({"status":"recorded","editor":editing.key}))
                }
                Ok(CommitOutcome::Conflict) => Ok(json!({"status":"conflict"})),
                _ => Ok(json!({"status":"not-confirmed"})),
            }
        })
    }
}

/// Ordinary Direct can use only the verified company currently in view.
/// No historical selector or mutation reaches an issuer through this command.
#[tauri::command]
pub(crate) async fn visit_company_note<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: tauri::ipc::Request<'_>,
) -> Result<Value, FollowedCompanyShelfError> {
    use FollowedCompanyShelfError::{StaleParent, Unavailable as Held};
    let caller = Caller::from_window(&window).map_err(|_| StaleParent)?;
    let action: NoteAction =
        company_shelf::company_envelope(window.label(), request.body()).map_err(|_| Held)?;
    if action.location() != Location::Company {
        return Err(Held);
    }
    let entry = action.entry();
    // Keep storage and the visit's lock sequence on one worker. Recheck the
    // caller before preparing any source after waiting for a worker slot.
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
        visit_note(&worker_window, &entries, &worker_caller, action)
    })
    .await
    .unwrap_or(Err(Unavailable));
    // Retire text on a lost parent even if the operation completed. A live
    // child can still check an uncertain result without repeating its write.
    if Caller::from_window(&window).map_err(|_| StaleParent)? != caller
        || state.current_company_child(&caller, entry).is_err()
    {
        return Err(StaleParent);
    }
    result.map_err(|_| Held)
}

/// Only the controlled integration host registers both company and history actions.
#[cfg(test)]
#[tauri::command]
pub(crate) fn visit_private_experience<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: tauri::ipc::Request<'_>,
) -> Result<Value, Unavailable> {
    let caller = Caller::from_window(&window)?;
    let action: NoteAction =
        company_shelf::company_envelope(window.label(), request.body()).map_err(|_| Unavailable)?;
    visit_note(&window, &state, &caller, action)
}

fn visit_note<R: tauri::Runtime>(
    window: &WebviewWindow<R>,
    state: &Entries,
    caller: &Caller,
    action: NoteAction,
) -> Result<Value, Unavailable> {
    let review = action
        .company_source()
        .map(|(entry, evidence)| state.shared_review(window, entry, evidence))
        .transpose()?;
    if caller != &Caller::from_window(window)? {
        return Err(Unavailable);
    }
    let issuer = applicant_issuer(window, action.purpose()).ok_or(Unavailable)?;
    state.visit_employer(
        caller,
        issuer.as_ref(),
        VisitAction::Note(action, review),
        None,
    )
}
