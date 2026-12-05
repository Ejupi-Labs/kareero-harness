use crate::{Error, Registration, RegistrationState, Result, Scheduler, WORKER_ARGUMENT};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    io::Write,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

const SCRIPT: &str = include_str!("task_scheduler.ps1");
const NO_WINDOW: u32 = 0x0800_0000;

pub struct WindowsScheduler<'a> {
    profile_identifier: &'a str,
}

impl<'a> WindowsScheduler<'a> {
    pub fn new(profile_identifier: &'a str) -> Self {
        Self { profile_identifier }
    }

    fn call(&self, action: Action, expected: Option<&Registration>) -> Result<Reply> {
        let request = Request {
            action,
            profile_identifier: self.profile_identifier,
            marker: expected.map(|registration| registration.marker.as_str()),
            executable: expected.map(|registration| registration.worker.executable.as_path()),
            worker_argument: WORKER_ARGUMENT,
        };
        let bytes = serde_json::to_vec(&request).map_err(|_| Error::SchedulerUnavailable)?;
        if bytes.len() > 3500 {
            return Err(Error::InstallationUnavailable);
        }
        let script = SCRIPT
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        let mut child = Command::new(system_powershell()?)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-EncodedCommand",
                &STANDARD.encode(script),
            ])
            .creation_flags(NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Error::SchedulerUnavailable)?;
        let wrote = child
            .stdin
            .take()
            .is_some_and(|mut input| input.write_all(&bytes).is_ok());
        let deadline = Instant::now() + Duration::from_secs(8);
        if wrote {
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => {
                        let output = child
                            .wait_with_output()
                            .map_err(|_| Error::SchedulerUnavailable)?;
                        if !output.status.success() || output.stdout.len() > 512 {
                            return Err(Error::SchedulerUnavailable);
                        }
                        return serde_json::from_slice(&output.stdout)
                            .map_err(|_| Error::SchedulerUnavailable);
                    }
                    Ok(None) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(25))
                    }
                    _ => break,
                }
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        Err(Error::SchedulerUnavailable)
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
}

impl WindowsScheduler<'_> {
    fn change(&self, action: Action, expected: &Registration) -> Result<()> {
        match self.call(action, Some(expected))? {
            Reply::Ok => Ok(()),
            Reply::Foreign => Err(Error::ForeignRegistration),
            _ => Err(Error::SchedulerUnavailable),
        }
    }
}

impl Scheduler for WindowsScheduler<'_> {
    fn observe(&self, expected: Option<&Registration>) -> Result<RegistrationState> {
        Ok(match self.call(Action::Observe, expected)? {
            Reply::Owned => RegistrationState::Owned,
            Reply::OwnedDisabled => RegistrationState::OwnedDisabled,
            Reply::Missing => RegistrationState::Missing,
            Reply::Foreign => RegistrationState::Foreign,
            Reply::Unavailable | Reply::Ok => RegistrationState::Unavailable,
        })
    }

    fn create(&self, desired: &Registration) -> Result<()> {
        self.change(Action::Create, desired)
    }

    fn remove(&self, expected: &Registration) -> Result<()> {
        self.change(Action::Remove, expected)
    }

    fn start(&self, expected: &Registration) -> Result<()> {
        self.change(Action::Start, expected)
    }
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
