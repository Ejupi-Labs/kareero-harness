//! One-shot native ownership of the original retained first request.
use super::{
    ChargedSearchStart, CurrentRetainedGoal, FirstSettlement, retained_settlement::FirstSendRead,
};
use crate::{
    AccessError, ReadData, ReadFailure,
    transport::{PreparedSend, RetainedDestination, StartedSend},
};
use std::{
    future::poll_fn,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, atomic::Ordering},
    task::Poll,
};
use time::OffsetDateTime;

#[cfg(test)]
thread_local! {
    static HANDOFF_TEST_HOOKS: std::cell::RefCell<Option<HandoffTestHooks>> = const {
        std::cell::RefCell::new(None)
    };
}

#[cfg(test)]
struct HandoffTestHooks {
    before: Option<Box<dyn FnOnce()>>,
    refuse_after_decision: bool,
}

#[cfg(test)]
pub(super) fn with_handoff_test_hooks<T>(
    before: impl FnOnce() + 'static,
    refuse_after_decision: bool,
    action: impl FnOnce() -> T,
) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            HANDOFF_TEST_HOOKS.with(|hooks| hooks.replace(None));
        }
    }
    HANDOFF_TEST_HOOKS.with(|hooks| {
        assert!(
            hooks
                .replace(Some(HandoffTestHooks {
                    before: Some(Box::new(before)),
                    refuse_after_decision,
                }))
                .is_none()
        );
    });
    let _reset = Reset;
    action()
}

#[cfg(test)]
fn before_first_poll() {
    let before = HANDOFF_TEST_HOOKS.with(|hooks| hooks.borrow_mut().as_mut()?.before.take());
    if let Some(before) = before {
        before();
    }
}

#[cfg(test)]
fn after_protected_decision() -> Result<(), AccessError> {
    HANDOFF_TEST_HOOKS.with(|hooks| {
        if hooks
            .borrow()
            .as_ref()
            .is_some_and(|hooks| hooks.refuse_after_decision)
        {
            Err(super::UNAVAILABLE)
        } else {
            Ok(())
        }
    })
}

/// An opaque identity allocated by the native entry owner, never a renderer key.
#[derive(Clone)]
pub struct RetainedEntryStamp(Arc<()>);

impl RetainedEntryStamp {
    pub fn issue() -> Self {
        Self(Arc::new(()))
    }

    pub(super) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The synchronous entry owner's result. Withdrawal needs independent positive
/// proof before touching the one-shot send, never a failed authorization.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum HandoffDecision {
    Authorized,
    Withdrawn,
    Unknown,
}

/// Borrowed by the synchronous authorizer. A caller cannot retain the send
/// future, use this token twice, or provide the request or provider response.
pub struct FirstSend<'a> {
    poll: &'a mut PollUnderAuthority<'a>,
}

