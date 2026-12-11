//! Bounded automatic-test evidence. Neither collection nor qualification drives the launcher.

use crate::BootstrapStage;
use serde::Serialize;
use std::{
    io::{self, Write},
    time::Duration,
};

pub(super) const MAX_RECORD_BYTES: usize = 256;
pub(super) const MAX_RECORDS: usize = 16;

#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Case {
    NonzeroExit,
    DelayedOwnedReply,
    ShortTimeout,
    LookupStall,
}

#[cfg(windows)]
pub(super) const EXPECTED: [Case; 4] = [
    Case::NonzeroExit,
    Case::DelayedOwnedReply,
    Case::ShortTimeout,
    Case::LookupStall,
];

/// A diagnostic is published locally only if its full encoded line was written.
/// Captured log coverage is reconciled independently.
pub(super) fn write_record(writer: &mut impl Write, record: &impl Serialize) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(record).map_err(io::Error::other)?;
    if bytes.len() >= MAX_RECORD_BYTES {
        return Err(io::Error::other("timing record exceeds limit"));
    }
    bytes.push(b'\n');
    writer.write_all(&bytes)
}

/// Windows Instant and Stopwatch use QPC but have independent origins. Allow
/// two microseconds for truncation of the reported parent and child offsets.
pub(super) fn child_elapsed_fits_parent(child: u64, parent_upper: u64) -> bool {
    const CLOCK_ROUNDING_US: u64 = 2;
    child <= parent_upper.saturating_add(CLOCK_ROUNDING_US)
}

pub(super) fn delay_fits_process_lifetime(start: u64, finish: u64, parent_upper: u64) -> bool {
    const MIN_CHILD_DELAY_US: u64 = 8_200_000;
    finish.checked_sub(start).is_some_and(|delay| {
        delay >= MIN_CHILD_DELAY_US && child_elapsed_fits_parent(delay, parent_upper)
    })
}

pub(super) const NATIVE_STOP_EXIT_CODE: i32 = 1;

/// The controlled fixture requires the raw stop acceptance, the requested
/// termination status, and a reap before the scripted natural exit.
pub(super) fn cutoff_stop_confirmed(
    native_stop_accepted: bool,
    reaped_exit_code: Option<i32>,
    reap_since_spawn_request: Duration,
    minimum_scripted_exit: Duration,
) -> bool {
    native_stop_accepted
        && reaped_exit_code == Some(NATIVE_STOP_EXIT_CODE)
        && reap_since_spawn_request < minimum_scripted_exit
}

