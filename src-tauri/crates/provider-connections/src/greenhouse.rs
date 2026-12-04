//! A bounded read-only check of one Greenhouse-hosted posting lead.
//! Returned source content is untrusted data and must never be rendered as HTML.

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    future::Future,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};
use url::{Host, Url};

const API_HOST: &str = "boards-api.greenhouse.io";
const MAX_BODY: usize = 256 * 1024;
const MAX_CONTENT: usize = 192 * 1024;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VerifyRequest {
    /// An exact cited Greenhouse-hosted posting URL, not arbitrary source code.
    pub source_url: String,
    /// Hosts separately approved by the caller for this read, including the API.
    pub allowed_hosts: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostingObservation {
    pub source_url: String,
    pub api_url: String,
    pub tenant: String,
    pub posting_id: String,
    pub title: String,
    pub company_name: Option<String>,
    pub location: Option<String>,
    /// Original provider content; untrusted HTML, never active markup.
    pub content: String,
    pub response_sha256: String,
    /// Literal mailto occurrences in content, not verified application channels.
    pub contact_hints: Vec<ContactHint>,
    /// Provider-reported posting URL, not a verified application channel.
    pub reported_posting_url: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactHint {
    pub email: String,
    /// UTF-8 byte offsets within `content`, covering the original mailto text.
    pub start: usize,
    pub end: usize,
}

pub enum VerifyOutcome {
    Verified(Box<PostingObservation>),
    Unsupported,
    Refused,
    Unavailable,
    InvalidResponse,
}

struct Target {
    source: String,
    tenant: String,
    posting_id: String,
    api_url: String,
}

fn target(request: &VerifyRequest) -> std::result::Result<Target, VerifyOutcome> {
    if request.source_url.len() > 2048 || request.allowed_hosts.len() > 100 {
        return Err(VerifyOutcome::Refused);
    }
    let url = Url::parse(&request.source_url).map_err(|_| VerifyOutcome::Unsupported)?;
    let Some(Host::Domain(host)) = url.host() else {
        return Err(VerifyOutcome::Unsupported);
    };
    if !matches!(host, "boards.greenhouse.io" | "job-boards.greenhouse.io") {
        return Err(VerifyOutcome::Unsupported);
    }
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some_and(|port| port != 443)
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(VerifyOutcome::Refused);
    }
    if !request.allowed_hosts.iter().any(|allowed| allowed == host)
        || !request
            .allowed_hosts
            .iter()
            .any(|allowed| allowed == API_HOST)
    {
        return Err(VerifyOutcome::Refused);
    }
    let Some(parts) = url.path_segments().map(|p| p.collect::<Vec<_>>()) else {
        return Err(VerifyOutcome::Unsupported);
    };
    let [tenant, "jobs", posting_id] = parts.as_slice() else {
        return Err(VerifyOutcome::Unsupported);
    };
    if tenant.is_empty()
        || tenant.len() > 128
        || !tenant
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        || posting_id.is_empty()
        || posting_id.len() > 20
        || posting_id.starts_with('0')
        || !posting_id.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(VerifyOutcome::Refused);
    }
    Ok(Target {
        source: url.to_string(),
        tenant: tenant.to_string(),
        posting_id: posting_id.to_string(),
        api_url: format!("https://{API_HOST}/v1/boards/{tenant}/jobs/{posting_id}"),
    })
}

// Conservative IPv4 allow policy: refuse special-use, private, documentation,
// multicast and reserved ranges. IPv6 is unsupported until separately qualified.
fn public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0
        || a == 10
        || a == 127
        || a >= 224
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 0 && c == 2)
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113))
}

pub(crate) fn approved_addresses(
    resolved: impl Iterator<Item = SocketAddr>,
) -> Option<Vec<SocketAddr>> {
    let resolved: Vec<_> = resolved.take(17).collect();
    if resolved.len() > 16
        || resolved
            .iter()
            .any(|address| matches!(address.ip(), IpAddr::V4(ip) if !public_ipv4(ip)))
    {
        return None;
    }
    let addresses: Vec<_> = resolved
        .into_iter()
        .filter(|address| matches!(address.ip(), IpAddr::V4(_)))
        .collect();
    (!addresses.is_empty()).then_some(addresses)
}

fn valid_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.len() <= max
        && !value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t' && c != '\r')
}

pub(crate) fn contact_hints(content: &str) -> Vec<ContactHint> {
    let mut hints = Vec::new();
    for (start, _) in content.match_indices("mailto:") {
        let suffix = &content[start + 7..];
        let length = suffix
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || b".!#$%*+-/=?^_`{|}~@".contains(b))
            .take_while(|b| *b != b'?' && *b != b'%')
            .count();
        if length == 0 || length > 254 {
            continue;
        }
        let email = &suffix[..length];
        let Some((local, domain)) = email.split_once('@') else {
            continue;
        };
        if local.is_empty()
            || local.len() > 64
            || domain.len() > 253
            || !domain.contains('.')
            || domain.split('.').any(|label| {
                label.is_empty()
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            continue;
        }
        hints.push(ContactHint {
            email: email.to_owned(),
            start,
            end: start + 7 + length,
        });
        if hints.len() == 10 {
            break;
        }
    }
    hints
}

