//! Direct employer choices stay bound to the selected applicant, goal and visit.
//! The controlled command is registered only by its explicit integration host.
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::{
        Unconfirmed,
        anchor::{HeldWritingOwner, WritingAccess, exclusion_store::transaction as store},
        company_shelf::with_verified_employer,
    },
    employer_exclusion::native_decisions::{
        self as decisions, Account, DecisionScopeChoice, FrozenRequest, prepared,
    },
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{cell::RefCell, time::Instant};
use store::{CheckOutcome, EmployerLabel};
use time::OffsetDateTime;
#[cfg(feature = "protected-employer-discovery")]
mod earlier_application;
pub(super) mod experience;
mod history;
mod request;
mod selectors;
use request::Action;
use selectors::{OwnerLabel, Views};

#[derive(Default)]
pub(super) struct DecisionViews(RefCell<Views>, RefCell<experience::Editors>);

impl DecisionViews {
    pub(super) fn release_note_editors(&self, shown: impl Fn(&SavedEmployerReview) -> bool) {
        self.1.borrow_mut().release(shown);
    }

    /// The review which the open company note editors already hold.
    pub(super) fn note_review(&self) -> Option<Arc<SavedEmployerReview>> {
        self.1.borrow().company_review()
    }

    /// Let every open note editor reach the end of its time.
    #[cfg(test)]
    pub(super) fn lapse_note_editors(&self) {
        self.1.borrow_mut().lapse();
    }
}

enum VisitAction {
    Decision(Action),
    Note(experience::NoteAction, Option<Arc<SavedEmployerReview>>),
}

struct Session<'a> {
    owner: &'a HeldWritingOwner<'a>,
    entry: store::Entry,
    account: Account,
    goal: &'a str,
    live: &'a dyn VisitCheck,
    state: &'a DecisionViews,
}

struct Selection<'a> {
    caller: &'a Caller,
    entry: store::Entry,
    root: &'a CompanyWritingRoot<'a>,
    visit: &'a CompanyVisit,
    check: HeldChecks<'a>,
}

impl Selection<'_> {
    fn verify<T>(
        &self,
        review: &SavedEmployerReview,
        visit: impl FnOnce(&dyn VisitCheck) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        let shown = || {
            self.root.check().is_ok()
                && review
                    .require_live(self.visit, self.caller, self.entry.entry, self.entry.goal)
                    .is_ok()
        };
        let current = VisitParts {
            full: || (self.check.full)().is_ok() && shown(),
            between_routes: || (self.check.between_routes)().is_ok() && shown(),
        };
        with_verified_employer(
            self.root,
            &current,
            &|| current.current().then_some(()).ok_or(Unavailable),
            |rows, ready| {
                self.visit.require_saved_employer_at_admission(
                    review,
                    self.caller,
                    self.entry.entry,
                    self.entry.goal,
                    rows,
                    ready,
                )
            },
            visit,
        )
    }
}

fn display(value: impl Serialize) -> Result<Value, Unavailable> {
    serde_json::to_value(value).map_err(|_| Unavailable)
}

fn submission_reply(
    outcome: Result<CheckOutcome, Unconfirmed>,
    live: &dyn VisitCheck,
    refuse: Option<impl FnOnce() -> bool>,
) -> Result<Value, Unavailable> {
    let reply = match outcome {
        Ok(outcome) => selectors::project_outcome(outcome),
        Err(_) if refuse.is_some_and(|retire| live.current() && retire()) => {
            selectors::Outcome::Refused
        }
        Err(_) => selectors::project_outcome(CheckOutcome::Unconfirmed),
    };
    if !live.current() {
        return Err(Unavailable);
    }
    display(reply)
}

fn employer(review: &SavedEmployerReview) -> EmployerLabel {
    EmployerLabel {
        company_name: review.evidence().name.clone(),
        domain: review.official_domain().to_owned(),
    }
}

