//! An attributable, read-only observation of one explicitly selected company page.

use crate::greenhouse::approved_addresses;
use crate::job_posting::source_client;
use reqwest::{
    Client, Request,
    header::{
        ACCEPT, ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_TYPE, HeaderMap, HeaderName, LOCATION,
    },
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    future::Future,
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::{Host, Url};

mod channel;
mod page;
#[cfg(test)]
mod tests;

use page::parse_observed_page;
#[cfg(test)]
use page::parse_page;

const MAX_BODY_BYTES: usize = 1024 * 1024;
const MAX_REDIRECTS: usize = 3;
const MAX_SECONDS: u64 = 15;
const MAX_URL_BYTES: usize = 2048;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CompanyIdentityProof {
    pub version: u8,
    pub name: String,
    pub official_domain: String,
    pub qualifier: Option<String>,
    pub publisher: String,
    pub source_authority: String,
    pub jurisdiction: Option<String>,
    pub organization_identifier: Option<String>,
    pub corroboration: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ApplicationChannel {
    pub destination: String,
    pub scope: String,
    pub instructions: String,
    pub excerpt: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CompanyObservation {
    pub source_url: String,
    pub final_url: String,
    pub publisher: String,
    pub observed_at: i64,
    pub publisher_date: Option<String>,
    pub excerpt: String,
    pub source_body_digest: [u8; 32],
    pub source_proof: CompanyIdentityProof,
    pub channel: Option<ApplicationChannel>,
}

/// Reciprocal opening evidence qualified from one attributable company response.
pub struct CompanyJob {
    observation: CompanyObservation,
    board_url: String,
    title: String,
}

impl CompanyJob {
    /// Return the exact opening fields only for the complete original observation.
    pub fn fields_for(&self, company: &CompanyObservation) -> Option<(&str, &str)> {
        self.matches(company)
            .then_some((self.board_url(), self.title()))
    }

    /// Check the spelling and bounds of stored fields without qualifying a proof.
    pub fn canonical_fields(page: &str, board_url: &str, title: &str) -> bool {
        crate::official_employer::canonical_page(page)
            && crate::greenhouse::canonical_job(board_url)
            && page::clean_text(title, 256).as_deref() == Some(title)
            && !title.contains(['<', '>'])
    }

    pub(crate) fn matches(&self, company: &CompanyObservation) -> bool {
        &self.observation == company
    }

    pub(crate) fn board_url(&self) -> &str {
        &self.board_url
    }

    pub(crate) fn title(&self) -> &str {
        &self.title
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadError {
    Refused,
    Unavailable,
    Timeout,
    UnsupportedContent,
    Unattributable,
}

struct PageReply {
    peer: SocketAddr,
    status: u16,
    location: Option<String>,
    content_type: Option<String>,
    body: Vec<u8>,
}

/// The native owner is responsible for admitting this one explicit selection.
/// This connector receives only the selected URL and never opens an application channel.
pub async fn read(source_url: &str) -> Result<CompanyObservation, ReadError> {
    let deadline = Instant::now() + Duration::from_secs(MAX_SECONDS);
    read_with(source_url, deadline, resolve, fetch).await
}

/// Read the same company observation and qualify a local opening proof when present.
pub async fn read_with_opening(
    source_url: &str,
) -> Result<(CompanyObservation, Option<CompanyJob>), ReadError> {
    let deadline = Instant::now() + Duration::from_secs(MAX_SECONDS);
    read_observation_with(source_url, deadline, resolve, fetch, true).await
}

pub(crate) fn unique_json(bytes: &[u8]) -> Option<serde_json::Value> {
    page::unique_json(bytes)
}

/// Parse controlled fixture bytes through the production opening parser.
#[cfg(any(test, feature = "campaign-network-fixture"))]
pub fn observed_opening(
    bytes: &[u8],
    url: &str,
    observed_at: i64,
) -> Result<(CompanyObservation, Option<CompanyJob>), ReadError> {
    let mut final_url = checked_url(url).ok_or(ReadError::Refused)?;
    final_url.set_fragment(None);
    parse_observed_page(bytes, url, &final_url, observed_at, true)
}

async fn resolve(host: String) -> Result<Vec<SocketAddr>, ReadError> {
    Ok(tokio::net::lookup_host((host.as_str(), 443))
        .await
        .map_err(|_| ReadError::Unavailable)?
        .take(17)
        .collect())
}

fn dns_name(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && ![
            ".local",
            ".internal",
            ".localhost",
            ".lan",
            ".home.arpa",
            ".onion",
        ]
        .iter()
        .any(|suffix| host.ends_with(suffix))
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

fn safe_reference(value: &str) -> bool {
    if value.is_empty()
        || value.len() > MAX_URL_BYTES
        || value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return false;
    }
    let authority = value.strip_prefix("//").or_else(|| {
        value
            .get(..8)
            .filter(|scheme| scheme.eq_ignore_ascii_case("https://"))
            .and_then(|_| value.get(8..))
    });
    !authority.is_some_and(|authority| {
        authority
            .split(['/', '?', '#'])
            .next()
            .is_some_and(|host| host.contains('@'))
    })
}

fn public_page_fields(url: &Url) -> bool {
    let mut keys = std::collections::BTreeSet::new();
    url.query_pairs().all(|(key, value)| {
        let valid = match key.as_ref() {
            "lang" | "language" | "locale" | "hl" => {
                let mut parts = value.split(['-', '_']);
                parts.next().is_some_and(|language| {
                    (2..=3).contains(&language.len())
                        && language.bytes().all(|byte| byte.is_ascii_alphabetic())
                }) && value.len() <= 20
                    && parts.all(|part| {
                        (2..=8).contains(&part.len())
                            && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
                    })
            }
            "page" => {
                value.len() <= 4
                    && !value.is_empty()
                    && value.bytes().all(|byte| byte.is_ascii_digit())
            }
            _ => false,
        };
        valid && keys.insert(key.into_owned())
    }) && url.fragment().is_none_or(|value| {
        matches!(
            value,
            "about"
                | "application"
                | "applications"
                | "careers"
                | "company"
                | "contact"
                | "jobs"
                | "recruitment"
                | "rail-applications"
                | "unsolicited-applications"
                | "candidature"
                | "candidatures"
                | "candidature-spontanee"
                | "recrutement"
                | "organization"
                | "publisher"
                | "webpage"
                | "website"
        )
    })
}

pub(crate) fn checked_url(value: &str) -> Option<Url> {
    if !safe_reference(value) || !value.get(..8)?.eq_ignore_ascii_case("https://") {
        return None;
    }
    if value.get(8..)?.split(['/', '?', '#']).next()?.is_empty() {
        return None;
    }
    let url = Url::parse(value).ok()?;
    let Host::Domain(host) = url.host()? else {
        return None;
    };
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port_or_known_default() == Some(443)
        && dns_name(host)
        && public_page_fields(&url))
    .then_some(url)
}

/// Qualify a saved company page locally for default-browser handoff.
pub fn is_public_company_page(address: &str) -> bool {
    checked_url(address).is_some()
}

fn redirected(current: &Url, location: &str) -> Option<Url> {
    if !safe_reference(location) {
        return None;
    }
    let mut next = checked_url(current.join(location).ok()?.as_str())?;
    if next.origin() != current.origin() {
        return None;
    }
    next.set_fragment(None);
    Some(next)
}

fn public_resolution(addresses: Vec<SocketAddr>) -> Option<Vec<SocketAddr>> {
    // The existing connector connects only over approved IPv4. Still refuse
    // special-use IPv6 answers rather than ignoring an unsafe mixed resolution.
    if addresses.len() > 16
        || addresses.iter().any(|address| {
            address.port() != 443
                || match address.ip() {
                    IpAddr::V4(_) => false,
                    IpAddr::V6(ip) => {
                        let [prefix, subnet, ..] = ip.segments();
                        !(0x2000..=0x3fff).contains(&prefix)
                            || matches!(prefix, 0x2002 | 0x3ffe | 0x3fff)
                            || (prefix == 0x2001 && (subnet < 0x0200 || subnet == 0x0db8))
                    }
                }
        })
    {
        return None;
    }
    approved_addresses(addresses.into_iter())
}

fn source_request(client: &Client, mut url: Url) -> Result<Request, ReadError> {
    url.set_fragment(None);
    client
        .get(url)
        .header(ACCEPT, "text/html")
        .header(ACCEPT_ENCODING, "identity")
        .build()
        .map_err(|_| ReadError::Unavailable)
}

fn single_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, ReadError> {
    let all = headers.get_all(name);
    let mut values = all.iter();
    let value = values
        .next()
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| ReadError::UnsupportedContent)?;
    if values.next().is_some() {
        return Err(ReadError::UnsupportedContent);
    }
    Ok(value)
}

async fn fetch(
    url: Url,
    addresses: Vec<SocketAddr>,
    remaining: usize,
) -> Result<PageReply, ReadError> {
    let client = source_client(url.host_str().ok_or(ReadError::Refused)?, &addresses)
        .map_err(|_| ReadError::Unavailable)?;
    let mut response = client
        .execute(source_request(&client, url)?)
        .await
        .map_err(|_| ReadError::Unavailable)?;
    let peer = response
        .remote_addr()
        .filter(|peer| addresses.contains(peer))
        .ok_or(ReadError::Refused)?;
    let status = response.status().as_u16();
    let location = single_header(response.headers(), LOCATION)?;
    let content_type = single_header(response.headers(), CONTENT_TYPE)?;
    if single_header(response.headers(), CONTENT_ENCODING)?
        .is_some_and(|encoding| !encoding.trim().eq_ignore_ascii_case("identity"))
        || response
            .content_length()
            .is_some_and(|size| size > remaining as u64)
    {
        return Err(ReadError::UnsupportedContent);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ReadError::Unavailable)? {
        if chunk.len() > remaining - body.len() {
            return Err(ReadError::UnsupportedContent);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(PageReply {
        peer,
        status,
        location,
        content_type,
        body,
    })
}

fn is_html(content_type: &str) -> bool {
    let mut fields = content_type.split(';');
    fields
        .next()
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("text/html"))
        && fields.all(|field| {
            field.split_once('=').is_some_and(|(key, value)| {
                !key.trim().eq_ignore_ascii_case("charset")
                    || value.trim().trim_matches('"').eq_ignore_ascii_case("utf-8")
            })
        })
}

async fn read_with<R, Rf, F, Ff>(
    source_url: &str,
    deadline: Instant,
    resolve: R,
    fetch: F,
) -> Result<CompanyObservation, ReadError>
where
    R: FnMut(String) -> Rf,
    Rf: Future<Output = Result<Vec<SocketAddr>, ReadError>>,
    F: FnMut(Url, Vec<SocketAddr>, usize) -> Ff,
    Ff: Future<Output = Result<PageReply, ReadError>>,
{
    read_observation_with(source_url, deadline, resolve, fetch, false)
        .await
        .map(|(observation, _)| observation)
}

async fn read_observation_with<R, Rf, F, Ff>(
    source_url: &str,
    deadline: Instant,
    mut resolve: R,
    mut fetch: F,
    with_opening: bool,
) -> Result<(CompanyObservation, Option<CompanyJob>), ReadError>
where
    R: FnMut(String) -> Rf,
    Rf: Future<Output = Result<Vec<SocketAddr>, ReadError>>,
    F: FnMut(Url, Vec<SocketAddr>, usize) -> Ff,
    Ff: Future<Output = Result<PageReply, ReadError>>,
{
    let mut current = checked_url(source_url).ok_or(ReadError::Refused)?;
    current.set_fragment(None);
    let operation = async {
        let mut remaining = MAX_BODY_BYTES;
        for redirects in 0..=MAX_REDIRECTS {
            if Instant::now() >= deadline {
                return Err(ReadError::Timeout);
            }
            let host = current.host_str().ok_or(ReadError::Refused)?.to_owned();
            let addresses = public_resolution(resolve(host).await?).ok_or(ReadError::Refused)?;
            if Instant::now() >= deadline {
                return Err(ReadError::Timeout);
            }
            let response = fetch(current.clone(), addresses.clone(), remaining).await?;
            if !addresses.contains(&response.peer) {
                return Err(ReadError::Refused);
            }
            remaining = remaining
                .checked_sub(response.body.len())
                .ok_or(ReadError::UnsupportedContent)?;
            if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
                if redirects == MAX_REDIRECTS {
                    return Err(ReadError::Refused);
                }
                current = response
                    .location
                    .as_deref()
                    .and_then(|location| redirected(&current, location))
                    .ok_or(ReadError::Refused)?;
            } else {
                if response.status != 200 {
                    return Err(ReadError::Unavailable);
                }
                if !response.content_type.as_deref().is_some_and(is_html) {
                    return Err(ReadError::UnsupportedContent);
                }
                let observed_at = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .ok()
                    .and_then(|value| i64::try_from(value.as_secs()).ok())
                    .ok_or(ReadError::Unavailable)?;
                // A caller may poll this read while it holds a lock, and no
                // deadline can interrupt tokenizing. A hostile page takes long.
                let source_url = source_url.to_owned();
                let final_url = current.clone();
                return tokio::task::spawn_blocking(move || {
                    parse_observed_page(
                        &response.body,
                        &source_url,
                        &final_url,
                        observed_at,
                        with_opening && redirects == 0,
                    )
                })
                .await
                .map_err(|_| ReadError::Unavailable)?;
            }
        }
        Err(ReadError::Refused)
    };
    let result = tokio::time::timeout_at(deadline.into(), operation)
        .await
        .map_err(|_| ReadError::Timeout)?;
    if Instant::now() >= deadline {
        return Err(ReadError::Timeout);
    }
    result
}
