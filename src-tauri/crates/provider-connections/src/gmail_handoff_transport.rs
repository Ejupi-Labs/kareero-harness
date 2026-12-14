use crate::{
    Failure, Result,
    gmail::ClaimedMailAuthority,
    gmail_active_write::{GuardedIo, WriteBoundary, WriteObservation},
    gmail_handoff::{HandoffClock, HandoffRefusal, OriginalCutoff},
};
use http_body_util::{BodyExt, Full};
use hyper::{
    Method, Request, Response, Uri,
    body::{Bytes, Incoming},
    client::conn::http1,
    header,
};
use hyper_tls::HttpsConnector;
use hyper_util::client::legacy::connect::HttpConnector;
use std::{
    future::{Future, poll_fn},
    pin::Pin,
    task::{Context, Poll, Waker},
};
use tower_service::Service;

type RequestBody = Full<Bytes>;

/// A one-request native TLS connection. No application request is queued
/// while DNS, TCP, TLS or HTTP/1 readiness is pending.
pub(super) struct ReadyTransport {
    sender: http1::SendRequest<RequestBody>,
    request: Request<RequestBody>,
    connection: HttpConnection,
    boundary: WriteBoundary,
}

type HttpConnection = Pin<Box<dyn Future<Output = hyper::Result<()>> + Send>>;
type HttpResponse = Pin<Box<dyn Future<Output = Result<Response<Incoming>>> + Send>>;

/// The request is accepted by the HTTP/1 dispatcher but its private driver
/// cannot serialize it. Drop closes the unpublished connection.
pub(super) struct StagedRequest {
    response: HttpResponse,
    connection: HttpConnection,
    boundary: WriteBoundary,
}

pub(super) struct ActiveRequest {
    response: HttpResponse,
    connection: HttpConnection,
    pub(super) accepted_at: HandoffClock,
}

#[derive(Debug)]
pub(super) enum ReleaseError {
    Refused(HandoffRefusal),
    PossiblyReleased,
}

struct Driver(tokio::task::JoinHandle<()>);

impl Drop for Driver {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl ReadyTransport {
    pub(super) async fn connect(
        method: Method,
        endpoint: &str,
        authorization: header::HeaderValue,
        json_body: Vec<u8>,
    ) -> Result<Self> {
        let uri: Uri = endpoint.parse().map_err(|_| Failure::InvalidInput)?;
        let google = (uri.host() == Some("gmail.googleapis.com") && method == Method::POST)
            || (uri.host() == Some("openidconnect.googleapis.com") && method == Method::GET);
        let secure = match (uri.scheme_str(), uri.host(), uri.port_u16()) {
            (Some("https"), _, None | Some(443)) if google => true,
            // Only native synthetic fixtures supply this loopback endpoint.
            (Some("http"), Some("127.0.0.1"), Some(port)) if port >= 1024 => false,
            _ => return Err(Failure::InvalidInput),
        };
        let tls = native_tls::TlsConnector::new().map_err(|_| Failure::Unavailable)?;
        Self::connect_http1(method, uri, authorization, json_body, secure, tls).await
    }

    async fn connect_http1(
        method: Method,
        uri: Uri,
        authorization: header::HeaderValue,
        json_body: Vec<u8>,
        secure: bool,
        tls: native_tls::TlsConnector,
    ) -> Result<Self> {
        let host = uri.authority().ok_or(Failure::InvalidInput)?.as_str();
        let path = uri.path_and_query().ok_or(Failure::InvalidInput)?.as_str();
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, host)
            .header(header::AUTHORIZATION, authorization)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::CONTENT_LENGTH, json_body.len())
            .header(header::CONNECTION, "close")
            .body(Full::new(Bytes::from(json_body)))
            .map_err(|_| Failure::InvalidInput)?;

