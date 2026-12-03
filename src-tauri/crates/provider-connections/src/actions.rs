//! Settings operations. Renderer input carries only public identifiers and
//! settings; secrets, executable paths and OAuth callbacks remain native.
use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    Failure,
    config::{ConnectionStatus, ProviderConnection, ProviderRoute, ProviderStore},
    copilot, generation, gmail, oauth,
    vault::SystemVault,
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ConfigureRoute {
    ApiKey { model: String },
    LocalServer { port: u16, model: String },
    CopilotSubscription { model: String },
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigureInput {
    pub request_id: String,
    pub route: ConfigureRoute,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectGmailInput {
    pub request_id: String,
    pub client_id: String,
    pub use_native_client_secret: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    Provider,
    Gmail,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DisconnectInput {
    pub request_id: String,
    pub id: String,
    pub generation: String,
    pub kind: ConnectionKind,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RevokeInput {
    pub request_id: String,
    pub id: String,
    pub generation: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegacyRecoveryInput {
    pub request_id: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ModelListInput {
    LocalServer { port: u16 },
    CopilotSubscription,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadInput {
    #[serde(deserialize_with = "required_nullable")]
    pub request_id: Option<String>,
}

fn required_nullable<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(deserializer)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionAction {
    pub request_id: String,
    pub outcome: &'static str,
    pub connection: Option<ConnectionStatus>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionStatus {
    pub request_id: Option<String>,
    pub state: &'static str,
    pub result: Option<ConnectionAction>,
}

#[derive(Serialize)]
pub struct ModelList {
    pub outcome: &'static str,
    pub models: Vec<copilot::ReportedModel>,
}

struct Entry {
    fingerprint: [u8; 32],
    result: Option<ConnectionAction>,
    process_lock: Option<Connection>,
}
#[derive(Default)]
struct Ledger {
    entries: HashMap<Uuid, Entry>,
    running: Option<Uuid>,
}
static LEDGER: OnceLock<Mutex<Ledger>> = OnceLock::new();
fn ledger() -> &'static Mutex<Ledger> {
    LEDGER.get_or_init(|| Mutex::new(Ledger::default()))
}

fn uuid(text: &str) -> Result<Uuid, &'static str> {
    let value = Uuid::parse_str(text).map_err(|_| "invalid_input")?;
    if value.get_version_num() != 4 || value.to_string() != text {
        return Err("invalid_input");
    }
    Ok(value)
}

fn fail(error: Failure) -> &'static str {
    match error {
        Failure::InvalidInput => "refused",
        Failure::Cancelled => "cancelled",
        Failure::Timeout => "expired",
        Failure::Refused => "refused",
        Failure::Unsupported => "unsupported",
        Failure::Disconnected => "connection_changed",
        _ => "unavailable",
    }
}

/// A lost IPC response is not evidence that an operation finished. Existing
/// request IDs are never replayed; a running operation fences new mutations.
fn marker_path(catalog: &Path) -> Result<PathBuf, &'static str> {
    if !catalog.is_absolute() {
        return Err("invalid_input");
    }
    Ok(catalog
        .parent()
        .ok_or("invalid_input")?
        .join("provider-connection-action-marker.sqlite3"))
}

fn marker_read(catalog: &Path) -> Result<Option<Uuid>, &'static str> {
    let path = marker_path(catalog)?;
    match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => (),
        _ => return Err("connection_status_unavailable"),
    }
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = path.as_os_str().to_os_string();
        sidecar.push(suffix);
        match std::fs::symlink_metadata(sidecar) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err("connection_status_unavailable"),
        }
    }
    let mut header = [0u8; 20];
    std::fs::File::open(&path)
        .and_then(|mut file| file.read_exact(&mut header))
        .map_err(|_| "connection_status_unavailable")?;
    if &header[..16] != b"SQLite format 3\0" || header[18] != 1 || header[19] != 1 {
        return Err("connection_status_unavailable");
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let db =
        Connection::open_with_flags(path, flags).map_err(|_| "connection_status_unavailable")?;
    let mode: String = db
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .map_err(|_| "connection_status_unavailable")?;
    if mode != "delete" {
        return Err("connection_status_unavailable");
    }
    let app: i64 = db
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(|_| "connection_status_unavailable")?;
    let version: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|_| "connection_status_unavailable")?;
    if (app, version) != (1263551567, 1) {
        return Err("connection_status_unavailable");
    }
    let value: Option<String> = db
        .query_row(
            "SELECT request_id FROM marker WHERE singleton=1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| "connection_status_unavailable")?;
    value
        .map(|value| uuid(&value).map_err(|_| "connection_status_unavailable"))
        .transpose()
}

fn marker_write(catalog: &Path, id: Uuid) -> Result<(), &'static str> {
    let path = marker_path(catalog)?;
    std::fs::create_dir_all(path.parent().ok_or("invalid_input")?)
        .map_err(|_| "connection_status_unavailable")?;
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let mut db =
        Connection::open_with_flags(path, flags).map_err(|_| "connection_status_unavailable")?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| "connection_status_unavailable")?;
    let app: i64 = tx
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(|_| "connection_status_unavailable")?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|_| "connection_status_unavailable")?;
    if (app, version) == (0, 0) {
        let count: i64 = tx
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'",
                [],
                |row| row.get(0),
            )
            .map_err(|_| "connection_status_unavailable")?;
        if count != 0 {
            return Err("connection_status_unavailable");
        }
        tx.execute_batch("CREATE TABLE marker(singleton INTEGER PRIMARY KEY CHECK(singleton=1),request_id TEXT NOT NULL) STRICT; CREATE TABLE used_ids(request_id TEXT PRIMARY KEY NOT NULL) STRICT; PRAGMA application_id=1263551567; PRAGMA user_version=1;").map_err(|_| "connection_status_unavailable")?;
    } else if (app, version) != (1263551567, 1) {
        return Err("connection_status_unavailable");
    }
    let inserted = tx
        .execute(
            "INSERT OR IGNORE INTO used_ids(request_id) VALUES(?1)",
            [id.to_string()],
        )
        .map_err(|_| "connection_status_unavailable")?;
    if inserted != 1 {
        return Err("invalid_input");
    }
    tx.execute("INSERT INTO marker(singleton,request_id) VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET request_id=excluded.request_id", [id.to_string()]).map_err(|_| "connection_status_unavailable")?;
    tx.commit().map_err(|_| "connection_status_unavailable")
}

