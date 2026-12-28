//! A diagnostic for a saved connection. A matched report is never a worker proof.
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Input {
    version: u8,
    #[serde(deserialize_with = "canonical_id")]
    connection_id: Uuid,
    #[serde(deserialize_with = "canonical_id")]
    generation: Uuid,
}

fn canonical_id<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Uuid, D::Error> {
    use serde::de::Error;
    let value = String::deserialize(deserializer)?;
    let id = Uuid::parse_str(&value).map_err(|_| D::Error::custom("invalid connection ID"))?;
    if id.get_version_num() != 4
        || id.get_variant() != uuid::Variant::RFC4122
        || id.hyphenated().to_string() != value
    {
        return Err(D::Error::custom("invalid connection ID"));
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
mod linux;
#[cfg(target_os = "linux")]
pub(crate) use linux::check;

#[cfg(test)]
mod tests;
