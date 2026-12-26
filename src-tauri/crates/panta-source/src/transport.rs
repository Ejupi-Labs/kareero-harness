use std::{error::Error, io::ErrorKind, time::Duration};

use reqwest::{Client, header};
use time::OffsetDateTime;
use url::Url;

use crate::{ErrorBodyState, ErrorDiagnostic, ReadFailure, Response, error_diagnostic};

const DEADLINE: Duration = Duration::from_secs(8);
#[cfg(all(test, target_os = "linux"))]
thread_local! {
    pub(crate) static RETAINED_TEST_TIME_ADVANCE: std::cell::Cell<Duration> = const {
        std::cell::Cell::new(Duration::ZERO)
    };
}

const ERROR_BODY_LIMIT: usize = 4096;
const ERROR_BODY_BUDGET: Duration = Duration::from_millis(100);
pub(crate) const MAX_BYTES: usize = 512 * 1024;
const USER_AGENT: &str = concat!(
    "Kareero/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/Ejupi-Labs/kareero-harness)"
);

pub(crate) struct Reply {
    pub(crate) status: u16,
    pub(crate) content_type: Option<String>,
    pub(crate) retry_after: Option<String>,
    pub(crate) request_id: Option<String>,
    pub(crate) received_at: OffsetDateTime,
    pub(crate) body: Vec<u8>,
    pub(crate) error_diagnostic: Option<ErrorDiagnostic>,
}

impl Reply {
    pub(crate) fn response(&self) -> Response<'_> {
        Response {
            status: self.status,
            content_type: self.content_type.as_deref(),
            retry_after: self.retry_after.as_deref(),
            received_at: self.received_at,
            body: &self.body,
        }
    }
}

fn builder() -> reqwest::ClientBuilder {
    Client::builder()
        .tls_backend_native()
        .http1_only()
        .no_proxy()
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .pool_max_idle_per_host(0)
        .timeout(DEADLINE)
        .user_agent(USER_AGENT)
}

pub(crate) fn client() -> Result<Client, ReadFailure> {
    builder()
        .https_only(true)
        .build()
        .map_err(|_| ReadFailure::TransportUnavailable)
}

fn classify_error(error: reqwest::Error) -> ReadFailure {
    if error.is_timeout() {
        return ReadFailure::Timeout;
    }
    let mut cause = error.source();
    while let Some(err) = cause {
        if let Some(io) = err.downcast_ref::<std::io::Error>()
            && io.kind() == ErrorKind::NetworkUnreachable
        {
            return ReadFailure::NetworkUnreachable;
        }
        cause = err.source();
    }
    ReadFailure::TransportUnavailable
}

fn provider_url(reviewed: &Url) -> Result<Url, ReadFailure> {
    let mut outgoing = crate::request::jobs_url();
    if reviewed.path() != outgoing.path() && !reviewed.path().starts_with("/api/v1/jobs/") {
        return Err(ReadFailure::InvalidRequest);
    }
    outgoing.set_path(reviewed.path());
    outgoing.set_query(reviewed.query());
    if &outgoing != reviewed {
        return Err(ReadFailure::InvalidRequest);
    }
    Ok(outgoing)
}

pub(crate) async fn get(client: &Client, reviewed: Url) -> Result<Reply, ReadFailure> {
    get_with_deadline(client, provider_url(&reviewed)?, DEADLINE).await
}

#[cfg(test)]
pub(super) async fn get_from_loopback_fixture(
    reviewed: Url,
    receiver: std::net::SocketAddr,
) -> Result<Reply, ReadFailure> {
    assert!(receiver.ip().is_loopback());
    let original = provider_url(&reviewed)?;
    let mut local = Url::parse(&format!("http://{receiver}")).unwrap();
    local.set_path(original.path());
    local.set_query(original.query());
    let client = builder().build().unwrap();
    get_with_deadline(&client, local, DEADLINE).await
}

async fn get_with_deadline(
    client: &Client,
    url: Url,
    deadline: Duration,
) -> Result<Reply, ReadFailure> {
    let until = tokio::time::Instant::now() + deadline;
    let response = tokio::time::timeout_at(until, send_request(client, url))
        .await
        .map_err(|_| ReadFailure::Timeout)?
        .map_err(classify_error)?;
    read_response(response, until, false).await
}

fn send_request(
    client: &Client,
    url: Url,
) -> impl std::future::Future<Output = Result<reqwest::Response, reqwest::Error>> + use<> {
    client
        .get(url)
        .header(header::ACCEPT, "application/json")
        .send()
}

