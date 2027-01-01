//! Settings operations. Renderer input carries only public identifiers and
//! settings; secrets, executable paths and OAuth callbacks remain native.
use std::{
    collections::HashMap,
    future::Future,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    task::Poll,
    time::Duration,
};

use ordinary_store::{first_save::OrdinaryStore, publication::rename_durably, save_durably};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    Failure,
    config::{ConnectionStatus, ProviderConnection, ProviderRoute, ProviderStore},
    connection_setup::{ConnectFailure, EnteredSecret, SignInStop},
    copilot, generation, gmail, oauth, unlisted_entries,
    vault::{SecretPurpose, SystemVault, Vault, usable_secret},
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StopInput {
    pub request_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StopReply {
    pub request_id: String,
    pub stopped: bool,
}

struct Entry {
    fingerprint: [u8; 32],
    result: Option<ConnectionAction>,
    process_lock: Option<Connection>,
    catalog: PathBuf,
    /// Whether the durable marker was written. A request which only asked for
    /// something leaves nothing behind.
    recorded: bool,
    stop: SignInStop,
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

/// The record of the last change which has not been acknowledged.
pub const ACTION_MARKER: OrdinaryStore<'static> = OrdinaryStore {
    folder: "",
    file_name: "provider-connection-action-marker.sqlite3",
    application_id: 1_263_551_567,
    versions: &[1],
    // Earlier versions created it readable by every user of the computer.
    owner_only: false,
};

/// A lost IPC response is not evidence that an operation finished. Existing
/// request IDs are never replayed; a running operation fences new mutations.
pub(crate) fn marker_path(catalog: &Path) -> Result<PathBuf, &'static str> {
    if !catalog.is_absolute() {
        return Err("invalid_input");
    }
    Ok(catalog
        .parent()
        .ok_or("invalid_input")?
        .join(ACTION_MARKER.file_name))
}

fn marker_read(catalog: &Path) -> Result<Option<Uuid>, &'static str> {
    let Some(db) = open_marker(catalog)? else {
        return Ok(None);
    };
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

/// The marker's file opened to be read, once it is shown to be the marker. None
/// while nothing is recorded.
pub(crate) fn open_marker(catalog: &Path) -> Result<Option<Connection>, &'static str> {
    let path = marker_path(catalog)?;
    match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        // Left by an interrupted first write: it records nothing.
        Ok(meta) if meta.is_file() && meta.len() == 0 => return Ok(None),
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
    Ok(Some(db))
}

/// Change the marker by writing a complete new file beside it and renaming that
/// over it, so an interruption leaves the old file or the new one, and a power
/// cut does not undo a finished change. Only its owner may read the new file.
/// The caller holds the process lock.
pub(crate) fn replace_marker(
    catalog: &Path,
    change: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    const FAILED: &str = "connection_status_unavailable";
    let path = marker_path(catalog)?;
    std::fs::create_dir_all(path.parent().ok_or("invalid_input")?).map_err(|_| FAILED)?;
    let existing = match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Ok(meta) if meta.is_file() => meta.len() > 0,
        _ => return Err(FAILED),
    };
    let mut new = path.as_os_str().to_os_string();
    new.push(".new");
    let new = PathBuf::from(new);
    let mut journal = new.as_os_str().to_os_string();
    journal.push("-journal");
    for left in [new.as_path(), Path::new(&journal)] {
        match std::fs::remove_file(left) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(FAILED),
            _ => (),
        }
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut copy = options.open(&new).map_err(|_| FAILED)?;
    if existing {
        let mut old = std::fs::File::open(&path).map_err(|_| FAILED)?;
        std::io::copy(&mut old, &mut copy).map_err(|_| FAILED)?;
    }
    drop(copy);
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let mut db = Connection::open_with_flags(&new, flags).map_err(|_| FAILED)?;
    save_durably(&db, "main").map_err(|_| FAILED)?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| FAILED)?;
    change(&tx)?;
    tx.commit().map_err(|_| FAILED)?;
    db.close().map_err(|_| FAILED)?;
    // Windows does not rename over a file which a reader has open for a moment.
    for _ in 0..50 {
        if rename_durably(&new, &path).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err(FAILED)
}

fn marker_write(catalog: &Path, id: Uuid) -> Result<(), &'static str> {
    replace_marker(catalog, |tx| {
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
        Ok(())
    })
}