pub fn read_action(catalog: &Path, input: ReadInput) -> Result<ActionStatus, &'static str> {
    let id = match input.request_id {
        Some(value) => Some(uuid(&value)?),
        None => marker_read(catalog)?,
    };
    let ledger = ledger()
        .lock()
        .map_err(|_| "connection_status_unavailable")?;
    let Some(id) = id else {
        return Ok(ActionStatus {
            request_id: None,
            state: "none",
            result: None,
        });
    };
    match ledger.entries.get(&id) {
        Some(entry) if entry.result.is_none() => Ok(ActionStatus {
            request_id: Some(id.to_string()),
            state: "pending",
            result: None,
        }),
        Some(entry) => Ok(ActionStatus {
            request_id: Some(id.to_string()),
            state: "settled",
            result: entry.result.clone(),
        }),
        None => Ok(ActionStatus {
            request_id: Some(id.to_string()),
            state: "unknown",
            result: None,
        }),
    }
}

/// Called only after the person reviews the current inventory. It clears the
/// matching last-action marker, never the history that prevents ID reuse.
pub fn acknowledge_action(catalog: &Path, input: ReadInput) -> Result<ActionStatus, &'static str> {
    let id = uuid(input.request_id.as_deref().ok_or("invalid_input")?)?;
    let guard = ledger()
        .lock()
        .map_err(|_| "connection_status_unavailable")?;
    if let Some(running) = guard.running {
        return Ok(ActionStatus {
            request_id: Some(id.to_string()),
            state: if running == id { "pending" } else { "unknown" },
            result: None,
        });
    }
    let Some(_process_lock) = acquire_process_lock(catalog)? else {
        return Ok(ActionStatus {
            request_id: Some(id.to_string()),
            state: "unknown",
            result: None,
        });
    };
    if marker_read(catalog)? != Some(id) {
        return Ok(ActionStatus {
            request_id: Some(id.to_string()),
            state: "unknown",
            result: None,
        });
    }
    let path = marker_path(catalog)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let mut db =
        Connection::open_with_flags(path, flags).map_err(|_| "connection_status_unavailable")?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| "connection_status_unavailable")?;
    let deleted = tx
        .execute(
            "DELETE FROM marker WHERE singleton=1 AND request_id=?1",
            [id.to_string()],
        )
        .map_err(|_| "connection_status_unavailable")?;
    if deleted != 1 {
        return Err("connection_status_unavailable");
    }
    tx.commit().map_err(|_| "connection_status_unavailable")?;
    drop(guard);
    Ok(ActionStatus {
        request_id: None,
        state: "none",
        result: None,
    })
}

