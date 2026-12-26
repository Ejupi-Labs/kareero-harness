//! Private format-one outcome codec. Storage, settlement and disclosure are separate gates.
use super::{HEADER_BYTES, Header, PAGE_BYTES, ROW_BYTES, operation_key, start_origin};
use crate::evidence::{BriefMatch, retained_evidence, timestamp};
use crate::request::{MAX_OFFSET, PAGE_SIZE};
use crate::{
    AccessError, JobLead, ProviderFailure, ReadFailure, RetryDelay, ReviewedBrief, SearchPage,
    UnresolvedLead, UnresolvedReason,
};
use serde::de::{IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fmt;
use time::OffsetDateTime;
use uuid::Uuid;

const PAGE: u8 = 1;
const FAILURE: u8 = 2;
const META_BYTES: usize = 8 * 1024;
const MAX_TERMS: usize = 12;
const REFUSED: AccessError = AccessError::LocalStateUnavailable;

#[derive(Clone, Copy)]
pub(super) struct Binding<'a> {
    pub store: [u8; 32],
    pub goal: Uuid,
    pub collection: Uuid,
    pub brief_id: Uuid,
    pub consent: Uuid,
    pub brief: &'a ReviewedBrief,
    pub header: &'a [u8],
    pub operation: [u8; 32],
    pub origin: [u8; 32],
    pub started: i64,
    pub observed: i64,
    pub ordinal: u8,
    pub format: u8,
}

impl Binding<'_> {
    fn validate(&self) -> Result<(), AccessError> {
        require(
            self.format == 1
                && self.ordinal == 1
                && self.started >= 0
                && self.observed >= self.started
                && (1..=HEADER_BYTES).contains(&self.header.len()),
        )?;
        let header = Header::from_brief(self.brief);
        require(
            self.operation == operation_key(self.brief)
                && self.header == json(&header)?
                && header.brief()? == *self.brief
                && self.origin
                    == start_origin(
                        self.collection,
                        self.goal,
                        self.brief_id,
                        self.consent,
                        self.started,
                        self.header,
                    ),
        )
    }

    fn digest(&self, bytes: &[u8]) -> [u8; 32] {
        Sha256::new()
            .chain_update(b"Panta retained outcome v1")
            .chain_update(self.store)
            .chain_update(self.goal.as_bytes())
            .chain_update(self.collection.as_bytes())
            .chain_update(self.brief_id.as_bytes())
            .chain_update(self.consent.as_bytes())
            .chain_update(self.operation)
            .chain_update(self.origin)
            .chain_update(self.started.to_be_bytes())
            .chain_update(self.observed.to_be_bytes())
            .chain_update([self.ordinal, self.format])
            .chain_update(bytes)
            .finalize()
            .into()
    }
}

