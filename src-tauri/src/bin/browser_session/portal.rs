use super::{Frame, MAX_FRAME, PortalPurpose, invalid, on_origin, windows::Pipe, write_frame};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use kareero_lib::portal_credentials::{
    Failure,
    broker::{
        Activation, Browser, CredentialFrame, Dispatch, FillResult, Preflight, ReadyFrame,
        RegistrationEvidence,
    },
};
use serde::{Deserialize, Serialize, de::IgnoredAny};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};
use std::time::{Duration, Instant};
use uuid::Uuid;
use zeroize::Zeroizing;

const SESSION_MS: i64 = 90_000;
const COMMAND_MS: i64 = 30_000;
const FILE_LIMIT: usize = 1_048_576;
const CHUNK_BYTES: usize = 4096;

pub(super) fn utc_ms() -> i64 {
    i64::try_from(time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000)
        .unwrap_or(i64::MAX)
}

fn id(value: Uuid) -> bool {
    value.get_version_num() == 4 && value.get_variant() == uuid::Variant::RFC4122
}

#[derive(Clone, Copy)]
struct Deadline {
    utc: i64,
    monotonic: Instant,
}

impl Deadline {
    fn new(utc: i64, maximum: i64) -> io::Result<Self> {
        let remaining = utc.saturating_sub(utc_ms());
        if !(1..=maximum).contains(&remaining) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(Self {
            utc,
            monotonic: Instant::now() + Duration::from_millis(remaining as u64),
        })
    }

    fn check(&self) -> io::Result<()> {
        if utc_ms() >= self.utc || Instant::now() >= self.monotonic {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }
}

pub(super) struct Binding {
    id: Uuid,
    grant: u32,
    next: u32,
    deadline: Deadline,
    ready: Option<Ready>,
    hosted: bool,
}

#[derive(Clone, Copy)]
struct Ready {
    action: Uuid,
    id: Uuid,
    deadline: Deadline,
}

impl Binding {
    pub(super) fn from_frame(frame: &Frame) -> io::Result<Self> {
        let Frame::PortalAttached {
            version: 1,
            session_id,
            grant_revision,
            expires_at,
            purpose,
            selection_digest,
        } = frame
        else {
            return Err(invalid());
        };
        let hosted = *purpose == Some(PortalPurpose::HostedApplication);
        if !id(*session_id)
            || *grant_revision == 0
            || match selection_digest {
                Some(digest) => {
                    !hosted
                        || digest.len() != 64
                        || !digest
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                }
                None => hosted,
            }
        {
            return Err(invalid());
        }
        Ok(Self {
            id: *session_id,
            grant: *grant_revision,
            next: 1,
            deadline: Deadline::new(*expires_at, SESSION_MS)?,
            ready: None,
            hosted,
        })
    }

    fn match_request(
        &self,
        session: Uuid,
        revision: u32,
        seq: u32,
        action: Uuid,
    ) -> io::Result<()> {
        self.deadline.check()?;
        if session != self.id || revision != self.grant || seq != self.next || !id(action) {
            return Err(invalid());
        }
        Ok(())
    }

    fn allow(&mut self, frame: Request) -> io::Result<Pending> {
        if self.hosted && !matches!(&frame, Request::PortalCommand { .. }) {
            return Err(invalid());
        }
        let (kind, action, deadline) = match frame {
            Request::PortalCommand {
                version: 1,
                session_id,
                grant_revision,
                seq,
                action_id,
                deadline,
            } if self.ready.is_none() => {
                self.match_request(session_id, grant_revision, seq, action_id)?;
                (
                    ReplyKind::Portal,
                    action_id,
                    Deadline::new(deadline, COMMAND_MS)?,
                )
            }
            Request::CredentialPreflight {
                session_id,
                grant_revision,
                seq,
                action_id,
                deadline,
            } if self.ready.is_none() => {
                self.match_request(session_id, grant_revision, seq, action_id)?;
                (
                    ReplyKind::Ready,
                    action_id,
                    Deadline::new(deadline, COMMAND_MS)?,
                )
            }
            Request::CredentialFill {
                session_id,
                grant_revision,
                seq,
                action_id,
                ready_ref,
            } => {
                self.match_request(session_id, grant_revision, seq, action_id)?;
                let ready = self.ready.take().ok_or_else(invalid)?;
                if ready.action != action_id || ready.id != ready_ref {
                    return Err(invalid());
                }
                (ReplyKind::Filled, action_id, ready.deadline)
            }
            _ => return Err(invalid()),
        };
        if deadline.utc > self.deadline.utc {
            return Err(invalid());
        }
        deadline.check()?;
        Ok(Pending {
            kind,
            action,
            seq: self.next,
            deadline,
        })
    }

