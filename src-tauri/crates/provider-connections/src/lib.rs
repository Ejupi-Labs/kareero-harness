//! Native ownership for provider connections and explicitly claimed Gmail attempts.
//! This crate does not register renderer commands or grant email authority.

pub mod actions;
pub mod config;
pub mod copilot;
pub mod discovery;
pub mod discovery_diagnostics;
pub mod generation;
pub mod gmail;
pub mod greenhouse;
pub mod job_posting;
pub mod oauth;
pub mod source_text;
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
