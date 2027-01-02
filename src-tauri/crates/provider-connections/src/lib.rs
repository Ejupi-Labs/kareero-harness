//! Native ownership for provider connections and explicitly claimed Gmail attempts.
//! This crate does not register renderer commands or grant email authority.

pub mod actions;
pub mod ats_posting;
#[cfg(feature = "campaign-network-fixture")]
pub mod campaign_fixture;
pub mod company_source;
pub mod config;
pub mod connection_setup;
pub mod copilot;
pub mod discovery;
pub mod discovery_diagnostics;
pub mod file_names;
pub mod generation;
pub mod gmail;
mod gmail_active_write;
pub mod gmail_correspondence;
pub mod gmail_handoff;
mod gmail_handoff_transport;
pub mod greenhouse;
pub mod job_posting;
pub mod oauth;
pub mod official_employer;
mod official_get;
#[cfg(target_os = "linux")]
mod secret_service_check;
pub mod source_text;
pub mod unlisted_entries;
pub mod vault;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    InvalidInput,
    NotConfigured,
    Disconnected,
    VaultUnavailable,
    Unsupported,
    Unavailable,
    Timeout,
    Refused,
    Cancelled,
    UnusableOutput,
}

pub type Result<T> = std::result::Result<T, Failure>;

/// End a save of the list of saved connections or of the action marker which a
/// stopped process left unfinished. A process calls this when it starts, before
/// it reads either. A busy file, or one which is not provably Kareero's, stays
/// as it is, and its reader answers for it.
pub fn end_stopped_saves(data_folder: &std::path::Path) {
    let _ = config::CATALOG.end_stopped_save(data_folder);
    let _ = actions::ACTION_MARKER.end_stopped_save(data_folder);
}

/// Remove from the password store what a connection which was stopped while it
/// was saved left there, without asking the person anything. The desktop and the
/// terminal helper call this when they start, after [`end_stopped_saves`]. A
/// password store can be slow to answer.
pub fn remove_unused_entries(data_folder: &std::path::Path) {
    let catalog = data_folder.join(config::CATALOG.file_name);
    unlisted_entries::remove_at_start(&catalog, &vault::SystemVault::default());
}
