use crate::goals::{CreateGoalInput, Field, normalize_input, validate_id};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftCode {
    InvalidRequest,
    DraftPending,
    RequestConflict,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DraftError {
    pub code: DraftCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<Field>,
}

impl From<DraftCode> for DraftError {
    fn from(code: DraftCode) -> Self {
        Self { code, field: None }
    }
}
impl From<rusqlite::Error> for DraftError {
    fn from(_: rusqlite::Error) -> Self {
        DraftCode::Unavailable.into()
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    version: u8,
    request_id: String,
    title: String,
    aim: Option<String>,
}

pub struct ProposedGoal {
    pub(crate) request_id: String,
    pub(crate) title: String,
    pub(crate) aim: Option<String>,
}

pub fn parse(input: impl Read) -> Result<ProposedGoal, DraftError> {
    const LIMIT: usize = 16 * 1024;
    let mut bytes = Vec::new();
    input
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| DraftCode::InvalidRequest)?;
    if bytes.len() > LIMIT {
        return Err(DraftCode::InvalidRequest.into());
    }
    let request: Request = serde_json::from_slice(&bytes).map_err(|_| DraftCode::InvalidRequest)?;
    if request.version != 1 {
        return Err(DraftCode::InvalidRequest.into());
    }
    let validated = normalize_input(CreateGoalInput {
        id: request.request_id,
        title: request.title,
        aim: request.aim,
    })
    .map_err(|e| DraftError {
        code: DraftCode::InvalidRequest,
        field: e.field,
    })?;
    Ok(ProposedGoal {
        request_id: validated.id,
        title: validated.title,
        aim: validated.aim,
    })
}

pub(crate) fn fingerprint(title: &str, aim: Option<&str>) -> [u8; 32] {
    // A JSON tuple separates title/aim boundaries and distinguishes null.
    let bytes = serde_json::to_vec(&(title, aim)).expect("text tuple can be serialized");
    Sha256::digest(bytes).into()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DraftStatus {
    Pending,
    Confirmed,
    Declined,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftReceipt {
    pub version: u8,
    pub status: DraftStatus,
    pub request_id: String,
    pub goal_id: String,
    pub title: String,
    pub aim: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SelectedDraft {
    pub request_id: String,
    pub goal_id: String,
}
impl SelectedDraft {
    pub fn validate(&self) -> Result<(), DraftError> {
        for id in [&self.request_id, &self.goal_id] {
            validate_id(id).map_err(|_| DraftCode::InvalidRequest)?;
        }
        if self.request_id == self.goal_id {
            return Err(DraftCode::InvalidRequest.into());
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ConfirmDraft {
    pub request_id: String,
    pub goal_id: String,
    pub title: String,
    pub aim: Option<String>,
}
