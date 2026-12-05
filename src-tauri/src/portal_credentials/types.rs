use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use url::{Host, Url};
use uuid::Uuid;
use zeroize::Zeroizing;

pub type Result<T> = std::result::Result<T, Failure>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    InvalidInput,
    Conflict,
    StaleRevision,
    Cancelled,
    Unavailable,
    Unsupported,
    NotFound,
    Disabled,
    AuthorityRequired,
    AuthorityExpired,
    Revoked,
    BudgetExhausted,
    ScopeMismatch,
    StalePage,
    Uncertain,
}

impl From<rusqlite::Error> for Failure {
    fn from(_: rusqlite::Error) -> Self {
        Self::Unavailable
    }
}

pub fn id(value: &str) -> Result<()> {
    let candidate = Uuid::parse_str(value).map_err(|_| Failure::InvalidInput)?;
    if candidate.get_version_num() == 4 && candidate.to_string() == value {
        Ok(())
    } else {
        Err(Failure::InvalidInput)
    }
}

pub fn fresh() -> String {
    Uuid::new_v4().to_string()
}

static FORMAT: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"\p{Cf}").expect("Unicode format category"));

fn visible(value: &str, max_units: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_units * 4
        && value.encode_utf16().count() <= max_units
        && value.trim() == value
        && !value.chars().any(char::is_control)
        && !FORMAT.is_match(value)
}

fn canonical_origin(value: &str) -> Result<String> {
    let (scheme, tail) = value.split_once("://").ok_or(Failure::InvalidInput)?;
    let authority = tail.strip_suffix('/').unwrap_or(tail);
    if value.len() > 1024
        || !scheme.eq_ignore_ascii_case("https")
        || !visible(authority, 1024)
        || authority.chars().any(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    '@' | '%' | '\\' | '/' | '[' | ']' | '?' | '#' | '。' | '．' | '｡'
                )
        })
    {
        return Err(Failure::InvalidInput);
    }

    if let Some((_, port)) = authority.split_once(':')
        && (port.starts_with('0')
            || port.is_empty()
            || !port.bytes().all(|byte| byte.is_ascii_digit())
            || port.parse::<u16>().is_err())
    {
        return Err(Failure::InvalidInput);
    }

    let url = Url::parse(&format!("https://{authority}")).map_err(|_| Failure::InvalidInput)?;
    let Some(Host::Domain(host)) = url.host() else {
        return Err(Failure::InvalidInput);
    };
    if host.len() > 253
        || !host.contains('.')
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
    {
        return Err(Failure::InvalidInput);
    }
    Ok(url.origin().ascii_serialization())
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Realm {
    Single,
    Tenant { key: String },
}

impl Realm {
    pub fn key(&self) -> &str {
        match self {
            Self::Single => "",
            Self::Tenant { key } => key,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub origin: String,
    pub realm: Realm,
    pub account: String,
}

impl Identity {
    pub fn canonical(mut self) -> Result<Self> {
        self.origin = canonical_origin(&self.origin)?;
        if !visible(&self.account, 256)
            || matches!(&self.realm, Realm::Tenant { key } if !visible(key, 128))
        {
            return Err(Failure::InvalidInput);
        }
        Ok(self)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Manual,
    Review,
    Delegable,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub generate_candidate: Decision,
    pub stage_candidate: Decision,
    pub fill_registration_password: Decision,
    pub activate_registration: Decision,
    pub retain_for_sign_in: Decision,
    pub fill_sign_in_password: Decision,
    pub activate_sign_in: Decision,
    pub reconcile_registration: Decision,
}

impl Policy {
    pub fn uniform(decision: Decision) -> Self {
        Self {
            generate_candidate: decision,
            stage_candidate: decision,
            fill_registration_password: decision,
            activate_registration: decision,
            retain_for_sign_in: decision,
            fill_sign_in_password: decision,
            activate_sign_in: decision,
            reconcile_registration: decision,
        }
    }

    pub fn allows_preparation(&self) -> bool {
        self.generate_candidate != Decision::Manual && self.stage_candidate != Decision::Manual
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistrationStatus {
    None,
    Proposed,
    Pending,
    Confirmed,
    Uncertain,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalStatus {
    Unchecked,
    Present,
    Missing,
    Unavailable,
    CleanupPending,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Credential {
    pub credential_ref: String,
    pub credential_revision: u32,
    pub identity: Identity,
    pub enabled: bool,
    pub local_status: LocalStatus,
    pub registration_status: RegistrationStatus,
    pub last_sign_in_status: &'static str,
    pub policy: Policy,
    pub write_pending: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub entries: Vec<Credential>,
    pub native_entry: bool,
    pub local_preparation: bool,
    pub terminal_entry: bool,
    pub next_cursor: Option<String>,
}

pub fn validate_secret(bytes: &[u8]) -> Result<()> {
    if bytes.is_empty()
        || bytes.len() > 1024
        || bytes.contains(&0)
        || std::str::from_utf8(bytes).is_err()
    {
        return Err(Failure::InvalidInput);
    }
    Ok(())
}

pub fn generate() -> Result<Zeroizing<Vec<u8>>> {
    const ALPHABET: &[u8; 64] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_!";
    // Every byte maps uniformly to one of 64 symbols. Twenty-six symbols carry 156 bits.
    let mut password = Zeroizing::new(vec![0; 26]);
    getrandom::fill(&mut password).map_err(|_| Failure::Unavailable)?;
    for byte in password.iter_mut() {
        *byte = ALPHABET[usize::from(*byte & 63)];
    }
    Ok(password)
}