/// The same stable handle must be positively pending on both sides of the query.
pub(super) fn sample_live_process<H, T, V>(
    handle: &H,
    mut pending: impl FnMut(&H) -> bool,
    query: impl FnOnce(&H) -> Option<V>,
    mut now: impl FnMut() -> T,
) -> Option<(T, T, V)> {
    if !pending(handle) {
        return None;
    }
    let before = now();
    let value = query(handle)?;
    let after = now();
    pending(handle).then_some((before, after, value))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Disposition {
    Verified,
    Discrepancy,
    Unqualified,
}

pub(super) fn compare<T: Eq>(expected: Option<T>, actual: T) -> Disposition {
    match expected {
        Some(value) if value == actual => Disposition::Verified,
        Some(_) => Disposition::Discrepancy,
        None => Disposition::Unqualified,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ReplyAtDecision {
    Absent,
    Present,
    Unavailable,
}

pub(super) fn reply_at_decision<T: Ord>(
    seen: Option<T>,
    decision: T,
    fixture_cannot_reply: bool,
) -> ReplyAtDecision {
    match seen {
        Some(at) if at <= decision => ReplyAtDecision::Present,
        None if fixture_cannot_reply => ReplyAtDecision::Absent,
        _ => ReplyAtDecision::Unavailable,
    }
}

pub(super) fn timeout_expected(
    pending_before_decision: bool,
    reply: ReplyAtDecision,
    reaped: bool,
    consumed_stage: Option<BootstrapStage>,
) -> Option<BootstrapStage> {
    (pending_before_decision && reply == ReplyAtDecision::Absent && reaped)
        .then_some(consumed_stage)
        .flatten()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Phase {
    Ready,
    DelayStart,
    DelayFinish,
    ReplyEmitted,
}

impl Phase {
    pub(super) const ORDER: [Self; 4] = [
        Self::Ready,
        Self::DelayStart,
        Self::DelayFinish,
        Self::ReplyEmitted,
    ];
}

/// The private phase channel accepts fixed fields only and retains no raw message.
pub(super) fn phase_record(nonce: &str, data: &[u8]) -> Option<(Phase, u64)> {
    if data.len() > MAX_RECORD_BYTES {
        return None;
    }
    let mut fields = std::str::from_utf8(data).ok()?.split('|');
    if fields.next()? != nonce {
        return None;
    }
    let phase = match fields.next()? {
        "ready" => Phase::Ready,
        "delay_start" => Phase::DelayStart,
        "delay_finish" => Phase::DelayFinish,
        "reply_emitted" => Phase::ReplyEmitted,
        _ => return None,
    };
    let micros = fields.next()?.parse().ok()?;
    fields.next().is_none().then_some((phase, micros))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheduler_progress::{TimeoutInput, UnavailableSnapshot, last_stage};
    use BootstrapStage::*;

    #[test]
    fn final_classifier_read_overrides_an_earlier_lookup() {
        let early = last_stage(b"lookup\r\n");
        assert_eq!(early, Some(SchedulerLookupTimeout));
        for (consumed, stage) in [
            (
                TimeoutInput::Complete(last_stage(b"lookup\r\nunknown\nownership")),
                SchedulerLookupTimeout,
            ),
            (
                TimeoutInput::Unavailable(UnavailableSnapshot::ReadFailed),
                SchedulerTimeout,
            ),
            (
                TimeoutInput::Unavailable(UnavailableSnapshot::OverLimit),
                SchedulerTimeout,
            ),
            (
                TimeoutInput::Complete(last_stage(b"lookup\nownership\n")),
                SchedulerOwnershipTimeout,
            ),
            (
                TimeoutInput::Complete(last_stage(b"unknown\nlookup")),
                SchedulerTimeout,
            ),
            (TimeoutInput::Disabled, SchedulerTimeout),
        ] {
            let expected =
                timeout_expected(true, ReplyAtDecision::Absent, true, Some(consumed.stage()));
            assert_eq!(compare(expected, stage), Disposition::Verified);
        }
        assert_eq!(
            compare(
                timeout_expected(true, ReplyAtDecision::Absent, true, None),
                SchedulerLookupTimeout
            ),
            Disposition::Unqualified
        );
    }

    #[test]
    fn pending_and_cleanup_cannot_substitute_for_reply_absence() {
        let decision = 50_000;
        assert_eq!(
            reply_at_decision(Some(decision), decision, true),
            ReplyAtDecision::Present
        );
        assert_eq!(
            reply_at_decision(Some(decision + 1), decision, true),
            ReplyAtDecision::Unavailable
        );
        assert_eq!(
            reply_at_decision(None, decision, false),
            ReplyAtDecision::Unavailable
        );
        assert_eq!(
            reply_at_decision(None, decision, true),
            ReplyAtDecision::Absent
        );
        for reply in [
            reply_at_decision(Some(decision), decision, true),
            reply_at_decision(Some(decision + 1), decision, true),
            reply_at_decision(None, decision, false),
        ] {
            let expected = timeout_expected(true, reply, true, Some(SchedulerTimeout));
            assert_eq!(
                compare(expected, SchedulerTimeout),
                Disposition::Unqualified
            );
        }
        assert_eq!(
            timeout_expected(true, ReplyAtDecision::Absent, false, Some(SchedulerTimeout)),
            None
        );
    }

    #[test]
    fn late_terminal_observation_gives_no_in_budget_evidence() {
        let cutoff = 8_000_000;
        for terminal_at in [cutoff - 1, cutoff, cutoff + 1] {
            let in_budget_exit = (terminal_at < cutoff).then_some(SchedulerExit);
            let disposition = if terminal_at < cutoff {
                Disposition::Discrepancy
            } else {
                Disposition::Unqualified
            };
            assert_eq!(compare(in_budget_exit, SchedulerTimeout), disposition);
        }
    }

    #[test]
    fn child_sample_fits_its_parent_receipt_with_rounding_allowance() {
        assert!(child_elapsed_fits_parent(37, 35));
        assert!(!child_elapsed_fits_parent(38, 35));
        assert!(!child_elapsed_fits_parent(1_000_000_025, 9_000_000));
    }

    #[test]
    fn child_delay_requires_a_causal_parent_bound_and_allows_only_clock_rounding() {
        let start = 25;
        let finish = 8_200_025;
        assert!(delay_fits_process_lifetime(start, finish, 8_199_998));
        assert!(!delay_fits_process_lifetime(start, finish, 8_199_997));
        assert!(!delay_fits_process_lifetime(start, finish, 200));
        assert!(!delay_fits_process_lifetime(start, finish - 1, 9_000_000));
        assert!(!delay_fits_process_lifetime(finish, start, 9_000_000));
    }

    #[test]
    fn forced_stop_requires_raw_acceptance_exit_status_and_reap_before_scripted_completion() {
        let early = Duration::from_millis(70);
        let natural = Duration::from_secs(10);
        assert!(cutoff_stop_confirmed(true, Some(1), early, natural));
        assert!(!cutoff_stop_confirmed(false, Some(1), early, natural));
        assert!(!cutoff_stop_confirmed(true, Some(29), natural, natural));
        assert!(!cutoff_stop_confirmed(false, Some(29), natural, natural));
        assert!(!cutoff_stop_confirmed(true, Some(1), natural, natural));
        assert!(!cutoff_stop_confirmed(true, None, early, natural));
    }

    #[test]
    fn local_publication_refuses_oversize_and_failed_writes() {
        struct RefusingWriter;
        impl Write for RefusingWriter {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::other("synthetic writer failure"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut captured = Vec::new();
        write_record(&mut captured, &"ready").unwrap();
        assert_eq!(captured, b"\"ready\"\n");
        assert!(write_record(&mut captured, &"a".repeat(MAX_RECORD_BYTES)).is_err());
        assert_eq!(captured, b"\"ready\"\n");
        assert!(write_record(&mut RefusingWriter, &"ready").is_err());
    }

    #[test]
    fn image_query_refuses_exited_handle_even_with_a_live_replacement() {
        let original = 7;
        let replacement = 8;
        let pending = |handle: &i32| *handle == replacement;
        assert!(pending(&replacement));
        assert_eq!(
            sample_live_process(
                &original,
                pending,
                |_| panic!("exited handle must never reach image query"),
                || 0
            ),
            None::<(_, _, bool)>
        );

        let mut observations = [true, false].into_iter();
        assert_eq!(
            sample_live_process(
                &original,
                |_| observations.next().unwrap(),
                |_| Some(true),
                || 0
            ),
            None
        );

        let mut ticks = [1, 2].into_iter();
        assert_eq!(
            sample_live_process(
                &original,
                |_| true,
                |handle| Some(*handle == original),
                || ticks.next().unwrap()
            ),
            Some((1, 2, true))
        );
    }

    #[test]
    fn private_phase_records_are_bounded_and_call_scoped() {
        let key = uuid::Uuid::new_v4().simple().to_string();
        let foreign_key = uuid::Uuid::new_v4().simple().to_string();
        assert_ne!(key, foreign_key);
        assert_eq!(
            phase_record(&key, format!("{key}|ready|17").as_bytes()),
            Some((Phase::Ready, 17))
        );
        for invalid in [
            format!("{foreign_key}|ready|17"),
            format!("{key}|unknown|17"),
            format!("{key}|delay_start|"),
            format!("{key}|ready|17|extra"),
            "x".repeat(MAX_RECORD_BYTES + 1),
        ] {
            assert!(phase_record(&key, invalid.as_bytes()).is_none());
        }
        assert_eq!(Phase::ORDER.len(), 4);
        assert_eq!(MAX_RECORDS * MAX_RECORD_BYTES, 4096);
    }
}