pub enum Outcome {
    Page {
        page: Box<SearchPage>,
        request_id: Option<String>,
    },
    Failure {
        failure: Failure,
        request_id: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum Failure {
    Withdrawn,
    Dispatched {
        #[serde(with = "ReadFailureWire")]
        failure: ReadFailure,
        retry_at: Option<i64>,
    },
    Response {
        #[serde(with = "ProviderFailureWire")]
        failure: ProviderFailure,
        retry_at: Option<i64>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "ReadFailure")]
enum ReadFailureWire {
    Source(#[serde(with = "ProviderFailureWire")] ProviderFailure),
    Timeout,
    NetworkUnreachable,
    TransportUnavailable,
    InvalidRequest,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "ProviderFailure")]
enum ProviderFailureWire {
    InvalidBrief,
    AccessRefused,
    MissingDetail,
    RateLimited(#[serde(with = "RetryDelayWire")] RetryDelay),
    Unavailable(#[serde(with = "RetryDelayWire")] RetryDelay),
    UnsupportedEndpoint,
    UnexpectedHttpStatus(u16),
    InvalidResponse,
    NoNextPage,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "RetryDelay")]
enum RetryDelayWire {
    Seconds(u64),
    Indefinite,
}

impl Failure {
    fn validate(self, observed: i64, request_id: Option<&str>) -> Result<(), AccessError> {
        use ProviderFailure as Provider;
        use ReadFailure as Read;
        let (delay, retry_at) = match self {
            Self::Withdrawn => return require(request_id.is_none()),
            Self::Dispatched { failure, retry_at } => {
                require(request_id.is_none())?;
                match failure {
                    Read::Timeout | Read::NetworkUnreachable | Read::TransportUnavailable => {
                        (Some(RetryDelay::Seconds(10)), retry_at)
                    }
                    Read::Source(_) | Read::InvalidRequest => return Err(REFUSED),
                }
            }
            Self::Response { failure, retry_at } => {
                let delay = match failure {
                    Provider::RateLimited(delay) => Some(delay),
                    Provider::Unavailable(RetryDelay::Seconds(value)) if value < 10 => {
                        return Err(REFUSED);
                    }
                    Provider::Unavailable(delay) => Some(delay),
                    Provider::InvalidBrief
                    | Provider::AccessRefused
                    | Provider::UnsupportedEndpoint
                    | Provider::InvalidResponse => None,
                    Provider::UnexpectedHttpStatus(status)
                        if (100..=599).contains(&status)
                            && !matches!(status, 200 | 400 | 401 | 403 | 404 | 405 | 429 | 503) =>
                    {
                        None
                    }
                    _ => return Err(REFUSED),
                };
                (delay, retry_at)
            }
        };
        let expected = delay.map(|value| crate::budget::retry_deadline(value, observed));
        require(retry_at == expected)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FailureMetadata {
    failure: Failure,
    request_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PageMetadata {
    request_id: Option<String>,
    snapshot_at: Option<String>,
    received_ns: i128,
    #[serde(deserialize_with = "terms")]
    interpreted_terms: Vec<String>,
    echoed_query: String,
    query_truncated: bool,
    loaded: usize,
    excluded: usize,
    unresolved: usize,
    duplicates: usize,
    next_offset: Option<u16>,
}

#[derive(Serialize)]
struct BorrowedLead<'a>(#[serde(with = "retained_evidence::Lead")] &'a JobLead);

#[derive(Deserialize)]
struct OwnedLead(#[serde(with = "retained_evidence::Lead")] JobLead);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Unresolved<T> {
    lead: T,
    reasons: u8,
}

fn reason_mask(reasons: &[UnresolvedReason]) -> u8 {
    reasons.iter().fold(0, |mask, reason| {
        mask | match reason {
            UnresolvedReason::SourceStatus => 1,
            UnresolvedReason::Workplace => 2,
            UnresolvedReason::Region => 4,
            UnresolvedReason::Engagement => 8,
        }
    })
}

fn terms<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    struct BoundedTerms;
    impl<'de> Visitor<'de> for BoundedTerms {
        type Value = Vec<String>;
        fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
            out.write_str("at most twelve bounded interpreted terms")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut values: A) -> Result<Self::Value, A::Error> {
            let mut terms = Vec::new();
            for _ in 0..MAX_TERMS {
                let Some(term) = values.next_element::<String>()? else {
                    return Ok(terms);
                };
                if !valid_query(&term) {
                    return Err(serde::de::Error::custom("invalid interpreted term"));
                }
                terms.push(term);
            }
            if values.next_element::<IgnoredAny>()?.is_some() {
                return Err(serde::de::Error::custom("too many interpreted terms"));
            }
            Ok(terms)
        }
    }
    deserializer.deserialize_seq(BoundedTerms)
}

fn valid_query(value: &str) -> bool {
    value.len() <= 200 && !value.chars().any(char::is_control)
}

fn valid_page(brief: &ReviewedBrief, page: &SearchPage, offset: u16) -> Result<(), AccessError> {
    let matched = page.leads.len();
    let unresolved = page.unresolved_leads.len();
    require(
        page.brief == *brief
            && page.offset == offset
            && page
                .next_offset
                .is_none_or(|value| value > offset && value <= MAX_OFFSET)
            && page.loaded <= PAGE_SIZE
            && matched <= PAGE_SIZE
            && unresolved <= PAGE_SIZE
            && page.excluded <= PAGE_SIZE
            && page.unresolved <= PAGE_SIZE
            && page.duplicates <= PAGE_SIZE
            && page.loaded == matched + page.excluded + page.unresolved + page.duplicates
            && unresolved <= page.unresolved
            && (offset != 0 || page.duplicates == 0 || matched + unresolved != 0)
            && valid_query(&page.echoed_query)
            && page.interpreted_terms.len() <= MAX_TERMS
            && page.interpreted_terms.iter().all(|term| valid_query(term))
            && page
                .snapshot_at
                .as_ref()
                .is_none_or(|value| timestamp(Some(value.clone())).is_some()),
    )?;
    let mut ids = HashSet::new();
    for row in &page.leads {
        require(
            retained_evidence::valid(row)
                && ids.insert(row.id())
                && matches!(row.matches(brief), BriefMatch::Matches),
        )?;
    }
    for row in &page.unresolved_leads {
        require(
            retained_evidence::valid(&row.lead)
                && ids.insert(row.lead.id())
                && matches!(row.lead.matches(brief), BriefMatch::Unknown(reasons) if reasons == row.reasons),
        )?;
    }
    Ok(())
}

pub(super) struct Encoded {
    pub bytes: Vec<u8>,
    pub digest: [u8; 32],
}

fn require(condition: bool) -> Result<(), AccessError> {
    condition.then_some(()).ok_or(REFUSED)
}

fn json<T: Serialize>(value: &T) -> Result<Vec<u8>, AccessError> {
    serde_json::to_vec(value).map_err(|_| REFUSED)
}

fn read_json<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, AccessError> {
    serde_json::from_slice(bytes).map_err(|_| REFUSED)
}

fn write_frames(
    tag: u8,
    matched: usize,
    unresolved: usize,
    metadata: &[u8],
    rows: &[&[u8]],
    limit: usize,
) -> Result<Vec<u8>, AccessError> {
    require(
        matches!(tag, PAGE | FAILURE)
            && (tag == PAGE || rows.is_empty())
            && rows.len() <= PAGE_SIZE
            && matched + unresolved == rows.len()
            && (1..=META_BYTES).contains(&metadata.len()),
    )?;
    let mut total = 5 + metadata.len();
    for row in rows {
        require((1..=ROW_BYTES).contains(&row.len()))?;
        total += 2 + row.len();
    }
    require(total <= limit)?;
    let mut bytes = Vec::with_capacity(total);
    bytes.extend([tag, matched as u8, unresolved as u8]);
    for part in std::iter::once(metadata).chain(rows.iter().copied()) {
        bytes.extend((part.len() as u16).to_be_bytes());
        bytes.extend(part);
    }
    Ok(bytes)
}

#[cfg(test)]
pub(super) fn digest_test(binding: &Binding<'_>, bytes: &[u8]) -> [u8; 32] {
    binding.digest(bytes)
}

#[cfg(test)]
pub(super) fn frame_test(tag: u8, metadata: &[u8], rows: &[&[u8]]) -> Result<Vec<u8>, AccessError> {
    write_frames(tag, rows.len(), 0, metadata, rows, PAGE_BYTES)
}

struct Frames<'a> {
    tag: u8,
    matched: usize,
    unresolved: usize,
    metadata: &'a [u8],
    rows: [&'a [u8]; PAGE_SIZE],
}

fn split_frames(mut bytes: &[u8]) -> Result<Frames<'_>, AccessError> {
    fn take<'a>(input: &mut &'a [u8], limit: usize) -> Result<&'a [u8], AccessError> {
        let (length, rest) = input.split_at_checked(2).ok_or(REFUSED)?;
        let length = usize::from(u16::from_be_bytes(length.try_into().map_err(|_| REFUSED)?));
        require((1..=limit).contains(&length))?;
        let (value, rest) = rest.split_at_checked(length).ok_or(REFUSED)?;
        *input = rest;
        Ok(value)
    }

