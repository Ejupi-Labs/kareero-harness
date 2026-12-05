use super::super::types::{Failure, Identity, Result, id, validate_secret};
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use url::Url;
use zeroize::Zeroizing;

const MAX_FRAME: usize = 16_384;
const MAX_LEASE_MS: i64 = 30_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    SignIn,
    Registration,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Session {
    pub session_id: String,
    pub grant_revision: u32,
}

impl Session {
    pub(super) fn validate(&self) -> Result<()> {
        id(&self.session_id)?;
        if self.grant_revision == 0 {
            return Err(Failure::InvalidInput);
        }
        Ok(())
    }
}

/// Browser observations are supplied only by the authenticated native session adapter.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormWitness {
    pub session: Session,
    pub identity: Identity,
    pub purpose: Purpose,
    pub page_ref: String,
    pub witness_ref: String,
    pub form_digest: String,
    pub destination: String,
    pub top_level: bool,
}

impl FormWitness {
    pub(super) fn validate(&self, identity: &Identity, purpose: Purpose) -> Result<()> {
        self.session.validate()?;
        id(&self.page_ref)?;
        id(&self.witness_ref)?;
        if !self.top_level
            || self.purpose != purpose
            || self.identity != *identity
            || self.form_digest.len() != 64
            || !self
                .form_digest
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(Failure::ScopeMismatch);
        }
        if self.destination.len() > 1024 {
            return Err(Failure::ScopeMismatch);
        }
        let destination = Url::parse(&self.destination).map_err(|_| Failure::ScopeMismatch)?;
        if destination.as_str() != self.destination
            || destination.origin().ascii_serialization() != identity.origin
            || !destination.username().is_empty()
            || destination.password().is_some()
            || destination.query().is_some()
            || destination.fragment().is_some()
        {
            return Err(Failure::ScopeMismatch);
        }
        Ok(())
    }

    pub(super) fn same_form(&self, other: &Self) -> bool {
        self.session == other.session
            && self.page_ref == other.page_ref
            && self.identity == other.identity
            && self.purpose == other.purpose
            && self.form_digest == other.form_digest
            && self.destination == other.destination
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Dispatch {
    pub action_id: String,
    pub seq: u32,
    pub deadline: i64,
    pub form: FormWitness,
}

pub(super) fn now_ms() -> i64 {
    i64::try_from(time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000)
        .unwrap_or(i64::MAX)
}

impl Dispatch {
    pub(super) fn validate(&self, identity: &Identity, purpose: Purpose, now: i64) -> Result<()> {
        id(&self.action_id)?;
        if self.seq == 0 || self.seq == u32::MAX {
            return Err(Failure::InvalidInput);
        }
        if !self.live(now) {
            return Err(Failure::AuthorityExpired);
        }
        self.form.validate(identity, purpose)
    }

    pub(super) fn live(&self, now: i64) -> bool {
        self.deadline > now && self.deadline.saturating_sub(now) <= MAX_LEASE_MS
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
enum Kind {
    #[serde(rename = "credential_preflight")]
    Preflight,
    #[serde(rename = "credential_ready")]
    Ready,
    #[serde(rename = "credential_fill")]
    Fill,
    #[serde(rename = "credential_result")]
    Result,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preflight<'a> {
    #[serde(rename = "type")]
    kind: Kind,
    session_id: &'a str,
    grant_revision: u32,
    seq: u32,
    action_id: &'a str,
    attempt_ref: &'a str,
    purpose: Purpose,
    page_ref: &'a str,
    identity: &'a Identity,
    witness_ref: &'a str,
    deadline: i64,
}

impl<'a> Preflight<'a> {
    pub(super) fn new(dispatch: &'a Dispatch, attempt_ref: &'a str) -> Self {
        Self {
            kind: Kind::Preflight,
            session_id: &dispatch.form.session.session_id,
            grant_revision: dispatch.form.session.grant_revision,
            seq: dispatch.seq,
            action_id: &dispatch.action_id,
            attempt_ref,
            purpose: dispatch.form.purpose,
            page_ref: &dispatch.form.page_ref,
            identity: &dispatch.form.identity,
            witness_ref: &dispatch.form.witness_ref,
            deadline: dispatch.deadline,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadyFrame {
    #[serde(rename = "type")]
    kind: Kind,
    session_id: String,
    seq: u32,
    action_id: String,
    ready_ref: String,
}

impl ReadyFrame {
    pub(super) fn checked_ref(&self, dispatch: &Dispatch) -> Result<&str> {
        if self.kind != Kind::Ready
            || self.session_id != dispatch.form.session.session_id
            || self.seq != dispatch.seq
            || self.action_id != dispatch.action_id
            || id(&self.ready_ref).is_err()
        {
            return Err(Failure::StalePage);
        }
        Ok(&self.ready_ref)
    }
}

/// A secret-bearing frame has no Debug, serde or password accessor.
/// The authenticated port adapter writes this directly to its bound transport.
pub struct CredentialFrame<'a> {
    dispatch: &'a Dispatch,
    ready_ref: &'a str,
    secret: &'a [u8],
}

impl<'a> CredentialFrame<'a> {
    pub(super) fn new(dispatch: &'a Dispatch, ready_ref: &'a str, secret: &'a [u8]) -> Self {
        Self {
            dispatch,
            ready_ref,
            secret,
        }
    }

    pub fn session(&self) -> &Session {
        &self.dispatch.form.session
    }

    pub fn deadline(&self) -> i64 {
        self.dispatch.deadline
    }

    pub fn action_id(&self) -> &str {
        &self.dispatch.action_id
    }

    pub fn seq(&self) -> u32 {
        self.dispatch.seq + 1
    }

    pub fn ready_ref(&self) -> &str {
        self.ready_ref
    }

    pub fn write_native(self, output: &mut impl Write) -> io::Result<()> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Wire<'a> {
            #[serde(rename = "type")]
            kind: Kind,
            session_id: &'a str,
            grant_revision: u32,
            seq: u32,
            action_id: &'a str,
            ready_ref: &'a str,
            password: &'a str,
        }

        let invalid = || io::Error::from(io::ErrorKind::InvalidData);
        validate_secret(self.secret).map_err(|_| invalid())?;
        let wire = Wire {
            kind: Kind::Fill,
            session_id: &self.dispatch.form.session.session_id,
            grant_revision: self.dispatch.form.session.grant_revision,
            seq: self.dispatch.seq + 1,
            action_id: &self.dispatch.action_id,
            ready_ref: self.ready_ref,
            password: std::str::from_utf8(self.secret).map_err(|_| invalid())?,
        };
        // One allocation avoids reallocating a buffer that already contains password bytes.
        let mut bytes = Zeroizing::new(Vec::with_capacity(MAX_FRAME));
        serde_json::to_writer(&mut *bytes, &wire).map_err(|_| invalid())?;
        if bytes.len() > MAX_FRAME {
            return Err(invalid());
        }
        output.write_all(&(bytes.len() as u32).to_ne_bytes())?;
        output.write_all(&bytes)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FillOutcome {
    Filled,
    NoEffect,
    AwaitingPerson,
    Uncertain,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FillRefusal {
    ScopeMismatch,
    StalePage,
    Revoked,
    UnsupportedForm,
    Mfa,
    Passkey,
    Sso,
    Captcha,
    AmbiguousAccount,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FillResult {
    #[serde(rename = "type")]
    kind: Kind,
    session_id: String,
    seq: u32,
    action_id: String,
    outcome: FillOutcome,
    reason: Option<FillRefusal>,
}

impl FillResult {
    pub(super) fn checked_outcome(
        &self,
        dispatch: &Dispatch,
    ) -> Result<(FillOutcome, Option<FillRefusal>)> {
        if self.kind != Kind::Result
            || self.session_id != dispatch.form.session.session_id
            || self.seq != dispatch.seq + 1
            || self.action_id != dispatch.action_id
            || self.reason.is_some()
                != matches!(
                    self.outcome,
                    FillOutcome::NoEffect | FillOutcome::AwaitingPerson
                )
        {
            return Err(Failure::Uncertain);
        }
        Ok((self.outcome, self.reason))
    }
}