enum Admission {
    Start(Uuid),
    Cached(ConnectionAction),
    Busy,
}

fn acquire_process_lock(catalog: &Path) -> Result<Option<Connection>, &'static str> {
    let parent = catalog.parent().ok_or("invalid_input")?;
    std::fs::create_dir_all(parent).map_err(|_| "connection_status_unavailable")?;
    let path = parent.join("provider-connection-action-lock.sqlite3");
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let db =
        Connection::open_with_flags(path, flags).map_err(|_| "connection_status_unavailable")?;
    db.busy_timeout(std::time::Duration::ZERO)
        .map_err(|_| "connection_status_unavailable")?;
    match db.execute_batch("BEGIN IMMEDIATE") {
        Ok(()) => Ok(Some(db)),
        Err(rusqlite::Error::SqliteFailure(error, _))
            if matches!(
                error.code,
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
            ) =>
        {
            Ok(None)
        }
        Err(_) => Err("connection_status_unavailable"),
    }
}
fn admit<T: Serialize>(
    catalog: &Path,
    request_id: &str,
    operation: &str,
    input: &T,
) -> Result<Admission, &'static str> {
    let id = uuid(request_id)?;
    let encoded = serde_json::to_vec(&(operation, input)).map_err(|_| "invalid_input")?;
    let fingerprint: [u8; 32] = Sha256::digest(encoded).into();
    let mut ledger = ledger()
        .lock()
        .map_err(|_| "connection_status_unavailable")?;
    if let Some(entry) = ledger.entries.get(&id) {
        if entry.fingerprint != fingerprint {
            return Err("invalid_input");
        }
        return Ok(entry
            .result
            .clone()
            .map_or(Admission::Busy, Admission::Cached));
    }
    if ledger.running.is_some() || ledger.entries.len() >= 512 {
        return Ok(Admission::Busy);
    }
    let Some(process_lock) = acquire_process_lock(catalog)? else {
        return Ok(Admission::Busy);
    };
    if marker_read(catalog)?.is_some() {
        return Ok(Admission::Busy);
    }
    marker_write(catalog, id)?;
    ledger.entries.insert(
        id,
        Entry {
            fingerprint,
            result: None,
            process_lock: Some(process_lock),
        },
    );
    ledger.running = Some(id);
    Ok(Admission::Start(id))
}