impl Session<'_> {
    fn with_views<T>(
        &self,
        use_views: impl FnOnce(&mut Views) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        let mut views = self.state.0.try_borrow_mut().map_err(|_| Unavailable)?;
        use_views(&mut views)
    }

    fn labels(&self) -> Result<OwnerLabel, Unavailable> {
        let (account, applicant) = self.owner.review_labels()?;
        Ok(OwnerLabel {
            account: account.to_owned(),
            applicant: applicant.to_owned(),
            goal: self.goal.to_owned(),
        })
    }

    fn present(
        &self,
        review: SavedEmployerReview,
        selection: &Selection<'_>,
        identify: bool,
    ) -> Result<Value, Unavailable> {
        let label = employer(&review);
        let coverage = selection.verify(&review, |current| {
            let live = BothVisits(self.live, current);
            if !live.current() {
                return Err(Unavailable);
            }
            if identify {
                return Ok(None);
            }
            let coverage = store::opening_coverage(self.owner, self.entry, &live, |account| {
                self.evidence(&review, account)
            })
            .map_err(|_| Unavailable)?;
            live.current().then_some(Some(coverage)).ok_or(Unavailable)
        })?;
        let Some(coverage) = coverage else {
            let verified = selectors::Employer::from_label(&label, &review.evidence().cue);
            return Ok(json!({"status":"verified","employer":verified}));
        };
        let owner = self.labels()?;
        self.with_views(|views| {
            display(views.issue_exclusion(
                self.account,
                owner,
                label,
                review,
                coverage,
                Instant::now(),
            )?)
        })
    }

    fn evidence(
        &self,
        review: &SavedEmployerReview,
        account: &Account,
    ) -> Option<decisions::VerifiedEmployerEvidence> {
        let facts = review.evidence();
        if facts.goal != self.entry.goal || !same_owner(account, &self.account) {
            return None;
        }
        Some(decisions::VerifiedEmployerEvidence {
            account: *account,
            company: facts.company,
            association: facts.association,
            observation: facts.observation,
            observed_at: OffsetDateTime::from_unix_timestamp(facts.observed_at).ok()?,
            cue: facts.cue.clone(),
        })
    }

    fn freeze_opening(
        &self,
        review: &SavedEmployerReview,
        scope: DecisionScopeChoice,
    ) -> Result<FrozenRequest, Unavailable> {
        store::with_account(self.owner, self.entry, self.live, |held| {
            prepared::freeze_exclusion(held, |account| self.evidence(review, account), scope)
                .map_err(|_| Unconfirmed)
        })
        .map_err(|_| Unavailable)
    }

    fn confirm_opening(
        &self,
        selection: &Selection<'_>,
        key: selectors::ExclusionReviewKey,
        scope: DecisionScopeChoice,
    ) -> Result<Value, Unavailable> {
        // Freeze inside an independently held selection. Reopen and recheck the
        // original files after taking the one-shot claim, before admitting any effect.
        let (request, claim) = self.with_views(|views| {
            let review = views.exclusion(self.account, key, scope, Instant::now())?;
            let request = selection.verify(review, |current| {
                if !current.current() {
                    return Err(Unavailable);
                }
                self.freeze_opening(review, scope)
            })?;
            let claim =
                views.claim_exclusion(self.account, key, scope, &request, Instant::now())?;
            Ok((request, claim))
        })?;
        if employer(&claim.review) != claim.confirmation.employer {
            return Err(Unavailable);
        }
        selection.verify(&claim.review, |current| {
            self.submit(
                &request,
                &claim.confirmation,
                store::ReviewedAction::Exclusion(&claim.coverage),
                current,
            )
        })
    }

    fn submit(
        &self,
        request: &FrozenRequest,
        confirmation: &selectors::Confirmation,
        policy: store::ReviewedAction<'_>,
        source: &dyn VisitCheck,
    ) -> Result<Value, Unavailable> {
        let live = BothVisits(self.live, source);
        let outcome = store::submit(
            self.owner,
            self.entry,
            &live,
            store::DeliberateDecision {
                request,
                policy,
                employer: confirmation.employer.clone(),
                review: &|bytes| confirmation.current(bytes, Instant::now()),
                retain: &|bytes| {
                    live.current()
                        && self
                            .with_views(|views| {
                                Ok(views.retain_original(
                                    self.account,
                                    confirmation,
                                    bytes,
                                    Instant::now(),
                                ))
                            })
                            .unwrap_or(false)
                },
            },
            OffsetDateTime::now_utc,
        );
        let retire = |review| {
            self.with_views(|views| {
                Ok(views.refuse_unretained_exclusion(
                    self.account,
                    review,
                    confirmation,
                    request.as_bytes(),
                    Instant::now(),
                ))
            })
            .unwrap_or(false)
        };
        let refusal = matches!(policy, store::ReviewedAction::Exclusion(_))
            .then(|| confirmation.exclusion_review())
            .flatten()
            .map(|review| move || retire(review));
        submission_reply(outcome, &live, refusal)
    }
}