#[cfg(target_os = "linux")]
mod retained_send {
    use super::*;
    use std::{
        future::Future,
        pin::Pin,
        task::{Context, Poll},
    };

    #[cfg(any(test, feature = "fixture-responses"))]
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    pub(crate) enum Destination {
        Provider,
        #[cfg(any(test, feature = "fixture-responses"))]
        Loopback {
            receiver: std::net::SocketAddr,
            first_polls: Option<Arc<AtomicUsize>>,
        },
    }

    type SendFuture =
        Pin<Box<dyn Future<Output = Result<reqwest::Response, reqwest::Error>> + Send>>;

    pub(crate) struct PreparedSend {
        client: Client,
        url: Url,
        until: tokio::time::Instant,
        #[cfg(any(test, feature = "fixture-responses"))]
        first_polls: Option<Arc<AtomicUsize>>,
    }

    impl PreparedSend {
        /// Prepare the validated endpoint and fixed TLS client before the last
        /// native accounting check. Do not construct the request future yet.
        pub(crate) fn prepare(
            reviewed: &Url,
            destination: &Destination,
        ) -> Result<Self, ReadFailure> {
            let original = provider_url(reviewed)?;
            let until = tokio::time::Instant::now() + DEADLINE;
            match destination {
                Destination::Provider => Ok(Self {
                    client: client()?,
                    url: original,
                    until,
                    #[cfg(any(test, feature = "fixture-responses"))]
                    first_polls: None,
                }),
                #[cfg(any(test, feature = "fixture-responses"))]
                Destination::Loopback {
                    receiver,
                    first_polls,
                } => {
                    if !receiver.ip().is_loopback() {
                        return Err(ReadFailure::InvalidRequest);
                    }
                    let mut url = Url::parse(&format!("http://{receiver}"))
                        .map_err(|_| ReadFailure::InvalidRequest)?;
                    url.set_path(original.path());
                    url.set_query(original.query());
                    let client = builder()
                        .build()
                        .map_err(|_| ReadFailure::TransportUnavailable)?;
                    Ok(Self {
                        client,
                        url,
                        until,
                        first_polls: first_polls.clone(),
                    })
                }
            }
        }

        pub(crate) fn still_current(&self) -> bool {
            retained_now() < self.until
        }

        /// Invoked only inside the native authority callback. Construct and poll
        /// the actual request together, preserving that future for the wait.
        pub(crate) fn start(&self, cx: &mut Context<'_>) -> Result<StartedSend, ReadFailure> {
            if !self.still_current() {
                return Err(ReadFailure::Timeout);
            }
            let mut future: SendFuture = Box::pin(send_request(&self.client, self.url.clone()));
            if !self.still_current() {
                return Err(ReadFailure::Timeout);
            }
            let first = future.as_mut().poll(cx);
            #[cfg(any(test, feature = "fixture-responses"))]
            if let Some(first_polls) = &self.first_polls {
                first_polls.fetch_add(1, Ordering::Release);
            }
            Ok(StartedSend {
                future,
                first,
                until: self.until,
            })
        }
    }

    fn retained_now() -> tokio::time::Instant {
        let now = tokio::time::Instant::now();
        #[cfg(test)]
        let now = now + RETAINED_TEST_TIME_ADVANCE.get();
        now
    }

    pub(super) async fn retained_timeout<T>(
        until: tokio::time::Instant,
        future: impl Future<Output = T>,
    ) -> Result<T, ReadFailure> {
        let mut future = std::pin::pin!(future);
        tokio::time::timeout_at(
            until,
            std::future::poll_fn(|cx| {
                if retained_now() >= until {
                    return Poll::Ready(Err(ReadFailure::Timeout));
                }
                future.as_mut().poll(cx).map(|value| {
                    if retained_now() >= until {
                        Err(ReadFailure::Timeout)
                    } else {
                        Ok(value)
                    }
                })
            }),
        )
        .await
        .map_err(|_| ReadFailure::Timeout)?
    }

    pub(crate) struct StartedSend {
        future: SendFuture,
        first: Poll<Result<reqwest::Response, reqwest::Error>>,
        until: tokio::time::Instant,
    }

