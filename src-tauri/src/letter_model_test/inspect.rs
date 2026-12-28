//! Foreground check inside the private process, mount and network namespaces.
//! The caller owns termination and retirement on every return path.
use super::{SERVER_ARGS, Status, install};
use crate::model_transport::saved_model_readiness::linux::{
    CHECK_TIME, CONNECT_TIME, READ_TIME, Read, unique_json,
};
use http_body_util::{BodyExt, Full};
use hyper::{Request, StatusCode, body::Bytes, client::conn::http1, header};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::{fs::File, io::Read as _, net::Ipv4Addr, process::Child, time::Duration};
use tokio::{
    net::TcpStream,
    task::JoinHandle,
    time::{Instant, sleep, timeout_at},
};

mod mappings;
mod report;
mod sockets;

const PROGRAM: &str = "/runtime/llama-server";
const MODEL: &str = "/model/Qwen3-4B-Q4_K_M.gguf";
const PORT: u16 = 18493;
type Result<T> = std::result::Result<T, Status>;

fn proc_text(pid: u32, leaf: &str, limit: u64) -> Result<String> {
    let mut text = String::new();
    File::open(format!("/proc/{pid}/{leaf}"))
        .and_then(|file| file.take(limit + 1).read_to_string(&mut text))
        .map_err(|_| Status::Isolation)?;
    if text.len() as u64 > limit {
        return Err(Status::Isolation);
    }
    Ok(text)
}

struct Worker<'a> {
    child: &'a mut Child,
    files: &'a install::Installation,
    inputs: mappings::Inputs,
    cancelled: &'a dyn Fn() -> bool,
}

impl Worker<'_> {
    fn check(&mut self, deadline: Instant) -> Result<()> {
        if (self.cancelled)() {
            return Err(Status::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(Status::Timeout);
        }
        // Keep the original Child. Its PID cannot be reused while it is
        // live or unreaped. Never adopt a process found in a socket table.
        if self
            .child
            .try_wait()
            .map_err(|_| Status::Isolation)?
            .is_some()
        {
            return Err(Status::Startup);
        }
        self.inputs.running(self.child.id())
    }

    fn loaded(&self) -> Result<mappings::Loaded> {
        if mappings::Inputs::linked(self.files, self.child.id())? != self.inputs {
            return Err(Status::Isolation);
        }
        self.inputs
            .verify(&proc_text(self.child.id(), "maps", 1024 * 1024)?)
    }

    async fn ready(&mut self, deadline: Instant) -> Result<Session> {
        let pid = self.child.id();
        let listener = loop {
            self.check(deadline)?;
            if let Some(listener) = sockets::listener(pid)? {
                break listener;
            }
            sleep(Duration::from_millis(50)).await;
        };
        loop {
            self.check(deadline)?;
            if sockets::listener(pid)? != Some(listener) {
                return Err(Status::Isolation);
            }
            let mut session = timeout_at(
                deadline.min(Instant::now() + CONNECT_TIME),
                Session::connect(pid, listener),
            )
            .await
            .map_err(|_| Status::Timeout)??;
            // Only a positive loading response permits a later readiness
            // probe. Keep the successful probe's stream for both reports.
            if session.get(self, None, deadline).await?.is_some() {
                return Ok(session);
            }
            drop(session);
            sleep(Duration::from_millis(500)).await;
        }
    }

    async fn verify(&mut self, mut session: Session, deadline: Instant) -> Result<()> {
        self.check(deadline)?;
        let loaded = self.loaded()?;
        for kind in [Read::Properties, Read::Inventory] {
            let value = session
                .get(self, Some(&kind), deadline)
                .await?
                .ok_or(Status::Incompatible)?;
            match kind {
                Read::Properties => report::properties(&value)?,
                Read::Inventory => report::inventory(&value)?,
            }
            if self.loaded()? != loaded {
                return Err(Status::Isolation);
            }
            session.pair.check()?;
            self.check(deadline)?;
        }
        Ok(())
    }
}

struct Session {
    pair: sockets::Pair,
    sender: http1::SendRequest<Full<Bytes>>,
    driver: JoinHandle<()>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.driver.abort();
    }
}

impl Session {
    async fn connect(pid: u32, listener: u64) -> Result<Self> {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, PORT))
            .await
            .map_err(|_| Status::Startup)?;
        let pair = sockets::Pair::bind(pid, listener, &stream).await?;
        let (sender, connection) = http1::handshake(TokioIo::new(stream))
            .await
            .map_err(|_| Status::Startup)?;
        let driver = tokio::spawn(async move {
            let _ = connection.await;
        });
        Ok(Self {
            pair,
            sender,
            driver,
        })
    }

    async fn get(
        &mut self,
        worker: &mut Worker<'_>,
        kind: Option<&Read>,
        deadline: Instant,
    ) -> Result<Option<Value>> {
        let (path, limit) = kind.map(Read::request).unwrap_or(("/health", 4096));
        let end = deadline.min(Instant::now() + READ_TIME);
        timeout_at(end, async {
            let request = Request::get(path)
                .header(header::HOST, format!("127.0.0.1:{PORT}"))
                .header(header::ACCEPT, "application/json")
                .body(Full::new(Bytes::new()))
                .map_err(|_| Status::Startup)?;
            self.sender.ready().await.map_err(|_| Status::Startup)?;
            self.pair.check()?;
            worker.check(end)?;
            let response = self
                .sender
                .send_request(request)
                .await
                .map_err(|_| Status::Startup)?;
            let (parts, mut body) = response.into_parts();
            let mut bytes = Vec::new();
            while let Some(frame) = body.frame().await {
                let data = frame
                    .map_err(|_| Status::Startup)?
                    .into_data()
                    .map_err(|_| Status::Incompatible)?;
                if data.len() > limit - bytes.len() {
                    return Err(Status::Incompatible);
                }
                bytes.extend_from_slice(&data);
            }
            let result = decode(kind.is_none(), parts.status, &parts.headers, &bytes)?;
            if result.is_some() {
                self.pair.check()?;
            }
            worker.check(end)?;
            Ok(result)
        })
        .await
        .map_err(|_| Status::Timeout)?
    }
}

