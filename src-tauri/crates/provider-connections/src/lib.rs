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
pub mod sqlite_header;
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
