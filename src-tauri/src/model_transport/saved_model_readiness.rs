//! A diagnostic for a saved connection. A matched report is never a worker proof.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize)]
#[serde(try_from = "Value")]
pub(crate) struct Input {
    version: u8,
    connection_id: Uuid,
    generation: Uuid,
}

// A derived struct decoder alone would also accept a positional array.
impl TryFrom<Value> for Input {
    type Error = &'static str;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        let row = value
            .as_object()
            .filter(|row| row.len() == 3)
            .ok_or("invalid input")?;
        let version = row
            .get("version")
            .and_then(Value::as_u64)
            .and_then(|n| u8::try_from(n).ok())
            .ok_or("invalid version")?;
        Ok(Self {
            version,
            connection_id: canonical_id(row.get("connectionId"))?,
            generation: canonical_id(row.get("generation"))?,
        })
    }
}

fn canonical_id(value: Option<&Value>) -> Result<Uuid, &'static str> {
    let value = value
        .and_then(Value::as_str)
        .ok_or("invalid connection ID")?;
    let id = Uuid::parse_str(value).map_err(|_| "invalid connection ID")?;
    if id.get_version_num() != 4
        || id.get_variant() != uuid::Variant::RFC4122
        || id.hyphenated().to_string() != value
    {
        return Err("invalid connection ID");
    }
    Ok(id)
}

impl Input {
    pub(crate) fn supported_version(self) -> bool {
        self.version == 1
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg(target_os = "linux")]
pub(crate) enum Evidence {
    ProfileIncomplete,
    OwnerUnverified,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum Status {
    #[cfg(target_os = "linux")]
    Stale,
    Unavailable,
    #[cfg(target_os = "linux")]
    NeedsModel,
    #[cfg(target_os = "linux")]
    Incompatible,
    #[cfg(target_os = "linux")]
    EvidenceMissing {
        reason: Evidence,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Reply {
    version: u8,
    connection_id: Uuid,
    generation: Uuid,
    #[serde(flatten)]
    status: Status,
}

impl Reply {
    pub(crate) fn new(input: Input, status: Status) -> Self {
        Self {
            version: 1,
            connection_id: input.connection_id,
            generation: input.generation,
            status,
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "linux")]
pub(crate) use linux::check;

#[cfg(test)]
mod tests;