pub fn read_action(catalog: &Path, input: ReadInput) -> Result<ActionStatus, &'static str> {
    let id = match input.request_id {
        Some(value) => Some(uuid(&value)?),
        None => marker_read(catalog)?,
    };
    let ledger = ledger()
        .lock()
        .map_err(|_| "connection_status_unavailable")?;
    // A request which is still asking has no marker yet.
    let id = id.or_else(|| {
        ledger
            .running
            .filter(|id| ledger.entries.get(id).is_some_and(|e| e.catalog == catalog))
    });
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
            state: if entry.stop.waiting() {
                "waiting"
            } else {
                "pending"
            },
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
    // A request whose marker could not be saved may be in the file all the
    // same, so the file decides.
    if guard
        .entries
        .get(&id)
        .is_some_and(|entry| !entry.recorded && entry.result.is_some())
        && !matches!(marker_read(catalog), Ok(Some(marked)) if marked == id)
    {
        return Ok(ActionStatus {
            request_id: None,
            state: "none",
            result: None,
        });
    }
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
    let cleared = replace_marker(catalog, |tx| {
        let deleted = tx
            .execute(
                "DELETE FROM marker WHERE singleton=1 AND request_id=?1",
                [id.to_string()],
            )
            .map_err(|_| "connection_status_unavailable")?;
        if deleted != 1 {
            return Err("connection_status_unavailable");
        }
        Ok(())
    });
    // The new marker may have its name although its folder was not synced.
    if let Err(code) = cleared
        && !matches!(marker_read(catalog), Ok(None))
    {
        return Err(code);
    }
    // The lock of changes is released before the ledger is.
    Ok(ActionStatus {
        request_id: None,
        state: "none",
        result: None,
    })
}

/// Ends a wait for Google which this request has open, and nothing else.
pub fn stop_gmail_sign_in(input: StopInput) -> Result<StopReply, &'static str> {
    let id = uuid(&input.request_id)?;
    let stopped = ledger()
        .lock()
        .map_err(|_| "connection_status_unavailable")?
        .entries
        .get(&id)
        .is_some_and(|entry| entry.result.is_none() && entry.stop.stop());
    Ok(StopReply {
        request_id: input.request_id,
        stopped,
    })
}

enum Admission {
    Start(Uuid, SignInStop),
    Cached(ConnectionAction),
    Busy,
}

pub(crate) fn acquire_process_lock(catalog: &Path) -> Result<Option<Connection>, &'static str> {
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
/// Read or tidy the record while no change is running; None while one is. The
/// ledger is held as long as the lock of changes, so that a change or an
/// acknowledgement of this process waits for it and is not refused as busy.
pub(crate) fn between_changes<T>(catalog: &Path, work: impl FnOnce() -> T) -> Option<T> {
    let _ledger = ledger().lock().ok()?;
    let _lock = acquire_process_lock(catalog).ok()??;
    Some(work())
}
/// Whether a change is running in this or another process, such as a sign-in
/// which still waits for Google.
pub fn change_in_progress(catalog: &Path) -> bool {
    matches!(acquire_process_lock(catalog), Ok(None))
}

fn admit<T: Serialize>(
    catalog: &Path,
    request_id: &str,
    operation: &str,
    input: &T,
    record_now: bool,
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
    let stop = SignInStop::default();
    let mut entry = Entry {
        fingerprint,
        result: None,
        process_lock: None,
        catalog: catalog.to_owned(),
        recorded: false,
        stop: stop.clone(),
    };
    match claim(catalog, id, record_now) {
        Ok(Some(lock)) => {
            entry.process_lock = Some(lock);
            entry.recorded = record_now;
        }
        Ok(None) => return Ok(Admission::Busy),
        Err("invalid_input") => return Err("invalid_input"),
        // No work has run. The result is kept, because the marker may be in
        // its file all the same, and only this request's ID can clear it.
        Err(_) => {
            let result = ConnectionAction {
                request_id: request_id.to_owned(),
                outcome: "not_started",
                connection: None,
            };
            entry.result = Some(result.clone());
            ledger.entries.insert(id, entry);
            return Ok(Admission::Cached(result));
        }
    }
    ledger.entries.insert(id, entry);
    ledger.running = Some(id);
    Ok(Admission::Start(id, stop))
}

/// Take the lock of changes and, for a request which asks for nothing, write its
/// marker. None while another change is open or waits for review.
fn claim(catalog: &Path, id: Uuid, record_now: bool) -> Result<Option<Connection>, &'static str> {
    let Some(lock) = acquire_process_lock(catalog)? else {
        return Ok(None);
    };
    if marker_read(catalog)?.is_some() {
        return Ok(None);
    }
    if record_now {
        marker_write(catalog, id)?;
    }
    Ok(Some(lock))
}