        let mut http = HttpConnector::new();
        http.enforce_http(false);
        let mut connector = HttpsConnector::from((http, tls.into()));
        connector.https_only(secure);
        let stream = connector
            .call(uri)
            .await
            .map_err(|_| Failure::Unavailable)?;
        let boundary = WriteBoundary::new();
        let (mut sender, connection) = http1::handshake(GuardedIo::new(stream, boundary.clone()))
            .await
            .map_err(|_| Failure::Unavailable)?;
        let mut connection: HttpConnection = Box::pin(connection);
        poll_fn(|cx| {
            if let Poll::Ready(result) = sender.poll_ready(cx) {
                return Poll::Ready(result.map_err(|_| Failure::Unavailable));
            }
            if connection.as_mut().poll(cx).is_ready() {
                return Poll::Ready(Err(Failure::Unavailable));
            }
            sender
                .poll_ready(cx)
                .map(|result| result.map_err(|_| Failure::Unavailable))
        })
        .await?;
        Ok(Self {
            sender,
            request,
            connection,
            boundary,
        })
    }

    /// Enqueue once on the ready sender while its private connection remains
    /// paused. Only Pending proves that the dispatcher kept the request: the
    /// untouched connection cannot have produced a response yet.
    pub(super) fn stage(self) -> Result<StagedRequest> {
        let Self {
            mut sender,
            request,
            connection,
            boundary,
        } = self;
        let attempt = sender.try_send_request(request);
        let mut response: HttpResponse =
            Box::pin(async move { attempt.await.map_err(|_| Failure::Unavailable) });
        match response
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Pending => Ok(StagedRequest {
                response,
                connection,
                boundary,
            }),
            Poll::Ready(_) => Err(Failure::Unavailable),
        }
    }
}

impl StagedRequest {
    /// Every poll before the first active write still needs the two native
    /// authority guards. After possible admission, never poll a replacement.
    pub(super) async fn release(
        mut self,
        cutoff: OriginalCutoff,
        authority: &impl ClaimedMailAuthority,
    ) -> std::result::Result<ActiveRequest, ReleaseError> {
        let deadline = cutoff.release_deadline();
        let release = poll_fn(|cx| {
            let guarded = authority
                .with_current(|verify| {
                    self.boundary.poll_with_witness(cutoff.clone(), verify, || {
                        self.connection.as_mut().poll(cx).is_ready()
                    })
                })
                .and_then(|result| result);
            let observed = self.boundary.observe_and_disarm();
            if let Err(refusal) = guarded {
                return Poll::Ready(Err(match observed {
                    WriteObservation::Accepted(_) | WriteObservation::Possible => {
                        ReleaseError::PossiblyReleased
                    }
                    _ => ReleaseError::Refused(refusal),
                }));
            }
            match observed {
                WriteObservation::Accepted(at) => Poll::Ready(Ok(at)),
                WriteObservation::Refused(reason) => {
                    Poll::Ready(Err(ReleaseError::Refused(reason)))
                }
                WriteObservation::Possible => Poll::Ready(Err(ReleaseError::PossiblyReleased)),
                WriteObservation::Unstarted if guarded == Ok(true) => Poll::Ready(Err(
                    ReleaseError::Refused(HandoffRefusal::TransportUnavailable),
                )),
                WriteObservation::Unstarted => Poll::Pending,
            }
        });
        let accepted_at = match tokio::time::timeout_at(deadline.into(), release).await {
            Ok(result) => result?,
            Err(_) => {
                let reason = cutoff
                    .availability(HandoffClock::sample())
                    .err()
                    .unwrap_or(HandoffRefusal::ClockUnproved);
                return Err(ReleaseError::Refused(reason));
            }
        };
        Ok(ActiveRequest {
            response: self.response,
            connection: self.connection,
            accepted_at,
        })
    }
}

