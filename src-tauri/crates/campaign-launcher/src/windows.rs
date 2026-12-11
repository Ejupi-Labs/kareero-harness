use crate::{
    BootstrapFailure, BootstrapStage, Error, Registration, RegistrationState, Result, Scheduler,
    WORKER_ARGUMENT,
    powershell_wait::{PollDecision, decode_reply, poll_decision},
    scheduler_progress::{TimeoutInput, UnavailableSnapshot},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    io::Write,
    os::windows::{ffi::OsStringExt, io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::{Pipes::PeekNamedPipe, SystemInformation::GetSystemDirectoryW};

#[cfg(test)]
mod timing_fixtures;

const SCRIPT: &str = include_str!("task_scheduler.ps1");
const NO_WINDOW: u32 = 0x0800_0000;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(8);
const ENTRY_TIMEOUT: Duration = Duration::from_secs(30);

pub struct WindowsScheduler<'a> {
    profile_identifier: &'a str,
}

impl<'a> WindowsScheduler<'a> {
    pub fn new(profile_identifier: &'a str) -> Self {
        Self { profile_identifier }
    }

    fn call<T: serde::de::DeserializeOwned>(
        &self,
        action: Action,
        expected: Option<&Registration>,
    ) -> std::result::Result<T, BootstrapStage> {
        let request = Request {
            action,
            profile_identifier: self.profile_identifier,
            marker: expected.map(|registration| registration.marker.as_str()),
            executable: expected.map(|registration| registration.worker.executable.as_path()),
            worker_argument: WORKER_ARGUMENT,
        };
        let bytes = serde_json::to_vec(&request).map_err(|_| BootstrapStage::SchedulerRequest)?;
        if bytes.len() > 3500 {
            return Err(BootstrapStage::SchedulerRequest);
        }
        let entry = matches!(action, Action::ObserveWorker);
        let timeout = if entry {
            ENTRY_TIMEOUT
        } else {
            COMMAND_TIMEOUT
        };
        powershell_reply(
            SCRIPT,
            &bytes,
            timeout,
            entry,
            #[cfg(test)]
            None,
        )
    }
}

fn powershell_reply<T: serde::de::DeserializeOwned>(
    script: &str,
    bytes: &[u8],
    timeout: Duration,
    track_entry: bool,
    #[cfg(test)] mut trace: Option<&mut timing_fixtures::NativeTrace>,
) -> std::result::Result<T, BootstrapStage> {
    let script = script
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    let executable = system_powershell().map_err(|_| BootstrapStage::SchedulerLaunch)?;
    #[cfg(test)]
    if let Some(trace) = trace.as_deref_mut() {
        trace.spawn_requested = Some(Instant::now());
    }
    let mut child = Command::new(executable)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-EncodedCommand",
            &STANDARD.encode(script),
        ])
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if track_entry {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .map_err(|_| BootstrapStage::SchedulerLaunch)?;
    #[cfg(test)]
    if let Some(trace) = trace.as_deref_mut() {
        trace.spawned(&mut child);
    }
    let wrote = child.stdin.take().is_some_and(|mut input| {
        input
            .write_all(bytes)
            .and_then(|_| input.write_all(b"\n"))
            .is_ok()
    });
    let origin = Instant::now();
    let deadline = origin + timeout;
    #[cfg(test)]
    if let Some(trace) = trace.as_deref_mut() {
        trace.input = Some((wrote, origin, deadline));
    }
    let failure = if wrote {
        loop {
            let status = child.try_wait();
            #[cfg(test)]
            let observed = trace.as_ref().map(|_| Instant::now());
            #[cfg(test)]
            if let (Some(trace), Some(at), Ok(Some(status))) =
                (trace.as_deref_mut(), observed, &status)
            {
                trace.exit = Some((at, status.code()));
            }
            match poll_decision(
                status.map(|status| status.map(|value| value.success())),
                deadline,
                Instant::now,
            ) {
                PollDecision::ReadReply => {
                    // The writer has exited. Inspect its reply without waiting for
                    // any inherited write handle to close in another process.
                    let mut reply = [0; 512];
                    let stdout = child.stdout.as_ref();
                    #[cfg(test)]
                    let stdout = trace.as_ref().and_then(|trace| trace.stdout()).or(stdout);
                    let reply = stdout.and_then(|pipe| pipe_snapshot(pipe, &mut reply).ok());
                    let outcome = decode_reply(reply);
                    #[cfg(test)]
                    if let Some(trace) = trace.as_deref_mut() {
                        trace.reply = Some((Instant::now(), reply.is_some(), outcome.is_ok()));
                    }
                    return outcome;
                }
                PollDecision::Sleep => thread::sleep(Duration::from_millis(25)),
                PollDecision::ClassifyTimeout {
                    threshold: _threshold,
                } => {
                    #[cfg(test)]
                    if let Some(trace) = trace.as_deref_mut() {
                        let input = timeout_input(trace.progress().or(child.stderr.as_ref()));
                        if let Some(pending) = observed {
                            trace.timeout = Some(timing_fixtures::TimeoutObservation {
                                pending,
                                threshold: _threshold,
                                classified: Instant::now(),
                                input,
                            });
                        }
                        break input.stage();
                    }
                    break timeout_input(child.stderr.as_ref()).stage();
                }
                PollDecision::NonzeroExit => return Err(BootstrapStage::SchedulerExit),
                PollDecision::WaitFailed => break BootstrapStage::SchedulerWait,
            }
        }
    } else {
        BootstrapStage::SchedulerInput
    };
    #[cfg(test)]
    if let Some(trace) = trace.as_deref_mut() {
        trace.kill_requested = Some(Instant::now());
    }
    let kill = child.kill();
    #[cfg(test)]
    if let Some(trace) = trace.as_deref_mut() {
        trace.kill = Some((Instant::now(), kill.is_ok()));
    }
    let reap = child.wait();
    #[cfg(test)]
    if let Some(trace) = trace {
        trace.reap = Some((
            Instant::now(),
            reap.is_ok(),
            reap.as_ref().ok().and_then(std::process::ExitStatus::code),
        ));
    }
    let _ = (kill, reap);
    Err(failure)
}