/// Write the durable marker of a request which has finished asking.
fn record(catalog: &Path, id: Uuid) -> Result<(), ConnectFailure> {
    marker_write(catalog, id).map_err(|_| ConnectFailure::Unavailable)?;
    let mut ledger = ledger().lock().map_err(|_| ConnectFailure::Unavailable)?;
    let entry = ledger
        .entries
        .get_mut(&id)
        .ok_or(ConnectFailure::Unavailable)?;
    entry.recorded = true;
    Ok(())
}

type Outcome = (&'static str, Option<ConnectionStatus>);

/// The password store which the comparison at the end of a change asks.
type Tidy = Arc<dyn Vault>;

async fn execute<T, F, Fut>(
    catalog: &Path,
    tidy: Tidy,
    input: T,
    request_id: String,
    operation: &'static str,
    work: F,
) -> Result<ConnectionAction, &'static str>
where
    T: Serialize,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Outcome> + Send + 'static,
{
    let admission = admit(catalog, &request_id, operation, &input, true)?;
    settle(catalog, tidy, admission, request_id, |_, _| work()).await
}

/// A request which asks for a secret is recorded only when it has one, so
/// ending Kareero while it asks leaves nothing behind. The work runs outside
/// the asynchronous runtime, where a window or a terminal can be waited for.
async fn execute_asking<T, F>(
    catalog: &Path,
    tidy: Tidy,
    input: T,
    request_id: String,
    operation: &'static str,
    work: F,
) -> Result<ConnectionAction, &'static str>
where
    T: Serialize,
    F: FnOnce(Uuid, SignInStop) -> Result<ConnectionStatus, ConnectFailure> + Send + 'static,
{
    let done = if operation == "connect_gmail" {
        "connected"
    } else {
        "configured"
    };
    let admission = admit(catalog, &request_id, operation, &input, false)?;
    settle(
        catalog,
        tidy,
        admission,
        request_id,
        move |id, stop| async move {
            match tokio::task::spawn_blocking(move || work(id, stop)).await {
                Ok(Ok(status)) => (done, Some(status)),
                Ok(Err(failure)) => (failure.outcome(), None),
                Err(_) => ("unavailable", None),
            }
        },
    )
    .await
}

async fn settle<F, Fut>(
    catalog: &Path,
    tidy: Tidy,
    admission: Admission,
    request_id: String,
    work: F,
) -> Result<ConnectionAction, &'static str>
where
    F: FnOnce(Uuid, SignInStop) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Outcome> + Send + 'static,
{
    match admission {
        Admission::Cached(value) => Ok(value),
        Admission::Busy => Ok(ConnectionAction {
            request_id,
            outcome: "busy",
            connection: None,
        }),
        Admission::Start(id, stop) => {
            let catalog = catalog.to_owned();
            // Dropping the IPC waiter does not cancel the native worker.
            tokio::spawn(async move {
                // A worker which panics still ends the running request.
                let (outcome, connection) = tokio::spawn(async move { work(id, stop).await })
                    .await
                    .unwrap_or(("unavailable", None));
                // While this change still holds the lock of changes.
                let _ = tokio::task::spawn_blocking(move || {
                    unlisted_entries::remove_after_change(&catalog, &*tidy);
                })
                .await;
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

/// Check what was asked for. A window may already have refused a value in
/// place; this is the same check for every way in.
fn checked(purpose: SecretPurpose, entered: &str) -> EnteredSecret {
    usable_secret(purpose, entered).map_err(|_| ConnectFailure::SecretUnusable)
}

fn configure_openai<V: Vault>(
    path: &Path,
    id: Uuid,
    model: String,
    vault: &V,
    ask: impl FnOnce(SecretPurpose) -> EnteredSecret,
    asked: impl FnOnce(),
) -> Result<ConnectionStatus, ConnectFailure> {
    vault.check_store()?;
    let purpose = SecretPurpose::OpenAiApiKey;
    let key = checked(purpose, &ask(purpose)?)?;
    asked();
    record(path, id)?;
    store(path)?.configure_openai(model, &key, vault, |entry| {
        unlisted_entries::name_before_saving(path, &[entry])
            .map_err(|_| ConnectFailure::Unavailable)
    })
}

/// `ask` shows a protected window or a hidden terminal prompt. Only the API key
/// route calls it, after the password store is known to save.
pub async fn configure(
    path: PathBuf,
    input: ConfigureInput,
    ask: impl FnOnce(SecretPurpose) -> EnteredSecret + Send + 'static,
) -> Result<ConnectionAction, &'static str> {
    configure_with(path, input, SystemVault::default(), ask, || ()).await
}

/// The terminal helper's setup. `interrupt` is first polled once Kareero has
/// what it asked for, and from then on does not end the program before the save
/// is finished.
pub async fn configure_from_terminal(
    path: PathBuf,
    input: ConfigureInput,
    ask: impl FnOnce(SecretPurpose) -> EnteredSecret + Send + 'static,
    interrupt: impl Future<Output = ()> + Send + 'static,
) -> Result<ConnectionAction, &'static str> {
    let vault = SystemVault::default();
    configure_interruptible(path, input, vault, ask, interrupt).await
}

async fn configure_interruptible<V: Vault + 'static>(
    path: PathBuf,
    input: ConfigureInput,
    vault: V,
    ask: impl FnOnce(SecretPurpose) -> EnteredSecret + Send + 'static,
    interrupt: impl Future<Output = ()> + Send + 'static,
) -> Result<ConnectionAction, &'static str> {
    let (asked, held) = hold_interrupt(interrupt, async {});
    let result = configure_with(path, input, vault, ask, asked).await;
    held.abort();
    result
}

/// Listen for an interrupt from the moment `asked` is called, so that it no
/// longer ends the program, and run `then` when one arrives. `asked` must be
/// called outside the asynchronous runtime; it returns once it is listened to.
fn hold_interrupt(
    interrupt: impl Future<Output = ()> + Send + 'static,
    then: impl Future<Output = ()> + Send + 'static,
) -> (impl FnOnce() + Send + 'static, tokio::task::JoinHandle<()>) {
    let (asked, has_asked) = tokio::sync::oneshot::channel();
    let (listening, is_listening) = std::sync::mpsc::sync_channel(1);
    let held = tokio::spawn(async move {
        if has_asked.await.is_err() {
            return;
        }
        let mut interrupt = Box::pin(interrupt);
        let first =
            std::future::poll_fn(|context| Poll::Ready(interrupt.as_mut().poll(context))).await;
        let _ = listening.send(());
        if first.is_pending() {
            interrupt.await;
        }
        then.await;
    });
    let asked = move || {
        if asked.send(()).is_ok() {
            let _ = is_listening.recv();
        }
    };
    (asked, held)
}

async fn configure_with<V: Vault + 'static>(
    path: PathBuf,
    input: ConfigureInput,
    vault: V,
    ask: impl FnOnce(SecretPurpose) -> EnteredSecret + Send + 'static,
    asked: impl FnOnce() + Send + 'static,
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
    let vault = Arc::new(vault);
    let tidy: Tidy = vault.clone();
    if let ConfigureRoute::ApiKey { model } = route {
        return execute_asking(
            &marker,
            tidy,
            input,
            request_id,
            "configure",
            move |id, _| configure_openai(&path, id, model, &*vault, ask, asked),
        )
        .await;
    }
    execute(
        &marker,
        tidy,
        input,
        request_id,
        "configure",
        move || async move {
            let task = tokio::task::spawn_blocking(move || {
                let mut store = store(&path)?;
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

pub async fn connect_gmail(
    path: PathBuf,
    input: ConnectGmailInput,
    ask: impl FnOnce(SecretPurpose) -> EnteredSecret + Send + 'static,
) -> Result<ConnectionAction, &'static str> {
    let vault = SystemVault::default();
    connect_gmail_with(path, input, vault, oauth::Google::default(), ask).await
}

/// The terminal helper's sign-in. Its prompt has no tick box, so Enter alone
/// means there is no client secret, and its own interrupt stops the wait for
/// Google. `interrupt` is first polled once Kareero has what it asked for, so an
/// interrupt before that ends the program and leaves nothing behind.
pub async fn connect_gmail_from_terminal(
    path: PathBuf,
    input: ConnectGmailInput,
    ask: impl FnOnce(SecretPurpose) -> EnteredSecret + Send + 'static,
    interrupt: impl Future<Output = ()> + Send + 'static,
    open: impl Fn(&str) -> bool + Send + Sync + 'static,
) -> Result<ConnectionAction, &'static str> {
    let vault = SystemVault::default();
    let google = oauth::Google {
        open: Box::new(move |url| open(url.as_str())),
        ..Default::default()
    };
    connect_gmail_interruptible(path, input, vault, google, ask, interrupt).await
}

async fn connect_gmail_interruptible<V: Vault + 'static>(
    path: PathBuf,
    input: ConnectGmailInput,
    vault: V,
    google: oauth::Google,
    ask: impl FnOnce(SecretPurpose) -> EnteredSecret + Send + 'static,
    interrupt: impl Future<Output = ()> + Send + 'static,
) -> Result<ConnectionAction, &'static str> {
    let request_id = input.request_id.clone();
    let (asked, stopper) = hold_interrupt(interrupt, async move {
        // The wait for Google may not have begun yet, so ask until it has.
        while let Ok(StopReply { stopped: false, .. }) = stop_gmail_sign_in(StopInput {
            request_id: request_id.clone(),
        }) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    let result = sign_in(path, input, vault, google, true, asked, ask).await;
    stopper.abort();
    result
}

async fn connect_gmail_with<V: Vault + 'static>(
    path: PathBuf,
    input: ConnectGmailInput,
    vault: V,
    google: oauth::Google,
    ask: impl FnOnce(SecretPurpose) -> EnteredSecret + Send + 'static,
) -> Result<ConnectionAction, &'static str> {
    sign_in(path, input, vault, google, false, || (), ask).await
}

async fn sign_in<V: Vault + 'static>(
    path: PathBuf,
    input: ConnectGmailInput,
    vault: V,
    google: oauth::Google,
    empty_means_none: bool,
    asked: impl FnOnce() + Send + 'static,
    ask: impl FnOnce(SecretPurpose) -> EnteredSecret + Send + 'static,
) -> Result<ConnectionAction, &'static str> {
    uuid(&input.request_id)?;
    if !crate::gmail::valid_client_id(&input.client_id) {
        return Err("invalid_input");
    }
    let request_id = input.request_id.clone();
    let client_id = input.client_id.clone();
    let prompt = input.use_native_client_secret;
    let marker = path.clone();
    let vault = Arc::new(vault);
    let tidy: Tidy = vault.clone();
    execute_asking(
        &marker,
        tidy,
        input,
        request_id,
        "connect_gmail",
        move |id, stop| {
            vault.check_store()?;
            let mut secret = None;
            if prompt {
                let purpose = SecretPurpose::GoogleClientSecret;
                let entered = ask(purpose)?;
                if !(empty_means_none && entered.trim_matches(' ').is_empty()) {
                    secret = Some(checked(purpose, &entered)?);
                }
            }
            asked();
            record(&path, id)?;
            let mut store = store(&path)?;
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| ConnectFailure::Unavailable)?;
            runtime.block_on(oauth::authorize_and_save(
                client_id,
                secret,
                &*vault,
                &mut store,
                &google,
                &stop,
                |entries| {
                    unlisted_entries::name_before_saving(&path, entries)
                        .map_err(|_| ConnectFailure::Unavailable)
                },
            ))
        },
    )
    .await
}

