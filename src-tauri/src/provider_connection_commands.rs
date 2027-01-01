use std::path::PathBuf;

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

#[tauri::command]
pub(crate) async fn list_provider_connections(
    app: AppHandle,
) -> Result<Vec<ConnectionStatus>, &'static str> {
    let path = catalog_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        ProviderStore::read_snapshot(&path).map_err(|_| UNAVAILABLE)
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}

#[tauri::command]
pub(crate) async fn get_provider_catalog_state(
    app: AppHandle,
) -> Result<CatalogState, &'static str> {
    let path = catalog_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        ProviderStore::read_catalog_state(&path).map_err(|_| UNAVAILABLE)
    })
    .await
    .map_err(|_| UNAVAILABLE)?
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
