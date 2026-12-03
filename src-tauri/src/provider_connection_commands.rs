use provider_connections::config::{ConnectionStatus, ProviderStore};
use tauri::{AppHandle, Manager};

pub(crate) const CATALOG: &str = "provider-connections.sqlite3";

#[tauri::command]
pub(crate) async fn list_provider_connections(
    app: AppHandle,
) -> Result<Vec<ConnectionStatus>, &'static str> {
    const UNAVAILABLE: &str = "connection_status_unavailable";
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| UNAVAILABLE)?
        .join(CATALOG);
    tauri::async_runtime::spawn_blocking(move || {
        ProviderStore::read_snapshot(&path).map_err(|_| UNAVAILABLE)
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}
