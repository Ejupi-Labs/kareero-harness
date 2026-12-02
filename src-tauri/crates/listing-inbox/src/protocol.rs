use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::{Uuid, Variant, Version};

const ORIGIN: &str = "http://127.0.0.1:18669";
const LISTING_URL: &str =
    "http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Source {
    pub kind: String,
    pub listing_id: String,
    pub origin: String,
    pub original_url: String,
}

// The closed v1 schema has ASCII property names, strings, null, and one integer.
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

impl Listing {
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, ProtocolError> {
        if self.schema_version != 1
            || self.source.kind != "odoo-recruitment"
            || self.source.origin != ORIGIN
            || self.source.listing_id != "1"
            || self.source.original_url != LISTING_URL
            || !valid_text(&self.title, 200)
            || self.employer.as_ref().is_some_and(|s| !valid_text(s, 200))
            || self.excerpt.as_ref().is_some_and(|s| !valid_text(s, 1000))
            || !self.observed_at.ends_with('Z')
            || OffsetDateTime::parse(&self.observed_at, &Rfc3339).is_err()
        {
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
enum Envelope {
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
        if bytes.len() > 32 * 1024 {
            return Err(ProtocolError);
        }
        let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| ProtocolError)?;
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
