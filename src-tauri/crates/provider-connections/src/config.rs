use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(not(unix))]
use std::io::Read;

use ordinary_store::{
    first_save::{Found, OrdinaryStore},
    save_durably,
};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    Failure, Result,
    connection_setup::ConnectFailure,
    gmail::GmailAccount,
    vault::{SecretRef, Vault, discard, save_new},
};

/// Safe renderer projection. Credential references and Google subjects remain native.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionStatus {
    pub id: Uuid,
    pub generation: Uuid,
    pub kind: &'static str,
    pub state: &'static str,
    pub model: Option<String>,
    pub endpoint: Option<String>,
    pub credential_present: Option<bool>,
    pub account_label: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CatalogState {
    CurrentOrAbsent,
    LegacyReconnectionRequired,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProviderRoute {
    /// Authentication remains entirely owned by the user's official CLI.
    OfficialCli { executable: PathBuf, model: String },
    /// Official Copilot CLI controlled by the SDK with no ambient tools.
    CopilotSubscription { executable: PathBuf, model: String },
    /// The API endpoint is fixed; a key cannot be sent to a different host.
    OpenAiApi {
        model: String,
        credential_ref: String,
    },
    /// HTTP is allowed only on the exact IPv4 loopback address.
    LocalServer { port: u16, model: String },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderConnection {
    pub id: Uuid,
    pub generation: Uuid,
    pub route: ProviderRoute,
}

pub(crate) fn valid_model(model: &str) -> bool {
    let looks_like_key = model.len() >= 23
        && model
            .get(..3)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("sk-"))
        && model[3..]
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    !model.is_empty()
        && model.len() <= 128
        && !looks_like_key
        && !model.starts_with('-')
        && model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.:/".contains(&c))
}

impl ProviderConnection {
    pub fn validate(&self) -> Result<()> {
        if self.id.get_version_num() != 4 || self.generation.get_version_num() != 4 {
            return Err(Failure::InvalidInput);
        }
        match &self.route {
            ProviderRoute::OfficialCli { executable, model } => {
                let name = executable.file_name().and_then(|n| n.to_str());
                if !executable.is_absolute()
                    || !matches!(name, Some("codex" | "codex.exe"))
                    || !valid_model(model)
                {
                    return Err(Failure::InvalidInput);
                }
            }
            ProviderRoute::CopilotSubscription { executable, model } => {
                let name = executable.file_name().and_then(|n| n.to_str());
                if !executable.is_absolute()
                    || !matches!(name, Some("copilot" | "copilot.exe"))
                    || !valid_model(model)
                    || model.bytes().any(|byte| matches!(byte, b'/' | b':'))
                    || model.eq_ignore_ascii_case("auto")
                    || model.eq_ignore_ascii_case("fusion")
                {
                    return Err(Failure::InvalidInput);
                }
            }
            ProviderRoute::OpenAiApi {
                model,
                credential_ref,
            } => {
                if !valid_model(model) || SecretRef::parse(credential_ref).is_err() {
                    return Err(Failure::InvalidInput);
                }
            }
            ProviderRoute::LocalServer { port, model } => {
                if *port == 0 || !valid_model(model) {
                    return Err(Failure::InvalidInput);
                }
            }
        }
        Ok(())
    }
}

/// A separate local catalog contains non-secret route data only. Credential
/// values remain in the system vault and are referenced by opaque identifiers.
pub struct ProviderStore {
    db: Connection,
}

const APPLICATION_ID: i64 = 1_263_551_566;

/// The list of saved connections, as the application keeps it in its data folder.
pub const CATALOG: OrdinaryStore<'static> = OrdinaryStore {
    folder: "",
    file_name: "provider-connections.sqlite3",
    application_id: APPLICATION_ID,
    versions: &[1, 2],
    // Earlier versions created it readable by every user of the computer.
    owner_only: false,
};

/// The folder of the list at `path` and the list as a store under that name.
fn catalog_store(path: &Path) -> Result<(&Path, OrdinaryStore<'_>)> {
    let folder = path.parent().ok_or(Failure::InvalidInput)?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(Failure::InvalidInput)?;
    Ok((
        folder,
        OrdinaryStore {
            file_name,
            ..CATALOG
        },
    ))
}

/// What the list says about the names of password store entries.
#[derive(Default)]
pub(crate) struct EntryNames {
    /// Given to a connection, also to one which is no longer shown.
    pub(crate) used: std::collections::HashSet<String>,
    /// About to be saved by a change which this list has seen.
    pub(crate) expected: std::collections::HashSet<String>,
}

const PROVIDER_CONNECTIONS_SCHEMA: &str = "CREATE TABLE provider_connections (id TEXT PRIMARY KEY NOT NULL, generation TEXT NOT NULL, active INTEGER NOT NULL CHECK(active IN (0,1)), config TEXT NOT NULL) STRICT";
const GMAIL_CONNECTIONS_SCHEMA: &str = "CREATE TABLE gmail_connections (id TEXT PRIMARY KEY NOT NULL, generation TEXT NOT NULL, active INTEGER NOT NULL CHECK(active IN (0,1)), config TEXT NOT NULL, revocation TEXT NOT NULL DEFAULT 'none' CHECK(revocation IN ('none','unconfirmed','confirmed'))) STRICT";
const USED_GENERATIONS_SCHEMA: &str = "CREATE TABLE used_generations (kind TEXT NOT NULL, id TEXT NOT NULL, generation TEXT NOT NULL, PRIMARY KEY(kind,id,generation)) STRICT";

fn bind_secret(tx: &Transaction<'_>, owner: &str, reference: &SecretRef) -> Result<()> {
    let existing: Option<String> = tx
        .query_row(
            "SELECT id FROM used_generations WHERE kind='secret' AND generation=?1 LIMIT 1",
            [reference.id()],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| Failure::Unavailable)?;
    if existing.as_deref().is_some_and(|id| id != owner) {
        return Err(Failure::InvalidInput);
    }
    tx.execute(
        "INSERT OR IGNORE INTO used_generations(kind,id,generation) VALUES ('secret',?1,?2)",
        params![owner, reference.id()],
    )
    .map_err(|_| Failure::Unavailable)?;
    Ok(())
}

