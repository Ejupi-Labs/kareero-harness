//! A local removal review belongs to one released first result, never to the last query.
pub(crate) mod row_actions;
mod row_recovery;
use super::{Caller, Entries, Entry, Unavailable, eligible};
use panta_source::{
    AccessError, RetainedFirstWitness, RetainedForgetReview, RetainedForgetStatus,
    RetainedShelfOrigin, ReviewedBrief,
};
use row_actions::RetainedRowReference;
pub(super) use row_recovery::RecoveryAcknowledgement;
use uuid::Uuid;

pub(super) struct FirstVisit {
    request: Uuid,
    selection: (Uuid, Uuid),
    displayed: Option<Box<Displayed>>,
}

struct Displayed {
    origin: RetainedShelfOrigin,
    witness: RetainedFirstWitness,
    brief: ReviewedBrief,
    removal: Option<RetainedForgetReview>,
    actions: Vec<RetainedRowReference>,
}

/// These identifiers can be retained for a passive Check after an uncertain reply.
/// They provide no authority to open a result or repeat a removal.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct RemovalReference {
    pub(crate) goal: Uuid,
    pub(crate) collection: Uuid,
    pub(crate) consent: Uuid,
    pub(crate) operation: Uuid,
}

impl From<&RetainedForgetReview> for RemovalReference {
    fn from(review: &RetainedForgetReview) -> Self {
        Self {
            goal: review.goal(),
            collection: review.collection(),
            consent: review.consent(),
            operation: review.operation(),
        }
    }
}

pub(crate) struct RemovalProposal {
    pub(crate) reference: RemovalReference,
    pub(crate) goal_title: String,
    pub(crate) brief: ReviewedBrief,
}

impl FirstVisit {
    fn displayed(&mut self, display: Uuid) -> Result<&mut Displayed, Unavailable> {
        if self.request != display {
            return Err(Unavailable);
        }
        self.displayed.as_deref_mut().ok_or(Unavailable)
    }

    fn take_review(
        &mut self,
        display: Uuid,
        reference: RemovalReference,
    ) -> Result<RetainedForgetReview, Unavailable> {
        let pending = &mut self.displayed(display)?.removal;
        if pending.as_ref().map(RemovalReference::from) != Some(reference) {
            return Err(Unavailable);
        }
        pending.take().ok_or(Unavailable)
    }
}