    require(bytes.len() <= PAGE_BYTES)?;
    let (header, rest) = bytes.split_at_checked(3).ok_or(REFUSED)?;
    let tag = header[0];
    let (matched, unresolved) = (usize::from(header[1]), usize::from(header[2]));
    require(
        matches!(tag, PAGE | FAILURE)
            && matched + unresolved <= PAGE_SIZE
            && (tag == PAGE || matched + unresolved == 0),
    )?;
    bytes = rest;
    let metadata = take(&mut bytes, META_BYTES)?;
    let mut rows: [&[u8]; PAGE_SIZE] = [&[]; PAGE_SIZE];
    for row in &mut rows[..matched + unresolved] {
        *row = take(&mut bytes, ROW_BYTES)?;
    }
    require(bytes.is_empty())?;
    Ok(Frames {
        tag,
        matched,
        unresolved,
        metadata,
        rows,
    })
}

fn encode_body(
    binding: &Binding<'_>,
    outcome: &Outcome,
    offset: u16,
    limit: usize,
) -> Result<Vec<u8>, AccessError> {
    match outcome {
        Outcome::Page { page, request_id } => {
            require(
                request_id
                    .as_deref()
                    .is_none_or(crate::transport::valid_request_id),
            )?;
            valid_page(binding.brief, page, offset)?;
            let received_ns = page.received_at.unix_timestamp_nanos();
            require(
                (i128::from(binding.started)..=i128::from(binding.observed))
                    .contains(&received_ns.div_euclid(1_000_000)),
            )?;
            let metadata = PageMetadata {
                request_id: request_id.clone(),
                snapshot_at: page.snapshot_at.clone(),
                received_ns,
                interpreted_terms: page.interpreted_terms.clone(),
                echoed_query: page.echoed_query.clone(),
                query_truncated: page.query_truncated,
                loaded: page.loaded,
                excluded: page.excluded,
                unresolved: page.unresolved,
                duplicates: page.duplicates,
                next_offset: page.next_offset,
            };
            let mut rows = Vec::with_capacity(page.leads.len() + page.unresolved_leads.len());
            for lead in &page.leads {
                rows.push(json(&BorrowedLead(lead))?);
            }
            for row in &page.unresolved_leads {
                rows.push(json(&Unresolved {
                    lead: BorrowedLead(&row.lead),
                    reasons: reason_mask(&row.reasons),
                })?);
            }
            let borrowed: Vec<_> = rows.iter().map(Vec::as_slice).collect();
            write_frames(
                PAGE,
                page.leads.len(),
                page.unresolved_leads.len(),
                &json(&metadata)?,
                &borrowed,
                limit,
            )
        }
        Outcome::Failure {
            failure,
            request_id,
        } => {
            require(
                request_id
                    .as_deref()
                    .is_none_or(crate::transport::valid_request_id),
            )?;
            failure.validate(binding.observed, request_id.as_deref())?;
            let metadata = FailureMetadata {
                failure: *failure,
                request_id: request_id.clone(),
            };
            write_frames(FAILURE, 0, 0, &json(&metadata)?, &[], limit)
        }
    }
}