fn decode(
    health: bool,
    status: StatusCode,
    headers: &header::HeaderMap,
    bytes: &[u8],
) -> Result<Option<Value>> {
    let value = unique_json::decode(bytes).map_err(|_| Status::Incompatible)?;
    let fields = headers.get_all(header::CONNECTION);
    let mut connections = fields.iter();
    let connection = connections.next().map(|value| value.as_bytes());
    if connections.next().is_some() {
        return Err(Status::Incompatible);
    }
    if health
        && status == StatusCode::SERVICE_UNAVAILABLE
        && connection.is_some_and(|field| field.eq_ignore_ascii_case(b"close"))
        && !headers.contains_key("keep-alive")
        && value
            == json!({"error":{"message":"Loading model","type":"unavailable_error","code":503}})
    {
        return Ok(None);
    }
    if connection.is_some_and(|field| !field.eq_ignore_ascii_case(b"keep-alive")) {
        return Err(Status::Incompatible);
    }
    if status != StatusCode::OK || (health && value != json!({"status":"ok"})) {
        return Err(Status::Incompatible);
    }
    Ok(Some(value))
}

pub(super) fn inspect(
    child: &mut Child,
    files: &install::Installation,
    cancelled: &dyn Fn() -> bool,
    verifying: &dyn Fn() -> bool,
) -> Result<()> {
    let startup = Instant::now() + Duration::from_secs(120);
    let inputs = mappings::Inputs::linked(files, child.id())?;
    let mut worker = Worker {
        child,
        files,
        inputs,
        cancelled,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Status::Isolation)?;
    runtime.block_on(async {
        tokio::select! {
            biased;
            _ = async {
                while !cancelled() {
                    sleep(Duration::from_millis(25)).await;
                }
            } => Err(Status::Cancelled),
            result = async {
                let session = timeout_at(startup, worker.ready(startup)).await.map_err(|_| Status::Timeout)??;
                worker.check(startup)?;
                if !verifying() {
                    return Err(Status::Cancelled);
                }
                let end = Instant::now() + CHECK_TIME;
                timeout_at(end, worker.verify(session, end)).await.map_err(|_| Status::Timeout)?
            } => result,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_loading_health_report_allows_another_probe() {
        let loading =
            br#"{"error":{"code":503,"message":"Loading model","type":"unavailable_error"}}"#;
        let unavailable = StatusCode::SERVICE_UNAVAILABLE;
        let mut closed = header::HeaderMap::new();
        closed.insert(
            header::CONNECTION,
            header::HeaderValue::from_static("close"),
        );
        assert!(matches!(
            decode(true, unavailable, &closed, loading),
            Ok(None)
        ));
        assert!(decode(false, unavailable, &closed, loading).is_err());
        let wrong_type = br#"{"error":{"code":503,"message":"Loading model","type":"other"}}"#;
        let extra = br#"{"error":{"code":503,"message":"Loading model","type":"unavailable_error"},"status":"ok"}"#;
        assert!(decode(true, unavailable, &closed, wrong_type).is_err());
        assert!(decode(true, unavailable, &closed, extra).is_err());
        assert!(decode(true, StatusCode::OK, &closed, br#"{"status":"ok"}"#).is_err());
        let mut open = header::HeaderMap::new();
        assert!(decode(true, unavailable, &open, loading).is_err());
        open.insert(
            header::CONNECTION,
            header::HeaderValue::from_static("keep-alive"),
        );
        assert!(decode(true, unavailable, &open, loading).is_err());
        closed.append(
            header::CONNECTION,
            header::HeaderValue::from_static("keep-alive"),
        );
        assert!(decode(true, unavailable, &closed, loading).is_err());
    }

    #[test]
    fn only_a_successful_unambiguous_report_can_continue() {
        let headers = header::HeaderMap::new();
        assert!(decode(true, StatusCode::FOUND, &headers, br#"{"status":"ok"}"#).is_err());
        assert!(decode(true, StatusCode::OK, &headers, br#"{"status":"ok"}"#).is_ok());
        assert!(
            decode(
                true,
                StatusCode::OK,
                &headers,
                br#"{"status":"ok","status":"ok"}"#
            )
            .is_err()
        );
        assert!(
            decode(
                false,
                StatusCode::OK,
                &headers,
                br#"{"data":[{"id":"a","id":"a"}]}"#
            )
            .is_err()
        );
    }
}