    fn finish(&mut self, result: Reply, pending: Pending) -> io::Result<()> {
        pending.deadline.check()?;
        self.deadline.check()?;
        match result {
            Reply::PortalResult {
                version: 1,
                session_id,
                grant_revision,
                seq,
                action_id,
                _result: _,
            } if pending.kind == ReplyKind::Portal
                && grant_revision == self.grant
                && (session_id, seq, action_id) == (self.id, pending.seq, pending.action) => {}
            Reply::CredentialReady {
                session_id,
                seq,
                action_id,
                ready_ref,
            } if pending.kind == ReplyKind::Ready
                && (session_id, seq, action_id) == (self.id, pending.seq, pending.action)
                && id(ready_ref) =>
            {
                self.ready = Some(Ready {
                    action: action_id,
                    id: ready_ref,
                    deadline: pending.deadline,
                });
            }
            Reply::CredentialResult {
                session_id,
                seq,
                action_id,
                _outcome: _,
                _reason: _,
            } if pending.kind == ReplyKind::Filled
                && (session_id, seq, action_id) == (self.id, pending.seq, pending.action) => {}
            _ => return Err(invalid()),
        }
        self.next = self.next.checked_add(1).ok_or_else(invalid)?;
        Ok(())
    }
}

enum Request {
    PortalCommand {
        version: u8,
        session_id: Uuid,
        grant_revision: u32,
        seq: u32,
        action_id: Uuid,
        deadline: i64,
    },
    CredentialPreflight {
        session_id: Uuid,
        grant_revision: u32,
        seq: u32,
        action_id: Uuid,
        deadline: i64,
    },
    CredentialFill {
        session_id: Uuid,
        grant_revision: u32,
        seq: u32,
        action_id: Uuid,
        ready_ref: Uuid,
    },
}

#[derive(Deserialize)]
struct RequestTag {
    #[serde(rename = "type")]
    kind: RequestKind,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RequestKind {
    PortalCommand,
    CredentialPreflight,
    CredentialFill,
}

fn request(packet: &[u8]) -> io::Result<Request> {
    // Struct deserialization skips ignored fields in the original buffer.
    // Internally tagged enums can buffer string values before ignoring them.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Command {
        #[serde(rename = "type")]
        _kind: RequestKind,
        version: u8,
        session_id: Uuid,
        grant_revision: u32,
        seq: u32,
        action_id: Uuid,
        deadline: i64,
        #[serde(rename = "action")]
        _action: IgnoredAny,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Preflight {
        #[serde(rename = "type")]
        _kind: RequestKind,
        session_id: Uuid,
        grant_revision: u32,
        seq: u32,
        action_id: Uuid,
        deadline: i64,
        #[serde(rename = "attemptRef")]
        attempt_ref: Uuid,
        #[serde(rename = "purpose")]
        _purpose: IgnoredAny,
        page_ref: Uuid,
        #[serde(rename = "identity")]
        _identity: IgnoredAny,
        witness_ref: Uuid,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Fill {
        #[serde(rename = "type")]
        _kind: RequestKind,
        session_id: Uuid,
        grant_revision: u32,
        seq: u32,
        action_id: Uuid,
        ready_ref: Uuid,
        #[serde(rename = "password")]
        _password: IgnoredAny,
    }

    let tag: RequestTag = serde_json::from_slice(packet).map_err(|_| invalid())?;
    Ok(match tag.kind {
        RequestKind::PortalCommand => {
            let frame: Command = serde_json::from_slice(packet).map_err(|_| invalid())?;
            Request::PortalCommand {
                version: frame.version,
                session_id: frame.session_id,
                grant_revision: frame.grant_revision,
                seq: frame.seq,
                action_id: frame.action_id,
                deadline: frame.deadline,
            }
        }
        RequestKind::CredentialPreflight => {
            let frame: Preflight = serde_json::from_slice(packet).map_err(|_| invalid())?;
            if !id(frame.attempt_ref) || !id(frame.page_ref) || !id(frame.witness_ref) {
                return Err(invalid());
            }
            Request::CredentialPreflight {
                session_id: frame.session_id,
                grant_revision: frame.grant_revision,
                seq: frame.seq,
                action_id: frame.action_id,
                deadline: frame.deadline,
            }
        }
        RequestKind::CredentialFill => {
            let frame: Fill = serde_json::from_slice(packet).map_err(|_| invalid())?;
            Request::CredentialFill {
                session_id: frame.session_id,
                grant_revision: frame.grant_revision,
                seq: frame.seq,
                action_id: frame.action_id,
                ready_ref: frame.ready_ref,
            }
        }
    })
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Reply {
    PortalResult {
        version: u8,
        session_id: Uuid,
        grant_revision: u32,
        seq: u32,
        action_id: Uuid,
        #[serde(rename = "result")]
        _result: IgnoredAny,
    },
    CredentialReady {
        session_id: Uuid,
        seq: u32,
        action_id: Uuid,
        ready_ref: Uuid,
    },
    CredentialResult {
        session_id: Uuid,
        seq: u32,
        action_id: Uuid,
        #[serde(rename = "outcome")]
        _outcome: IgnoredAny,
        #[serde(rename = "reason")]
        _reason: Option<IgnoredAny>,
    },
}

#[derive(PartialEq, Eq)]
enum ReplyKind {
    Portal,
    Ready,
    Filled,
}

struct Pending {
    kind: ReplyKind,
    action: Uuid,
    seq: u32,
    deadline: Deadline,
}

fn read_packet(source: &mut impl Read) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
    let mut prefix = [0; 4];
    if source.read(&mut prefix[..1])? == 0 {
        return Ok(None);
    }
    source.read_exact(&mut prefix[1..])?;
    let length = u32::from_ne_bytes(prefix) as usize;
    if !(1..=MAX_FRAME).contains(&length) {
        return Err(invalid());
    }
    let mut payload = Zeroizing::new(vec![0; length]);
    source.read_exact(&mut payload)?;
    Ok(Some(payload))
}

fn write_packet(destination: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    destination.write_all(&(payload.len() as u32).to_ne_bytes())?;
    destination.write_all(payload)?;
    destination.flush()
}

pub(super) fn relay(
    mut binding: Binding,
    worker: &mut (impl Read + Write),
    browser: &mut impl Read,
    output: &mut impl Write,
    prove_registration: impl Fn() -> io::Result<()>,
) -> io::Result<()> {
    while let Some(packet) = read_packet(worker)? {
        let command = request(&packet)?;
        let pending = binding.allow(command)?;
        prove_registration()?;
        pending.deadline.check()?;
        binding.deadline.check()?;
        write_packet(output, &packet)?;
        drop(packet);
        let reply = read_packet(browser)?.ok_or(io::ErrorKind::UnexpectedEof)?;
        binding.finish(
            serde_json::from_slice(&reply).map_err(|_| invalid())?,
            pending,
        )?;
        write_packet(worker, &reply)?;
    }
    Ok(())
}

pub(super) struct Client<'a> {
    pipe: &'a mut Pipe,
    binding: Binding,
    origin: &'a str,
    healthy: bool,
    registration_status: Option<String>,
}

pub(super) struct Attachment<'a> {
    pub route: &'a Value,
    pub control_id: &'a str,
    pub witness: &'a str,
    pub file: &'a Value,
    pub bytes: &'a [u8],
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum AttachmentAction<'a> {
    FileBegin {
        transfer_id: Uuid,
        route: &'a Value,
        control_id: &'a str,
        witness: &'a str,
        file: &'a Value,
    },
    FileChunk {
        transfer_id: Uuid,
        offset: usize,
        data: &'a str,
    },
    FileFinish {
        transfer_id: Uuid,
    },
}

fn transfer_attachment(
    attachment: Attachment<'_>,
    mut send: impl FnMut(AttachmentAction<'_>) -> io::Result<Value>,
) -> io::Result<()> {
    let Attachment {
        route,
        control_id,
        witness,
        file,
        bytes,
    } = attachment;
    if bytes.is_empty()
        || bytes.len() > FILE_LIMIT
        || file["size"].as_u64() != Some(bytes.len() as u64)
        || file["sha256"].as_str() != Some(format!("{:x}", Sha256::digest(bytes)).as_str())
    {
        return Err(invalid());
    }

    let transfer_id = Uuid::new_v4();
    let begin = send(AttachmentAction::FileBegin {
        transfer_id,
        route,
        control_id,
        witness,
        file,
    })?;
    if begin != json!({"outcome":"transfer_started"}) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut offset = 0;
    for chunk in bytes.chunks(CHUNK_BYTES) {
        let data = Zeroizing::new(STANDARD.encode(chunk));
        let received = send(AttachmentAction::FileChunk {
            transfer_id,
            offset,
            data: data.as_str(),
        })?;
        offset += chunk.len();
        if received != json!({"outcome":"chunk_received","bytes":offset}) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    if send(AttachmentAction::FileFinish { transfer_id })?
        != json!({"outcome":"placement_attempted"})
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PortalCommand<T> {
    #[serde(rename = "type")]
    kind: &'static str,
    version: u8,
    session_id: Uuid,
    grant_revision: u32,
    seq: u32,
    action_id: Uuid,
    deadline: i64,
    action: T,
}

impl<'a> Client<'a> {
    pub(super) fn begin(
        pipe: &'a mut Pipe,
        origin: &'a str,
        session_id: Uuid,
        grant_revision: u32,
        expires_at: i64,
        registration_status: Option<String>,
    ) -> io::Result<Self> {
        if registration_status
            .as_deref()
            .is_some_and(|url| !on_origin(url, origin))
        {
            return Err(invalid());
        }
        let frame = Frame::PortalAttached {
            version: 1,
            session_id,
            grant_revision,
            expires_at,
            purpose: None,
            selection_digest: None,
        };
        Self::begin_bound(pipe, origin, frame, registration_status)
    }

    pub(super) fn begin_hosted(
        pipe: &'a mut Pipe,
        origin: &'a str,
        session_id: Uuid,
        expires_at: i64,
        selection_digest: String,
    ) -> io::Result<Self> {
        let frame = Frame::PortalAttached {
            version: 1,
            session_id,
            grant_revision: 1,
            expires_at,
            purpose: Some(PortalPurpose::HostedApplication),
            selection_digest: Some(selection_digest),
        };
        Self::begin_bound(pipe, origin, frame, None)
    }

    fn begin_bound(
        pipe: &'a mut Pipe,
        origin: &'a str,
        frame: Frame,
        registration_status: Option<String>,
    ) -> io::Result<Self> {
        let binding = Binding::from_frame(&frame)?;
        write_frame(&mut *pipe, &frame)?;
        Ok(Self {
            pipe,
            binding,
            origin,
            healthy: true,
            registration_status,
        })
    }

    pub(super) fn next(&self) -> u32 {
        self.binding.next
    }

    fn exchange(
        &mut self,
        pending: Pending,
        write: impl FnOnce(&mut Pipe) -> io::Result<()>,
    ) -> io::Result<Zeroizing<Vec<u8>>> {
        if !self.healthy {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.healthy = false;
        pending.deadline.check()?;
        self.binding.deadline.check()?;
        let original = self.pipe.limit_until(pending.deadline.monotonic);
        let result = (|| {
            write(self.pipe)?;
            let reply = read_packet(self.pipe)?.ok_or(io::ErrorKind::UnexpectedEof)?;
            self.binding.finish(
                serde_json::from_slice(&reply).map_err(|_| invalid())?,
                pending,
            )?;
            Ok(reply)
        })();
        self.pipe.restore_deadline(original);
        self.healthy = result.is_ok();
        result
    }

    fn send(&mut self, value: &impl Serialize) -> io::Result<Zeroizing<Vec<u8>>> {
        if !self.healthy {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let payload = Zeroizing::new(serde_json::to_vec(value)?);
        if payload.len() > MAX_FRAME {
            return Err(invalid());
        }
        let pending = self.binding.allow(request(&payload)?)?;
        self.exchange(pending, |pipe| write_packet(pipe, &payload))
    }

    pub(super) fn command(
        &mut self,
        action: impl Serialize,
        action_id: Uuid,
        deadline: i64,
    ) -> io::Result<Value> {
        let response = self.send(&PortalCommand {
            kind: "portal_command",
            version: 1,
            session_id: self.binding.id,
            grant_revision: self.binding.grant,
            seq: self.next(),
            action_id,
            deadline,
            action,
        })?;
        let mut reply: Value = serde_json::from_slice(&response)?;
        Ok(reply.get_mut("result").ok_or_else(invalid)?.take())
    }

    pub(super) fn upload_attachment(
        &mut self,
        attachment: Attachment<'_>,
        deadline: i64,
    ) -> io::Result<()> {
        let span = Deadline::new(deadline, COMMAND_MS)?;
        let result = transfer_attachment(attachment, |action| {
            span.check()?;
            self.command(action, Uuid::new_v4(), deadline)
        });
        if result.is_err() {
            self.healthy = false;
        }
        result
    }

    pub(super) fn submit_with_admission(
        &mut self,
        route: &Value,
        command: Value,
        confirmation_url: &str,
        deadline: i64,
        admit: impl FnOnce(&mut dyn FnMut() -> io::Result<()>) -> io::Result<()>,
    ) -> io::Result<io::Result<Value>> {
        let deadline = Deadline::new(deadline, COMMAND_MS)?;
        deadline.check()?;
        self.binding.deadline.check()?;
        if !self.healthy
            || route["intent"] != "submit"
            || command["kind"] != "submit"
            || !on_origin(confirmation_url, self.origin)
        {
            return Err(invalid());
        }
        let action = json!({
            "kind":"form", "route":route, "command":command, "confirmationUrl":confirmation_url
        });
        once_admitted(admit, || {
            deadline.check()?;
            self.command(action, Uuid::new_v4(), deadline.utc)
        })
    }

    pub(super) fn receipt(
        &mut self,
        url: &str,
        attempt: Uuid,
        deadline: i64,
    ) -> io::Result<Option<Uuid>> {
        if !on_origin(url, self.origin) || !id(attempt) {
            return Err(invalid());
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Confirmed {
            outcome: String,
            attempt_ref: Uuid,
            evidence_ref: Uuid,
        }
        let result = self.command(
            json!({"kind":"receipt","url":url,"attemptRef":attempt}),
            Uuid::new_v4(),
            deadline,
        )?;
        if result == json!({"outcome":"unavailable"}) {
            return Ok(None);
        }
        let received: Confirmed = serde_json::from_value(result)?;
        if received.outcome != "confirmed"
            || received.attempt_ref != attempt
            || !id(received.evidence_ref)
        {
            self.healthy = false;
            return Err(invalid());
        }
        Ok(Some(received.evidence_ref))
    }
}

fn once_admitted<T>(
    admit: impl FnOnce(&mut dyn FnMut() -> io::Result<()>) -> io::Result<()>,
    activate: impl FnOnce() -> io::Result<T>,
) -> io::Result<io::Result<T>> {
    let mut activate = Some(activate);
    let mut reply = None;
    admit(&mut || {
        let run = activate.take().ok_or_else(invalid)?;
        reply = Some(run());
        Ok(())
    })?;
    reply.ok_or_else(invalid)
}

impl Browser for Client<'_> {
    fn preflight(&mut self, frame: &Preflight<'_>) -> Result<ReadyFrame, Failure> {
        let packet = self.send(frame).map_err(|_| Failure::StalePage)?;
        serde_json::from_slice(&packet).map_err(|_| Failure::StalePage)
    }

    fn fill(&mut self, frame: CredentialFrame<'_>) -> Result<FillResult, Failure> {
        let session_id =
            Uuid::parse_str(&frame.session().session_id).map_err(|_| Failure::ScopeMismatch)?;
        let action_id = Uuid::parse_str(frame.action_id()).map_err(|_| Failure::ScopeMismatch)?;
        let ready_ref = Uuid::parse_str(frame.ready_ref()).map_err(|_| Failure::StalePage)?;
        if self
            .binding
            .ready
            .is_none_or(|ready| ready.deadline.utc != frame.deadline())
        {
            return Err(Failure::StalePage);
        }
        let pending = self
            .binding
            .allow(Request::CredentialFill {
                session_id,
                grant_revision: frame.session().grant_revision,
                seq: frame.seq(),
                action_id,
                ready_ref,
            })
            .map_err(|_| Failure::StalePage)?;
        let packet = self
            .exchange(pending, |pipe| frame.write_native(pipe))
            .map_err(|_| Failure::Uncertain)?;
        serde_json::from_slice(&packet).map_err(|_| Failure::Uncertain)
    }

    fn activate_registration(
        &mut self,
        dispatch: &Dispatch,
        attempt_ref: &str,
    ) -> Result<Activation, Failure> {
        let Some(url) = self.registration_status.clone() else {
            return Err(Failure::AuthorityRequired);
        };
        let attempt = Uuid::parse_str(attempt_ref).map_err(|_| Failure::ScopeMismatch)?;
        let action = Uuid::parse_str(&dispatch.action_id).map_err(|_| Failure::ScopeMismatch)?;
        if !id(attempt)
            || dispatch.seq != self.next()
            || dispatch.form.session.session_id != self.binding.id.to_string()
            || dispatch.form.session.grant_revision != self.binding.grant
            || !on_origin(&dispatch.form.destination, self.origin)
            || dispatch.form.identity.origin != self.origin
        {
            return Err(Failure::ScopeMismatch);
        }
        let result = self.command(json!({"kind":"registration_activate","attemptRef":attempt,
            "witnessRef":dispatch.form.witness_ref,"destination":dispatch.form.destination,"confirmationUrl":url}),
            action, dispatch.deadline).map_err(|_| Failure::Uncertain)?;
        if result != json!({"outcome":"activation_attempted","url":url}) {
            return Ok(Activation::Uncertain);
        }
        let Some(evidence) = self
            .receipt(&url, attempt, dispatch.deadline)
            .map_err(|_| Failure::Uncertain)?
        else {
            return Ok(Activation::Uncertain);
        };
        Ok(Activation::Verified(RegistrationEvidence {
            attempt_ref: attempt.to_string(),
            identity: dispatch.form.identity.clone(),
            evidence_ref: evidence.to_string(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::{cell::Cell, io::Cursor};

    #[test]
    fn application_activation_runs_only_once_inside_the_admitting_callback() {
        let active = Cell::new(false);
        let dispatched = Cell::new(0);
        let result = once_admitted(
            |activate| {
                active.set(true);
                activate()?;
                assert!(activate().is_err());
                active.set(false);
                Ok(())
            },
            || {
                assert!(active.get());
                dispatched.set(dispatched.get() + 1);
                Ok("visible receipt")
            },
        );
        assert_eq!(result.unwrap().unwrap(), "visible receipt");
        assert_eq!(dispatched.get(), 1);
        assert!(
            once_admitted(
                |_| Ok(()),
                || -> io::Result<()> { panic!("missing admission dispatched") }
            )
            .is_err()
        );
        assert!(
            once_admitted(
                |_| Err(invalid()),
                || -> io::Result<()> { panic!("refused admission dispatched") }
            )
            .is_err()
        );
    }

    #[test]
    fn attachment_transfers_exact_bytes_in_bounded_order_without_resending() {
        let bytes = vec![0xA7; CHUNK_BYTES * 2 + 1];
        let route = json!({"pageUrl":"https://portal.example/apply"});
        let file = json!({"size":bytes.len(),"sha256":format!("{:x}", Sha256::digest(&bytes))});
        let witness = Uuid::new_v4().to_string();
        let attachment = || Attachment {
            route: &route,
            control_id: "document",
            witness: &witness,
            file: &file,
            bytes: &bytes,
        };
        let mut recovered = Vec::new();
        let mut transfer = None;
        let mut finished = false;
        transfer_attachment(attachment(), |action| {
            let frame = serde_json::to_value(action)?;
            assert!(serde_json::to_vec(&frame)?.len() < MAX_FRAME);
            match frame["kind"].as_str().unwrap() {
                "file_begin" => {
                    assert!(transfer.is_none());
                    transfer = Some(frame["transferId"].clone());
                    assert_eq!(frame["file"], file);
                    assert_eq!(frame["controlId"], "document");
                    assert_eq!(frame["witness"], witness);
                    Ok(json!({"outcome":"transfer_started"}))
                }
                "file_chunk" => {
                    assert_eq!(frame["offset"], recovered.len());
                    assert_eq!(Some(&frame["transferId"]), transfer.as_ref());
                    let chunk = STANDARD.decode(frame["data"].as_str().unwrap()).unwrap();
                    assert_eq!(chunk.len(), CHUNK_BYTES.min(bytes.len() - recovered.len()));
                    recovered.extend(chunk);
                    Ok(json!({"outcome":"chunk_received","bytes":recovered.len()}))
                }
                "file_finish" => {
                    assert!(!finished);
                    assert_eq!(Some(&frame["transferId"]), transfer.as_ref());
                    assert_eq!(recovered, bytes);
                    finished = true;
                    Ok(json!({"outcome":"placement_attempted"}))
                }
                _ => panic!("unexpected attachment action"),
            }
        })
        .unwrap();
        assert!(finished);

        let mut calls = 0;
        assert!(
            transfer_attachment(attachment(), |_| {
                calls += 1;
                Ok(if calls == 1 {
                    json!({"outcome":"transfer_started"})
                } else {
                    json!({"outcome":"chunk_received","bytes":CHUNK_BYTES - 1})
                })
            })
            .is_err()
        );
        assert_eq!(calls, 2);

        let wrong_file = json!({"size":bytes.len(),"sha256":"0".repeat(64)});
        assert!(
            transfer_attachment(
                Attachment {
                    file: &wrong_file,
                    ..attachment()
                },
                |_| { panic!("wrong digest cannot start a transfer") }
            )
            .is_err()
        );
    }

    struct Worker {
        requests: Cursor<Vec<u8>>,
        replies: Vec<u8>,
    }

    impl Read for Worker {
        fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
            self.requests.read(data)
        }
    }

    impl Write for Worker {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.replies.write(data)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn packets(values: &[Value]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for value in values {
            write_packet(&mut bytes, &serde_json::to_vec(value).unwrap()).unwrap();
        }
        bytes
    }

    fn attach() -> Binding {
        Binding::from_frame(&Frame::PortalAttached {
            version: 1,
            session_id: Uuid::new_v4(),
            grant_revision: 3,
            expires_at: utc_ms() + 50_000,
            purpose: None,
            selection_digest: None,
        })
        .unwrap()
    }

    fn exchange(
        binding: Binding,
        requests: &[Value],
        replies: &[Value],
        proof: impl Fn() -> io::Result<()>,
    ) -> (io::Result<()>, Vec<u8>, Vec<u8>) {
        let mut wire = Worker {
            requests: Cursor::new(packets(requests)),
            replies: Vec::new(),
        };
        let mut observed = Vec::new();
        let result = relay(
            binding,
            &mut wire,
            &mut Cursor::new(packets(replies)),
            &mut observed,
            proof,
        );
        (result, observed, wire.replies)
    }

    fn credential_frames(binding: &Binding) -> ([Value; 2], [Value; 2]) {
        let action = Uuid::new_v4();
        let readiness = Uuid::new_v4();
        let preflight = json!({
            "type":"credential_preflight","sessionId":binding.id,"grantRevision":binding.grant,
            "seq":1,"actionId":action,"attemptRef":Uuid::new_v4(),"purpose":"sign_in",
            "pageRef":Uuid::new_v4(),"identity":{"origin":"https://portal.example"},
            "witnessRef":Uuid::new_v4(),"deadline":utc_ms()+10_000
        });
        let fill = json!({"type":"credential_fill","sessionId":binding.id,"grantRevision":binding.grant,
            "seq":2,"actionId":action,"readyRef":readiness,"password":Uuid::new_v4()});
        let ready = json!({"type":"credential_ready","sessionId":binding.id,"seq":1,
            "actionId":action,"readyRef":readiness});
        let confirmed = json!({"type":"credential_result","sessionId":binding.id,"seq":2,
            "actionId":action,"outcome":"filled"});
        ([preflight, fill], [ready, confirmed])
    }

    #[test]
    fn raw_credential_relay_checks_readiness_and_preserves_wire_bytes() {
        let binding = attach();
        let (commands, replies) = credential_frames(&binding);
        let proofs = Cell::new(0);
        let (outcome, output, worker) = exchange(binding, &commands, &replies, || {
            proofs.set(proofs.get() + 1);
            Ok(())
        });
        outcome.unwrap();
        assert_eq!(output, packets(&commands));
        assert_eq!(worker, packets(&replies));
        assert_eq!(proofs.get(), 2);
    }

    #[test]
    fn wrong_readiness_or_revocation_cannot_forward_the_credential() {
        for revoke in [false, true] {
            let binding = attach();
            let (mut commands, replies) = credential_frames(&binding);
            if !revoke {
                commands[1]["readyRef"] = json!(Uuid::new_v4());
            }
            let proofs = Cell::new(0);
            let (result, output, worker) = exchange(binding, &commands, &replies, || {
                proofs.set(proofs.get() + 1);
                if revoke && proofs.get() == 2 {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                Ok(())
            });
            assert!(result.is_err());
            assert_eq!(output, packets(&commands[..1]));
            assert_eq!(worker, packets(&replies[..1]));
        }
    }

    #[test]
    fn portal_reply_is_bound_to_attempt_sequence_and_generation() {
        let binding = attach();
        let action = Uuid::new_v4();
        let request = json!({"type":"portal_command","version":1,"sessionId":binding.id,"grantRevision":3,
            "seq":1,"actionId":action,"deadline":utc_ms()+10_000,"action":{"kind":"receipt"}});
        let reply = json!({"type":"portal_result","version":1,"sessionId":binding.id,"grantRevision":4,
            "seq":1,"actionId":action,"result":{"outcome":"confirmed"}});
        let (outcome, output, returned) =
            exchange(binding, std::slice::from_ref(&request), &[reply], || Ok(()));
        assert!(outcome.is_err());
        assert_eq!(output, packets(&[request]));
        assert!(returned.is_empty());
    }
}
