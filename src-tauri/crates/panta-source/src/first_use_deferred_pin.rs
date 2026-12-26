//! Attach only in an offline, disposable copy of deferred source 513f574b:
//! #[cfg(all(test, target_os = "linux"))]
//! #[path = "first_use_deferred_pin.rs"] mod first_use_deferred_pin;
//!
//! Copy first_use_client_fixture.rs alongside it. The original source already
//! exposes the exact test-only cut used here. Both tests create their own TempDirs.
use super::*;
use std::{
    path::PathBuf,
    sync::{Mutex, atomic::AtomicUsize},
};

#[path = "first_use_client_fixture.rs"]
mod fixture;
use fixture::{
    Cut, compare_protected_publication_at_legacy_cut, compare_unmodified_client,
    confirm_fixture_only,
};

async fn deferred(
    profile: PathBuf,
    seen: std::sync::Arc<AtomicUsize>,
    cut: Option<Cut>,
) -> Result<ReadReceipt, AccessError> {
    let mut access = PantaAccess::for_review(&profile)?;
    if let Some(publish) = cut {
        let pending = Mutex::new(Some(publish));
        access.before_first_budget_open(move || pending.lock().unwrap().take().unwrap()());
    }
    confirm_fixture_only(access, seen).await
}

#[tokio::test]
async fn pinned_deferred_ordinary_history_and_protected_refusal() {
    compare_unmodified_client(deferred).await;
}

#[tokio::test]
async fn pinned_deferred_loses_after_reviewing_without_history() {
    compare_protected_publication_at_legacy_cut(deferred).await;
}