async fn execute<T, F, Fut>(
    catalog: &Path,
    input: T,
    request_id: String,
    operation: &'static str,
    work: F,
) -> Result<ConnectionAction, &'static str>
where
    T: Serialize,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = (&'static str, Option<ConnectionStatus>)> + Send + 'static,
{
    match admit(catalog, &request_id, operation, &input)? {
        Admission::Cached(value) => Ok(value),
        Admission::Busy => Ok(ConnectionAction {
            request_id,
            outcome: "busy",
            connection: None,
        }),
        Admission::Start(id) => {
            // Dropping the IPC waiter does not cancel the native worker.
            tokio::spawn(async move {
                let (outcome, connection) = work().await;
                let result = ConnectionAction {
                    request_id,
                    outcome,
                    connection,
                };
                if let Ok(mut ledger) = ledger().lock() {
                    if let Some(entry) = ledger.entries.get_mut(&id) {
                        entry.result = Some(result.clone());
                        entry.process_lock.take();
                    }
                    if ledger.running == Some(id) {
                        ledger.running = None;
                    }
                }
                result
            })
            .await
            .map_err(|_| "connection_status_unavailable")
        }
    }
}

fn store(path: &Path) -> crate::Result<ProviderStore> {
    let parent = path.parent().ok_or(Failure::InvalidInput)?;
    std::fs::create_dir_all(parent).map_err(|_| Failure::Unavailable)?;
    ProviderStore::open(path)
}

pub async fn configure(
    path: PathBuf,
    input: ConfigureInput,
) -> Result<ConnectionAction, &'static str> {
    uuid(&input.request_id)?;
    let check = match &input.route {
        ConfigureRoute::ApiKey { model } => ProviderRoute::OpenAiApi {
            model: model.clone(),
            credential_ref: crate::vault::SecretRef::fresh().id(),
        },
        ConfigureRoute::LocalServer { port, model } => ProviderRoute::LocalServer {
            port: *port,
            model: model.clone(),
        },
        ConfigureRoute::CopilotSubscription { model } => ProviderRoute::CopilotSubscription {
            executable: if cfg!(windows) {
                PathBuf::from(r"C:\copilot.exe")
            } else {
                PathBuf::from("/copilot")
            },
            model: model.clone(),
        },
    };
    ProviderConnection {
        id: Uuid::new_v4(),
        generation: Uuid::new_v4(),
        route: check,
    }
    .validate()
    .map_err(|_| "invalid_input")?;
    let request_id = input.request_id.clone();
    let route = input.route.clone();
    let marker = path.clone();
    execute(
        &marker,
        input,
        request_id,
        "configure",
        move || async move {
            let task = tokio::task::spawn_blocking(move || {
                let mut store = store(&path)?;
                let vault = SystemVault::default();
                if let ConfigureRoute::ApiKey { model } = route {
                    return store.configure_openai(model, &vault);
                }
                let route = match route {
                    ConfigureRoute::LocalServer { port, model } => {
                        ProviderRoute::LocalServer { port, model }
                    }
                    ConfigureRoute::CopilotSubscription { model } => {
                        ProviderRoute::CopilotSubscription {
                            executable: copilot::discover_official_cli()?,
                            model,
                        }
                    }
                    ConfigureRoute::ApiKey { .. } => unreachable!(),
                };
                let id = Uuid::new_v4();
                let generation = Uuid::new_v4();
                let (kind, state, model, endpoint) = match &route {
                    ProviderRoute::LocalServer { port, model } => (
                        "localServer",
                        "ready",
                        model.clone(),
                        Some(format!("http://127.0.0.1:{port}")),
                    ),
                    ProviderRoute::CopilotSubscription { model, .. } => {
                        ("officialCli", "authorizationRequired", model.clone(), None)
                    }
                    _ => return Err(Failure::InvalidInput),
                };
                store.save(
                    &ProviderConnection {
                        id,
                        generation,
                        route,
                    },
                    None,
                )?;
                Ok(ConnectionStatus {
                    id,
                    generation,
                    kind,
                    state,
                    model: Some(model),
                    endpoint,
                    credential_present: None,
                    account_label: None,
                })
            })
            .await;
            match task {
                Ok(Ok(status)) => ("configured", Some(status)),
                Ok(Err(error)) => (fail(error), None),
                Err(_) => panic!("native settings worker failed"),
            }
        },
    )
    .await
}

/// Terminal-only API-key setup. The secret is read without echo from the
/// controlling terminal and never included in the operation fingerprint.
pub async fn configure_openai_from_terminal(
    path: PathBuf,
    input: ConfigureInput,
) -> Result<ConnectionAction, &'static str> {
    use crate::vault::{SecretRef, Vault};
    use zeroize::Zeroizing;
    uuid(&input.request_id)?;
    let ConfigureRoute::ApiKey { model } = &input.route else {
        return Err("invalid_input");
    };
    let model = model.clone();
    let reference = SecretRef::fresh();
    let value = ProviderConnection {
        id: Uuid::new_v4(),
        generation: Uuid::new_v4(),
        route: ProviderRoute::OpenAiApi {
            model,
            credential_ref: reference.id(),
        },
    };
    value.validate().map_err(|_| "invalid_input")?;
    let request_id = input.request_id.clone();
    let marker = path.clone();
    execute(
        &marker,
        input,
        request_id,
        "configure_openai_terminal",
        move || async move {
            let task = tokio::task::spawn_blocking(move || -> crate::Result<ConnectionStatus> {
                let key = Zeroizing::new(
                    rpassword::prompt_password("OpenAI API key (input hidden): ")
                        .map_err(|_| Failure::Unavailable)?,
                );
                if key.is_empty() || key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic())
                {
                    return Err(Failure::InvalidInput);
                }
                let mut store = store(&path)?;
                let vault = SystemVault::default();
                vault.put(&reference, key.as_bytes())?;
                if let Err(error) = store.save(&value, None) {
                    vault.remove(&reference)?;
                    return Err(error);
                }
                let ProviderRoute::OpenAiApi { model, .. } = value.route else {
                    unreachable!()
                };
                Ok(ConnectionStatus {
                    id: value.id,
                    generation: value.generation,
                    kind: "apiKey",
                    state: "unavailable",
                    model: Some(model),
                    endpoint: None,
                    credential_present: None,
                    account_label: None,
                })
            })
            .await;
            match task {
                Ok(Ok(status)) => ("configured", Some(status)),
                Ok(Err(error)) => (fail(error), None),
                Err(_) => panic!("native settings worker failed"),
            }
        },
    )
    .await
}

