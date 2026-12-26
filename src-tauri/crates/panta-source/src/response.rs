use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::HashSet;
use time::OffsetDateTime;
use url::Url;

use crate::evidence::{
    BriefMatch, DetailBody, JobDetail, JobLead, SearchJob, UnresolvedReason, timestamp,
};
use crate::request::{MAX_OFFSET, PAGE_SIZE, ReviewedBrief};

/// Transport must also cap bytes while reading the body.
const MAX_BODY_BYTES: usize = 512 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetryDelay {
    Seconds(u64),
    /// The provider supplied a longer delay than the client can represent.
    Indefinite,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProviderFailure {
    InvalidBrief,
    AccessRefused,
    MissingDetail,
    RateLimited(RetryDelay),
    Unavailable(RetryDelay),
    UnsupportedEndpoint,
    UnexpectedHttpStatus(u16),
    InvalidResponse,
    NoNextPage,
}

fn retry_delay(
    header: Option<&str>,
    now: OffsetDateTime,
    missing: u64,
    minimum: u64,
) -> RetryDelay {
    let Some(value) = header.map(str::trim).filter(|s| !s.is_empty()) else {
        return RetryDelay::Seconds(missing);
    };
    if value.bytes().all(|c| c.is_ascii_digit()) {
        return match value.parse::<u64>() {
            Ok(seconds) => RetryDelay::Seconds(seconds.max(minimum)),
            Err(_) => RetryDelay::Indefinite,
        };
    }
    let Ok(until) = httpdate::parse_http_date(value) else {
        return RetryDelay::Seconds(missing);
    };
    let seconds =
        (OffsetDateTime::from(until).unix_timestamp() - now.unix_timestamp()).max(0) as u64;
    RetryDelay::Seconds(seconds.max(minimum))
}

/// Classify the status before inspecting potentially absent/non-JSON error bodies.
fn check_status(
    status: u16,
    detail: bool,
    retry_after: Option<&str>,
    now: OffsetDateTime,
) -> Result<(), ProviderFailure> {
    use ProviderFailure::*;
    Err(match status {
        200 => return Ok(()),
        400 => InvalidBrief,
        401 | 403 => AccessRefused,
        404 if detail => MissingDetail,
        404 | 405 => UnsupportedEndpoint,
        429 => RateLimited(retry_delay(retry_after, now, 60, 0)),
        503 => Unavailable(retry_delay(retry_after, now, 10, 10)),
        other => UnexpectedHttpStatus(other),
    })
}

/// Native HTTP response metadata. `received_at` is the client's clock, distinct from source dates.
pub struct Response<'a> {
    pub status: u16,
    pub content_type: Option<&'a str>,
    pub retry_after: Option<&'a str>,
    pub received_at: OffsetDateTime,
    pub body: &'a [u8],
}

