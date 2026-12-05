use serde::Serialize;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum BootstrapStage {
    LocalDirectory = 20,
    Executable,
    InstalledRelease,
    ControlLock,
    DeviceState,
    SchedulerRequest,
    SchedulerLaunch,
    SchedulerInput,
    SchedulerWait,
    SchedulerTimeout,
    SchedulerExit,
    SchedulerReply,
    SchedulerUnavailable,
    RegistrationMissing,
    RegistrationForeign,
    RegistrationDisabled,
    Lease,
    ActivityRead,
    ActivityWrite,
    WorkerLoop,
    SchedulerAccessDenied,
    SchedulerInputTimeout,
    SchedulerAccountTimeout,
    SchedulerConnectTimeout,
    SchedulerLookupTimeout,
    SchedulerOwnershipTimeout,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapFailure {
    pub stage: BootstrapStage,
    pub elapsed_ms: u16,
}

impl BootstrapStage {
    pub fn exit_code(self, elapsed: Duration) -> i32 {
        let milliseconds = elapsed.as_millis().min(u128::from(u16::MAX)) as i32;
        0x4b00_0000 | ((self as i32) << 16) | milliseconds
    }
}

pub fn from_task_result(code: u32) -> Option<BootstrapFailure> {
    use BootstrapStage::*;
    if code >> 24 != 0x4b {
        return None;
    }
    let stage = [
        LocalDirectory,
        Executable,
        InstalledRelease,
        ControlLock,
        DeviceState,
        SchedulerRequest,
        SchedulerLaunch,
        SchedulerInput,
        SchedulerWait,
        SchedulerTimeout,
        SchedulerExit,
        SchedulerReply,
        SchedulerUnavailable,
        RegistrationMissing,
        RegistrationForeign,
        RegistrationDisabled,
        Lease,
        ActivityRead,
        ActivityWrite,
        WorkerLoop,
        SchedulerAccessDenied,
        SchedulerInputTimeout,
        SchedulerAccountTimeout,
        SchedulerConnectTimeout,
        SchedulerLookupTimeout,
        SchedulerOwnershipTimeout,
    ]
    .into_iter()
    .find(|stage| *stage as u8 == (code >> 16) as u8)?;
    Some(BootstrapFailure {
        stage,
        elapsed_ms: code as u16,
    })
}
