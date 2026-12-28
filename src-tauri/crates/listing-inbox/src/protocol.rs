use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::{Uuid, Variant, Version};

const ORIGIN: &str = "http://127.0.0.1:18669";
const LISTING_URL: &str =
    "http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1";
const LEVER_ORIGIN: &str = "https://jobs.lever.co";
const LEVER_KIND: &str = "lever-posting";
const LEVER_SCHEMA_VERSION: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Source {
    pub kind: String,
    pub listing_id: String,
    pub origin: String,
    pub original_url: String,
}

// Both closed observation schemas have ASCII property names, strings, null, and one integer.
// Both structs declare fields in JCS key order. The selected JSON writer's compact
// string escaping and the fixture vectors also cover non-ASCII scalar values.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Listing {
    #[serde(deserialize_with = "nullable_text")]
    pub employer: Option<String>,
    #[serde(deserialize_with = "nullable_text")]
    pub excerpt: Option<String>,
    pub observed_at: String,
    pub schema_version: u8,
    pub source: Source,
    pub title: String,
}

fn nullable_text<'de, D: Deserializer<'de>>(value: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(value)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProtocolError;

fn valid_text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.encode_utf16().count() <= max
        && !value.contains("  ")
        && !value
            .chars()
            .any(|c| c.is_control() || (c != ' ' && c.is_whitespace()) || c == '\u{feff}')
}