pub async fn connect_gmail(
    path: PathBuf,
    input: ConnectGmailInput,
) -> Result<ConnectionAction, &'static str> {
    uuid(&input.request_id)?;
    if !crate::gmail::valid_client_id(&input.client_id) {
        return Err("invalid_input");
    }
    let request_id = input.request_id.clone();
    let client_id = input.client_id.clone();
    let prompt = input.use_native_client_secret;
    let marker = path.clone();
    execute(
        &marker,
        input,
        request_id,
        "connect_gmail",
        move || async move {
            let task = tokio::task::spawn_blocking(move || {
                let mut store = store(&path)?;
                let vault = SystemVault::default();
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| Failure::Unavailable)?;
                runtime.block_on(oauth::authorize_and_save(
                    client_id, prompt, &vault, &mut store,
                ))
            })
            .await;
            match task {
                Ok(Ok(status)) => ("connected", Some(status)),
                Ok(Err(error)) => (fail(error), None),
                Err(_) => panic!("native settings worker failed"),
            }
        },
    )
    .await
}

pub async fn disconnect(
    path: PathBuf,
    input: DisconnectInput,
) -> Result<ConnectionAction, &'static str> {
    let id = uuid(&input.id)?;
    let generation = uuid(&input.generation)?;
    uuid(&input.request_id)?;
    let request_id = input.request_id.clone();
    let kind = input.kind;
    let marker = path.clone();
    execute(
        &marker,
        input,
        request_id,
        "disconnect",
        move || async move {
            let Ok(mut store) = store(&path) else {
                return ("unavailable", None);
            };
            let vault = SystemVault::default();
            let result = match kind {
                ConnectionKind::Provider => store.disconnect_provider(id, generation, &vault),
                ConnectionKind::Gmail => store.disconnect_gmail(id, generation, &vault),
            };
            match result {
                Ok(()) => ("disconnected", None),
                Err(error) => (fail(error), None),
            }
        },
    )
    .await
}

pub async fn revoke_google(
    path: PathBuf,
    input: RevokeInput,
) -> Result<ConnectionAction, &'static str> {
    let id = uuid(&input.id)?;
    let generation = uuid(&input.generation)?;
    uuid(&input.request_id)?;
    let request_id = input.request_id.clone();
    let marker = path.clone();
    execute(
        &marker,
        input,
        request_id,
        "revoke_google",
        move || async move {
            let Ok(mut store) = store(&path) else {
                return ("unavailable", None);
            };
            match gmail::revoke_google_grant(&mut store, id, generation, &SystemVault::default())
                .await
            {
                Ok(result) if result.remote_confirmed && result.local_secret_removed => {
                    ("revoked", None)
                }
                Ok(_) => ("revocation_unconfirmed", None),
                Err(error) => (fail(error), None),
            }
        },
    )
    .await
}

/// Explicitly prepare an undistributed v1 catalog for fresh connections. Old
/// records are retained disabled; this never restores a consent or a secret.
pub async fn prepare_legacy_reconnection(
    path: PathBuf,
    input: LegacyRecoveryInput,
) -> Result<ConnectionAction, &'static str> {
    uuid(&input.request_id)?;
    let request_id = input.request_id.clone();
    let marker = path.clone();
    execute(
        &marker,
        input,
        request_id,
        "prepare_legacy_reconnection",
        move || async move {
            match ProviderStore::prepare_legacy_reconnection(&path) {
                Ok(()) => ("prepared", None),
                Err(error) => (fail(error), None),
            }
        },
    )
    .await
}