impl ActiveRequest {
    /// Invoke only for a staged request already admitted by the original
    /// native authority and cutoff. Its response cannot grant a retry.
    pub(super) async fn finish(self) -> Result<serde_json::Value> {
        let Self {
            response,
            connection,
            ..
        } = self;
        let _driver = Driver(tokio::spawn(async move {
            let _ = connection.await;
        }));
        let response = response.await.map_err(|_| Failure::Unavailable)?;
        if !response.status().is_success() {
            return Err(Failure::Unavailable);
        }
        let mut body = response.into_body();
        let mut data = Vec::new();
        while let Some(frame) = body.frame().await {
            let frame = frame.map_err(|_| Failure::Unavailable)?;
            if let Ok(chunk) = frame.into_data() {
                if chunk.len() > super::gmail::MAX_REPLY.saturating_sub(data.len()) {
                    return Err(Failure::Unavailable);
                }
                data.extend_from_slice(&chunk);
            }
        }
        serde_json::from_slice(&data).map_err(|_| Failure::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gmail_handoff::{HandoffAuthority, HandoffClock, HandoffRefusal, MailHandoff};
    use std::time::{Duration, Instant, SystemTime};
    use tokio::{io::AsyncReadExt, net::TcpListener};
    use uuid::Uuid;

    async fn ready_loopback(listener: &TcpListener) -> ReadyTransport {
        ReadyTransport::connect(
            Method::POST,
            &format!("http://{}/send", listener.local_addr().unwrap()),
            header::HeaderValue::from_static("Bearer synthetic"),
            b"approved synthetic bytes".to_vec(),
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn staging_after_an_old_open_sample_cannot_send_at_cutoff_equality() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ready = ready_loopback(&listener).await;
        let (mut peer, _) = listener.accept().await.unwrap();

        let time = Instant::now();
        let clock =
            HandoffClock::synthetic(SystemTime::UNIX_EPOCH + Duration::from_secs(300), time);
        let deadline = SystemTime::UNIX_EPOCH + Duration::from_secs(301);
        let attempt = Uuid::new_v4();
        let mut gate = MailHandoff::new(attempt, Some(deadline), clock);

        // A caller obtained a pre-cutoff sample while preparing its request.
        // The connected driver stays parked through the later enqueue.
        let staged = ready.stage().unwrap();
        let final_sample = HandoffClock::synthetic(deadline, time + Duration::from_secs(1));
        assert!(matches!(
            gate.accept_at(attempt, HandoffAuthority::Current, final_sample, || staged),
            Err(HandoffRefusal::Expired)
        ));
        let mut bytes = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), peer.read_to_end(&mut bytes))
            .await
            .unwrap()
            .unwrap();
        assert!(bytes.is_empty());
    }

    struct AuthorityPause(Instant);

    impl ClaimedMailAuthority for AuthorityPause {
        fn with_current<T>(
            &self,
            action: impl FnOnce(&crate::gmail::MailCustodyWitness<'_>) -> T,
        ) -> std::result::Result<T, HandoffRefusal> {
            std::thread::sleep(self.0.saturating_duration_since(Instant::now()));
            Ok(action(&|| Ok(())))
        }
    }

    struct InvalidatedBeforeWrite;

    impl ClaimedMailAuthority for InvalidatedBeforeWrite {
        fn with_current<T>(
            &self,
            _: impl FnOnce(&crate::gmail::MailCustodyWitness<'_>) -> T,
        ) -> std::result::Result<T, HandoffRefusal> {
            Err(HandoffRefusal::AuthorityEnded)
        }
    }

    struct LostAuthorityReceipt;

    impl ClaimedMailAuthority for LostAuthorityReceipt {
        fn with_current<T>(
            &self,
            action: impl FnOnce(&crate::gmail::MailCustodyWitness<'_>) -> T,
        ) -> std::result::Result<T, HandoffRefusal> {
            let _ = action(&|| Ok(()));
            Err(HandoffRefusal::AuthorityUnproved)
        }
    }

    #[tokio::test]
    async fn pause_after_authority_observation_cannot_first_write_after_cutoff() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let staged = ready_loopback(&listener).await.stage().unwrap();
        let (mut peer, _) = listener.accept().await.unwrap();

        let deadline = SystemTime::now() + Duration::from_millis(100);
        let gate = MailHandoff::new(Uuid::new_v4(), Some(deadline), HandoffClock::sample());
        let pause = AuthorityPause(Instant::now() + Duration::from_millis(140));
        assert!(matches!(
            staged.release(gate.for_release().unwrap(), &pause).await,
            Err(ReleaseError::Refused(HandoffRefusal::Expired))
        ));
        let mut bytes = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), peer.read_to_end(&mut bytes))
            .await
            .unwrap()
            .unwrap();
        assert!(bytes.is_empty());
    }

    #[tokio::test]
    async fn invalidation_before_write_refuses_but_lost_proof_after_write_is_uncertain() {
        for lost_after_write in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let staged = ready_loopback(&listener).await.stage().unwrap();
            let (mut peer, _) = listener.accept().await.unwrap();
            let gate = MailHandoff::new(
                Uuid::new_v4(),
                Some(SystemTime::now() + Duration::from_secs(3)),
                HandoffClock::sample(),
            );
            if lost_after_write {
                assert!(matches!(
                    staged
                        .release(gate.for_release().unwrap(), &LostAuthorityReceipt)
                        .await,
                    Err(ReleaseError::PossiblyReleased)
                ));
            } else {
                assert!(matches!(
                    staged
                        .release(gate.for_release().unwrap(), &InvalidatedBeforeWrite)
                        .await,
                    Err(ReleaseError::Refused(HandoffRefusal::AuthorityEnded))
                ));
            }
            let mut bytes = Vec::new();
            tokio::time::timeout(Duration::from_secs(2), peer.read_to_end(&mut bytes))
                .await
                .unwrap()
                .unwrap();
            if lost_after_write {
                assert!(bytes.starts_with(b"POST /send HTTP/1.1\r\n"));
            } else {
                assert!(bytes.is_empty());
            }
        }
    }

