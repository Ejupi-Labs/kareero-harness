use crate::BootstrapStage;

#[derive(Clone, Copy)]
pub(super) enum UnavailableSnapshot {
    ReadFailed,
    OverLimit,
}

#[derive(Clone, Copy)]
pub(super) enum TimeoutInput {
    Disabled,
    Unavailable(UnavailableSnapshot),
    Complete(Option<BootstrapStage>),
}

impl TimeoutInput {
    pub(super) fn stage(self) -> BootstrapStage {
        match self {
            Self::Complete(Some(stage)) => stage,
            Self::Disabled
            | Self::Unavailable(UnavailableSnapshot::ReadFailed | UnavailableSnapshot::OverLimit)
            | Self::Complete(None) => BootstrapStage::SchedulerTimeout,
        }
    }
}

pub(super) fn last_stage(bytes: &[u8]) -> Option<BootstrapStage> {
    bytes
        .split_inclusive(|byte| *byte == b'\n')
        .rev()
        .find_map(|record| {
            match record
                .strip_suffix(b"\r\n")
                .or_else(|| record.strip_suffix(b"\n"))
            {
                Some(b"input") => Some(BootstrapStage::SchedulerInputTimeout),
                Some(b"account") => Some(BootstrapStage::SchedulerAccountTimeout),
                Some(b"connect") => Some(BootstrapStage::SchedulerConnectTimeout),
                Some(b"lookup") => Some(BootstrapStage::SchedulerLookupTimeout),
                Some(b"ownership") => Some(BootstrapStage::SchedulerOwnershipTimeout),
                _ => None,
            }
        })
}