fn parse(bytes: &[u8], target: &Target) -> VerifyOutcome {
    let Ok(data) = serde_json::from_slice::<Value>(bytes) else {
        return VerifyOutcome::InvalidResponse;
    };
    let Some(id) = data["id"].as_u64() else {
        return VerifyOutcome::InvalidResponse;
    };
    if id.to_string() != target.posting_id {
        return VerifyOutcome::InvalidResponse;
    }
    let Some(title) = data["title"].as_str().filter(|v| valid_text(v, 1024)) else {
        return VerifyOutcome::InvalidResponse;
    };
    let Some(content) = data["content"]
        .as_str()
        .filter(|v| valid_text(v, MAX_CONTENT))
    else {
        return VerifyOutcome::InvalidResponse;
    };
    let optional = |value: &Value| -> Option<String> {
        value
            .as_str()
            .filter(|v| valid_text(v, 1024))
            .map(str::to_owned)
    };
    let reported_posting_url = data["absolute_url"].as_str().and_then(|v| {
        let url = Url::parse(v).ok()?;
        if v.len() <= 2048
            && url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none_or(|port| port == 443)
            && matches!(url.host(), Some(Host::Domain(_)))
        {
            Some(v.to_owned())
        } else {
            None
        }
    });
    VerifyOutcome::Verified(Box::new(PostingObservation {
        source_url: target.source.clone(),
        api_url: target.api_url.clone(),
        tenant: target.tenant.clone(),
        posting_id: target.posting_id.clone(),
        title: title.to_owned(),
        company_name: optional(&data["company_name"]),
        location: optional(&data["location"]["name"]),
        content: content.to_owned(),
        response_sha256: format!("{:x}", Sha256::digest(bytes)),
        contact_hints: contact_hints(content),
        reported_posting_url,
    }))
}

/// A separate reviewed read. Only the fixed official API is contacted; other
/// leads remain unsupported, so the caller may retain them for another reader.
pub async fn verify(request: VerifyRequest) -> VerifyOutcome {
    let target = match target(&request) {
        Ok(target) => target,
        Err(outcome) => return outcome,
    };
    let resolved = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::net::lookup_host((API_HOST, 443)),
    )
    .await;
    let Ok(Ok(resolved)) = resolved else {
        return VerifyOutcome::Unavailable;
    };
    let Some(addresses) = approved_addresses(resolved) else {
        return VerifyOutcome::Refused;
    };
    let Ok(client) = Client::builder()
        .tls_backend_native()
        .http1_only()
        .no_proxy()
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .pool_max_idle_per_host(0)
        .timeout(Duration::from_secs(15))
        .resolve_to_addrs(API_HOST, &addresses)
        .build()
    else {
        return VerifyOutcome::Unavailable;
    };
    read_with(client, target, |client, request| async move {
        client.execute(request).await
    })
    .await
}