pub async fn disconnect(
    path: PathBuf,
    input: DisconnectInput,
) -> Result<ConnectionAction, &'static str> {
    disconnect_with(path, input, SystemVault::default()).await
}

async fn disconnect_with<V: Vault + 'static>(
    path: PathBuf,
    input: DisconnectInput,
    vault: V,
) -> Result<ConnectionAction, &'static str> {
    let id = uuid(&input.id)?;
    let generation = uuid(&input.generation)?;
    uuid(&input.request_id)?;
    let request_id = input.request_id.clone();
    let kind = input.kind;
    let marker = path.clone();
    let vault = Arc::new(vault);
    let tidy: Tidy = vault.clone();
    execute(
        &marker,
        tidy,
        input,
        request_id,
        "disconnect",
        move || async move {
            let Ok(mut store) = store(&path) else {
                return ("unavailable", None);
            };
            let result = match kind {
                ConnectionKind::Provider => store.disconnect_provider(id, generation, &*vault),
                ConnectionKind::Gmail => store.disconnect_gmail(id, generation, &*vault),
            };
            match result {
                Ok(()) => ("disconnected", None),
                Err(failure) => (failure.outcome(), None),
            }
        },
    )
    .await
}

pub async fn revoke_google(
    path: PathBuf,
    input: RevokeInput,
) -> Result<ConnectionAction, &'static str> {
    revoke_google_with(
        path,
        input,
        SystemVault::default(),
        gmail::REVOKE.to_owned(),
    )
    .await
}

