use std::path::{Path, PathBuf};

use provider_connections::config::{CatalogState, ConnectionStatus, ProviderStore};
use tauri::{AppHandle, Manager};

pub(crate) const CATALOG: &str = "provider-connections.sqlite3";
const UNAVAILABLE: &str = "connection_status_unavailable";

pub(super) fn catalog_path(app: &AppHandle) -> Result<PathBuf, &'static str> {
    app.path()
        .app_local_data_dir()
        .map(|path| path.join(CATALOG))
        .map_err(|_| UNAVAILABLE)
}

/// The saved connections as a page reads them. A save which a stopped process left
/// unfinished is ended first, since it refuses every reading. A save still being made
/// is left alone.
fn saved_connections(path: &Path) -> Result<Vec<ConnectionStatus>, &'static str> {
    end_stopped_saves_beside(path);
    ProviderStore::read_snapshot(path).map_err(|_| UNAVAILABLE)
}

fn saved_catalog_state(path: &Path) -> Result<CatalogState, &'static str> {
    end_stopped_saves_beside(path);
    ProviderStore::read_catalog_state(path).map_err(|_| UNAVAILABLE)
}

fn end_stopped_saves_beside(catalog: &Path) {
    if let Some(folder) = catalog.parent() {
        provider_connections::end_stopped_saves(folder);
    }
}

#[tauri::command]
pub(crate) async fn list_provider_connections(
    app: AppHandle,
) -> Result<Vec<ConnectionStatus>, &'static str> {
    let path = catalog_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || saved_connections(&path))
        .await
        .map_err(|_| UNAVAILABLE)?
}

#[tauri::command]
pub(crate) async fn get_provider_catalog_state(
    app: AppHandle,
) -> Result<CatalogState, &'static str> {
    let path = catalog_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || saved_catalog_state(&path))
        .await
        .map_err(|_| UNAVAILABLE)?
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use provider_connections::config::{ProviderConnection, ProviderRoute};
    use rusqlite::Connection;
    use uuid::Uuid;

    /// A save of the connections which is being made, with its first pages written.
    fn begin_a_save(catalog: &Path) -> Connection {
        let saving = Connection::open(catalog).unwrap();
        // A small cache makes SQLite write the store before the save ends.
        saving
            .execute_batch(
                "PRAGMA cache_size=1; BEGIN IMMEDIATE; UPDATE gmail_connections SET active=0;
                 UPDATE provider_connections SET active=0;
                 CREATE TABLE filler(data BLOB); INSERT INTO filler VALUES (randomblob(200000));",
            )
            .unwrap();
        saving
    }

    /// The connections file and its journal as a process leaves them which stops in
    /// the middle of a save. A read-only opening is refused beside them.
    pub(crate) fn leave_a_stopped_connections_save(catalog: &Path) {
        let journal = catalog.with_extension("sqlite3-journal");
        let saving = begin_a_save(catalog);
        // Copies keep the permissions of the two files.
        let copies = ["database.left", "journal.left"].map(|name| catalog.with_file_name(name));
        std::fs::copy(catalog, &copies[0]).unwrap();
        std::fs::copy(&journal, &copies[1]).unwrap();
        saving.execute_batch("ROLLBACK;").unwrap();
        drop(saving);
        // Written into the same file, which a test may hold open.
        std::fs::copy(&copies[0], catalog).unwrap();
        std::fs::copy(&copies[1], &journal).unwrap();
        assert!(ProviderStore::read_snapshot(catalog).is_err());
    }

    pub(crate) fn save_one_connection(catalog: &Path) {
        let connection = ProviderConnection {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            route: ProviderRoute::LocalServer {
                port: 4321,
                model: "synthetic-model".into(),
            },
        };
        ProviderStore::open(catalog)
            .unwrap()
            .save(&connection, None)
            .unwrap();
    }

    #[test]
    fn settings_ends_a_stopped_save_before_it_reads_and_leaves_a_running_one() {
        let dir = tempfile::tempdir().unwrap();
        let catalog = dir.path().join(CATALOG);
        let journal = catalog.with_extension("sqlite3-journal");
        assert!(saved_connections(&catalog).unwrap().is_empty());
        assert!(saved_catalog_state(&catalog).is_ok());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        save_one_connection(&catalog);
        let saving = begin_a_save(&catalog);
        assert!(saved_connections(&catalog).is_err());
        assert!(journal.exists());
        saving.execute_batch("ROLLBACK;").unwrap();
        drop(saving);
        leave_a_stopped_connections_save(&catalog);
        assert_eq!(saved_connections(&catalog).unwrap().len(), 1);
        assert!(!journal.exists());
        leave_a_stopped_connections_save(&catalog);
        assert!(saved_catalog_state(&catalog).is_ok());
        assert!(!journal.exists());
    }
}

/// Whether a connection which was stopped while it was saved may have left an
/// entry in the password store. Opens no password store.
#[tauri::command]
pub(crate) async fn has_unused_password_entry(app: AppHandle) -> Result<bool, &'static str> {
    let path = catalog_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        provider_connections::unlisted_entries::may_remain(&path)
    })
    .await
    .map_err(|_| UNAVAILABLE)
}