    #[tokio::test]
    async fn loss_of_the_ready_connection_refuses_staging_before_any_peer_bytes() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut ready = ready_loopback(&listener).await;
        let (mut peer, _) = listener.accept().await.unwrap();
        // Drop the exact established driver after readiness and before enqueue.
        ready.connection = Box::pin(async { Ok(()) });
        assert!(matches!(ready.stage(), Err(Failure::Unavailable)));
        let mut bytes = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), peer.read_to_end(&mut bytes))
            .await
            .unwrap()
            .unwrap();
        assert!(bytes.is_empty());
    }

    struct CurrentAuthority;

    impl ClaimedMailAuthority for CurrentAuthority {
        fn with_current<T>(
            &self,
            action: impl FnOnce(&crate::gmail::MailCustodyWitness<'_>) -> T,
        ) -> std::result::Result<T, HandoffRefusal> {
            Ok(action(&|| Ok(())))
        }
    }

    #[tokio::test]
    #[ignore = "requires a disposable localhost certificate and key from the offline TLS fixture"]
    async fn native_tls_requires_current_custody_at_the_original_first_write() {
        use std::{
            fs,
            io::{BufRead, BufReader, Read, Write},
        };

        let certificate =
            fs::read(std::env::var_os("KAREERO_TLS_FIXTURE_CERTIFICATE").unwrap()).unwrap();
        let key = fs::read(std::env::var_os("KAREERO_TLS_FIXTURE_KEY").unwrap()).unwrap();
        let identity = native_tls::Identity::from_pkcs8(&certificate, &key).unwrap();
        let root = native_tls::Certificate::from_pem(&certificate).unwrap();
        let connector = native_tls::TlsConnector::builder()
            .add_root_certificate(root)
            .build()
            .unwrap();
        for admit in [false, true] {
            let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let endpoint = format!(
                "https://localhost:{}/send",
                server.local_addr().unwrap().port()
            );
            let acceptor = native_tls::TlsAcceptor::new(identity.clone()).unwrap();
            let peer = std::thread::spawn(move || {
                let (stream, _) = server.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let tls = acceptor.accept(stream).unwrap();
                let mut stream = BufReader::new(tls);
                let mut first = String::new();
                let got = stream.read_line(&mut first);
                if !admit {
                    assert!(
                        matches!(got, Ok(0))
                            || matches!(got, Err(ref e) if e.kind()==std::io::ErrorKind::UnexpectedEof)
                    );
                    assert!(first.is_empty());
                    return;
                }
                assert_ne!(got.unwrap(), 0);
                assert_eq!(first, "POST /send HTTP/1.1\r\n");
                loop {
                    let mut line = String::new();
                    assert_ne!(stream.read_line(&mut line).unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                }
                let mut body = [0; 24];
                stream.read_exact(&mut body).unwrap();
                assert_eq!(&body, b"approved synthetic bytes");
                stream.get_mut().write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 21\r\nConnection: close\r\n\r\n{\"id\":\"accepted-tls\"}").unwrap();
            });
            let ready = ReadyTransport::connect_http1(
                Method::POST,
                endpoint.parse().unwrap(),
                header::HeaderValue::from_static("Bearer synthetic"),
                b"approved synthetic bytes".to_vec(),
                true,
                connector.clone(),
            )
            .await
            .unwrap();
            let staged = ready.stage().unwrap();
            let gate = MailHandoff::new(
                Uuid::new_v4(),
                Some(SystemTime::now() + Duration::from_secs(3)),
                HandoffClock::sample(),
            );
            if admit {
                let active = staged
                    .release(gate.for_release().unwrap(), &CurrentAuthority)
                    .await
                    .unwrap();
                assert_eq!(active.finish().await.unwrap()["id"], "accepted-tls");
            } else {
                assert!(matches!(
                    staged
                        .release(gate.for_release().unwrap(), &InvalidatedBeforeWrite)
                        .await,
                    Err(ReleaseError::Refused(HandoffRefusal::AuthorityEnded))
                ));
            }
            peer.join().unwrap();
        }
    }
}
