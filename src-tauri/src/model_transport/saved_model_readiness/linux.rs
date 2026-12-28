use super::{Evidence, Input, Reply, Status};
use crate::{
    career_document_db::{check_read_snapshot, open_bound_initialized_read},
    model_transport::{BodyExt, Bytes, Full, Method, Request},
    provider_connection_commands::CATALOG,
    store_file::StoreFile,
};
use hyper::{StatusCode, client::conn::http1, header::HOST};
use hyper_util::rt::TokioIo;
use provider_connections::{
    Failure,
    config::{ProviderConnection, ProviderRoute, ProviderStore},
};
use rusqlite::Connection;
use serde_json::Value;
use std::{net::Ipv4Addr, path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    net::TcpStream,
    sync::Mutex,
    task::JoinHandle,
    time::{Instant, timeout_at},
};

pub(crate) mod profile;
pub(crate) mod unique_json;

type Result<T> = std::result::Result<T, Status>;
static CHECK: Mutex<()> = Mutex::const_new(());
pub(crate) const CHECK_TIME: Duration = Duration::from_secs(10);
pub(crate) const CONNECT_TIME: Duration = Duration::from_secs(2);
pub(crate) const READ_TIME: Duration = Duration::from_secs(4);

struct Catalog {
    root: PathBuf,
    file: StoreFile,
    selection: Input,
}

impl Catalog {
    async fn bind(root: PathBuf, selection: Input) -> Result<(Arc<Self>, ProviderConnection)> {
        tokio::task::spawn_blocking(move || {
            let file = StoreFile::bind(&root, CATALOG, false).map_err(|_| Status::Unavailable)?;
            let catalog = Arc::new(Self {
                root,
                file,
                selection,
            });
            let (_, connection) = catalog.snapshot()?;
            if !matches!(connection.route, ProviderRoute::LocalServer { .. }) {
                return Err(Status::Incompatible);
            }
            Ok((catalog, connection))
        })
        .await
        .map_err(|_| Status::Unavailable)?
    }

    fn snapshot(&self) -> Result<(Connection, ProviderConnection)> {
        let db = open_bound_initialized_read(&self.file, &self.root, CATALOG)
            .map_err(|_| Status::Unavailable)?;
        db.execute_batch("BEGIN DEFERRED")
            .map_err(|_| Status::Unavailable)?;
        let result = ProviderStore::resolve_current_catalog(
            &db,
            self.selection.connection_id,
            self.selection.generation,
        );
        self.recheck()?;
        let connection = result.map_err(|error| match error {
            Failure::Disconnected => Status::Stale,
            _ => Status::Unavailable,
        })?;
        // The returned connection owns the read transaction until drop.
        Ok((db, connection))
    }

    fn recheck(&self) -> Result<()> {
        check_read_snapshot(&self.file, &self.root, CATALOG).map_err(|_| Status::Unavailable)
    }

    async fn current(self: &Arc<Self>, expected: &ProviderConnection) -> Result<Connection> {
        let catalog = Arc::clone(self);
        let expected = expected.clone();
        tokio::task::spawn_blocking(move || {
            let (db, actual) = catalog.snapshot()?;
            if actual != expected {
                return Err(Status::Stale);
            }
            Ok(db)
        })
        .await
        .map_err(|_| Status::Unavailable)?
    }
}

pub(crate) enum Read {
    Properties,
    Inventory,
}

impl Read {
    pub(crate) fn request(&self) -> (&'static str, usize) {
        match self {
            Self::Properties => ("/props?autoload=false", 512 * 1024),
            Self::Inventory => ("/v1/models?autoload=false", 64 * 1024),
        }
    }
}

struct Sender {
    port: u16,
    sender: http1::SendRequest<Full<Bytes>>,
    driver: JoinHandle<()>,
    shutdown: std::net::TcpStream,
}

