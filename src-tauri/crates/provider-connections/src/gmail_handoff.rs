//! Native evidence for the original claimed message's first transport handoff.

use std::{
    ops::RangeInclusive,
    time::{Duration, Instant, SystemTime},
};
use uuid::Uuid;

// A sample joins UTC to monotonic time only while the two clocks agree within
// this tolerance. The tolerance never admits a handoff after either cutoff.
const CLOCK_TOLERANCE: Duration = Duration::from_millis(10);
const IDENTITY_CLASSIFICATION_GRACE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy)]
pub struct HandoffClock {
    wall: SystemTime,
    before: Instant,
    after: Instant,
}

impl HandoffClock {
    pub fn sample() -> Self {
        let before = Instant::now();
        let wall = SystemTime::now();
        let after = Instant::now();
        Self {
            wall,
            before,
            after,
        }
    }

    pub(super) fn wall_time(self) -> SystemTime {
        self.wall
    }

    #[cfg(test)]
    pub(super) fn synthetic(wall: SystemTime, time: Instant) -> Self {
        Self {
            wall,
            before: time,
            after: time,
        }
    }

    fn bounded(self) -> bool {
        self.after
            .checked_duration_since(self.before)
            .is_some_and(|span| span <= CLOCK_TOLERANCE)
    }
}

#[derive(Clone)]
pub(super) struct OriginalCutoff {
    wall: SystemTime,
    observed: HandoffClock,
    monotonic: RangeInclusive<Instant>,
}

impl OriginalCutoff {
    fn new(wall: SystemTime, observed: HandoffClock) -> Option<Self> {
        if !observed.bounded() {
            return None;
        }
        let project = |instant: Instant| match wall.duration_since(observed.wall) {
            Ok(delta) => instant.checked_add(delta),
            Err(error) => instant.checked_sub(error.duration()),
        };
        let monotonic = project(observed.before)?..=project(observed.after)?;
        Some(Self {
            wall,
            observed,
            monotonic,
        })
    }

    pub(super) fn release_deadline(&self) -> Instant {
        *self.monotonic.end()
    }