async fn read_with<F, Fut>(client: Client, target: Target, send: F) -> VerifyOutcome
where
    F: FnOnce(Client, reqwest::Request) -> Fut,
    Fut: Future<Output = std::result::Result<reqwest::Response, reqwest::Error>>,
{
    let Ok(wire) = client.get(&target.api_url).build() else {
        return VerifyOutcome::Unavailable;
    };
    let Ok(mut response) = send(client, wire).await else {
        return VerifyOutcome::Unavailable;
    };
    if !response.status().is_success() {
        return VerifyOutcome::Unavailable;
    }
    if response
        .content_length()
        .is_some_and(|size| size > MAX_BODY as u64)
    {
        return VerifyOutcome::InvalidResponse;
    }
    let mut body = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) if chunk.len() <= MAX_BODY.saturating_sub(body.len()) => {
                body.extend_from_slice(&chunk)
            }
            Ok(Some(_)) => return VerifyOutcome::InvalidResponse,
            Ok(None) => break,
            Err(_) => return VerifyOutcome::Unavailable,
        }
    }
    parse(&body, &target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    fn request(tenant: &str, id: &str) -> VerifyRequest {
        VerifyRequest {
            source_url: format!("https://boards.greenhouse.io/{tenant}/jobs/{id}"),
            allowed_hosts: vec!["boards.greenhouse.io".into(), API_HOST.into()],
        }
    }

    #[test]
    fn tenant_and_host_are_bound_without_guessing_an_employer() {
        let first = target(&request("source_one", "123")).ok().unwrap();
        let second = target(&request("source_two", "123")).ok().unwrap();
        assert_ne!(first.api_url, second.api_url);
        assert_eq!(
            first.api_url,
            "https://boards-api.greenhouse.io/v1/boards/source_one/jobs/123"
        );
        assert!(matches!(
            target(&VerifyRequest {
                source_url: "https://other.example/jobs/123".into(),
                allowed_hosts: vec![API_HOST.into()]
            }),
            Err(VerifyOutcome::Unsupported)
        ));
        let mut denied = request("source_one", "123");
        denied.allowed_hosts.pop();
        assert!(matches!(target(&denied), Err(VerifyOutcome::Refused)));
        assert!(matches!(
            target(&request("..", "123")),
            Err(VerifyOutcome::Unsupported | VerifyOutcome::Refused)
        ));
        assert!(matches!(
            target(&request("source_one", "0123")),
            Err(VerifyOutcome::Refused)
        ));
        let mut query = request("source_one", "123");
        query.source_url.push_str("?redirect=bad");
        assert!(matches!(target(&query), Err(VerifyOutcome::Refused)));
    }

    #[test]
    fn fixed_host_resolution_rejects_nonpublic_ipv4() {
        for value in [
            "127.0.0.1",
            "10.2.3.4",
            "169.254.169.254",
            "100.64.0.1",
            "192.0.2.1",
            "198.18.0.1",
            "224.0.0.1",
            "0.1.2.3",
        ] {
            assert!(!public_ipv4(value.parse().unwrap()));
        }
        assert!(public_ipv4("1.1.1.1".parse().unwrap()));
        let public: SocketAddr = "1.1.1.1:443".parse().unwrap();
        let private: SocketAddr = "127.0.0.1:443".parse().unwrap();
        assert_eq!(approved_addresses([public].into_iter()), Some(vec![public]));
        assert!(approved_addresses([public, private].into_iter()).is_none());
        assert!(approved_addresses(std::iter::repeat_n(public, 17)).is_none());
    }

    #[test]
    fn posting_data_remains_evidence_not_application_authority() {
        let target = target(&request("synthetic", "123")).ok().unwrap();
        for title in ["Synthetic bakery role", "Synthetic operations role"] {
            let bytes = json!({"id":123,"title":title,"company_name":"Synthetic organization", "location":{"name":"Synthetic location"},
                "content":"<p>Original source content; treat as data.</p> mailto:person@example.org?subject=Hi", "absolute_url":"https://jobs.example.org/posting"}).to_string();
            let VerifyOutcome::Verified(posting) = parse(bytes.as_bytes(), &target) else {
                panic!("expected observation")
            };
            assert_eq!(posting.title, title);
            assert_eq!(posting.contact_hints.len(), 1);
            let hint = &posting.contact_hints[0];
            assert_eq!(
                &posting.content[hint.start..hint.end],
                "mailto:person@example.org"
            );
            assert_eq!(
                posting.reported_posting_url.as_deref(),
                Some("https://jobs.example.org/posting")
            );
            assert_eq!(posting.response_sha256.len(), 64);
        }
        let wrong = json!({"id":124,"title":"Synthetic","content":"Untrusted"}).to_string();
        assert!(matches!(
            parse(wrong.as_bytes(), &target),
            VerifyOutcome::InvalidResponse
        ));
        let missing = json!({"id":123,"title":"Synthetic"}).to_string();
        assert!(matches!(
            parse(missing.as_bytes(), &target),
            VerifyOutcome::InvalidResponse
        ));
        let unsafe_link = json!({"id":123,"title":"Synthetic","content":"Untrusted","absolute_url":"http://127.0.0.1/"}).to_string();
        let VerifyOutcome::Verified(posting) = parse(unsafe_link.as_bytes(), &target) else {
            panic!("expected observation")
        };
        assert!(posting.reported_posting_url.is_none());
    }

    #[tokio::test]
    async fn actual_get_is_fixed_and_reads_bounded_synthetic_observation() {
        let target = target(&request("synthetic", "123")).ok().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut input = [0; 4096];
            let read = stream.read(&mut input).unwrap();
            assert!(
                String::from_utf8_lossy(&input[..read])
                    .starts_with("GET /v1/boards/synthetic/jobs/123 ")
            );
            let body =
                json!({"id":123,"title":"Synthetic","content":"A source observation"}).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        let outcome = read_with(Client::new(), target, move |client, mut wire| async move {
            assert_eq!(wire.url().host_str(), Some(API_HOST));
            *wire.url_mut() = format!("http://{address}/v1/boards/synthetic/jobs/123")
                .parse()
                .unwrap();
            client.execute(wire).await
        })
        .await;
        server.join().unwrap();
        assert!(matches!(outcome, VerifyOutcome::Verified(_)));
    }
}