impl Sender {
    async fn connect(port: u16, deadline: Instant) -> Result<Self> {
        timeout_at(deadline.min(Instant::now() + CONNECT_TIME), async move {
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
                .await
                .map_err(|_| Status::Unavailable)?;
            // Hold a second handle to the same nonblocking socket. The HTTP
            // driver may not be polled again after cancellation or timeout.
            let stream = stream.into_std().map_err(|_| Status::Unavailable)?;
            let shutdown = stream.try_clone().map_err(|_| Status::Unavailable)?;
            let stream = TcpStream::from_std(stream).map_err(|_| Status::Unavailable)?;
            let (sender, connection) = http1::handshake(TokioIo::new(stream))
                .await
                .map_err(|_| Status::Unavailable)?;
            let driver = tokio::spawn(async move {
                let _ = connection.await;
            });
            Ok(Self {
                port,
                sender,
                driver,
                shutdown,
            })
        })
        .await
        .map_err(|_| Status::Unavailable)?
    }

    async fn read(
        &mut self,
        kind: Read,
        catalog: &Arc<Catalog>,
        expected: &ProviderConnection,
        deadline: Instant,
    ) -> Result<Value> {
        let (path, limit) = kind.request();
        let limit_at = deadline.min(Instant::now() + READ_TIME);
        timeout_at(limit_at, async {
            let request = Request::builder()
                .method(Method::GET)
                .uri(path)
                .header(HOST, format!("127.0.0.1:{}", self.port))
                .body(Full::new(Bytes::new()))
                .map_err(|_| Status::Unavailable)?;
            self.sender.ready().await.map_err(|_| Status::Unavailable)?;
            let held = catalog.current(expected).await?;
            catalog.recheck()?;
            if !self.sender.is_ready() || self.sender.is_closed() || Instant::now() >= limit_at {
                return Err(Status::Unavailable);
            }
            // Hyper enqueues synchronously here. Keep the original read held
            // through this call, then release it before awaiting the response.
            let response = self.sender.send_request(request);
            drop(held);
            let result = response.await.map_err(|_| Status::Unavailable)?;
            if result.status() != StatusCode::OK {
                return Err(Status::Unavailable);
            }
            let mut body = result.into_body();
            let mut bytes = Vec::new();
            while let Some(frame) = body.frame().await {
                let frame = frame.map_err(|_| Status::Unavailable)?;
                let data = frame.into_data().map_err(|_| Status::Unavailable)?;
                if data.len() > limit - bytes.len() {
                    return Err(Status::Unavailable);
                }
                bytes.extend_from_slice(&data);
            }
            if Instant::now() >= limit_at {
                return Err(Status::Unavailable);
            }
            let decoded = unique_json::decode(&bytes)?;
            // Decoding is synchronous. The outer timeout cannot preempt it.
            if Instant::now() >= limit_at {
                return Err(Status::Unavailable);
            }
            Ok(decoded)
        })
        .await
        .map_err(|_| Status::Unavailable)?
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        // Close both directions now, even on a single-threaded executor.
        // An already closed peer needs no further network action.
        let _ = self.shutdown.shutdown(std::net::Shutdown::Both);
        self.driver.abort();
    }
}

async fn inspect(root: PathBuf, input: Input, deadline: Instant) -> Result<Status> {
    let (catalog, expected) = Catalog::bind(root, input).await?;
    let ProviderRoute::LocalServer { port, model } = &expected.route else {
        return Err(Status::Incompatible);
    };
    let report = async {
        let mut sender = Sender::connect(*port, deadline).await?;
        let properties = sender
            .read(Read::Properties, &catalog, &expected, deadline)
            .await?;
        profile::properties(&properties, model)?;
        let inventory = sender
            .read(Read::Inventory, &catalog, &expected, deadline)
            .await?;
        profile::inventory(&inventory, model)?;
        Ok(Status::EvidenceMissing {
            reason: Evidence::OwnerUnverified,
        })
    }
    .await;
    // The diagnostic must still belong to the same selection, even on a
    // valid first-response hold or a failed exchange.
    let _final_read = catalog.current(&expected).await?;
    catalog.recheck()?;
    if Instant::now() >= deadline {
        return Err(Status::Unavailable);
    }
    report
}

pub(crate) async fn check(root: PathBuf, input: Input) -> Reply {
    let Ok(_exclusive) = CHECK.try_lock() else {
        return Reply::new(input, Status::Unavailable);
    };
    let deadline = Instant::now() + CHECK_TIME;
    let status = match timeout_at(deadline, inspect(root, input, deadline)).await {
        Ok(Ok(status) | Err(status)) if Instant::now() < deadline => status,
        _ => Status::Unavailable,
    };
    Reply::new(input, status)
}

#[cfg(test)]
mod tests;
