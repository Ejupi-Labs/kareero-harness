use crate::manual_listings::{
    ImportError, LinkListing, ListingPage, ListingStore, ManualListing, ReviewedListing,
};
use tauri::Manager;

async fn access<T: Send + 'static>(
    app: tauri::AppHandle,
    operation: impl FnOnce(ListingStore) -> Result<T, ImportError> + Send + 'static,
) -> Result<T, ImportError> {
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| ImportError::Unavailable)?;
    tauri::async_runtime::spawn_blocking(move || operation(ListingStore::new(path)))
        .await
        .map_err(|_| ImportError::Unavailable)?
}

#[tauri::command]
pub async fn save_manual_listing(
    app: tauri::AppHandle,
    input: ReviewedListing,
) -> Result<ManualListing, ImportError> {
    access(app, move |store| store.save(input)).await
}

#[tauri::command]
pub async fn get_manual_listing(
    app: tauri::AppHandle,
    listing_id: String,
) -> Result<Option<ManualListing>, ImportError> {
    access(app, move |store| store.get(&listing_id)).await
}

#[tauri::command]
pub async fn get_goal_manual_listing(
    app: tauri::AppHandle,
    goal_id: String,
    listing_id: String,
) -> Result<Option<ManualListing>, ImportError> {
    access(app, move |store| store.get_for_goal(&goal_id, &listing_id)).await
}

#[tauri::command]
pub async fn list_unassigned_manual_listings(
    app: tauri::AppHandle,
    after_listing_id: Option<String>,
) -> Result<ListingPage, ImportError> {
    access(app, move |store| {
        store.page(None, after_listing_id.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn list_goal_manual_listings(
    app: tauri::AppHandle,
    goal_id: String,
    after_listing_id: Option<String>,
) -> Result<ListingPage, ImportError> {
    access(app, move |store| {
        store.page(Some(&goal_id), after_listing_id.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn link_manual_listing(
    app: tauri::AppHandle,
    input: LinkListing,
) -> Result<ManualListing, ImportError> {
    access(app, move |store| store.link(input)).await
}