pub async fn list_models(input: ModelListInput) -> Result<ModelList, &'static str> {
    let result = match input {
        ModelListInput::LocalServer { port: 0 } => return Err("invalid_input"),
        ModelListInput::LocalServer { port } => generation::list_local_models(port).await,
        ModelListInput::CopilotSubscription => copilot::list_models().await,
    };
    Ok(match result {
        Ok(models) => ModelList {
            outcome: "available",
            models,
        },
        Err(error) => ModelList {
            outcome: match fail(error) {
                "refused" => "refused",
                "unsupported" => "unsupported",
                _ => "unavailable",
            },
            models: Vec::new(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };
    use tokio::sync::Notify;
    static TEST_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[test]
    fn closed_inputs_refuse_unknown_fields_and_noncanonical_ids() {
        assert!(
            serde_json::from_str::<ConfigureInput>(
                r#"{"requestId":"x","route":{"kind":"api_key","model":"m","secret":"no"}}"#
            )
            .is_err()
        );
        assert_eq!(uuid("not-a-uuid"), Err("invalid_input"));
        assert!(serde_json::from_str::<ReadInput>("{}").is_err());
        assert!(serde_json::from_str::<ReadInput>(r#"{"requestId":null}"#).is_ok());
    }

    #[tokio::test]
    async fn legacy_recovery_is_explicit_fenced_and_preserves_old_records() {
        let _gate = TEST_GATE.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.sqlite3");
        let old = ProviderConnection {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            route: ProviderRoute::LocalServer {
                port: 4321,
                model: "local-test".into(),
            },
        };
        let mut store = ProviderStore::open(&path).unwrap();
        store.save(&old, None).unwrap();
        drop(store);
        let db = Connection::open(&path).unwrap();
        db.execute_batch("DROP TABLE used_generations; PRAGMA user_version=1;")
            .unwrap();
        drop(db);
        let input = LegacyRecoveryInput {
            request_id: Uuid::new_v4().to_string(),
        };
        let result = prepare_legacy_reconnection(path.clone(), input.clone())
            .await
            .unwrap();
        assert_eq!(result.outcome, "prepared");
        assert_eq!(
            prepare_legacy_reconnection(path.clone(), input.clone())
                .await
                .unwrap()
                .outcome,
            "prepared"
        );
        assert_eq!(
            ProviderStore::open(&path)
                .unwrap()
                .resolve(old.id, old.generation),
            Err(Failure::Disconnected)
        );
        assert_eq!(
            acknowledge_action(
                &path,
                ReadInput {
                    request_id: Some(input.request_id)
                }
            )
            .unwrap()
            .state,
            "none"
        );
        let db = Connection::open(&path).unwrap();
        let count: i64 = db
            .query_row(
                "SELECT count(*) FROM provider_connections WHERE active=0",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn lost_waiter_does_not_repeat_or_unfence_running_action() {
        let _gate = TEST_GATE.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.sqlite3");
        assert_eq!(
            read_action(&path, ReadInput { request_id: None })
                .unwrap()
                .state,
            "none"
        );
        let id = Uuid::new_v4().to_string();
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let count = Arc::new(AtomicUsize::new(0));
        let task = tokio::spawn({
            let id = id.clone();
            let entered = entered.clone();
            let release = release.clone();
            let count = count.clone();
            let path = path.clone();
            async move {
                execute(&path, "synthetic", id, "test", move || async move {
                    count.fetch_add(1, Ordering::SeqCst);
                    entered.notify_one();
                    release.notified().await;
                    ("configured", None)
                })
                .await
            }
        });
        entered.notified().await;
        assert!(acquire_process_lock(&path).unwrap().is_none());
        assert_eq!(
            acknowledge_action(
                &path,
                ReadInput {
                    request_id: Some(id.clone())
                }
            )
            .unwrap()
            .state,
            "pending"
        );
        assert_eq!(
            read_action(
                &path,
                ReadInput {
                    request_id: Some(id.clone())
                }
            )
            .unwrap()
            .state,
            "pending"
        );
        let duplicate = execute(&path, "synthetic", id.clone(), "test", || async {
            panic!("must not repeat")
        })
        .await
        .unwrap();
        assert_eq!(duplicate.outcome, "busy");
        assert!(
            execute(&path, "changed", id.clone(), "test", || async {
                panic!("must not repeat")
            })
            .await
            .is_err()
        );
        let other = execute(
            &path,
            "other",
            Uuid::new_v4().to_string(),
            "test",
            || async { panic!("must stay fenced") },
        )
        .await
        .unwrap();
        assert_eq!(other.outcome, "busy");
        let terminal = configure_openai_from_terminal(
            path.clone(),
            ConfigureInput {
                request_id: Uuid::new_v4().to_string(),
                route: ConfigureRoute::ApiKey {
                    model: "fixture".into(),
                },
            },
        )
        .await
        .unwrap();
        assert_eq!(terminal.outcome, "busy"); // no terminal prompt or vault access
        task.abort();
        release.notify_one();
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if read_action(
                    &path,
                    ReadInput {
                        request_id: Some(id.clone()),
                    },
                )
                .unwrap()
                .state
                    == "settled"
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert!(acquire_process_lock(&path).unwrap().is_some());
        let cached = execute(&path, "synthetic", id.clone(), "test", || async {
            panic!("must return cached")
        })
        .await
        .unwrap();
        assert_eq!(cached.outcome, "configured");
        assert_eq!(marker_read(&path).unwrap().unwrap().to_string(), id);
        ledger().lock().unwrap().entries.remove(&uuid(&id).unwrap());
        let cold = read_action(&path, ReadInput { request_id: None }).unwrap();
        assert_eq!(cold.state, "unknown");
        assert_eq!(cold.request_id.as_deref(), Some(id.as_str()));
        assert!(cold.result.is_none());
        assert_eq!(
            execute(&path, "synthetic", id.clone(), "test", || async {
                panic!("must never replay after restart")
            })
            .await
            .unwrap()
            .outcome,
            "busy"
        );
        assert_eq!(
            acknowledge_action(
                &path,
                ReadInput {
                    request_id: Some(id.clone())
                }
            )
            .unwrap()
            .state,
            "none"
        );
        assert_eq!(
            read_action(&path, ReadInput { request_id: None })
                .unwrap()
                .state,
            "none"
        );
        assert!(
            execute(&path, "synthetic", id.clone(), "test", || async {
                panic!("used ID must remain refused")
            })
            .await
            .is_err()
        );
        assert_eq!(
            read_action(
                &path,
                ReadInput {
                    request_id: Some(Uuid::new_v4().to_string())
                }
            )
            .unwrap()
            .state,
            "unknown"
        );
    }

    #[tokio::test]
    async fn local_connection_configure_replays_and_disconnects() {
        let _gate = TEST_GATE.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.sqlite3");
        let input = ConfigureInput {
            request_id: Uuid::new_v4().to_string(),
            route: ConfigureRoute::LocalServer {
                port: 4321,
                model: "local-test".into(),
            },
        };
        let original = configure(path.clone(), input.clone()).await.unwrap();
        assert_eq!(original.outcome, "configured");
        let connection = original.connection.unwrap();
        let replay = configure(path.clone(), input.clone()).await.unwrap();
        assert_eq!(replay.connection.unwrap().id, connection.id);
        let status = read_action(
            &path,
            ReadInput {
                request_id: Some(input.request_id.clone()),
            },
        )
        .unwrap();
        assert_eq!(status.state, "settled");
        assert_eq!(status.result.unwrap().outcome, "configured");
        assert_eq!(
            acknowledge_action(
                &path,
                ReadInput {
                    request_id: Some(input.request_id.clone())
                }
            )
            .unwrap()
            .state,
            "none"
        );
        let disconnected = disconnect(
            path.clone(),
            DisconnectInput {
                request_id: Uuid::new_v4().to_string(),
                id: connection.id.to_string(),
                generation: connection.generation.to_string(),
                kind: ConnectionKind::Provider,
            },
        )
        .await
        .unwrap();
        assert_eq!(disconnected.outcome, "disconnected");
        assert!(ProviderStore::read_snapshot(&path).unwrap().is_empty());
    }
}
