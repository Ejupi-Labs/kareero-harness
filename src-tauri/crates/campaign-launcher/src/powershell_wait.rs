use crate::BootstrapStage;
use serde::de::DeserializeOwned;

pub(super) enum PollDecision<T> {
    ReadReply,
    Sleep,
    ClassifyTimeout { threshold: T },
    NonzeroExit,
    WaitFailed,
}

/// The supplied clock is consulted only for a still-pending child.
pub(super) fn poll_decision<T: Ord>(
    status: std::io::Result<Option<bool>>,
    deadline: T,
    now: impl FnOnce() -> T,
) -> PollDecision<T> {
    match status {
        Ok(Some(true)) => PollDecision::ReadReply,
        Ok(Some(false)) => PollDecision::NonzeroExit,
        Err(_) => PollDecision::WaitFailed,
        Ok(None) => {
            let threshold = now();
            if threshold < deadline {
                PollDecision::Sleep
            } else {
                PollDecision::ClassifyTimeout { threshold }
            }
        }
    }
}

pub(super) fn decode_reply<T: DeserializeOwned>(
    snapshot: Option<&[u8]>,
) -> Result<T, BootstrapStage> {
    snapshot
        .and_then(|bytes| serde_json::from_slice(bytes).ok())
        .ok_or(BootstrapStage::SchedulerReply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn terminal_success_nonzero_and_wait_error_precede_cutoff_and_reply_decode() {
        let cutoff = 100;
        for at in [cutoff - 1, cutoff, cutoff + 1] {
            let clock_reads = Cell::new(0);
            let clock = || {
                clock_reads.set(clock_reads.get() + 1);
                at
            };
            assert!(matches!(
                poll_decision(Ok(Some(true)), cutoff, clock),
                PollDecision::ReadReply
            ));
            assert_eq!(
                decode_reply::<String>(Some(br#""owned""#)),
                Ok("owned".to_owned())
            );
            assert_eq!(
                decode_reply::<String>(Some(b"invalid")),
                Err(BootstrapStage::SchedulerReply)
            );
            assert_eq!(
                decode_reply::<String>(None),
                Err(BootstrapStage::SchedulerReply)
            );
            assert!(matches!(
                poll_decision(Ok(Some(false)), cutoff, clock),
                PollDecision::NonzeroExit
            ));
            assert!(matches!(
                poll_decision(
                    Err(std::io::Error::other("failed test poll")),
                    cutoff,
                    clock
                ),
                PollDecision::WaitFailed
            ));
            assert_eq!(
                clock_reads.get(),
                0,
                "terminal observations do not consult the cutoff"
            );
        }
    }

    #[test]
    fn pending_poll_sleeps_before_cutoff_and_classifies_at_or_after_cutoff() {
        let cutoff = 100;
        assert!(matches!(
            poll_decision(Ok(None), cutoff, || cutoff - 1),
            PollDecision::Sleep
        ));
        for at in [cutoff, cutoff + 1] {
            assert!(
                matches!(poll_decision(Ok(None), cutoff, || at), PollDecision::ClassifyTimeout { threshold } if threshold == at)
            );
        }
    }
}