fn same_owner(account: &Account, selected: &Account) -> bool {
    *account
        == Account {
            availability: account.availability,
            ..*selected
        }
}

impl Session<'_> {
    fn perform(
        &self,
        action: Action,
        company: Option<Selection<'_>>,
        prepared: Option<SavedEmployerReview>,
    ) -> Result<Value, Unavailable> {
        match action {
            Action::Identify { .. } | Action::ReviewExclusion { .. } => self.present(
                prepared.ok_or(Unavailable)?,
                &company.ok_or(Unavailable)?,
                matches!(action, Action::Identify { .. }),
            ),
            Action::ConfirmExclusion { review, scope, .. } => {
                self.confirm_opening(&company.ok_or(Unavailable)?, review, scope.into())
            }
            // The ordinary exclusion owner cannot lend the original mail or publisher.
            #[cfg(feature = "protected-employer-discovery")]
            Action::EarlierApplication { .. } => Err(Unavailable),
            Action::Check { original, .. } => self.check(original),
            Action::Shelf { after, .. } => self.shelf(after),
            Action::ReviewReinstatement { decision, .. } => self.reinstate(decision),
            Action::ConfirmReinstatement { review, .. } => self.close(review),
            Action::LeaveExclusion { review, .. } => {
                self.with_views(|views| {
                    views.retire_exclusion(self.account, review, Instant::now())
                })?;
                Ok(Value::Null)
            }
            Action::LeaveReinstatement { review, .. } => {
                self.with_views(|views| {
                    views.retire_reinstatement(self.account, review, Instant::now())
                })?;
                Ok(Value::Null)
            }
        }
    }
}

impl Entries {
    fn visit_employer(
        &self,
        caller: &Caller,
        issuer: &dyn ApplicantAuthority,
        action: VisitAction,
        prepared: Option<SavedEmployerReview>,
    ) -> Result<Value, Unavailable> {
        let (purpose, handle, access, needs_company) = match &action {
            VisitAction::Decision(value) => (
                value.purpose(),
                value.entry(),
                value.access(),
                value.on_company(),
            ),
            VisitAction::Note(value, _) => (
                value.purpose(),
                value.entry(),
                value.access(),
                value.purpose() == ApplicantPurpose::SavedEmployerDecision,
            ),
        };
        self.with_applicant_route_checks(
            caller,
            handle,
            issuer,
            purpose,
            |entry, applicant, goal, held, check, held_check, continuity| {
                let on_company = Self::is_direct_company_child(entry);
                let correct_route = if matches!(action, VisitAction::Decision(Action::Check { .. }))
                {
                    on_company || matches!(entry.route, Route::Direct)
                } else if needs_company {
                    on_company
                } else {
                    matches!(entry.route, Route::Direct)
                };
                if continuity.is_none() || !correct_route {
                    return Err(Unavailable);
                }
                check()?;
                let visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
                let id = store::Entry {
                    entry: handle,
                    goal: entry.goal.id,
                };
                #[cfg(feature = "protected-employer-discovery")]
                if let VisitAction::Decision(Action::EarlierApplication { history, .. }) = &action {
                    let original = HeldSavedGoal {
                        window_instance: entry.window_instance,
                        child_generation: handle,
                        parent_generation: handle,
                        profile: &caller.profile,
                        original_profile: held.original_profile(),
                        checks: held_check,
                        goal,
                        applicant,
                        assessment_history_allowed: false,
                        assessment_facts_allowed: false,
                        assessment_directory: None,
                        discovery_selection: None,
                        application_selection: None,
                        publication_selection: None,
                        continuity,
                        #[cfg(test)]
                        parent: FeatureParent::SavedGoal,
                    };
                    let answer = earlier_application::read(
                        held,
                        &original,
                        id,
                        &visit.employer_decisions,
                        *history,
                    )?;
                    check()?;
                    return Ok((answer, None));
                }
                let selected = if purpose == ApplicantPurpose::SavedEmployerDecision {
                    let root = held.company_writing_root().ok_or(Unavailable)?;
                    root.check()?;
                    Some(Selection {
                        caller,
                        entry: id,
                        root,
                        visit: &visit,
                        check: held_check,
                    })
                } else {
                    None
                };
                let mut work = Some((action, selected, prepared));
                let mut result = None;
                held.with_exclusion_owner(access, &mut |owner| {
                    let live = VisitParts {
                        full: || owner.current() && (held_check.full)().is_ok(),
                        between_routes: || {
                            owner.own_facts_current() && (held_check.between_routes)().is_ok()
                        },
                    };
                    if !live.current()
                        || owner.receipt.applicant_id != applicant.applicant_id
                        || owner.receipt.enrollment_generation != applicant.enrollment_generation
                        || owner.receipt.selection_generation != applicant.selection_generation
                    {
                        return Err(Unavailable);
                    }
                    let (action, company, review) = work.take().ok_or(Unavailable)?;
                    result = Some(match action {
                        VisitAction::Decision(action) => {
                            let account = store::selected_account(owner, id, &live)
                                .map_err(|_| Unavailable)?;
                            let session = Session {
                                owner,
                                entry: id,
                                account,
                                goal: &goal.title,
                                live: &live,
                                state: &visit.employer_decisions,
                            };
                            session.perform(action, company, review)?
                        }
                        VisitAction::Note(action, note_review) => experience::NoteVisit {
                            owner,
                            entry: id,
                            live: &live,
                            views: &visit.employer_decisions,
                            selected: company,
                        }
                        .perform(action, note_review)?,
                    });
                    live.current().then_some(()).ok_or(Unavailable)
                })?;
                check()?;
                Ok((result.ok_or(Unavailable)?, None))
            },
        )
    }
}