async fn revoke_google_with<V: Vault + 'static>(
    path: PathBuf,
    input: RevokeInput,
    vault: V,
    endpoint: String,
) -> Result<ConnectionAction, &'static str> {
    let id = uuid(&input.id)?;
    let generation = uuid(&input.generation)?;
    uuid(&input.request_id)?;
    let request_id = input.request_id.clone();
    let marker = path.clone();
    let vault = Arc::new(vault);
    let tidy: Tidy = vault.clone();
    execute(
        &marker,
        tidy,
        input,
        request_id,
        "revoke_google",
        move || async move {
            let Ok(mut store) = store(&path) else {
                return ("unavailable", None);
            };
            match gmail::revoke_at(&mut store, id, generation, &*vault, &endpoint).await {
                Ok(result) => (
                    match (result.remote_confirmed, result.local_secret_removed) {
                        (true, true) => "revoked",
                        (false, true) => "revocation_unconfirmed",
                        (true, false) => "revoked_left_in_store",
                        (false, false) => "revocation_unconfirmed_left_in_store",
                    },
                    None,
                ),
                Err(failure) => (failure.outcome(), None),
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
        Arc::new(SystemVault::default()),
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
#[path = "connection_setup_tests.rs"]
mod connection_setup_tests;

#[cfg(test)]
#[path = "stopped_connection_tests.rs"]
mod stopped_connection_tests;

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
    pub(super) static TEST_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn no_secret(_: SecretPurpose) -> EnteredSecret {
        panic!("this route has no secret")
    }

    struct UntouchedVault;
    impl Vault for UntouchedVault {
        fn put(&self, _: &crate::vault::SecretRef, _: &[u8]) -> crate::Result<()> {
            panic!("must not touch the vault")
        }
        fn get(&self, _: &crate::vault::SecretRef) -> crate::Result<zeroize::Zeroizing<Vec<u8>>> {
            panic!("must not touch the vault")
        }
        fn remove(&self, _: &crate::vault::SecretRef) -> crate::Result<()> {
            panic!("must not touch the vault")
        }
        fn check_store(&self) -> Result<(), crate::vault::StoreProblem> {
            panic!("must not touch the vault")
        }
    }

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
                execute(
                    &path,
                    Arc::new(UntouchedVault),
                    "synthetic",
                    id,
                    "test",
                    move || async move {
                        count.fetch_add(1, Ordering::SeqCst);
                        entered.notify_one();
                        release.notified().await;
                        ("configured", None)
                    },
                )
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
        let duplicate = execute(
            &path,
            Arc::new(UntouchedVault),
            "synthetic",
            id.clone(),
            "test",
            || async { panic!("must not repeat") },
        )
        .await
        .unwrap();
        assert_eq!(duplicate.outcome, "busy");
        assert!(
            execute(
                &path,
                Arc::new(UntouchedVault),
                "changed",
                id.clone(),
                "test",
                || async { panic!("must not repeat") }
            )
            .await
            .is_err()
        );
        let other = execute(
            &path,
            Arc::new(UntouchedVault),
            "other",
            Uuid::new_v4().to_string(),
            "test",
            || async { panic!("must stay fenced") },
        )
        .await
        .unwrap();
        assert_eq!(other.outcome, "busy");
        let asking = configure_with(
            path.clone(),
            ConfigureInput {
                request_id: Uuid::new_v4().to_string(),
                route: ConfigureRoute::ApiKey {
                    model: "fixture".into(),
                },
            },
            UntouchedVault,
            |_| panic!("must not ask while another change is open"),
            || (),
        )
        .await
        .unwrap();
        assert_eq!(asking.outcome, "busy"); // no prompt and no vault access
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
        let cached = execute(
            &path,
            Arc::new(UntouchedVault),
            "synthetic",
            id.clone(),
            "test",
            || async { panic!("must return cached") },
        )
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
            execute(
                &path,
                Arc::new(UntouchedVault),
                "synthetic",
                id.clone(),
                "test",
                || async { panic!("must never replay after restart") }
            )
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
            execute(
                &path,
                Arc::new(UntouchedVault),
                "synthetic",
                id.clone(),
                "test",
                || async { panic!("used ID must remain refused") }
            )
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
        let original = configure(path.clone(), input.clone(), no_secret)
            .await
            .unwrap();
        assert_eq!(original.outcome, "configured");
        let connection = original.connection.unwrap();
        let replay = configure(path.clone(), input.clone(), no_secret)
            .await
            .unwrap();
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