    pub(super) fn availability(&self, current: HandoffClock) -> Result<(), HandoffRefusal> {
        if !current.bounded() || current.before < self.observed.after {
            return Err(HandoffRefusal::ClockUnproved);
        }
        let wall_elapsed = current
            .wall
            .duration_since(self.observed.wall)
            .map_err(|_| HandoffRefusal::ClockUnproved)?;
        let earliest_elapsed = current.before.duration_since(self.observed.after);
        let latest_elapsed = current.after.duration_since(self.observed.before);
        if wall_elapsed.saturating_add(CLOCK_TOLERANCE) < earliest_elapsed
            || wall_elapsed > latest_elapsed.saturating_add(CLOCK_TOLERANCE)
        {
            return Err(HandoffRefusal::ClockUnproved);
        }
        if current.wall < self.wall && current.after < *self.monotonic.start() {
            Ok(())
        } else if current.wall >= self.wall && current.before >= *self.monotonic.end() {
            Err(HandoffRefusal::Expired)
        } else {
            Err(HandoffRefusal::ClockUnproved)
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HandoffRefusal {
    WrongAttempt,
    WrongCutoff,
    AlreadyDecided,
    IdentityAlreadyEntered,
    IdentityWindowNotEntered,
    TransportUnavailable,
    Expired,
    ClockUnproved,
    AuthorityEnded,
    AuthorityUnproved,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HandoffAuthority {
    Current,
    /// The caller has proved that a competing authority change won before
    /// either original expiry or actual transport acceptance.
    EndedFirst,
    Unproved,
}

/// A pre-handoff cutoff observation made while the original authority is held.
/// The clock intervals are relative to the original UTC-to-monotonic sample.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BeforeHandoffExpiry {
    attempt: Uuid,
    cutoff: SystemTime,
    sampled_at: SystemTime,
    wall_elapsed: Duration,
    monotonic_lower: Duration,
    monotonic_upper: Duration,
}

impl BeforeHandoffExpiry {
    pub fn attempt(&self) -> Uuid {
        self.attempt
    }

    pub fn cutoff(&self) -> SystemTime {
        self.cutoff
    }

    pub fn sampled_at(&self) -> SystemTime {
        self.sampled_at
    }

    pub fn elapsed(&self) -> (Duration, Duration, Duration) {
        (
            self.wall_elapsed,
            self.monotonic_lower,
            self.monotonic_upper,
        )
    }
}

/// Owns one admission decision. Its caller supplies the original authority
/// under the same native fence as the synchronous transport acceptance call.
pub struct MailHandoff {
    attempt: Uuid,
    deadline: Option<SystemTime>,
    cutoff: Option<Result<OriginalCutoff, HandoffRefusal>>,
    decided: bool,
    identity_entered: bool,
}

impl MailHandoff {
    pub fn new(attempt: Uuid, deadline: Option<SystemTime>, observed: HandoffClock) -> Self {
        Self {
            attempt,
            deadline,
            cutoff: deadline.map(|deadline| {
                OriginalCutoff::new(deadline, observed).ok_or(HandoffRefusal::ClockUnproved)
            }),
            decided: false,
            identity_entered: false,
        }
    }

    pub(super) fn assert_claim(
        &self,
        attempt: Uuid,
        deadline: Option<SystemTime>,
    ) -> Result<(), HandoffRefusal> {
        if attempt != self.attempt {
            return Err(HandoffRefusal::WrongAttempt);
        }
        if deadline.is_none() || deadline != self.deadline {
            return Err(HandoffRefusal::WrongCutoff);
        }
        Ok(())
    }

    pub(super) fn for_release(&self) -> Result<OriginalCutoff, HandoffRefusal> {
        if self.decided {
            return Err(HandoffRefusal::AlreadyDecided);
        }
        self.cutoff
            .as_ref()
            .ok_or(HandoffRefusal::WrongCutoff)?
            .clone()
    }

    pub(super) fn check_before_connect(&self) -> Result<(), HandoffRefusal> {
        if self.decided {
            return Err(HandoffRefusal::AlreadyDecided);
        }
        if let Some(cutoff) = &self.cutoff {
            cutoff
                .as_ref()
                .map_err(|reason| *reason)?
                .availability(HandoffClock::sample())?;
        }
        Ok(())
    }

    /// Validate the original capture before claiming a separate authority ended first.
    pub fn original_window_open(&self) -> bool {
        self.original_window().is_ok()
    }

    /// Sample the original absolute and monotonic deadline as one boundary.
    pub fn original_window(&self) -> Result<(), HandoffRefusal> {
        self.deadline.ok_or(HandoffRefusal::WrongCutoff)?;
        self.check_before_connect()
    }

    pub(super) fn observe_before_handoff_expiry(
        &self,
    ) -> Result<BeforeHandoffExpiry, HandoffRefusal> {
        let cutoff = self.for_release()?;
        let sample = HandoffClock::sample();
        match cutoff.availability(sample) {
            Err(HandoffRefusal::Expired) => Ok(BeforeHandoffExpiry {
                attempt: self.attempt,
                cutoff: cutoff.wall,
                sampled_at: sample.wall,
                wall_elapsed: sample
                    .wall
                    .duration_since(cutoff.observed.wall)
                    .map_err(|_| HandoffRefusal::ClockUnproved)?,
                monotonic_lower: sample.before.duration_since(cutoff.observed.after),
                monotonic_upper: sample.after.duration_since(cutoff.observed.before),
            }),
            _ => Err(HandoffRefusal::ClockUnproved),
        }
    }

    /// Obtain the classification-only deadline immediately before the final
    /// identity request. Its holder cannot make any transport decision.
    pub fn begin_identity(&mut self) -> Result<Option<IdentityClassification>, HandoffRefusal> {
        self.begin_identity_at(HandoffClock::sample())
    }

    pub(super) fn begin_identity_at(
        &mut self,
        now: HandoffClock,
    ) -> Result<Option<IdentityClassification>, HandoffRefusal> {
        if self.decided {
            return Err(HandoffRefusal::AlreadyDecided);
        }
        if self.identity_entered {
            return Err(HandoffRefusal::IdentityAlreadyEntered);
        }
        let Some(cutoff) = &self.cutoff else {
            return Ok(None);
        };
        let cutoff = cutoff.as_ref().map_err(|reason| *reason)?;
        cutoff.availability(now)?;
        let ends_at = cutoff
            .monotonic
            .start()
            .checked_add(IDENTITY_CLASSIFICATION_GRACE)
            .ok_or(HandoffRefusal::ClockUnproved)?;
        self.identity_entered = true;
        Ok(Some(IdentityClassification {
            attempt: self.attempt,
            ends_at,
        }))
    }

    /// The caller reaches this method only as an already-connected transport
    /// can accept the original request. The closure must submit synchronously.
    /// Dropping or delaying its response future cannot grant another request.
    pub fn accept<T>(
        &mut self,
        attempt: Uuid,
        authority: HandoffAuthority,
        accept_on_transport: impl FnOnce() -> T,
    ) -> Result<T, HandoffRefusal> {
        self.accept_at(
            attempt,
            authority,
            HandoffClock::sample(),
            accept_on_transport,
        )
    }

    pub(super) fn accept_at<T>(
        &mut self,
        attempt: Uuid,
        authority: HandoffAuthority,
        now: HandoffClock,
        accept_on_transport: impl FnOnce() -> T,
    ) -> Result<T, HandoffRefusal> {
        if attempt != self.attempt {
            return Err(HandoffRefusal::WrongAttempt);
        }
        if std::mem::replace(&mut self.decided, true) {
            return Err(HandoffRefusal::AlreadyDecided);
        }
        match authority {
            HandoffAuthority::Current => (),
            HandoffAuthority::EndedFirst => return Err(HandoffRefusal::AuthorityEnded),
            HandoffAuthority::Unproved => return Err(HandoffRefusal::AuthorityUnproved),
        }
        if let Some(cutoff) = &self.cutoff {
            cutoff
                .as_ref()
                .map_err(|reason| *reason)?
                .availability(now)?;
        }
        Ok(accept_on_transport())
    }
}

/// Permits classification of one already-entered identity response. It has
/// no method to construct, dispatch or authorize a message.
pub struct IdentityClassification {
    attempt: Uuid,
    ends_at: Instant,
}

impl IdentityClassification {
    pub fn deadline(&self) -> Instant {
        self.ends_at
    }

    pub fn can_classify(&self, attempt: Uuid, now: Instant) -> bool {
        attempt == self.attempt && now < self.ends_at
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn start() -> HandoffClock {
        let monotonic = Instant::now();
        HandoffClock {
            wall: SystemTime::UNIX_EPOCH + Duration::from_secs(10_000),
            before: monotonic,
            after: monotonic,
        }
    }

    fn at(start: HandoffClock, wall_ms: u64, monotonic_ms: u64) -> HandoffClock {
        let monotonic = start.before + Duration::from_millis(monotonic_ms);
        HandoffClock {
            wall: start.wall + Duration::from_millis(wall_ms),
            before: monotonic,
            after: monotonic,
        }
    }

    #[test]
    fn only_a_current_original_attempt_can_hand_off_once() {
        let attempt = Uuid::new_v4();
        let observed = start();
        let cutoff = observed.wall + Duration::from_secs(1);
        let mut gate = MailHandoff::new(attempt, Some(cutoff), observed);
        let calls = Cell::new(0);
        let submit = || calls.set(calls.get() + 1);
        assert_eq!(
            gate.accept_at(
                Uuid::new_v4(),
                HandoffAuthority::Current,
                at(observed, 999, 999),
                submit
            ),
            Err(HandoffRefusal::WrongAttempt),
        );
        assert_eq!(
            gate.accept_at(
                attempt,
                HandoffAuthority::Current,
                at(observed, 999, 999),
                submit
            ),
            Ok(()),
        );
        assert_eq!(
            gate.accept_at(
                attempt,
                HandoffAuthority::Current,
                at(observed, 1_001, 1_001),
                submit
            ),
            Err(HandoffRefusal::AlreadyDecided),
        );
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn equality_and_late_poll_close_the_original_before_transport() {
        let attempt = Uuid::new_v4();
        let observed = start();
        let cutoff = observed.wall + Duration::from_secs(1);
        for time in [1_000, 1_001] {
            let mut gate = MailHandoff::new(attempt, Some(cutoff), observed);
            assert_eq!(
                gate.accept_at(
                    attempt,
                    HandoffAuthority::Current,
                    at(observed, time, time),
                    || {
                        panic!("expired original reached transport");
                    }
                ),
                Err(HandoffRefusal::Expired),
            );
            assert_eq!(
                gate.accept_at(
                    attempt,
                    HandoffAuthority::Current,
                    at(observed, 999, 999),
                    || ()
                ),
                Err(HandoffRefusal::AlreadyDecided),
            );
        }
    }

    #[test]
    fn clock_disagreement_and_ambiguous_cutoff_withhold_both_send_and_expiry_proof() {
        let attempt = Uuid::new_v4();
        let observed = start();
        let cutoff = observed.wall + Duration::from_secs(1);
        for (wall, monotonic) in [(1_000, 999), (999, 1_000), (900, 999), (1_500, 1_001)] {
            let mut gate = MailHandoff::new(attempt, Some(cutoff), observed);
            assert_eq!(
                gate.accept_at(
                    attempt,
                    HandoffAuthority::Current,
                    at(observed, wall, monotonic),
                    || {
                        panic!("unproved clock reached transport");
                    }
                ),
                Err(HandoffRefusal::ClockUnproved),
            );
        }
    }

    #[test]
    fn an_entered_identity_can_finish_after_cutoff_without_reopening_transport() {
        let attempt = Uuid::new_v4();
        let observed = start();
        let cutoff = observed.wall + Duration::from_secs(1);
        let mut gate = MailHandoff::new(attempt, Some(cutoff), observed);
        let identity = gate
            .begin_identity_at(at(observed, 999, 999))
            .unwrap()
            .unwrap();
        assert!(identity.can_classify(attempt, at(observed, 1_100, 1_100).after));
        assert!(!identity.can_classify(Uuid::new_v4(), at(observed, 1_100, 1_100).after));
        assert!(!identity.can_classify(attempt, identity.deadline()));
        assert!(matches!(
            gate.begin_identity_at(at(observed, 1_100, 1_100)),
            Err(HandoffRefusal::IdentityAlreadyEntered)
        ));
        let mut too_late = MailHandoff::new(attempt, Some(cutoff), observed);
        assert!(matches!(
            too_late.begin_identity_at(at(observed, 1_100, 1_100)),
            Err(HandoffRefusal::Expired)
        ));
        assert_eq!(
            gate.accept_at(
                attempt,
                HandoffAuthority::Current,
                at(observed, 1_100, 1_100),
                || {
                    panic!("classification reopened transport");
                }
            ),
            Err(HandoffRefusal::Expired),
        );
    }

    #[test]
    fn invalidation_keeps_its_own_cause_and_individual_approval_has_no_cutoff() {
        let attempt = Uuid::new_v4();
        let observed = start();
        let cutoff = observed.wall + Duration::from_secs(1);
        let mut expired = MailHandoff::new(attempt, Some(cutoff), observed);
        assert_eq!(
            expired.accept_at(
                attempt,
                HandoffAuthority::EndedFirst,
                at(observed, 1_001, 1_001),
                || ()
            ),
            Err(HandoffRefusal::AuthorityEnded),
        );
        let mut individual = MailHandoff::new(attempt, None, observed);
        assert_eq!(
            individual.accept_at(
                attempt,
                HandoffAuthority::Current,
                at(observed, 60_000, 60_000),
                || 7
            ),
            Ok(7),
        );
    }
}
