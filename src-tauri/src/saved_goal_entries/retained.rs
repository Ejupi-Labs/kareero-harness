//! Native first-use authority for the original Direct or person Agent search entry.
//! These entry points remain internal until installed confirmation is qualified.
#![allow(
    dead_code,
    reason = "The internal first-use flow is not registered for IPC"
)]
use super::{Caller, Current, Entries, Entry, Route, Unavailable};
use panta_source::{
    AccessError, CurrentRetainedGoal, FirstSend, HandoffDecision, RetainedEntryStamp,
    RetainedFirstWait, RetainedSearches, ReviewedBrief, SwissLocation,
};
use std::sync::Arc;
use uuid::Uuid;

pub(crate) struct RetainedReviewFields<'a> {
    pub(crate) terms: &'a str,
    pub(crate) canton: Option<&'a str>,
    pub(crate) location: Option<SwissLocation>,
    pub(crate) internship_only: bool,
    pub(crate) retain: bool,
}

pub(crate) struct RetainedReview {
    pub(crate) consent: Uuid,
    pub(crate) collection: Uuid,
    pub(crate) brief: ReviewedBrief,
}

#[derive(Default)]
pub(super) struct RetainedEntry {
    pending: Option<Pending>,
    // Reservation consumes the choice. This marker only keeps the admitted
    // worker's stamp live until the native owner changes.
    live: Option<Uuid>,
}

struct Pending {
    consent: Uuid,
    stamp: RetainedEntryStamp,
    searches: RetainedSearches,
}

enum Dispatch {
    Provider,
    #[cfg(test)]
    Fixture(std::net::SocketAddr),
}

fn clock() -> Result<i64, Unavailable> {
    let now = time::OffsetDateTime::now_utc().unix_timestamp_nanos();
    i64::try_from(now.div_euclid(1_000_000))
        .ok()
        .filter(|value| *value >= 0)
        .ok_or(Unavailable)
}

fn eligible(state: &Current, caller: &Caller, handle: Uuid) -> Result<Entry, Unavailable> {
    state
        .entry
        .as_ref()
        .filter(|entry| {
            caller.window == "main"
                && entry.caller == *caller
                && entry.handle == handle
                && entry.window_instance == state.window_instance
                && matches!(entry.route, Route::Direct | Route::AgentSearch { .. })
        })
        .cloned()
        .ok_or(Unavailable)
}