impl ProviderStore {
    /// Settings may show the explicit recovery action without creating state.
    pub fn read_catalog_state(path: &Path) -> Result<CatalogState> {
        let (_, version) = Self::catalog_snapshot(path)?;
        match version {
            Some(1) => Ok(CatalogState::LegacyReconnectionRequired),
            None | Some(2) => Ok(CatalogState::CurrentOrAbsent),
            _ => Err(Failure::Unavailable),
        }
    }
    /// Explicit, non-destructive recovery for the unpublished v1 catalog. Old
    /// entries and vault references are retained but disabled; the user must
    /// configure and authorize new connections with fresh identities.
    pub fn prepare_legacy_reconnection(path: &Path) -> Result<()> {
        if !path.is_absolute() || path.parent().is_none_or(|parent| !parent.is_dir()) {
            return Err(Failure::InvalidInput);
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let mut db = Connection::open_with_flags(path, flags).map_err(|_| Failure::Unavailable)?;
        save_durably(&db, "main").map_err(|_| Failure::Unavailable)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| Failure::Unavailable)?;
        let version: i64 = tx
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(|_| Failure::Unavailable)?;
        let app_id: i64 = tx
            .pragma_query_value(None, "application_id", |r| r.get(0))
            .map_err(|_| Failure::Unavailable)?;
        if (version, app_id) != (1, 1263551566) {
            return Err(Failure::Unavailable);
        }
        tx.execute_batch("CREATE TABLE used_generations (kind TEXT NOT NULL, id TEXT NOT NULL, generation TEXT NOT NULL, PRIMARY KEY(kind,id,generation)) STRICT;").map_err(|_| Failure::Unavailable)?;
        {
            let mut query = tx
                .prepare("SELECT id,generation,active,config FROM provider_connections")
                .map_err(|_| Failure::Unavailable)?;
            let rows = query
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, bool>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })
                .map_err(|_| Failure::Unavailable)?;
            for row in rows {
                let (id, generation, active, encoded) = row.map_err(|_| Failure::Unavailable)?;
                let value: ProviderConnection =
                    serde_json::from_str(&encoded).map_err(|_| Failure::Unavailable)?;
                value.validate()?;
                if value.id.to_string() != id
                    || (active && value.generation.to_string() != generation)
                {
                    return Err(Failure::Unavailable);
                }
                tx.execute(
                    "INSERT INTO used_generations(kind,id,generation) VALUES ('provider',?1,?2)",
                    params![id, generation],
                )
                .map_err(|_| Failure::Unavailable)?;
                if let ProviderRoute::OpenAiApi { credential_ref, .. } = value.route {
                    bind_secret(
                        &tx,
                        &format!("provider:{}", value.id),
                        &SecretRef::parse(&credential_ref)?,
                    )?;
                }
            }
        }
        {
            let mut query = tx
                .prepare("SELECT id,generation,active,config FROM gmail_connections")
                .map_err(|_| Failure::Unavailable)?;
            let rows = query
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, bool>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })
                .map_err(|_| Failure::Unavailable)?;
            for row in rows {
                let (id, generation, active, encoded) = row.map_err(|_| Failure::Unavailable)?;
                let account: GmailAccount =
                    serde_json::from_str(&encoded).map_err(|_| Failure::Unavailable)?;
                account.validate()?;
                // Disabled v1 entries deliberately had their row revision rotated.
                if account.id.to_string() != id
                    || (active && account.generation.to_string() != generation)
                {
                    return Err(Failure::Unavailable);
                }
                tx.execute(
                    "INSERT INTO used_generations(kind,id,generation) VALUES ('gmail',?1,?2)",
                    params![id, generation],
                )
                .map_err(|_| Failure::Unavailable)?;
                let owner = format!("gmail:{}", account.id);
                bind_secret(&tx, &owner, &account.refresh_token)?;
                if let Some(reference) = &account.client_secret {
                    bind_secret(&tx, &owner, reference)?;
                }
            }
        }
        tx.execute_batch("UPDATE provider_connections SET active=0; UPDATE gmail_connections SET active=0; PRAGMA user_version=2;").map_err(|_| Failure::Unavailable)?;
        tx.commit().map_err(|_| Failure::Unavailable)
    }

    /// Called only by a user-initiated native settings command, with the key it
    /// asked for. The key never crosses the renderer boundary.
    /// `naming` records the entry which is about to be saved.
    pub fn configure_openai<V: Vault>(
        &mut self,
        model: String,
        key: &str,
        vault: &V,
        naming: impl FnOnce(&SecretRef) -> std::result::Result<(), ConnectFailure>,
    ) -> std::result::Result<ConnectionStatus, ConnectFailure> {
        let reference = SecretRef::fresh();
        let connection = ProviderConnection {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            route: ProviderRoute::OpenAiApi {
                model,
                credential_ref: reference.id(),
            },
        };
        connection.validate()?;
        // A store which does not unlock has had nothing written to it.
        vault.unlock().map_err(|_| ConnectFailure::NotStored)?;
        naming(&reference)?;
        save_new(vault, &reference, key.as_bytes())?;
        match self.commit_save(&connection, None) {
            Ok(true) => (),
            Ok(false) => {
                let (id, generation) = (connection.id, connection.generation);
                match self.lists_after_an_error("provider_connections", id, generation) {
                    Some(true) => (),
                    Some(false) => {
                        discard(vault, &reference)?;
                        return Err(Failure::Unavailable.into());
                    }
                    // The key stays, as the saved connection may need it.
                    None => return Err(ConnectFailure::LeftInStore),
                }
            }
            Err(error) => {
                discard(vault, &reference)?;
                return Err(error.into());
            }
        }
        let ProviderRoute::OpenAiApi { model, .. } = connection.route else {
            unreachable!()
        };
        Ok(ConnectionStatus {
            id: connection.id,
            generation: connection.generation,
            kind: "apiKey",
            state: "unavailable",
            model: Some(model),
            endpoint: None,
            credential_present: None,
            account_label: None,
        })
    }
    /// Whether the list names a connection whose commit reported an error. The
    /// folder is synced after the change, so the save may be made all the same.
    /// None when the list cannot be read.
    pub(crate) fn lists_after_an_error(
        &self,
        table: &'static str,
        id: Uuid,
        generation: Uuid,
    ) -> Option<bool> {
        // A change which was not rolled back would be read back as if saved.
        if !self.db.is_autocommit() {
            return None;
        }
        self.db
            .query_row(
                &format!(
                    "SELECT EXISTS(SELECT 1 FROM {table} WHERE id=?1 AND generation=?2 AND active=1)"
                ),
                params![id.to_string(), generation.to_string()],
                |row| row.get(0),
            )
            .ok()
    }
    /// Leave a change open, as a commit does which could not be rolled back.
    #[cfg(test)]
    pub(crate) fn begin_unfinished_change(&self) {
        self.db.execute_batch("BEGIN IMMEDIATE").unwrap();
    }
    /// Leave in the list the trace of a change which is about to save these
    /// entries. Only a list which has it can later say that one is unused.
    pub(crate) fn expect_entries(&mut self, entries: &[&SecretRef]) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| Failure::Unavailable)?;
        for entry in entries {
            tx.execute(
                "INSERT OR IGNORE INTO used_generations(kind,id,generation) VALUES ('expected',?1,'')",
                [entry.id()],
            )
            .map_err(|_| Failure::Unavailable)?;
        }
        tx.commit().map_err(|_| Failure::Unavailable)
    }
    /// What the list can say about password store entries. A missing list says
    /// nothing; an error while one which is there cannot be read.
    pub(crate) fn entry_names(path: &Path) -> Result<EntryNames> {
        let mut names = EntryNames::default();
        match Self::catalog_snapshot(path)? {
            (_, None) => return Ok(names),
            (_, Some(2)) => (),
            _ => return Err(Failure::Unavailable),
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let db = Connection::open_with_flags(path, flags).map_err(|_| Failure::Unavailable)?;
        let mut query = db
            .prepare(
                "SELECT kind, CASE kind WHEN 'secret' THEN generation ELSE id END
                 FROM used_generations WHERE kind IN ('secret','expected')",
            )
            .map_err(|_| Failure::Unavailable)?;
        let rows = query
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|_| Failure::Unavailable)?;
        for row in rows {
            let (kind, name) = row.map_err(|_| Failure::Unavailable)?;
            if kind == "secret" {
                names.used.insert(name);
            } else {
                names.expected.insert(name);
            }
        }
        Ok(names)
    }
    /// Settings uses this read-only entry point: it never creates a database or
    /// opens the system vault simply because the user viewed the page.
    pub fn read_snapshot(path: &Path) -> Result<Vec<ConnectionStatus>> {
        Self::catalog_snapshot(path).map(|(statuses, _)| statuses)
    }

    /// The saved model connection with this identity and generation, read as
    /// `read_snapshot` reads. A missing catalog is not created.
    pub fn read_connection(path: &Path, id: Uuid, generation: Uuid) -> Result<ProviderConnection> {
        match Self::open_snapshot(path)? {
            Some((store, 2)) => store.resolve(id, generation),
            _ => Err(Failure::Disconnected),
        }
    }

    /// The saved Gmail account with this identity and generation, read as
    /// `read_snapshot` reads. No other record is read.
    pub fn read_gmail(path: &Path, id: Uuid, generation: Uuid) -> Result<GmailAccount> {
        match Self::open_snapshot(path)? {
            Some((store, 2)) => store.resolve_gmail(id, generation),
            _ => Err(Failure::Disconnected),
        }
    }

    fn catalog_snapshot(path: &Path) -> Result<(Vec<ConnectionStatus>, Option<i64>)> {
        let Some((store, version)) = Self::open_snapshot(path)? else {
            return Ok((Vec::new(), None));
        };
        let mut statuses = store.list_connections()?;
        if version == 1 {
            for status in &mut statuses {
                status.state = "unavailable";
            }
        }
        Ok((statuses, Some(version)))
    }

    /// The catalog opened to be read and never changed, with its version. `None`
    /// while there is no catalog.
    fn open_snapshot(path: &Path) -> Result<Option<(Self, i64)>> {
        if !path.is_absolute() || path.parent().is_none() {
            return Err(Failure::InvalidInput);
        }
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(value) => value,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(None);
            }
            Err(_) => return Err(Failure::Unavailable),
        };
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(Failure::Unavailable);
        }
        // A first save which did not finish holds no connection.
        let (folder, store) = catalog_store(path)?;
        if store.look(folder) != Found::Store {
            return Ok(None);
        }
        // This catalog uses SQLite's default rollback journal. Refuse WAL and
        // its auxiliary files rather than creating or updating shared memory
        // while Settings is opened. Recheck the journal mode after opening.
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = path.as_os_str().to_os_string();
            sidecar.push(suffix);
            match std::fs::symlink_metadata(&sidecar) {
                Ok(_) => return Err(Failure::Unavailable),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                Err(_) => return Err(Failure::Unavailable),
            }
        }
        let mut header = [0u8; 20];
        let is_rollback = |header: &[u8; 20]| {
            &header[..16] == b"SQLite format 3\0" && header[18] == 1 && header[19] == 1
        };
        #[cfg(not(unix))]
        {
            std::fs::File::open(path)
                .and_then(|mut file| file.read_exact(&mut header))
                .map_err(|_| Failure::Unavailable)?;
            if !is_rollback(&header) {
                return Err(Failure::Unavailable);
            }
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let db = Connection::open_with_flags(path, flags).map_err(|_| Failure::Unavailable)?;
        #[cfg(unix)]
        {
            // A second readable descriptor for this inode could drop the
            // process's held SQLite locks when Settings closes that file.
            use ordinary_store::sqlite_header::{HeaderRead, read_header};
            if !matches!(
                read_header(&db, c"main", &mut header),
                Ok(HeaderRead::Present)
            ) || !is_rollback(&header)
            {
                return Err(Failure::Unavailable);
            }
        }
        let mode: String = db
            .pragma_query_value(None, "journal_mode", |r| r.get(0))
            .map_err(|_| Failure::Unavailable)?;
        if mode != "delete" {
            return Err(Failure::Unavailable);
        }
        let version: i64 = db
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(|_| Failure::Unavailable)?;
        let app_id: i64 = db
            .pragma_query_value(None, "application_id", |r| r.get(0))
            .map_err(|_| Failure::Unavailable)?;
        if !matches!((version, app_id), (1 | 2, 1263551566)) {
            return Err(Failure::Unavailable);
        }
        Ok(Some((Self { db }, version)))
    }

    /// Open the list to change it. A missing list, and one which a stopped first
    /// save left unfinished, is created first.
    pub fn open(path: &Path) -> Result<Self> {
        if !path.is_absolute() || path.parent().is_none_or(|parent| !parent.is_dir()) {
            return Err(Failure::InvalidInput);
        }
        if let Ok(meta) = std::fs::symlink_metadata(path)
            && (!meta.is_file() || meta.file_type().is_symlink())
        {
            return Err(Failure::Unavailable);
        }
        let (folder, list) = catalog_store(path)?;
        list.create(folder, |db| {
            db.execute_batch(&format!(
                "{PROVIDER_CONNECTIONS_SCHEMA};{GMAIL_CONNECTIONS_SCHEMA};{USED_GENERATIONS_SCHEMA}"
            ))
        })
        .map_err(|_| Failure::Unavailable)?;
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| Failure::Unavailable)?;
        db.busy_timeout(Duration::from_millis(500))
            .map_err(|_| Failure::Unavailable)?;
        let version: i64 = db
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(|_| Failure::Unavailable)?;
        let app_id: i64 = db
            .pragma_query_value(None, "application_id", |r| r.get(0))
            .map_err(|_| Failure::Unavailable)?;
        if app_id != APPLICATION_ID || !CATALOG.versions.contains(&version) {
            return Err(Failure::Unavailable);
        }
        save_durably(&db, "main").map_err(|_| Failure::Unavailable)?;
        if version == 1 {
            // A legacy populated catalog cannot prove which older revisions
            // were used. Preserve it and require explicit reconnection.
            let count: i64 = db.query_row("SELECT (SELECT count(*) FROM provider_connections) + (SELECT count(*) FROM gmail_connections)", [], |row| row.get(0)).map_err(|_| Failure::Unavailable)?;
            if count != 0 {
                return Err(Failure::Unavailable);
            }
            db.execute_batch("BEGIN IMMEDIATE; CREATE TABLE used_generations (kind TEXT NOT NULL, id TEXT NOT NULL, generation TEXT NOT NULL, PRIMARY KEY(kind,id,generation)) STRICT; PRAGMA user_version=2; COMMIT;").map_err(|_| Failure::Unavailable)?;
        }
        Ok(Self { db })
    }

    /// Create or replace with an expected revision. A stale writer is refused.
    pub fn save(&mut self, value: &ProviderConnection, previous: Option<Uuid>) -> Result<()> {
        if self.commit_save(value, previous)?
            || self.lists_after_an_error("provider_connections", value.id, value.generation)
                == Some(true)
        {
            Ok(())
        } else {
            Err(Failure::Unavailable)
        }
    }

    /// Save as [`Self::save`] does, telling an error of the commit apart: false
    /// when the commit reported one, after which the save may be made all the
    /// same. Every other error has changed nothing.
    fn commit_save(&mut self, value: &ProviderConnection, previous: Option<Uuid>) -> Result<bool> {
        value.validate()?;
        let encoded = serde_json::to_string(value).map_err(|_| Failure::InvalidInput)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| Failure::Unavailable)?;
        let old: Option<(String, bool)> = tx
            .query_row(
                "SELECT generation, active FROM provider_connections WHERE id=?1",
                [value.id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|_| Failure::Unavailable)?;
        if old.as_ref().map(|(generation, _)| generation.as_str())
            != previous.map(|id| id.to_string()).as_deref()
            || old.as_ref().is_some_and(|(_, active)| !active)
        {
            return Err(Failure::Disconnected);
        }
        let inserted = tx.execute("INSERT OR IGNORE INTO used_generations(kind,id,generation) VALUES ('provider',?1,?2)", params![value.id.to_string(), value.generation.to_string()]).map_err(|_| Failure::Unavailable)?;
        if inserted != 1 {
            return Err(Failure::Disconnected);
        }
        if let ProviderRoute::OpenAiApi { credential_ref, .. } = &value.route {
            bind_secret(
                &tx,
                &format!("provider:{}", value.id),
                &SecretRef::parse(credential_ref)?,
            )?;
        }
        tx.execute("INSERT INTO provider_connections(id,generation,active,config) VALUES (?1,?2,1,?3)
            ON CONFLICT(id) DO UPDATE SET generation=excluded.generation,active=1,config=excluded.config",
            params![value.id.to_string(), value.generation.to_string(), encoded]).map_err(|_| Failure::Unavailable)?;
        Ok(tx.commit().is_ok())
    }

    pub fn resolve(&self, id: Uuid, generation: Uuid) -> Result<ProviderConnection> {
        Self::resolve_in(&self.db, id, generation)
    }

    /// Resolve within a caller-held snapshot without opening or migrating the catalog.
    pub fn resolve_current_catalog(
        db: &Connection,
        id: Uuid,
        generation: Uuid,
    ) -> Result<ProviderConnection> {
        let version: i64 = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|_| Failure::Unavailable)?;
        let application: i64 = db
            .pragma_query_value(None, "application_id", |row| row.get(0))
            .map_err(|_| Failure::Unavailable)?;
        if (version, application) != (2, 1263551566) {
            return Err(Failure::Unavailable);
        }
        Self::resolve_in(db, id, generation)
    }

    fn resolve_in(db: &Connection, id: Uuid, generation: Uuid) -> Result<ProviderConnection> {
        let encoded: Option<String> = db.query_row(
            "SELECT config FROM provider_connections WHERE id=?1 AND generation=?2 AND active=1",
            params![id.to_string(), generation.to_string()], |r| r.get(0),
        ).optional().map_err(|_| Failure::Unavailable)?;
        let value: ProviderConnection =
            serde_json::from_str(&encoded.ok_or(Failure::Disconnected)?)
                .map_err(|_| Failure::Unavailable)?;
        value.validate()?;
        if value.id != id || value.generation != generation {
            return Err(Failure::Unavailable);
        }
        Ok(value)
    }

    /// State means locally configured only; it is not a remote connection test.
    pub fn list_connections(&self) -> Result<Vec<ConnectionStatus>> {
        let mut statuses = Vec::new();
        let mut statement = self
            .db
            .prepare("SELECT config FROM provider_connections WHERE active=1 ORDER BY id")
            .map_err(|_| Failure::Unavailable)?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|_| Failure::Unavailable)?;
        for row in rows {
            let value: ProviderConnection =
                serde_json::from_str(&row.map_err(|_| Failure::Unavailable)?)
                    .map_err(|_| Failure::Unavailable)?;
            value.validate()?;
            let (kind, state, model, endpoint, present) = match value.route {
                ProviderRoute::OfficialCli { model, .. } => {
                    ("officialCli", "unsupported", Some(model), None, None)
                }
                ProviderRoute::CopilotSubscription { model, .. } => (
                    "officialCli",
                    if crate::copilot::platform_supported() {
                        "authorizationRequired"
                    } else {
                        "unsupported"
                    },
                    Some(model),
                    None,
                    None,
                ),
                ProviderRoute::OpenAiApi {
                    model,
                    credential_ref,
                } => {
                    SecretRef::parse(&credential_ref)?;
                    ("apiKey", "unavailable", Some(model), None, None)
                }
                ProviderRoute::LocalServer { port, model } => (
                    "localServer",
                    "ready",
                    Some(model),
                    Some(format!("http://127.0.0.1:{port}")),
                    None,
                ),
            };
            statuses.push(ConnectionStatus {
                id: value.id,
                generation: value.generation,
                kind,
                state,
                model,
                endpoint,
                credential_present: present,
                account_label: None,
            });
        }
        let mut statement = self.db.prepare("SELECT config, revocation FROM gmail_connections WHERE active=1 OR revocation='unconfirmed' ORDER BY id").map_err(|_| Failure::Unavailable)?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|_| Failure::Unavailable)?;
        for row in rows {
            let (encoded, revocation) = row.map_err(|_| Failure::Unavailable)?;
            let account: GmailAccount =
                serde_json::from_str(&encoded).map_err(|_| Failure::Unavailable)?;
            account.validate()?;
            let state = if revocation == "unconfirmed" {
                "revocationUnconfirmed"
            } else {
                "unavailable"
            };
            statuses.push(ConnectionStatus {
                id: account.id,
                generation: account.generation,
                kind: "gmailSend",
                state,
                model: None,
                endpoint: None,
                credential_present: None,
                account_label: Some(account.label),
            });
        }
        Ok(statuses)
    }

    /// Delete an owned API credential, then disable its record, so a record
    /// whose credential remains stays listed. CLI authentication is
    /// user-managed and is not modified by Kareero. A store which does not
    /// unlock is found before anything changes.
    pub fn disconnect_provider<V: Vault>(
        &mut self,
        id: Uuid,
        generation: Uuid,
        vault: &V,
    ) -> std::result::Result<(), ConnectFailure> {
        if let ProviderRoute::OpenAiApi { credential_ref, .. } = self.resolve(id, generation)?.route
        {
            let secret = SecretRef::parse(&credential_ref)?;
            vault.unlock()?;
            vault
                .remove(&secret)
                .map_err(|_| ConnectFailure::LeftInStore)?;
        }
        Ok(self.disable(id, generation)?)
    }

    /// A local disconnect does not revoke the broader Google project grant. A
    /// connection whose revocation is unconfirmed is already disabled; this
    /// removes what it still keeps and takes it off the list.
    pub fn disconnect_gmail<V: Vault>(
        &mut self,
        id: Uuid,
        generation: Uuid,
        vault: &V,
    ) -> std::result::Result<(), ConnectFailure> {
        let unconfirmed = self.unconfirmed_revocation(id, generation)?;
        let revoking = unconfirmed.is_some();
        let account = match unconfirmed {
            Some(account) => account,
            None => self.resolve_gmail(id, generation)?,
        };
        vault.unlock()?;
        if !crate::gmail::remove_owned_secrets(vault, &account) {
            return Err(ConnectFailure::LeftInStore);
        }
        if revoking {
            self.db.execute("UPDATE gmail_connections SET revocation='none' WHERE id=?1 AND active=0 AND revocation='unconfirmed'", [id.to_string()]).map_err(|_| Failure::Unavailable)?;
        } else {
            self.disable_gmail(id, generation)?;
        }
        Ok(())
    }

    /// The listed account whose revocation Google did not confirm. The list
    /// shows the revision which it had before it was disabled.
    fn unconfirmed_revocation(&self, id: Uuid, generation: Uuid) -> Result<Option<GmailAccount>> {
        let encoded: Option<String> = self.db.query_row("SELECT config FROM gmail_connections WHERE id=?1 AND active=0 AND revocation='unconfirmed'", [id.to_string()], |row| row.get(0)).optional().map_err(|_| Failure::Unavailable)?;
        let Some(encoded) = encoded else {
            return Ok(None);
        };
        let account: GmailAccount =
            serde_json::from_str(&encoded).map_err(|_| Failure::Unavailable)?;
        account.validate()?;
        Ok((account.id == id && account.generation == generation).then_some(account))
    }

    /// Disable first; secret removal may then be attempted without reviving it.
    pub fn disable(&mut self, id: Uuid, generation: Uuid) -> Result<()> {
        let changed = self.db.execute("UPDATE provider_connections SET active=0, generation=?3 WHERE id=?1 AND generation=?2 AND active=1", params![id.to_string(), generation.to_string(), Uuid::new_v4().to_string()]).map_err(|_| Failure::Unavailable)?;
        if changed != 1 {
            return Err(Failure::Disconnected);
        }
        Ok(())
    }

    pub fn save_gmail(&mut self, account: &GmailAccount, previous: Option<Uuid>) -> Result<()> {
        if self.commit_gmail_save(account, previous)? {
            Ok(())
        } else {
            Err(Failure::Unavailable)
        }
    }

    /// As [`Self::commit_save`], for a Gmail account.
    pub(crate) fn commit_gmail_save(
        &mut self,
        account: &GmailAccount,
        previous: Option<Uuid>,
    ) -> Result<bool> {
        account.validate()?;
        let encoded = serde_json::to_string(account).map_err(|_| Failure::InvalidInput)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| Failure::Unavailable)?;
        let old: Option<(String, bool)> = tx
            .query_row(
                "SELECT generation, active FROM gmail_connections WHERE id=?1",
                [account.id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|_| Failure::Unavailable)?;
        if old.as_ref().map(|(generation, _)| generation.as_str())
            != previous.map(|id| id.to_string()).as_deref()
            || old.as_ref().is_some_and(|(_, active)| !active)
        {
            return Err(Failure::Disconnected);
        }
        let inserted = tx
            .execute(
                "INSERT OR IGNORE INTO used_generations(kind,id,generation) VALUES ('gmail',?1,?2)",
                params![account.id.to_string(), account.generation.to_string()],
            )
            .map_err(|_| Failure::Unavailable)?;
        if inserted != 1 {
            return Err(Failure::Disconnected);
        }
        if account.client_secret.as_ref() == Some(&account.refresh_token) {
            return Err(Failure::InvalidInput);
        }
        let owner = format!("gmail:{}", account.id);
        bind_secret(&tx, &owner, &account.refresh_token)?;
        if let Some(reference) = &account.client_secret {
            bind_secret(&tx, &owner, reference)?;
        }
        tx.execute("INSERT INTO gmail_connections(id,generation,active,config) VALUES (?1,?2,1,?3)
            ON CONFLICT(id) DO UPDATE SET generation=excluded.generation,active=1,config=excluded.config,revocation='none'",
            params![account.id.to_string(), account.generation.to_string(), encoded]).map_err(|_| Failure::Unavailable)?;
        Ok(tx.commit().is_ok())
    }

    /// Resolve only the same active revision that the native session reviewed.
    pub fn resolve_gmail(&self, id: Uuid, generation: Uuid) -> Result<GmailAccount> {
        Self::resolve_gmail_in(&self.db, id, generation, false)
    }

    /// Resolve within a caller-held current mailbox catalogue, without opening it.
    /// An absent active generation remains distinct from an unreadable catalogue.
    pub fn resolve_current_gmail_catalog(
        db: &Connection,
        id: Uuid,
        generation: Uuid,
    ) -> Result<GmailAccount> {
        Self::verify_current_gmail_catalog(db)?;
        let account = Self::resolve_gmail_in(db, id, generation, true)?;
        let registered: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM used_generations WHERE kind='gmail' AND id=?1 AND generation=?2)",
            params![id.to_string(), generation.to_string()], |row| row.get(0),
        ).map_err(|_| Failure::Unavailable)?;
        if !registered || account.client_secret.as_ref() == Some(&account.refresh_token) {
            return Err(Failure::Unavailable);
        }
        let owner = format!("gmail:{id}");
        for reference in
            std::iter::once(&account.refresh_token).chain(account.client_secret.as_ref())
        {
            let owned: bool = db.query_row(
                "SELECT count(*)=1 AND min(id)=?2 FROM used_generations WHERE kind='secret' AND generation=?1",
                params![reference.id(), owner], |row| row.get::<_, Option<bool>>(0),
            ).map_err(|_| Failure::Unavailable)?.unwrap_or(false);
            if !owned {
                return Err(Failure::Unavailable);
            }
        }
        Ok(account)
    }

    /// Validate the current existing catalogue before admitting an expiring action.
    pub fn verify_current_gmail_catalog(db: &Connection) -> Result<()> {
        let version: i64 = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|_| Failure::Unavailable)?;
        let application: i64 = db
            .pragma_query_value(None, "application_id", |row| row.get(0))
            .map_err(|_| Failure::Unavailable)?;
        if (version, application) != (2, 1263551566) {
            return Err(Failure::Unavailable);
        }
        for (name, expected) in [
            ("gmail_connections", GMAIL_CONNECTIONS_SCHEMA),
            ("used_generations", USED_GENERATIONS_SCHEMA),
        ] {
            let actual: String = db
                .query_row(
                    "SELECT sql FROM sqlite_schema WHERE name=?1 AND type='table'",
                    [name],
                    |row| row.get(0),
                )
                .map_err(|_| Failure::Unavailable)?;
            if actual != expected {
                return Err(Failure::Unavailable);
            }
        }
        Ok(())
    }

    fn resolve_gmail_in(
        db: &Connection,
        id: Uuid,
        generation: Uuid,
        held: bool,
    ) -> Result<GmailAccount> {
        let sql = if held {
            "SELECT config FROM gmail_connections WHERE id=?1 AND generation=?2 AND active=1 AND revocation='none'"
        } else {
            "SELECT config FROM gmail_connections WHERE id=?1 AND generation=?2 AND active=1"
        };
        let encoded: Option<String> = db
            .query_row(sql, params![id.to_string(), generation.to_string()], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|_| Failure::Unavailable)?;
        let account: GmailAccount = serde_json::from_str(&encoded.ok_or(Failure::Disconnected)?)
            .map_err(|_| Failure::Unavailable)?;
        account.validate()?;
        if account.id != id || account.generation != generation {
            return Err(Failure::Unavailable);
        }
        Ok(account)
    }

    /// A disconnected revision cannot be resurrected by a stale settings write.
    pub fn disable_gmail(&mut self, id: Uuid, generation: Uuid) -> Result<GmailAccount> {
        let account = self.resolve_gmail(id, generation)?;
        let changed = self.db.execute("UPDATE gmail_connections SET active=0, generation=?3 WHERE id=?1 AND generation=?2 AND active=1", params![id.to_string(), generation.to_string(), Uuid::new_v4().to_string()]).map_err(|_| Failure::Unavailable)?;
        if changed != 1 {
            return Err(Failure::Disconnected);
        }
        Ok(account)
    }

    /// Marks remote revocation unconfirmed before any network access. The old
    /// revision can no longer be used even if the request or process fails.
    pub(crate) fn begin_google_revocation(
        &mut self,
        id: Uuid,
        generation: Uuid,
    ) -> Result<GmailAccount> {
        let account = self.resolve_gmail(id, generation)?;
        let changed = self.db.execute("UPDATE gmail_connections SET active=0, generation=?3, revocation='unconfirmed' WHERE id=?1 AND generation=?2 AND active=1", params![id.to_string(), generation.to_string(), Uuid::new_v4().to_string()]).map_err(|_| Failure::Unavailable)?;
        if changed != 1 {
            return Err(Failure::Disconnected);
        }
        Ok(account)
    }

    pub(crate) fn confirm_google_revocation(&mut self, id: Uuid) -> Result<()> {
        let changed = self.db.execute("UPDATE gmail_connections SET revocation='confirmed' WHERE id=?1 AND active=0 AND revocation='unconfirmed'", [id.to_string()]).map_err(|_| Failure::Unavailable)?;
        if changed != 1 {
            return Err(Failure::Disconnected);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connection(route: ProviderRoute) -> ProviderConnection {
        ProviderConnection {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            route,
        }
    }

    #[test]
    fn routes_reject_unbound_and_invalid_inputs() {
        assert!(
            connection(ProviderRoute::LocalServer {
                port: 0,
                model: "test".into()
            })
            .validate()
            .is_err()
        );
        assert!(
            connection(ProviderRoute::LocalServer {
                port: 9,
                model: "--unsafe".into()
            })
            .validate()
            .is_err()
        );
        assert!(
            connection(ProviderRoute::OpenAiApi {
                model: "test".into(),
                credential_ref: "not-a-uuid".into()
            })
            .validate()
            .is_err()
        );
        assert!(
            connection(ProviderRoute::LocalServer {
                port: 1234,
                model: "test-model".into()
            })
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn a_list_which_is_opened_to_change_it_saves_durably() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.sqlite3");
        // The first opening creates the list, the second finds it.
        for _ in 0..2 {
            let store = ProviderStore::open(&path).unwrap();
            let read = |pragma| {
                store
                    .db
                    .pragma_query_value::<i64, _>(None, pragma, |row| row.get(0))
                    .unwrap()
            };
            assert_eq!((read("synchronous"), read("fullfsync")), (3, 1));
        }
    }

    #[test]
    fn saved_revision_survives_restart_and_revocation_rejects_stale_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.sqlite3");
        let first = connection(ProviderRoute::LocalServer {
            port: 1234,
            model: "test-model".into(),
        });
        let mut store = ProviderStore::open(&path).unwrap();
        store.save(&first, None).unwrap();
        drop(store);
        let mut store = ProviderStore::open(&path).unwrap();
        assert_eq!(store.resolve(first.id, first.generation).unwrap(), first);
        let mut changed = first.clone();
        changed.generation = Uuid::new_v4();
        store.save(&changed, Some(first.generation)).unwrap();
        assert_eq!(
            store.resolve(first.id, first.generation),
            Err(Failure::Disconnected)
        );
        let mut reused = changed.clone();
        reused.generation = first.generation;
        assert_eq!(
            store.save(&reused, Some(changed.generation)),
            Err(Failure::Disconnected)
        );
        assert_eq!(
            store.resolve(changed.id, changed.generation).unwrap(),
            changed
        );
        store.disable(changed.id, changed.generation).unwrap();
        assert_eq!(
            store.resolve(changed.id, changed.generation),
            Err(Failure::Disconnected)
        );
        changed.generation = Uuid::new_v4();
        assert_eq!(
            store.save(&changed, Some(first.generation)),
            Err(Failure::Disconnected)
        );
    }

    #[test]
    fn settings_projection_contains_only_public_fields() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ProviderStore::open(&dir.path().join("connections.sqlite3")).unwrap();
        let credential = SecretRef::fresh();
        let provider = connection(ProviderRoute::OpenAiApi {
            model: "synthetic-model".into(),
            credential_ref: credential.id(),
        });
        store.save(&provider, None).unwrap();
        let gmail = GmailAccount {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            google_subject: "private-google-subject".into(),
            label: "owner@example.org".into(),
            client_id: "synthetic.apps.googleusercontent.com".into(),
            client_secret: None,
            refresh_token: SecretRef::fresh(),
        };
        store.save_gmail(&gmail, None).unwrap();
        let mut foreign = gmail.clone();
        foreign.id = Uuid::new_v4();
        foreign.generation = Uuid::new_v4();
        assert_eq!(store.save_gmail(&foreign, None), Err(Failure::InvalidInput));
        let shared = connection(ProviderRoute::OpenAiApi {
            model: "synthetic-model".into(),
            credential_ref: gmail.refresh_token.id(),
        });
        assert_eq!(store.save(&shared, None), Err(Failure::InvalidInput));
        let mut changed = gmail.clone();
        changed.generation = Uuid::new_v4();
        store.save_gmail(&changed, Some(gmail.generation)).unwrap();
        assert_eq!(
            store.save_gmail(&gmail, Some(changed.generation)),
            Err(Failure::Disconnected)
        );
        let json = serde_json::to_string(&store.list_connections().unwrap()).unwrap();
        assert!(json.contains("synthetic-model"));
        assert!(json.contains("owner@example.org"));
        assert!(!json.contains("private-google-subject"));
        assert!(!json.contains(&credential.id()));
        assert!(!json.contains(&gmail.refresh_token.id()));
        store
            .begin_google_revocation(gmail.id, changed.generation)
            .unwrap();
        assert_eq!(
            store.resolve_gmail(gmail.id, gmail.generation).err(),
            Some(Failure::Disconnected)
        );
        assert!(
            serde_json::to_string(&store.list_connections().unwrap())
                .unwrap()
                .contains("revocationUnconfirmed")
        );
        store.confirm_google_revocation(gmail.id).unwrap();
        assert!(
            !serde_json::to_string(&store.list_connections().unwrap())
                .unwrap()
                .contains("owner@example.org")
        );
    }

    fn synthetic_gmail() -> GmailAccount {
        GmailAccount {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            google_subject: "synthetic-subject".into(),
            label: "sender@example.invalid".into(),
            client_id: "synthetic.apps.googleusercontent.com".into(),
            client_secret: None,
            refresh_token: SecretRef::fresh(),
        }
    }

    #[test]
    fn one_gmail_account_is_read_without_the_other_records() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.sqlite3");
        let account = synthetic_gmail();
        let read = |generation| ProviderStore::read_gmail(&path, account.id, generation);
        assert_eq!(read(account.generation).err(), Some(Failure::Disconnected));
        assert!(!path.exists());
        let mut store = ProviderStore::open(&path).unwrap();
        store.save_gmail(&account, None).unwrap();
        let damaged = "INSERT INTO provider_connections VALUES ('other','other',1,'{}')";
        store.db.execute(damaged, []).unwrap();
        assert!(ProviderStore::read_snapshot(&path).is_err());
        assert!(read(account.generation).is_ok());
        assert_eq!(read(Uuid::new_v4()).err(), Some(Failure::Disconnected));
        // A catalog of an earlier version has to be connected again.
        store.db.pragma_update(None, "user_version", 1).unwrap();
        assert_eq!(read(account.generation).err(), Some(Failure::Disconnected));
        store.db.pragma_update(None, "user_version", 2).unwrap();
        // Google did not confirm the revocation: still listed, never usable.
        store
            .begin_google_revocation(account.id, account.generation)
            .unwrap();
        assert_eq!(read(account.generation).err(), Some(Failure::Disconnected));
    }

    #[test]
    fn a_save_which_was_stopped_is_undone_and_a_running_one_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CATALOG.file_name);
        let journal = dir.path().join("provider-connections.sqlite3-journal");
        crate::end_stopped_saves(dir.path());
        assert!(ProviderStore::read_snapshot(&path).unwrap().is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        let account = synthetic_gmail();
        ProviderStore::open(&path)
            .unwrap()
            .save_gmail(&account, None)
            .unwrap();
        let read = || ProviderStore::read_gmail(&path, account.id, account.generation);
        // A small cache makes SQLite write the store before the save ends.
        let saving = Connection::open(&path).unwrap();
        saving
            .execute_batch(
                "PRAGMA cache_size=1; BEGIN IMMEDIATE; UPDATE gmail_connections SET active=0;
                 CREATE TABLE filler(data BLOB); INSERT INTO filler VALUES (randomblob(200000));",
            )
            .unwrap();
        // Copies keep the permissions of the two files.
        let copies = ["database.left", "journal.left"].map(|name| dir.path().join(name));
        std::fs::copy(&path, &copies[0]).unwrap();
        std::fs::copy(&journal, &copies[1]).unwrap();
        // A save of this same process is still being made.
        crate::end_stopped_saves(dir.path());
        assert!(journal.exists());
        saving.execute_batch("ROLLBACK;").unwrap();
        drop(saving);
        // The two files as a stopped process leaves them.
        std::fs::copy(&copies[0], &path).unwrap();
        std::fs::copy(&copies[1], &journal).unwrap();
        assert!(read().is_err());
        crate::end_stopped_saves(dir.path());
        assert!(!journal.exists());
        assert!(read().is_ok());
    }

    #[test]
    fn empty_settings_read_does_not_create_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.sqlite3");
        assert!(ProviderStore::read_snapshot(&path).unwrap().is_empty());
        assert_eq!(
            ProviderStore::read_catalog_state(&path).unwrap(),
            CatalogState::CurrentOrAbsent
        );
        assert!(!path.exists());
        let mut store = ProviderStore::open(&path).unwrap();
        let value = connection(ProviderRoute::LocalServer {
            port: 1234,
            model: "local".into(),
        });
        store.save(&value, None).unwrap();
        drop(store);
        let snapshot = ProviderStore::read_snapshot(&path).unwrap();
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot[0].state, "ready");
    }

    #[test]
    fn populated_legacy_catalog_is_preserved_and_not_reused_without_history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.sqlite3");
        let mut store = ProviderStore::open(&path).unwrap();
        let value = connection(ProviderRoute::LocalServer {
            port: 1234,
            model: "local".into(),
        });
        store.save(&value, None).unwrap();
        store
            .db
            .execute_batch("DROP TABLE used_generations; PRAGMA user_version=1;")
            .unwrap();
        drop(store);
        let before = std::fs::read(&path).unwrap();
        assert_eq!(
            ProviderStore::read_catalog_state(&path).unwrap(),
            CatalogState::LegacyReconnectionRequired
        );
        let snapshot = ProviderStore::read_snapshot(&path).unwrap();
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot[0].state, "unavailable");
        assert!(ProviderStore::open(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        ProviderStore::prepare_legacy_reconnection(&path).unwrap();
        assert_eq!(
            ProviderStore::read_catalog_state(&path).unwrap(),
            CatalogState::CurrentOrAbsent
        );
        let mut recovered = ProviderStore::open(&path).unwrap();
        assert_eq!(
            recovered.resolve(value.id, value.generation),
            Err(Failure::Disconnected)
        );
        let retained: i64 = recovered
            .db
            .query_row(
                "SELECT count(*) FROM provider_connections WHERE active=0",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(retained, 1);
        let replacement = connection(ProviderRoute::LocalServer {
            port: 1234,
            model: "local".into(),
        });
        recovered.save(&replacement, None).unwrap();
        assert_eq!(
            recovered
                .resolve(replacement.id, replacement.generation)
                .unwrap(),
            replacement
        );
        assert!(ProviderStore::prepare_legacy_reconnection(&path).is_err());
    }

    #[test]
    fn malformed_legacy_catalog_rolls_back_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.sqlite3");
        let mut store = ProviderStore::open(&path).unwrap();
        let value = connection(ProviderRoute::LocalServer {
            port: 1234,
            model: "local".into(),
        });
        store.save(&value, None).unwrap();
        store.db.execute_batch("UPDATE provider_connections SET config='{}'; DROP TABLE used_generations; PRAGMA user_version=1;").unwrap();
        drop(store);
        assert!(ProviderStore::prepare_legacy_reconnection(&path).is_err());
        let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let version: i64 = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        let (active, encoded): (bool, String) = db
            .query_row(
                "SELECT active, config FROM provider_connections",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((version, active, encoded.as_str()), (1, true, "{}"));
        let tables: i64 = db
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name='used_generations'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 0);
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "spawned by the same-process catalog lock regression"]
    fn competing_catalog_writer_reports_its_actual_lock_result() {
        let path = std::env::var_os("KAREERO_CATALOG_LOCK_FIXTURE").unwrap();
        let db = Connection::open(path).unwrap();
        db.busy_timeout(Duration::ZERO).unwrap();
        match db.execute_batch("BEGIN EXCLUSIVE; ROLLBACK;") {
            Ok(()) => println!("catalog-writer-acquired"),
            Err(rusqlite::Error::SqliteFailure(error, _))
                if matches!(
                    error.code,
                    rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
                ) =>
            {
                println!("catalog-writer-blocked");
            }
            Err(error) => panic!("unexpected catalog writer failure: {error}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn settings_header_probe_preserves_the_original_process_catalog_read_lock() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("provider-connections.sqlite3");
        drop(ProviderStore::open(&path).unwrap());
        let db = Connection::open(&path).unwrap();
        db.execute_batch("BEGIN;").unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM gmail_connections", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            0,
        );
        let writer = |expected: &str| {
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "config::tests::competing_catalog_writer_reports_its_actual_lock_result",
                    "--nocapture",
                ])
                .env("KAREERO_CATALOG_LOCK_FIXTURE", &path)
                .output()
                .unwrap();
            assert!(child.status.success(), "{child:?}");
            assert!(
                String::from_utf8_lossy(&child.stdout).contains(expected),
                "{child:?}"
            );
        };
        writer("catalog-writer-blocked");
        assert!(ProviderStore::read_snapshot(&path).unwrap().is_empty());
        writer("catalog-writer-blocked");
        db.execute_batch("ROLLBACK;").unwrap();
        writer("catalog-writer-acquired");
    }

    #[test]
    fn settings_refuses_real_wal_without_changing_sidecars() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.sqlite3");
        let store = ProviderStore::open(&path).unwrap();
        store.db.pragma_update(None, "journal_mode", "WAL").unwrap();
        store
            .db
            .execute("CREATE TABLE synthetic_witness (id INTEGER)", [])
            .unwrap();
        let names = || {
            let mut items: Vec<_> = std::fs::read_dir(dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            items.sort();
            items
        };
        let before = names();
        assert!(ProviderStore::read_snapshot(&path).is_err());
        assert!(ProviderStore::read_catalog_state(&path).is_err());
        assert_eq!(names(), before);
    }
}