    impl StartedSend {
        pub(crate) async fn finish(self) -> Result<Reply, ReadFailure> {
            let response = retained_timeout(self.until, async {
                match self.first {
                    Poll::Ready(value) => value,
                    Poll::Pending => self.future.await,
                }
            })
            .await?
            .map_err(classify_error)?;
            read_response(response, self.until, true).await
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) use retained_send::{Destination as RetainedDestination, PreparedSend, StartedSend};

async fn read_response(
    mut response: reqwest::Response,
    until: tokio::time::Instant,
    retained: bool,
) -> Result<Reply, ReadFailure> {
    #[cfg(not(target_os = "linux"))]
    let _ = retained;
    let received_at = OffsetDateTime::now_utc();
    let headers = response.headers();
    let status = response.status().as_u16();
    let short = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.len() <= 256)
            .map(str::to_owned)
    };
    let request_id = short("x-request-id").filter(|s| valid_request_id(s));
    let content_type = short("content-type");
    // Preserve Retry-After even for a slow or non-JSON error body. The body of
    // an unsuccessful response contains no listing evidence and is never needed.
    let mut waits = headers.get_all(header::RETRY_AFTER).iter();
    let retry_after = match (waits.next(), waits.next()) {
        (None, _) => None,
        (Some(value), None) => value.to_str().ok().map(str::to_owned),
        // Multiple incompatible holds cannot safely establish an earlier deadline.
        (Some(_), Some(_)) => Some(u128::MAX.to_string()),
    };
    let mut body = Vec::new();
    let mut error_diagnostic = None;
    if status == 200 {
        if response
            .content_length()
            .is_some_and(|len| len > MAX_BYTES as u64)
        {
            return Err(ReadFailure::Source(crate::ProviderFailure::InvalidResponse));
        }
        loop {
            let chunk = response.chunk();
            #[cfg(target_os = "linux")]
            let chunk = if retained {
                retained_send::retained_timeout(until, chunk).await?
            } else {
                tokio::time::timeout_at(until, chunk)
                    .await
                    .map_err(|_| ReadFailure::Timeout)?
            };
            #[cfg(not(target_os = "linux"))]
            let chunk = tokio::time::timeout_at(until, chunk)
                .await
                .map_err(|_| ReadFailure::Timeout)?;
            let Some(chunk) = chunk.map_err(classify_error)? else {
                break;
            };
            if chunk.len() > MAX_BYTES - body.len() {
                return Err(ReadFailure::Source(crate::ProviderFailure::InvalidResponse));
            }
            body.extend_from_slice(&chunk);
        }
    } else if status == 400 {
        let json = content_type
            .as_deref()
            .and_then(|v| v.split(';').next())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
        error_diagnostic = Some(if !json {
            ErrorDiagnostic::unavailable(ErrorBodyState::NotJson)
        } else if response
            .content_length()
            .is_some_and(|v| v > ERROR_BODY_LIMIT as u64)
        {
            ErrorDiagnostic::unavailable(ErrorBodyState::TooLarge)
        } else {
            let end = until.min(tokio::time::Instant::now() + ERROR_BODY_BUDGET);
            let body = collect_error_body(&mut response);
            #[cfg(target_os = "linux")]
            let diagnostic = if retained {
                retained_send::retained_timeout(end, body).await.ok()
            } else {
                tokio::time::timeout_at(end, body).await.ok()
            };
            #[cfg(not(target_os = "linux"))]
            let diagnostic = tokio::time::timeout_at(end, body).await.ok();
            diagnostic.unwrap_or_else(|| ErrorDiagnostic::unavailable(ErrorBodyState::TimedOut))
        });
    }
    Ok(Reply {
        status,
        content_type,
        retry_after,
        request_id,
        received_at,
        body,
        error_diagnostic,
    })
}

async fn collect_error_body(response: &mut reqwest::Response) -> ErrorDiagnostic {
    let mut bytes = Vec::new();
    let state = loop {
        match response.chunk().await {
            Ok(Some(chunk)) if chunk.len() <= ERROR_BODY_LIMIT.saturating_sub(bytes.len()) => {
                bytes.extend_from_slice(&chunk)
            }
            Ok(Some(_)) => break Some(ErrorBodyState::TooLarge),
            Ok(None) => break None,
            Err(_) => break Some(ErrorBodyState::Unavailable),
        }
    };
    let result = state.map_or_else(
        || error_diagnostic::parse(&bytes),
        ErrorDiagnostic::unavailable,
    );
    bytes.fill(0);
    result
}