fn pipe_snapshot<'a>(
    pipe: &impl AsRawHandle,
    buffer: &'a mut [u8],
) -> std::result::Result<&'a [u8], UnavailableSnapshot> {
    let mut read = 0;
    let mut available = 0;
    // The borrowed handle and output buffer remain valid for this non-consuming call.
    let ok = unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            buffer.as_mut_ptr().cast(),
            buffer.len() as u32,
            &mut read,
            &mut available,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(UnavailableSnapshot::ReadFailed);
    }
    if read != available {
        return Err(UnavailableSnapshot::OverLimit);
    }
    Ok(&buffer[..read as usize])
}

fn timeout_input(stderr: Option<&std::process::ChildStderr>) -> TimeoutInput {
    let mut progress = [0; 256];
    match stderr.map(|pipe| pipe_snapshot(pipe, &mut progress)) {
        None => TimeoutInput::Disabled,
        Some(Ok(bytes)) => TimeoutInput::Complete(crate::scheduler_progress::last_stage(bytes)),
        Some(Err(error)) => TimeoutInput::Unavailable(error),
    }
}

fn system_powershell() -> Result<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(Error::SchedulerUnavailable);
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..length]))
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe"))
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Observe,
    ObserveWorker,
    Create,
    Remove,
    Start,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Request<'a> {
    action: Action,
    profile_identifier: &'a str,
    marker: Option<&'a str>,
    executable: Option<&'a Path>,
    worker_argument: &'static str,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reply {
    Ok,
    Owned,
    OwnedDisabled,
    Missing,
    Foreign,
    Unavailable,
    AccessDenied,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Observation {
    Simple(Reply),
    Owned {
        status: RegistrationState,
        #[serde(rename = "lastResult")]
        last_result: u32,
    },
}