type PollUnderAuthority<'a> =
    dyn FnMut(&CurrentRetainedGoal<'_>, &RetainedEntryStamp, bool) -> Result<(), AccessError> + 'a;

impl FirstSend<'_> {
    /// Call inside the same locked native entry used for reauthorization.
    pub fn poll_current(
        &mut self,
        current: &CurrentRetainedGoal<'_>,
        stamp: &RetainedEntryStamp,
        opted_in: bool,
    ) -> Result<(), AccessError> {
        (self.poll)(current, stamp, opted_in)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetainedDispatchStatus {
    Settled,
    Uncertain,
}

/// Dropping this wait detaches the task. There is no abort or page-return API.
pub struct RetainedFirstWait(tokio::task::JoinHandle<RetainedDispatchStatus>);

impl RetainedFirstWait {
    pub async fn wait(self) -> RetainedDispatchStatus {
        self.0.await.unwrap_or(RetainedDispatchStatus::Uncertain)
    }
}

impl ChargedSearchStart {
    /// Consume the shared dispatch claim synchronously before returning a wait.
    /// The authorizer is invoked once by the worker at the actual send edge.
    pub fn launch_first(
        &self,
        authorize: impl FnOnce(&mut FirstSend<'_>) -> HandoffDecision + Send + 'static,
    ) -> Result<RetainedFirstWait, AccessError> {
        self.launch(RetainedDestination::Provider, authorize)
    }

    #[cfg(any(test, feature = "fixture-responses"))]
    pub fn launch_first_fixture(
        &self,
        destination: std::net::SocketAddr,
        authorize: impl FnOnce(&mut FirstSend<'_>) -> HandoffDecision + Send + 'static,
    ) -> Result<RetainedFirstWait, AccessError> {
        self.launch(
            RetainedDestination::Loopback {
                receiver: destination,
                first_polls: None,
            },
            authorize,
        )
    }

    #[cfg(test)]
    pub(super) fn launch_first_observed_fixture(
        &self,
        destination: std::net::SocketAddr,
        first_polls: Arc<std::sync::atomic::AtomicUsize>,
        authorize: impl FnOnce(&mut FirstSend<'_>) -> HandoffDecision + Send + 'static,
    ) -> Result<RetainedFirstWait, AccessError> {
        self.launch(
            RetainedDestination::Loopback {
                receiver: destination,
                first_polls: Some(first_polls),
            },
            authorize,
        )
    }

    fn launch(
        &self,
        target: RetainedDestination,
        authorize: impl FnOnce(&mut FirstSend<'_>) -> HandoffDecision + Send + 'static,
    ) -> Result<RetainedFirstWait, AccessError> {
        self.verified_charge()?;
        if self.entry.is_none() {
            return Err(AccessError::NoCurrentReview);
        }
        self.dispatch_claim
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| AccessError::AlreadyAttempted)?;
        let runtime =
            tokio::runtime::Handle::try_current().map_err(|_| AccessError::UnsettledAttempt)?;
        let owned = self.clone();
        Ok(RetainedFirstWait(
            runtime.spawn(run(owned, target, authorize)),
        ))
    }

    fn start_send(
        &self,
        current: &CurrentRetainedGoal<'_>,
        stamp: &RetainedEntryStamp,
        opted_in: bool,
        prepared: &PreparedSend,
        cx: &mut std::task::Context<'_>,
        started: &mut Option<StartedSend>,
    ) -> Result<FirstSendRead, AccessError> {
        let charge = self.verified_charge()?;
        if !opted_in
            || current.goal != charge.goal
            || self
                .entry
                .as_ref()
                .is_none_or(|original| !original.same(stamp))
        {
            return Err(AccessError::NoCurrentReview);
        }
        self.history.verify_profile(&current.searches.profile)?;
        let decision = self.history.with_retained_send_read(
            charge,
            || wall_clock().ok_or(AccessError::ClockChanged),
            |decision| {
                #[cfg(test)]
                before_first_poll();
                match decision {
                    FirstSendRead::Live => {
                        // Store ownership before closing the original read, whose
                        // final custody validation can still fail after the poll.
                        *started = Some(
                            prepared
                                .start(cx)
                                .map_err(|_| AccessError::UnsettledAttempt)?,
                        );
                    }
                    FirstSendRead::RemovedBeforePoll(_) if !prepared.still_current() => {
                        return Err(AccessError::UnsettledAttempt);
                    }
                    FirstSendRead::RemovedBeforePoll(_) => {}
                }
                #[cfg(test)]
                after_protected_decision()?;
                Ok(())
            },
        )?;
        if matches!(decision, FirstSendRead::RemovedBeforePoll(_)) && !prepared.still_current() {
            return Err(AccessError::UnsettledAttempt);
        }
        Ok(decision)
    }
}

async fn run(
    charge: ChargedSearchStart,
    target: RetainedDestination,
    authorize: impl FnOnce(&mut FirstSend<'_>) -> HandoffDecision + Send,
) -> RetainedDispatchStatus {
    let Ok(prepared) =
        PreparedSend::prepare(charge.charge.operation.reviewed_identity().1, &target)
    else {
        return RetainedDispatchStatus::Uncertain;
    };
    let mut authorize = Some(authorize);
    let (started, attempted, read_accepted, contradiction, decision) = poll_fn(|cx| {
        let mut started = None;
        let mut attempted = false;
        let mut read_accepted = None;
        let mut contradiction = false;
        let mut poll = |current: &CurrentRetainedGoal<'_>, stamp: &RetainedEntryStamp, opted_in| {
            if attempted {
                contradiction = true;
                return Err(AccessError::AlreadyAttempted);
            }
            attempted = true;
            read_accepted =
                Some(charge.start_send(current, stamp, opted_in, &prepared, cx, &mut started)?);
            Ok(())
        };
        let decision = authorize.take().and_then(|authorize| {
            catch_unwind(AssertUnwindSafe(|| {
                authorize(&mut FirstSend { poll: &mut poll })
            }))
            .ok()
        });
        Poll::Ready((started, attempted, read_accepted, contradiction, decision))
    })
    .await;

    let authorized = decision == Some(HandoffDecision::Authorized) && !contradiction;
    let (evidence, report_settled, received_at) = if let Some(send) = started {
        let (evidence, received_at) = match send.finish().await {
            Ok(reply) => {
                let Some(received_at) = millis(reply.received_at) else {
                    return RetainedDispatchStatus::Uncertain;
                };
                let evidence = match charge.charge.operation.decode(&reply) {
                    Ok(ReadData::Page(page)) => FirstSettlement::Page {
                        page,
                        request_id: reply.request_id,
                    },
                    Err(ReadFailure::Source(failure)) => FirstSettlement::ResponseFailure {
                        failure,
                        request_id: reply.request_id,
                    },
                    _ => return RetainedDispatchStatus::Uncertain,
                };
                (evidence, Some(received_at))
            }
            Err(ReadFailure::Source(failure)) => (
                FirstSettlement::ResponseFailure {
                    failure,
                    request_id: None,
                },
                None,
            ),
            Err(failure) => (FirstSettlement::DispatchedFailure(failure), None),
        };
        (
            evidence,
            authorized && matches!(read_accepted, Some(FirstSendRead::Live)),
            received_at,
        )
    } else if let Some(FirstSendRead::RemovedBeforePoll(proof)) = read_accepted
        && authorized
    {
        (FirstSettlement::RemovedBeforePoll(proof), true, None)
    } else if !attempted && decision == Some(HandoffDecision::Withdrawn) {
        (FirstSettlement::WithdrawnBeforeHandoff, true, None)
    } else {
        return RetainedDispatchStatus::Uncertain;
    };

    let Some(wall_now) = wall_clock() else {
        return RetainedDispatchStatus::Uncertain;
    };
    let now = received_at.unwrap_or(wall_now);
    if now > wall_now {
        return RetainedDispatchStatus::Uncertain;
    }
    #[cfg(test)]
    super::retained_dispatch_tests::first_response_before_settlement(
        charge.consent,
        &evidence,
        now,
    );
    if charge.settle_first(evidence, now).is_ok() && report_settled {
        RetainedDispatchStatus::Settled
    } else {
        RetainedDispatchStatus::Uncertain
    }
}

fn wall_clock() -> Option<i64> {
    millis(OffsetDateTime::now_utc())
}

fn millis(time: OffsetDateTime) -> Option<i64> {
    i64::try_from(time.unix_timestamp_nanos().div_euclid(1_000_000)).ok()
}