pub(crate) fn valid_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b':'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn retained_cutoff_rejects_ready_and_pending_stages_without_polling() {
        use super::retained_send::retained_timeout;
        use std::{future::poll_fn, task::Poll};

        for ready in [true, false] {
            let polls = std::cell::Cell::new(0);
            let cutoff = tokio::time::Instant::now() - Duration::from_millis(1);
            let result = retained_timeout(
                cutoff,
                poll_fn(|_| {
                    polls.set(polls.get() + 1);
                    if ready {
                        Poll::Ready(())
                    } else {
                        Poll::Pending
                    }
                }),
            )
            .await;
            assert!(matches!(result, Err(ReadFailure::Timeout)));
            assert_eq!(polls.get(), 0);
        }
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn retained_cutoff_refuses_buffered_success_body_but_keeps_an_observed_hold() {
        for (status, extra) in [
            ("200 OK", "Content-Type: application/json"),
            ("429 Too Many Requests", "Retry-After: 80"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
            let receiver = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    assert!(request.len() < 4096);
                    request.push(socket.read_u8().await.unwrap());
                }
                let response = format!(
                    "HTTP/1.1 {status}\r\n{extra}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                );
                socket.write_all(response.as_bytes()).await.unwrap();
            });
            let response = send_request(&builder().build().unwrap(), url)
                .await
                .unwrap();
            receiver.await.unwrap();
            let result = read_response(response, tokio::time::Instant::now(), true).await;
            if status == "200 OK" {
                assert!(matches!(result, Err(ReadFailure::Timeout)));
            } else {
                assert_eq!(result.unwrap().retry_after.as_deref(), Some("80"));
            }
        }
    }

    #[tokio::test]
    async fn bad_request_body_is_bounded_closed_and_never_exposed() {
        use crate::{ErrorParameter, ProviderErrorCode};
        for (content_type, payload, expected_body, expected_code, expected_parameter) in [
            (
                "application/json",
                r#"{"error":{"code":"invalid_request","message":"limit must be an integer.","request_id":"synthetic"}}"#,
                ErrorBodyState::Parsed,
                ProviderErrorCode::InvalidRequest,
                ErrorParameter::Limit,
            ),
            (
                "application/json",
                r#"{"error":{"code":"invalid_request","message":"private query reflected"}}"#,
                ErrorBodyState::Parsed,
                ProviderErrorCode::InvalidRequest,
                ErrorParameter::Unknown,
            ),
            (
                "application/json",
                r#"{"error":{"code":"new_code","message":"limit must be an integer."}}"#,
                ErrorBodyState::Parsed,
                ProviderErrorCode::Other,
                ErrorParameter::Unknown,
            ),
            (
                "application/json",
                "not json",
                ErrorBodyState::Malformed,
                ProviderErrorCode::Missing,
                ErrorParameter::Unknown,
            ),
            (
                "text/plain",
                "private query",
                ErrorBodyState::NotJson,
                ProviderErrorCode::Missing,
                ErrorParameter::Unknown,
            ),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let body = payload.to_owned();
            let writer = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0; 1024];
                let _ = socket.read(&mut request).await;
                socket.write_all(format!("HTTP/1.1 400 Bad Request\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
                drop(socket);
                assert!(
                    tokio::time::timeout(Duration::from_millis(100), listener.accept())
                        .await
                        .is_err()
                );
            });
            let url = Url::parse(&format!("http://{address}/jobs")).unwrap();
            let reply = get_with_deadline(&builder().build().unwrap(), url, DEADLINE)
                .await
                .unwrap();
            assert_eq!(reply.status, 400);
            assert!(reply.body.is_empty());
            let diagnostic = reply.error_diagnostic.unwrap();
            assert_eq!(
                (diagnostic.body_state, diagnostic.code, diagnostic.parameter),
                (expected_body, expected_code, expected_parameter)
            );
            assert!(
                !serde_json::to_string(&diagnostic)
                    .unwrap()
                    .contains("private")
            );
            writer.await.unwrap();
        }
    }

    #[tokio::test]
    async fn slow_or_oversized_400_preserves_status_without_retaining_body() {
        for oversized in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let writer = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0; 1024];
                let _ = socket.read(&mut request).await;
                let length = if oversized { 4097 } else { 100 };
                socket.write_all(format!("HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {length}\r\n\r\n").as_bytes()).await.unwrap();
                if !oversized {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            });
            let start = std::time::Instant::now();
            let url = Url::parse(&format!("http://{address}/jobs")).unwrap();
            let reply = get_with_deadline(&builder().build().unwrap(), url, Duration::from_secs(2))
                .await
                .unwrap();
            assert_eq!(reply.status, 400);
            assert!(reply.body.is_empty());
            assert_eq!(
                reply.error_diagnostic.unwrap().body_state,
                if oversized {
                    ErrorBodyState::TooLarge
                } else {
                    ErrorBodyState::TimedOut
                }
            );
            assert!(start.elapsed() < Duration::from_secs(1));
            writer.await.unwrap();
        }
    }

    #[tokio::test]
    async fn local_http_observation_measures_one_bounded_get_and_no_redirect_follow() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let test_client = builder().build().unwrap();
        let request = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = [0; 4096];
            let mut len = 0;
            while !bytes[..len].windows(4).any(|w| w == b"\r\n\r\n") {
                let n = socket.read(&mut bytes[len..]).await.unwrap();
                assert!(n > 0);
                len += n;
            }
            let request = String::from_utf8_lossy(&bytes[..len]).to_ascii_lowercase();
            assert!(request.starts_with("get /jobs http/1.1\r\n"));
            assert!(request.contains("accept: application/json"));
            assert!(request.contains("user-agent: kareero/"));
            assert!(!request.contains("authorization:") && !request.contains("cookie:"));
            socket.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://{addr}/other\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
            drop(socket);
            assert!(
                tokio::time::timeout(Duration::from_millis(100), listener.accept())
                    .await
                    .is_err()
            );
        });
        let result = get_with_deadline(
            &test_client,
            Url::parse(&format!("http://{addr}/jobs")).unwrap(),
            DEADLINE,
        )
        .await
        .unwrap();
        assert_eq!(result.status, 302);
        request.await.unwrap();
    }

    #[tokio::test]
    async fn slow_body_cannot_extend_the_total_attempt_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let writer = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 1024];
            let _ = socket.read(&mut buf).await;
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n")
                .await
                .unwrap();
            for _ in 0..20 {
                if socket.write_all(b"x").await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
        });
        let result = get_with_deadline(
            &builder().build().unwrap(),
            Url::parse(&format!("http://{addr}/jobs")).unwrap(),
            Duration::from_millis(250),
        )
        .await;
        assert!(matches!(result, Err(ReadFailure::Timeout)));
        writer.await.unwrap();
    }

    #[test]
    fn provider_endpoint_preserves_reviewed_path_and_query() {
        for reviewed in [
            "https://withpanta.com/api/v1/jobs?q=data+analysis%2B&offset=0",
            "https://withpanta.com/api/v1/jobs/a%2Fb%20caf%C3%A9",
            "https://withpanta.com/api/v1/jobs?",
        ] {
            let url = Url::parse(reviewed).unwrap();
            assert_eq!(provider_url(&url).unwrap().as_str(), reviewed);
        }
    }

    #[tokio::test]
    async fn production_transport_rejects_nonprovider_destinations_before_io() {
        let c = client().unwrap();
        for url in [
            "http://withpanta.com/api/v1/jobs",
            "https://example.test/api/v1/jobs",
            "https://withpanta.com/api/v1/workspace",
            "https://withpanta.com/api/v1/jobs-preview",
            "https://withpanta.com/api/v1/jobs#details",
            "https://withpanta.com:8443/api/v1/jobs",
            "https://user@withpanta.com/api/v1/jobs",
        ] {
            assert!(matches!(
                get(&c, Url::parse(url).unwrap()).await,
                Err(ReadFailure::InvalidRequest)
            ));
        }
    }

    #[tokio::test]
    async fn applies_size_limit_to_declared_and_streamed_bodies() {
        let client = builder().build().unwrap();
        for declared in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let writer = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0; 1024];
                let _ = socket.read(&mut request).await;
                let header = if declared {
                    format!("Content-Length: {}\r\n", MAX_BYTES + 1)
                } else {
                    "Connection: close\r\n".into()
                };
                socket
                    .write_all(format!("HTTP/1.1 200 OK\r\n{header}\r\n").as_bytes())
                    .await
                    .unwrap();
                if !declared {
                    let _ = socket.write_all(&vec![b'x'; MAX_BYTES + 1]).await;
                }
            });
            let url = Url::parse(&format!("http://{address}/jobs")).unwrap();
            assert!(matches!(
                get_with_deadline(&client, url, DEADLINE).await,
                Err(ReadFailure::Source(crate::ProviderFailure::InvalidResponse))
            ));
            writer.await.unwrap();
        }
    }

    #[tokio::test]
    async fn rate_limit_headers_survive_an_unread_error_body() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let writer = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 1024];
            let _ = socket.read(&mut request).await;
            socket.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 120\r\nX-Request-ID: read-7\r\nContent-Length: 65536\r\n\r\n").await.unwrap();
            // End the exchange with an incomplete body.
        });
        let url = Url::parse(&format!("http://{address}/jobs")).unwrap();
        let reply = get_with_deadline(&builder().build().unwrap(), url, DEADLINE)
            .await
            .unwrap();
        assert_eq!(reply.status, 429);
        assert_eq!(reply.retry_after.as_deref(), Some("120"));
        assert_eq!(reply.request_id.as_deref(), Some("read-7"));
        assert!(reply.body.is_empty());
        writer.await.unwrap();
    }
}
