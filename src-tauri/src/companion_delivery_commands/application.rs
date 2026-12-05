use super::{ApplicationChange, Error, LiveApplication, Selection, installed_cli};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    os::windows::process::CommandExt,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
use uuid::Uuid;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const LIMIT: usize = 16 * 1024;
const UNAVAILABLE: &str = "companion_unavailable";

pub(super) struct Host {
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
    session_id: Uuid,
    expires_at: i64,
}

impl Drop for Host {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

fn response(input: &mut impl Read) -> Result<Result<Value, Error>, Error> {
    let unavailable = || Error::new(UNAVAILABLE);
    let mut size = [0; 4];
    input.read_exact(&mut size).map_err(|_| unavailable())?;
    let size = u32::from_le_bytes(size) as usize;
    if !(1..=LIMIT).contains(&size) {
        return Err(unavailable());
    }
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes).map_err(|_| unavailable())?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
    let object = value
        .as_object()
        .filter(|o| o.len() == 2)
        .ok_or_else(unavailable)?;
    match object.get("ok").and_then(Value::as_bool) {
        Some(true) => Ok(Ok(object.get("value").ok_or_else(unavailable)?.clone())),
        Some(false) => {
            let error = object.get("error").ok_or_else(unavailable)?;
            let code = match error["code"].as_str() {
                Some("application_review_changed") => "application_review_changed",
                Some("duplicate_application") => "duplicate_application",
                Some("history_review_required") => "history_review_required",
                Some("mandate_unavailable") => "mandate_unavailable",
                Some("request_conflict") => "request_conflict",
                Some("stale_revision") => "stale_revision",
                Some("store_unavailable") => "store_unavailable",
                Some("write_outcome_unknown") => "write_outcome_unknown",
                Some("validation") => "validation",
                _ => UNAVAILABLE,
            };
            Ok(Err(Error::from_host(code, error["revision"].as_u64())))
        }
        None => Err(unavailable()),
    }
}

fn send(mut output: impl Write, value: &impl Serialize) -> Result<(), Error> {
    let buffer = serde_json::to_vec(value).map_err(|_| Error::new("validation"))?;
    if !(1..=LIMIT).contains(&buffer.len()) {
        return Err(Error::new("validation"));
    }
    output
        .write_all(&(buffer.len() as u32).to_le_bytes())
        .and_then(|_| output.write_all(&buffer))
        .and_then(|_| output.flush())
        .map_err(|_| Error::new(UNAVAILABLE))
}

fn inspect(review: &Value) -> Result<Value, Error> {
    let unavailable = || Error::new(UNAVAILABLE);
    let (_, _, cli) = installed_cli()?;
    let bytes = serde_json::to_vec(review).map_err(|_| unavailable())?;
    if bytes.len() > LIMIT {
        return Err(Error::new("validation"));
    }
    let mut child = Command::new(cli)
        .args(["browser-session", "inspect-application-form"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| unavailable())?;
    let entered = child
        .stdin
        .take()
        .is_some_and(|mut input| input.write_all(&bytes).is_ok());
    if !entered {
        let _ = child.kill();
        let _ = child.wait();
        return Err(unavailable());
    }
    let reply = child.wait_with_output().map_err(|_| unavailable())?;
    if !reply.status.success() || reply.stdout.len() > LIMIT {
        return Err(unavailable());
    }
    serde_json::from_slice(&reply.stdout).map_err(|_| unavailable())
}

impl Host {
    fn active(&mut self) -> bool {
        self.expires_at > time::OffsetDateTime::now_utc().unix_timestamp()
            && self.child.try_wait().ok().flatten().is_none()
    }

    fn open(selection: &Selection) -> Result<(Self, Value), Error> {
        let unavailable = || Error::new(UNAVAILABLE);
        let (_, _, cli) = installed_cli()?;
        let mut child = Command::new(cli)
            .args(["browser-session", "deliver-reviewed-application"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|_| unavailable())?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(unavailable());
        };
        let mut host = Self {
            child,
            input,
            output,
            session_id: Uuid::nil(),
            expires_at: 0,
        };
        send(&mut host.input, selection)?;
        let opened = response(&mut host.output)??;
        host.session_id =
            serde_json::from_value(opened["sessionId"].clone()).map_err(|_| unavailable())?;
        host.expires_at = opened["expiresAt"].as_i64().ok_or_else(unavailable)?;
        if host.session_id.get_version_num() != 4 || !host.active() {
            return Err(unavailable());
        }
        Ok((host, opened))
    }
}

pub(super) fn request(state: &LiveApplication, change: ApplicationChange) -> Result<Value, Error> {
    let mut host = state.host.lock().map_err(|_| Error::new(UNAVAILABLE))?;
    let (session, command, terminal) = match change {
        ApplicationChange::Inspect {
            reference,
            assessment_id,
            request_id,
            review_digest,
        } => {
            if host.as_mut().is_some_and(Host::active) {
                return Err(Error::new("companion_session_active"));
            }
            return inspect(&json!({"version":1,"reference":reference,
                "assessmentId":assessment_id,"requestId":request_id,"reviewDigest":review_digest}));
        }
        ApplicationChange::Open { selection } => {
            if host.as_mut().is_some_and(Host::active) {
                return Err(Error::new("companion_session_active"));
            }
            let (started, opened) = Host::open(&selection)?;
            *host = Some(started);
            return Ok(opened);
        }
        ApplicationChange::Review {
            session_id,
            choices,
        } => (
            session_id,
            json!({"action":"review","choices":choices}),
            false,
        ),
        ApplicationChange::Place {
            session_id,
            approval,
        } => (
            session_id,
            json!({"action":"place","approval":approval}),
            false,
        ),
        ApplicationChange::Submit {
            session_id,
            approval,
        } => (
            session_id,
            json!({"action":"submit","approval":approval}),
            true,
        ),
        ApplicationChange::Stop {
            session_id,
            approval,
        } => (
            session_id,
            json!({"action":"stop","approval":approval}),
            true,
        ),
    };
    let active = host
        .as_mut()
        .filter(|active| active.session_id == session)
        .ok_or_else(|| Error::new("companion_session_unavailable"))?;
    let result = send(&mut active.input, &command).and_then(|_| response(&mut active.output));
    if terminal || result.is_err() {
        *host = None;
    }
    result?
}
