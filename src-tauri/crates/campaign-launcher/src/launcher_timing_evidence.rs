//! Bounded automatic-test evidence. Neither collection nor qualification drives the launcher.

use crate::BootstrapStage;
use serde::Serialize;

pub(super) const MAX_RECORD_BYTES: usize = 256;
pub(super) const MAX_RECORDS: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Case {
    NonzeroExit,
    DelayedOwnedReply,
    ShortTimeout,
    LookupStall,
}

pub(super) const EXPECTED: [Case; 4] = [
    Case::NonzeroExit,
    Case::DelayedOwnedReply,
    Case::ShortTimeout,
    Case::LookupStall,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Receipt {
    Started,
    Terminal { phases_complete: bool },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Inventory {
    NoAttributableStart,
    StartedWithoutTerminal,
    TerminalWithMissingPhase,
    Terminal,
    ConflictingReceipts,
}

pub(super) fn inventory(receipts: &[(Case, Receipt)]) -> [(Case, Inventory); 4] {
    EXPECTED.map(|case| {
        let mut start = false;
        let mut terminal = None;
        for (_, receipt) in receipts.iter().filter(|(observed, _)| *observed == case) {
            match *receipt {
                Receipt::Started if !start => start = true,
                Receipt::Terminal { phases_complete } if terminal.is_none() => {
                    terminal = Some(phases_complete);
                }
                _ => return (case, Inventory::ConflictingReceipts),
            }
        }
        let state = match (start, terminal) {
            (_, Some(true)) => Inventory::Terminal,
            (_, Some(false)) => Inventory::TerminalWithMissingPhase,
            (true, None) => Inventory::StartedWithoutTerminal,
            (false, None) => Inventory::NoAttributableStart,
        };
        (case, state)
    })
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
    fn evidence_qualifies_contradictions_only_with_attributable_inputs() {
        let cutoff = 8_000_000;
        for terminal_at in [cutoff - 1, cutoff, cutoff + 1] {
            // Native terminal-first polling accepts all three; the in-budget
            // positive fixture earns evidence credit only in the first case.
            let in_budget_exit = (terminal_at < cutoff).then_some(SchedulerExit);
            let in_budget_reply = (terminal_at < cutoff).then_some(Ok(()));
            let disposition = if terminal_at < cutoff {
                Disposition::Discrepancy
            } else {
                Disposition::Unqualified
            };
            assert_eq!(compare(in_budget_exit, SchedulerTimeout), disposition);
            assert_eq!(compare(in_budget_reply, Err(SchedulerTimeout)), disposition);
        }
    }

    #[test]
    fn fixed_inventory_accounts_for_every_case_without_capture() {
        assert!(
            inventory(&[])
                .iter()
                .all(|(_, state)| *state == Inventory::NoAttributableStart)
        );
        let unique = inventory(&[
            (Case::NonzeroExit, Receipt::Started),
            (
                Case::DelayedOwnedReply,
                Receipt::Terminal {
                    phases_complete: false,
                },
            ),
            (Case::LookupStall, Receipt::Started),
            (
                Case::LookupStall,
                Receipt::Terminal {
                    phases_complete: true,
                },
            ),
        ]);
        assert_eq!(
            unique.map(|(_, state)| state),
            [
                Inventory::StartedWithoutTerminal,
                Inventory::TerminalWithMissingPhase,
                Inventory::NoAttributableStart,
                Inventory::Terminal,
            ]
        );
        assert_eq!(
            inventory(&[(Case::NonzeroExit, Receipt::Started); 2])[0].1,
            Inventory::ConflictingReceipts
        );
    }

    #[test]
    fn private_phase_records_are_bounded_and_call_scoped() {
        assert_eq!(
            phase_record("call", b"call|ready|17"),
            Some((Phase::Ready, 17))
        );
        for invalid in [
            b"another|ready|17".as_slice(),
            b"call|unknown|17",
            b"call|delay_start|",
            b"call|ready|17|extra",
            &[b'x'; MAX_RECORD_BYTES + 1],
        ] {
            assert!(phase_record("call", invalid).is_none());
        }
        assert_eq!(Phase::ORDER.len(), 4);
        assert_eq!(MAX_RECORDS * MAX_RECORD_BYTES, 4096);
    }
}