fn valid_lever_source(source: &Source) -> bool {
    if source.kind != LEVER_KIND
        || source.origin != LEVER_ORIGIN
        || !Uuid::parse_str(&source.listing_id)
            .is_ok_and(|id| !id.is_nil() && id.to_string() == source.listing_id)
    {
        return false;
    }
    let Some((site, posting)) = source
        .original_url
        .strip_prefix(LEVER_ORIGIN)
        .and_then(|path| path.strip_prefix('/'))
        .and_then(|path| path.split_once('/'))
    else {
        return false;
    };
    posting == source.listing_id
        && (1..=80).contains(&site.len())
        && site.as_bytes()[0].is_ascii_alphanumeric()
        && site
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn valid_lever_instant(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 24
        && bytes
            .iter()
            .enumerate()
            .all(|(position, byte)| match position {
                4 | 7 => *byte == b'-',
                10 => *byte == b'T',
                13 | 16 => *byte == b':',
                19 => *byte == b'.',
                23 => *byte == b'Z',
                _ => byte.is_ascii_digit(),
            })
        && &bytes[..4] != b"0000"
        && &bytes[17..19] != b"60"
        && OffsetDateTime::parse(value, &Rfc3339).is_ok()
}

impl Listing {
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, ProtocolError> {
        let valid_observation = match self.schema_version {
            1 => {
                self.source.kind == "odoo-recruitment"
                    && self.source.origin == ORIGIN
                    && self.source.listing_id == "1"
                    && self.source.original_url == LISTING_URL
                    && self.employer.as_ref().is_none_or(|s| valid_text(s, 200))
                    && self.excerpt.as_ref().is_none_or(|s| valid_text(s, 1000))
                    && self.observed_at.ends_with('Z')
                    && OffsetDateTime::parse(&self.observed_at, &Rfc3339).is_ok()
            }
            LEVER_SCHEMA_VERSION => {
                valid_lever_source(&self.source)
                    && self.employer.is_none()
                    && self.excerpt.is_none()
                    && valid_lever_instant(&self.observed_at)
                    && !self.title.chars().any(|c| {
                        matches!(
                            c,
                            '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                                | '\u{2066}'..='\u{2069}'
                        )
                    })
            }
            _ => false,
        };
        if !valid_observation || !valid_text(&self.title, 200) {
            return Err(ProtocolError);
        }
        let bytes = serde_json::to_vec(self).map_err(|_| ProtocolError)?;
        if bytes.len() > 16 * 1024 {
            return Err(ProtocolError);
        }
        Ok(bytes)
    }

    pub fn digest(&self) -> Result<String, ProtocolError> {
        Ok(format!("{:x}", Sha256::digest(self.canonical_bytes()?)))
    }
}

pub(crate) fn valid_id(s: &str) -> bool {
    Uuid::parse_str(s).is_ok_and(|id| {
        id.get_variant() == Variant::RFC4122
            && id.get_version() == Some(Version::Random)
            && id.to_string() == s
    })
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "SCREAMING_SNAKE_CASE",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Envelope {
    Submit {
        version: u8,
        exchange_id: String,
        operation_id: String,
        payload_sha256: String,
        payload: Listing,
    },
    Status {
        version: u8,
        exchange_id: String,
        operation_id: String,
        payload_sha256: String,
    },
    ListingSupport {
        version: u8,
        exchange_id: String,
    },
}

impl Envelope {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() > 32 * 1024 {
            return Err(ProtocolError);
        }
        let envelope = serde_json::from_slice(bytes).map_err(|_| ProtocolError)?;
        if let Self::ListingSupport {
            version,
            exchange_id,
        } = &envelope
            && (*version != 1 || !valid_id(exchange_id))
        {
            return Err(ProtocolError);
        }
        Ok(envelope)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SupportResponse {
    version: u8,
    kind: &'static str,
    exchange_id: String,
    schema_version: u8,
    source_kind: &'static str,
}

impl SupportResponse {
    pub(crate) fn new(exchange_id: String) -> Self {
        Self {
            version: 1,
            kind: "LISTING_SUPPORT_RESULT",
            exchange_id,
            schema_version: LEVER_SCHEMA_VERSION,
            source_kind: LEVER_KIND,
        }
    }
}

#[derive(Debug)]
pub struct Request {
    pub(crate) exchange: String,
    pub(crate) operation: String,
    pub(crate) digest: String,
    pub(crate) payload: Option<Listing>,
}

impl Request {
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        Self::from_envelope(Envelope::decode(bytes)?)
    }

    pub(crate) fn from_envelope(envelope: Envelope) -> Result<Self, ProtocolError> {
        let (version, exchange, operation, digest, payload) = match envelope {
            Envelope::Submit {
                version,
                exchange_id,
                operation_id,
                payload_sha256,
                payload,
            } => (
                version,
                exchange_id,
                operation_id,
                payload_sha256,
                Some(payload),
            ),
            Envelope::Status {
                version,
                exchange_id,
                operation_id,
                payload_sha256,
            } => (version, exchange_id, operation_id, payload_sha256, None),
            Envelope::ListingSupport { .. } => return Err(ProtocolError),
        };
        if version != 1
            || !valid_id(&exchange)
            || !valid_id(&operation)
            || exchange == operation
            || digest.len() != 64
            || !digest
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Err(ProtocolError);
        }
        if let Some(listing) = &payload
            && listing.digest()? != digest
        {
            return Err(ProtocolError);
        }
        Ok(Self {
            exchange,
            operation,
            digest,
            payload,
        })
    }

    pub(crate) fn reply(&self, outcome: Outcome) -> Response {
        Response {
            version: 1,
            kind: if self.payload.is_some() {
                "SUBMIT_RESULT"
            } else {
                "STATUS_RESULT"
            },
            exchange_id: self.exchange.clone(),
            operation_id: self.operation.clone(),
            payload_sha256: self.digest.clone(),
            outcome,
            commit_receipt_id: None,
            committed_exchange_id: None,
            current_slot: self.payload.is_none().then_some(CurrentSlot {
                state: SlotState::Unknown,
                checked_at: None,
            }),
            retry_exchange_id: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Outcome {
    Committed,
    RecordedForThisSend,
    IdenticalAlreadyWaiting,
    OccupiedDifferent,
    VerifiedEmptyNotCommitted,
    Unavailable,
    InvalidInput,
    BusyRefused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SlotState {
    MatchingCurrent,
    Empty,
    Other,
    Unknown,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentSlot {
    pub state: SlotState,
    pub checked_at: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub version: u8,
    pub kind: &'static str,
    pub outcome: Outcome,
    pub exchange_id: String,
    pub operation_id: String,
    pub payload_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit_receipt_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub committed_exchange_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_slot: Option<CurrentSlot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_exchange_id: Option<String>,
}