pub(super) fn encode(binding: &Binding<'_>, outcome: &Outcome) -> Result<Encoded, AccessError> {
    binding.validate()?;
    let bytes = encode_body(binding, outcome, 0, PAGE_BYTES)?;
    Ok(Encoded {
        digest: binding.digest(&bytes),
        bytes,
    })
}

pub(super) fn decode(
    binding: &Binding<'_>,
    bytes: &[u8],
    digest: &[u8; 32],
) -> Result<Outcome, AccessError> {
    let frames = split_frames(bytes)?;
    binding.validate()?;
    require(binding.digest(bytes) == *digest)?;
    let outcome = decode_body(binding, frames, 0)?;
    require(encode(binding, &outcome)?.bytes == bytes)?;
    Ok(outcome)
}

fn decode_body(
    binding: &Binding<'_>,
    frames: Frames<'_>,
    offset: u16,
) -> Result<Outcome, AccessError> {
    if frames.tag == PAGE {
        let metadata: PageMetadata = read_json(frames.metadata)?;
        let mut leads = Vec::with_capacity(frames.matched);
        let mut unresolved_leads = Vec::with_capacity(frames.unresolved);
        for row in &frames.rows[..frames.matched] {
            leads.push(read_json::<OwnedLead>(row)?.0);
        }
        for row in &frames.rows[frames.matched..frames.matched + frames.unresolved] {
            let Unresolved {
                lead: OwnedLead(lead),
                reasons: mask,
            } = read_json(row)?;
            let BriefMatch::Unknown(reasons) = lead.matches(binding.brief) else {
                return Err(REFUSED);
            };
            require(mask == reason_mask(&reasons))?;
            unresolved_leads.push(UnresolvedLead { lead, reasons });
        }
        let page = SearchPage {
            brief: binding.brief.clone(),
            offset,
            next_offset: metadata.next_offset,
            snapshot_at: metadata.snapshot_at,
            received_at: OffsetDateTime::from_unix_timestamp_nanos(metadata.received_ns)
                .map_err(|_| REFUSED)?,
            interpreted_terms: metadata.interpreted_terms,
            echoed_query: metadata.echoed_query,
            query_truncated: metadata.query_truncated,
            loaded: metadata.loaded,
            leads,
            unresolved_leads,
            excluded: metadata.excluded,
            unresolved: metadata.unresolved,
            duplicates: metadata.duplicates,
        };
        Ok(Outcome::Page {
            page: Box::new(page),
            request_id: metadata.request_id,
        })
    } else {
        let metadata: FailureMetadata = read_json(frames.metadata)?;
        Ok(Outcome::Failure {
            failure: metadata.failure,
            request_id: metadata.request_id,
        })
    }
}

#[cfg(test)]
#[path = "retained_page_payload.rs"]
pub(super) mod followup;

#[cfg(test)]
#[path = "retained_page_payload_tests.rs"]
mod followup_tests;