/// The ordinary permission set intentionally excludes this controlled command.
/// Decode the complete envelope in the same main window that holds the entry.
#[cfg_attr(test, tauri::command)]
pub(crate) fn visit_employer_decisions<R: tauri::Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Arc<Entries>>,
    request: tauri::ipc::Request<'_>,
) -> Result<Value, Unavailable> {
    let caller = Caller::from_window(&window)?;
    let action: Action =
        company_shelf::company_envelope(window.label(), request.body()).map_err(|_| Unavailable)?;
    let review = action
        .evidence()
        .map(|evidence| state.selected_employer(&window, action.entry(), evidence))
        .transpose()?;
    if caller != Caller::from_window(&window)? {
        return Err(Unavailable);
    }
    let issuer = applicant_issuer(&window, action.purpose()).ok_or(Unavailable)?;
    state.visit_employer(
        &caller,
        issuer.as_ref(),
        VisitAction::Decision(action),
        review,
    )
}

#[cfg(test)]
mod submission_reply_tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn only_a_current_proven_writer_refusal_is_disclosed() {
        let called = Cell::new(0);
        let retire = || {
            called.set(called.get() + 1);
            true
        };
        assert_eq!(
            submission_reply(Err(Unconfirmed), &|| true, Some(retire)).unwrap(),
            json!({"status":"refused"})
        );
        assert_eq!(called.get(), 1);
        assert_eq!(
            submission_reply(Ok(CheckOutcome::Unconfirmed), &|| true, Some(retire)).unwrap(),
            json!({"status":"not-confirmed"})
        );
        assert_eq!(
            submission_reply(Err(Unconfirmed), &|| true, None::<fn() -> bool>).unwrap(),
            json!({"status":"not-confirmed"})
        );
        assert_eq!(
            submission_reply(Err(Unconfirmed), &|| true, Some(|| false)).unwrap(),
            json!({"status":"not-confirmed"})
        );
        assert!(submission_reply(Err(Unconfirmed), &|| false, Some(retire)).is_err());
        assert_eq!(called.get(), 1);

        let live = Cell::new(true);
        assert!(
            submission_reply(
                Err(Unconfirmed),
                &|| live.get(),
                Some(|| {
                    live.set(false);
                    true
                }),
            )
            .is_err()
        );
    }
}