impl Response<'_> {
    fn decode<T: DeserializeOwned>(&self, detail: bool) -> Result<T, ProviderFailure> {
        check_status(self.status, detail, self.retry_after, self.received_at)?;
        let json = self
            .content_type
            .and_then(|v| v.split(';').next())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
        if !json || self.body.len() > MAX_BODY_BYTES {
            return Err(ProviderFailure::InvalidResponse);
        }
        serde_json::from_slice(self.body).map_err(|_| ProviderFailure::InvalidResponse)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PageDisposition {
    Matches,
    Empty,
    FilteredOut,
    Partial,
}

/// Quantities describe this page only. The provider does not return a total vacancy count.
#[derive(Clone, Debug)]
pub struct SearchPage {
    pub(crate) brief: ReviewedBrief,
    pub(crate) offset: u16,
    pub(crate) next_offset: Option<u16>,
    pub snapshot_at: Option<String>,
    pub received_at: OffsetDateTime,
    pub interpreted_terms: Vec<String>,
    pub echoed_query: String,
    pub query_truncated: bool,
    pub loaded: usize,
    pub leads: Vec<JobLead>,
    /// Decodable source references, never accepted as matching leads.
    pub unresolved_leads: Vec<UnresolvedLead>,
    pub excluded: usize,
    pub unresolved: usize,
    pub duplicates: usize,
}

#[derive(Clone, Debug)]
pub struct UnresolvedLead {
    pub lead: JobLead,
    pub reasons: Vec<UnresolvedReason>,
}

impl SearchPage {
    pub fn disposition(&self) -> PageDisposition {
        if self.next_offset.is_some()
            || self.unresolved > 0
            || self.interpretation_changed()
            || self.duplicates > 0
        {
            PageDisposition::Partial
        } else if self.loaded == 0 {
            PageDisposition::Empty
        } else if self.leads.is_empty() {
            PageDisposition::FilteredOut
        } else {
            PageDisposition::Matches
        }
    }

    pub fn interpretation_changed(&self) -> bool {
        self.query_truncated
            || self.echoed_query != self.brief.terms
            || self
                .brief
                .terms
                .split_whitespace()
                .map(str::to_lowercase)
                .ne(self
                    .interpreted_terms
                    .iter()
                    .map(|term| term.to_lowercase()))
    }

    pub fn has_more(&self) -> bool {
        self.next_offset.is_some()
    }

    /// This pilot may request only a first page and one continuation.
    pub fn next_page_url(&self) -> Option<Url> {
        self.next_offset
            .filter(|_| self.offset == 0)
            .map(|offset| self.brief.page_url(offset))
    }

    pub fn read_next_page(&self, response: &Response<'_>) -> Result<Self, ProviderFailure> {
        let offset = self
            .next_offset
            .filter(|_| self.offset == 0)
            .ok_or(ProviderFailure::NoNextPage)?;
        let earlier: Vec<_> = self
            .leads
            .iter()
            .chain(self.unresolved_leads.iter().map(|row| &row.lead))
            .cloned()
            .collect();
        self.brief.read_page(response, offset, &earlier)
    }
}

impl JobLead {
    pub fn read_detail(&self, response: &Response<'_>) -> Result<JobDetail, ProviderFailure> {
        response
            .decode::<DetailBody>(true)?
            .project(self)
            .ok_or(ProviderFailure::InvalidResponse)
    }
}

#[derive(Deserialize)]
struct PageBody {
    // Value requires the field to be present, including when its value is null.
    count: Value,
    page_count: usize,
    limit: usize,
    offset: u16,
    has_more: bool,
    next_offset: Value,
    snapshot_at: String,
    query: String,
    interpreted_terms: Vec<String>,
    query_truncated: bool,
    jobs: Vec<Value>,
}

impl ReviewedBrief {
    pub fn read_first_page(&self, response: &Response<'_>) -> Result<SearchPage, ProviderFailure> {
        self.read_page(response, 0, &[])
    }

    fn read_page(
        &self,
        response: &Response<'_>,
        offset: u16,
        earlier: &[JobLead],
    ) -> Result<SearchPage, ProviderFailure> {
        use ProviderFailure::InvalidResponse;
        let page: PageBody = response.decode(false)?;
        let next_offset: Option<u16> =
            serde_json::from_value(page.next_offset).map_err(|_| InvalidResponse)?;
        if !page.count.is_null()
            || page.limit != PAGE_SIZE
            || page.offset != offset
            || page.jobs.len() > PAGE_SIZE
            || page.jobs.len() != page.page_count
            || page.has_more != next_offset.is_some()
            || next_offset.is_some_and(|value| value <= offset || value > MAX_OFFSET)
            || page.query.len() > 200
            || page.query.chars().any(char::is_control)
            || page.interpreted_terms.len() > 12
            || page
                .interpreted_terms
                .iter()
                .any(|term| term.len() > 200 || term.chars().any(char::is_control))
        {
            return Err(InvalidResponse);
        }
        let mut result = SearchPage {
            brief: self.clone(),
            offset,
            next_offset,
            snapshot_at: timestamp(Some(page.snapshot_at)),
            received_at: response.received_at,
            echoed_query: page.query,
            interpreted_terms: page.interpreted_terms,
            query_truncated: page.query_truncated,
            loaded: page.jobs.len(),
            leads: Vec::new(),
            unresolved_leads: Vec::new(),
            excluded: 0,
            unresolved: 0,
            duplicates: 0,
        };
        let mut seen: HashSet<String> = earlier.iter().map(|lead| lead.id().to_owned()).collect();
        for row in page.jobs {
            let Some(lead) = serde_json::from_value::<SearchJob>(row)
                .ok()
                .and_then(SearchJob::project)
            else {
                result.unresolved += 1;
                continue;
            };
            match lead.matches(self) {
                BriefMatch::Excluded => {
                    result.excluded += 1;
                    continue;
                }
                BriefMatch::Unknown(reasons) => {
                    if !seen.insert(lead.id().to_owned()) {
                        result.duplicates += 1;
                        continue;
                    }
                    result.unresolved += 1;
                    result
                        .unresolved_leads
                        .push(UnresolvedLead { lead, reasons });
                    continue;
                }
                BriefMatch::Matches => {}
            }
            if !seen.insert(lead.id().to_owned()) {
                result.duplicates += 1;
                continue;
            }
            result.leads.push(lead);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod overlap_tests;
