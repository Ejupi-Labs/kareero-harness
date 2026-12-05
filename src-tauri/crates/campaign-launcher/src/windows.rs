use crate::{
    BootstrapFailure, BootstrapStage, Error, Registration, RegistrationState, Result, Scheduler,
    WORKER_ARGUMENT,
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
        powershell_reply(SCRIPT, &bytes, timeout, entry)
    }
}

fn powershell_reply<T: serde::de::DeserializeOwned>(
    script: &str,
    bytes: &[u8],
    timeout: Duration,
    track_entry: bool,
) -> std::result::Result<T, BootstrapStage> {
    let script = script
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    let mut child = Command::new(system_powershell().map_err(|_| BootstrapStage::SchedulerLaunch)?)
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
    let wrote = child.stdin.take().is_some_and(|mut input| {
        input
            .write_all(bytes)
            .and_then(|_| input.write_all(b"\n"))
            .is_ok()
    });
    let deadline = Instant::now() + timeout;
    let failure = if wrote {
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        return Err(BootstrapStage::SchedulerExit);
                    }
                    // The writer has exited. Inspect its reply without waiting for
                    // any inherited write handle to close in another process.
                    let mut reply = [0; 512];
                    let reply = child
                        .stdout
                        .as_ref()
                        .and_then(|pipe| pipe_snapshot(pipe, &mut reply))
                        .ok_or(BootstrapStage::SchedulerReply)?;
                    return serde_json::from_slice(reply)
                        .map_err(|_| BootstrapStage::SchedulerReply);
                }
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
                Ok(None) => break entry_timeout(child.stderr.as_ref()),
                Err(_) => break BootstrapStage::SchedulerWait,
            }
        }
    } else {
        BootstrapStage::SchedulerInput
    };
    let _ = child.kill();
    let _ = child.wait();
    Err(failure)
}

fn pipe_snapshot<'a>(pipe: &impl AsRawHandle, buffer: &'a mut [u8]) -> Option<&'a [u8]> {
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
    (ok != 0 && read == available).then(|| &buffer[..read as usize])
}

fn entry_timeout(stderr: Option<&std::process::ChildStderr>) -> BootstrapStage {
    let mut progress = [0; 256];
    let bytes = stderr
        .and_then(|pipe| pipe_snapshot(pipe, &mut progress))
        .unwrap_or_default();
    let mut stage = BootstrapStage::SchedulerTimeout;
    for record in bytes.split_inclusive(|byte| *byte == b'\n') {
        stage = match record
            .strip_suffix(b"\r\n")
            .or_else(|| record.strip_suffix(b"\n"))
        {
            Some(b"input") => BootstrapStage::SchedulerInputTimeout,
            Some(b"account") => BootstrapStage::SchedulerAccountTimeout,
            Some(b"connect") => BootstrapStage::SchedulerConnectTimeout,
            Some(b"lookup") => BootstrapStage::SchedulerLookupTimeout,
            Some(b"ownership") => BootstrapStage::SchedulerOwnershipTimeout,
            _ => continue,
        };
    }
    stage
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
fn powershell_timeout_exit_and_reply_are_distinct() {
    let response = |script: &str, timeout: Duration| {
        powershell_reply::<Observation>(script, b"{}", timeout, false)
            .and_then(Observation::into_state)
    };
    let bound = Duration::from_secs(8);
    assert_eq!(
        response("Start-Sleep -Seconds 10", Duration::from_millis(50)),
        Err(BootstrapStage::SchedulerTimeout)
    );
    assert_eq!(
        response("exit 7", bound),
        Err(BootstrapStage::SchedulerExit)
    );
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
fn cold_entry_can_finish_after_the_command_budget_and_identifies_a_stalled_phase() {
    let script = r#"
        $request = [Console]::In.ReadLine() | ConvertFrom-Json
        if ($request.action -ne 'observe_worker') { exit 7 }
        Start-Sleep -Milliseconds 8200
        [Console]::WriteLine('"owned"')
    "#;
    let request = br#"{"action":"observe_worker"}"#;
    let started = Instant::now();
    let reply: Observation = powershell_reply(script, request, ENTRY_TIMEOUT, true).unwrap();
    assert_eq!(reply.into_state(), Ok((RegistrationState::Owned, None)));
    assert!(started.elapsed() > COMMAND_TIMEOUT);

    let stall = "[Console]::Error.WriteLine('lookup'); Start-Sleep -Seconds 60";
    let timeout = powershell_reply::<Observation>(stall, request, COMMAND_TIMEOUT, true);
    assert_eq!(timeout.err(), Some(BootstrapStage::SchedulerLookupTimeout));
    let code = BootstrapStage::SchedulerLookupTimeout.exit_code(COMMAND_TIMEOUT);
    let failure = crate::from_task_result(code as u32).unwrap();
    assert_eq!(failure.stage, BootstrapStage::SchedulerLookupTimeout);
    assert_eq!(failure.elapsed_ms, 8000);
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