impl Entries {
    pub(crate) fn begin_retained_display(
        &self,
        caller: &Caller,
        handle: Uuid,
        selection: (Uuid, Uuid),
    ) -> Result<(Entry, Uuid), Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let owner = eligible(&state, caller, handle)?;
        let request = Uuid::new_v4();
        // Reopening the same collection also retires its previous review.
        state.retained.visit = Some(FirstVisit {
            request,
            selection,
            displayed: None,
        });
        Ok((owner, request))
    }

    pub(crate) fn release_retained_display<T>(
        &self,
        caller: &Caller,
        handle: Uuid,
        request: Uuid,
        origin: RetainedShelfOrigin,
        witness: RetainedFirstWitness,
        project: impl FnOnce(
            &Entry,
            &RetainedShelfOrigin,
            &RetainedFirstWitness,
        )
            -> Result<(T, ReviewedBrief, Vec<RetainedRowReference>), Unavailable>,
    ) -> Result<(T, Uuid, Vec<RetainedRowReference>), Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        let visit = state
            .retained
            .visit
            .as_mut()
            .filter(|visit| visit.request == request && visit.displayed.is_none())
            .ok_or(Unavailable)?;
        let (response, brief, actions) = project(&entry, &origin, &witness)?;
        visit.displayed = Some(Box::new(Displayed {
            origin,
            witness,
            brief,
            removal: None,
            actions: actions.clone(),
        }));
        Ok((response, request, actions))
    }

    /// The caller can inspect inert request facts only during this exact display.
    /// No pending first review or removal is consumed by this local read.
    pub(crate) fn inspect_displayed_next<T>(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
        inspect: impl FnOnce(Option<&panta_source::RetainedNextCandidate>) -> T,
    ) -> Result<T, Unavailable> {
        let state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        let visit = state
            .retained
            .visit
            .as_ref()
            .filter(|visit| visit.request == display)
            .ok_or(Unavailable)?;
        let shown = visit.displayed.as_deref().ok_or(Unavailable)?;
        let (collection, consent) = visit.selection;
        entry.with_checked_original_retained(
            || true,
            |active, check_file| {
                let next = active.derive_original_next(
                    &shown.origin,
                    collection,
                    consent,
                    &shown.witness,
                )?;
                check_file()?;
                active.verify_shelf_origin(&shown.origin)?;
                Ok(inspect(next.as_ref()))
            },
        )
    }

    pub(crate) fn dismiss_retained_display(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
    ) -> Result<(), Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        eligible(&state, caller, handle)?;
        if state.retained.visit.as_ref().map(|visit| visit.request) != Some(display) {
            return Err(Unavailable);
        }
        state.retained.visit = None;
        Ok(())
    }

    pub(crate) fn review_retained_forget(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
    ) -> Result<RemovalProposal, Unavailable> {
        self.review_retained_forget_with(caller, handle, display, Ok)
    }

    pub(crate) fn review_retained_forget_with<T>(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
        project: impl FnOnce(RemovalProposal) -> Result<T, AccessError>,
    ) -> Result<T, Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        let shown = state
            .retained
            .visit
            .as_mut()
            .ok_or(Unavailable)?
            .displayed(display)?;
        let (review, reply) = entry.with_original_retained(
            || true,
            |active| {
                active.with_forget_review(&shown.origin, &shown.witness, |review| {
                    let proposal = RemovalProposal {
                        reference: RemovalReference::from(&review),
                        goal_title: entry.opened.title.clone(),
                        brief: shown.brief.clone(),
                    };
                    Ok((review, project(proposal)?))
                })
            },
        )?;
        shown.removal = Some(review);
        Ok(reply)
    }

    pub(crate) fn retained_removal_reference(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
        operation: Uuid,
    ) -> Result<RemovalReference, Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        eligible(&state, caller, handle)?;
        let shown = state
            .retained
            .visit
            .as_mut()
            .ok_or(Unavailable)?
            .displayed(display)?;
        let reference = RemovalReference::from(shown.removal.as_ref().ok_or(Unavailable)?);
        (reference.operation == operation)
            .then_some(reference)
            .ok_or(Unavailable)
    }

    pub(crate) fn cancel_retained_forget(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
        reference: RemovalReference,
    ) -> Result<(), Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        eligible(&state, caller, handle)?;
        state
            .retained
            .visit
            .as_mut()
            .ok_or(Unavailable)?
            .take_review(display, reference)?;
        Ok(())
    }

    pub(crate) fn confirm_retained_forget(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
        reference: RemovalReference,
    ) -> Result<RetainedForgetStatus, Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        let review = state
            .retained
            .visit
            .as_mut()
            .ok_or(Unavailable)?
            .take_review(display, reference)?;
        // Consume before changing storage. Even a lost acknowledgment leaves
        // only the content-free reference for a fresh passive check.
        let shown = state
            .retained
            .visit
            .take()
            .and_then(|visit| visit.displayed)
            .ok_or(Unavailable)?;
        entry.with_original_retained(
            || true,
            |active| active.confirm_forget(&shown.origin, review),
        )
    }

    pub(crate) fn check_retained_forget(
        &self,
        caller: &Caller,
        handle: Uuid,
        reference: RemovalReference,
    ) -> Result<RetainedForgetStatus, Unavailable> {
        self.release_checked_removal(caller, handle, reference, || Ok(()))
    }

    pub(crate) fn check_retained_forget_selection(
        &self,
        caller: &Caller,
        handle: Uuid,
        selection: (Uuid, Uuid),
        operation: Uuid,
        before_reply: impl FnOnce() -> Result<(), AccessError>,
    ) -> Result<RetainedForgetStatus, Unavailable> {
        let goal = self.get(caller, handle)?.goal.id;
        self.release_checked_removal(
            caller,
            handle,
            RemovalReference {
                goal,
                collection: selection.0,
                consent: selection.1,
                operation,
            },
            before_reply,
        )
    }

    fn release_checked_removal(
        &self,
        caller: &Caller,
        handle: Uuid,
        reference: RemovalReference,
        before_reply: impl FnOnce() -> Result<(), AccessError>,
    ) -> Result<RetainedForgetStatus, Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        if reference.goal != entry.goal.id {
            return Err(Unavailable);
        }
        let status = entry.with_original_retained(
            || true,
            |active| {
                let origin = active.pin_shelf()?;
                let status = active.with_checked_forget(
                    &origin,
                    reference.collection,
                    reference.consent,
                    reference.operation,
                    |status| {
                        before_reply()?;
                        Ok(status)
                    },
                )?;
                active.verify_shelf_origin(&origin)?;
                Ok(status)
            },
        )?;
        if status == RetainedForgetStatus::Confirmed
            && state
                .retained
                .visit
                .as_ref()
                .is_some_and(|visit| visit.selection == (reference.collection, reference.consent))
        {
            state.retained.visit = None;
        }
        Ok(status)
    }
}