fn with_original<T>(
    entry: &Entry,
    searches: &mut RetainedSearches,
    action: impl FnOnce(&mut CurrentRetainedGoal<'_>) -> Result<T, AccessError>,
) -> Result<T, Unavailable> {
    // The original goal read pins and requalifies its physical profile and
    // goal file. The caller is already holding the native navigation owner.
    entry.goal.read_with_file_check(
        || true,
        |saved, check_file| {
            if saved != entry.opened {
                return Err(Unavailable);
            }
            if matches!(entry.route, Route::AgentSearch { .. }) {
                crate::goal_agent::original_person_session(&entry.caller.profile, &saved.id)
                    .map_err(|_| Unavailable)?;
            }
            searches
                .with_current_goal(
                    entry.goal.id,
                    |profile, goal| {
                        if profile != entry.caller.profile || goal != entry.goal.id {
                            return Err(AccessError::NoCurrentReview);
                        }
                        check_file().map_err(|_| AccessError::LocalStateUnavailable)
                    },
                    action,
                )
                .map_err(|_| Unavailable)
        },
    )
}

impl Entries {
    pub(crate) fn review_retained_first(
        &self,
        caller: &Caller,
        handle: Uuid,
        fields: RetainedReviewFields<'_>,
    ) -> Result<Option<RetainedReview>, Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        state.clear_retained();
        if !fields.retain {
            return Ok(None);
        }
        let brief = ReviewedBrief::new(
            fields.terms,
            fields.canton,
            fields.location,
            fields.internship_only,
        )
        .map_err(|_| Unavailable)?;
        let stamp = RetainedEntryStamp::issue();
        let mut searches = RetainedSearches::new(&entry.caller.profile);
        let preview = with_original(&entry, &mut searches, |current| {
            let now = clock().map_err(|_| AccessError::ClockChanged)?;
            current.review_start_for_entry(brief, true, now, &stamp)
        })?
        .ok_or(Unavailable)?;
        state.retained.pending = Some(Pending {
            consent: preview.consent,
            stamp,
            searches,
        });
        Ok(Some(RetainedReview {
            consent: preview.consent,
            collection: preview.collection,
            brief: preview.brief,
        }))
    }

    pub(crate) fn dismiss_retained_first(
        &self,
        caller: &Caller,
        handle: Uuid,
        consent: Uuid,
    ) -> Result<(), Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        eligible(&state, caller, handle)?;
        if state
            .retained
            .pending
            .as_ref()
            .map(|pending| pending.consent)
            != Some(consent)
        {
            return Err(Unavailable);
        }
        state.retained.pending = None;
        Ok(())
    }

    pub(crate) fn confirm_retained_first(
        self: &Arc<Self>,
        caller: &Caller,
        handle: Uuid,
        consent: Uuid,
    ) -> Result<RetainedFirstWait, Unavailable> {
        self.confirm_retained_with(caller, handle, consent, Dispatch::Provider)
    }

    fn confirm_retained_with(
        self: &Arc<Self>,
        caller: &Caller,
        handle: Uuid,
        consent: Uuid,
        dispatch: Dispatch,
    ) -> Result<RetainedFirstWait, Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        if state
            .retained
            .pending
            .as_ref()
            .map(|pending| pending.consent)
            != Some(consent)
        {
            return Err(Unavailable);
        }
        let Pending {
            stamp,
            mut searches,
            ..
        } = state.retained.pending.take().ok_or(Unavailable)?;
        let charge = with_original(&entry, &mut searches, |current| {
            let now = clock().map_err(|_| AccessError::ClockChanged)?;
            current.reserve_start_for_entry(consent, now, &stamp)
        })?;
        state.retained.live = Some(consent);
        let owner = Arc::clone(self);
        let caller = caller.clone();
        let authorize = move |send: &mut FirstSend<'_>| {
            owner.authorize_retained_send(&caller, handle, consent, &stamp, send)
        };
        match dispatch {
            Dispatch::Provider => charge.launch_first(authorize),
            #[cfg(test)]
            Dispatch::Fixture(receiver) => charge.launch_first_fixture(receiver, authorize),
        }
        .map_err(|_| Unavailable)
    }

    fn authorize_retained_send(
        &self,
        caller: &Caller,
        handle: Uuid,
        consent: Uuid,
        stamp: &RetainedEntryStamp,
        send: &mut FirstSend<'_>,
    ) -> HandoffDecision {
        let Ok(state) = self.0.lock() else {
            return HandoffDecision::Unknown;
        };
        if state
            .entry
            .as_ref()
            .is_none_or(|entry| entry.handle != handle)
        {
            return HandoffDecision::Withdrawn;
        }
        let Ok(entry) = eligible(&state, caller, handle) else {
            return HandoffDecision::Unknown;
        };
        if state.retained.live != Some(consent) {
            return HandoffDecision::Withdrawn;
        }
        let mut searches = RetainedSearches::new(&entry.caller.profile);
        if with_original(&entry, &mut searches, |current| {
            clock().map_err(|_| AccessError::ClockChanged)?;
            send.poll_current(current, stamp, true)
        })
        .is_ok()
        {
            HandoffDecision::Authorized
        } else {
            HandoffDecision::Unknown
        }
    }

    #[cfg(test)]
    pub(crate) fn confirm_retained_fixture(
        self: &Arc<Self>,
        caller: &Caller,
        handle: Uuid,
        consent: Uuid,
        receiver: std::net::SocketAddr,
    ) -> Result<RetainedFirstWait, Unavailable> {
        assert!(receiver.ip().is_loopback());
        self.confirm_retained_with(caller, handle, consent, Dispatch::Fixture(receiver))
    }
}