fn launcher_error(stage: BootstrapStage) -> Error {
    if stage == BootstrapStage::SchedulerRequest {
        Error::InstallationUnavailable
    } else {
        Error::SchedulerUnavailable
    }
}

impl WindowsScheduler<'_> {
    fn change(&self, action: Action, expected: &Registration) -> Result<()> {
        match self.call(action, Some(expected)).map_err(launcher_error)? {
            Reply::Ok => Ok(()),
            Reply::Foreign => Err(Error::ForeignRegistration),
            _ => Err(Error::SchedulerUnavailable),
        }
    }
}

impl Scheduler for WindowsScheduler<'_> {
    fn observe(&self, expected: Option<&Registration>) -> Result<RegistrationState> {
        self.observation(expected)
            .map(|(state, _)| state)
            .map_err(launcher_error)
    }

    fn observation(
        &self,
        expected: Option<&Registration>,
    ) -> std::result::Result<(RegistrationState, Option<BootstrapFailure>), BootstrapStage> {
        self.call::<Observation>(Action::Observe, expected)?
            .into_state()
    }

    fn create(&self, desired: &Registration) -> Result<()> {
        self.change(Action::Create, desired)
    }

    fn observe_for_entry(
        &self,
        expected: &Registration,
    ) -> std::result::Result<RegistrationState, BootstrapStage> {
        self.call::<Observation>(Action::ObserveWorker, Some(expected))?
            .into_state()
            .map(|(state, _)| state)
    }

    fn remove(&self, expected: &Registration) -> Result<()> {
        self.change(Action::Remove, expected)
    }

    fn start(&self, expected: &Registration) -> Result<()> {
        self.change(Action::Start, expected)
    }
}

impl Observation {
    fn into_state(
        self,
    ) -> std::result::Result<(RegistrationState, Option<BootstrapFailure>), BootstrapStage> {
        let state = match self {
            Observation::Owned {
                status: state @ (RegistrationState::Owned | RegistrationState::OwnedDisabled),
                last_result,
            } => return Ok((state, crate::from_task_result(last_result))),
            Observation::Simple(Reply::Owned) => RegistrationState::Owned,
            Observation::Simple(Reply::OwnedDisabled) => RegistrationState::OwnedDisabled,
            Observation::Simple(Reply::Missing) => RegistrationState::Missing,
            Observation::Simple(Reply::Foreign) => RegistrationState::Foreign,
            Observation::Simple(Reply::Unavailable) => RegistrationState::Unavailable,
            Observation::Simple(Reply::AccessDenied) => {
                return Err(BootstrapStage::SchedulerAccessDenied);
            }
            _ => return Err(BootstrapStage::SchedulerReply),
        };
        Ok((state, None))
    }
}

#[cfg(test)]
#[test]
fn powershell_replies_preserve_protocol_classifications() {
    let response = |script: &str, timeout: Duration| {
        powershell_reply::<Observation>(script, b"{}", timeout, false, None)
            .and_then(Observation::into_state)
    };
    let bound = Duration::from_secs(8);
    assert_eq!(
        response("'unknown_reply'", bound),
        Err(BootstrapStage::SchedulerReply)
    );
    assert_eq!(
        response(r#"'"access_denied"'"#, bound),
        Err(BootstrapStage::SchedulerAccessDenied)
    );
    let failure = BootstrapStage::Lease.exit_code(Duration::from_millis(95));
    let script = format!(r#"'{{"status":"owned","lastResult":{failure}}}'"#);
    let (state, detail) = response(&script, bound).unwrap();
    assert_eq!(state, RegistrationState::Owned);
    assert_eq!(detail.unwrap().stage, BootstrapStage::Lease);
    assert_eq!(detail.unwrap().elapsed_ms, 95);
    let script = script.replace("owned", "foreign");
    assert_eq!(
        response(&script, bound),
        Err(BootstrapStage::SchedulerReply)
    );
}

#[cfg(test)]
#[test]
fn registered_principal_and_trigger_must_both_identify_the_current_sid() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scheduler_identity.ps1");
    let result = Command::new(system_powershell().unwrap())
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(fixture)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
