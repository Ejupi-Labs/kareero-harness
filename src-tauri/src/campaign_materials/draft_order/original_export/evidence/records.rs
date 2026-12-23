//! Closed, bounded encodings for the independent Materials publications.
use super::{MaterialsWorkspace, ObjectWitness, Unconfirmed};
#[cfg(test)]
use super::{ClaimBinding, FileBinding};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(super) const MAX_RECORD: usize = 16 * 1024;
#[cfg(test)]
pub(super) const MAX_OPERATIONS: usize = 1024;
pub(super) const ZERO_DIGEST: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";
const PURPOSE: &str = "saved-cv-materials-original-export";

#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ExportBinding {
    pub(super) store: ObjectWitness,
    pub(super) directory: ObjectWitness,
    pub(super) claim: ClaimBinding,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Phase {
    OriginReserved {
        operation: Uuid,
    },
    OriginSettled {
        operation: Uuid,
        store: ObjectWitness,
    },
    #[cfg(test)]
    ExportReserved {
        binding: ExportBinding,
    },
    #[cfg(test)]
    ExportClaimed {
        binding: ExportBinding,
    },
    #[cfg(test)]
    ExportCompleted {
        binding: ExportBinding,
        file: Box<FileBinding>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Record {
    version: u32,
    purpose: String,
    workspace: MaterialsWorkspace,
    control: ObjectWitness,
    pub(super) witness: ObjectWitness,
    pub(super) predecessor: String,
    pub(super) phase: Phase,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Publication {
    pub(super) record: Record,
    pub(super) digest: String,
}

impl Record {
    pub(super) fn new(
        workspace: &MaterialsWorkspace,
        control: &ObjectWitness,
        witness: ObjectWitness,
        predecessor: &str,
        phase: Phase,
    ) -> Self {
        Self {
            version: 1,
            purpose: PURPOSE.into(),
            workspace: workspace.clone(),
            control: control.clone(),
            witness,
            predecessor: predecessor.into(),
            phase,
        }
    }

    pub(super) fn valid(
        &self,
        workspace: &MaterialsWorkspace,
        control: &ObjectWitness,
        witness: &ObjectWitness,
    ) -> bool {
        let phase_valid = match &self.phase {
            Phase::OriginReserved { operation } | Phase::OriginSettled { operation, .. } => {
                valid_operation(*operation)
            }
            #[cfg(test)]
            Phase::ExportReserved { binding } | Phase::ExportClaimed { binding } => {
                valid_operation(binding.claim.operation()) && binding.claim.valid()
            }
            #[cfg(test)]
            Phase::ExportCompleted { binding, file } => {
                valid_operation(binding.claim.operation())
                    && binding.claim.valid()
                    && file.valid_for(&binding.claim)
            }
        };
        self.version == 1
            && self.purpose == PURPOSE
            && &self.workspace == workspace
            && &self.control == control
            && &self.witness == witness
            && valid_digest(&self.predecessor)
            && phase_valid
    }
}

impl Publication {
    pub(super) fn new(record: Record, bytes: &[u8]) -> Self {
        Self {
            record,
            digest: format!("{:x}", Sha256::digest(bytes)),
        }
    }
}

/// Verify the two independently supplied, exact Materials origin records and
/// return the digest committed by the ordinary workspace publication.
pub(crate) fn verify_materials_origin(
    workspace: &MaterialsWorkspace,
    control: &ObjectWitness,
    reserved_file: &ObjectWitness,
    settled_file: &ObjectWitness,
    store: &ObjectWitness,
    reserved_bytes: &[u8],
    settled_bytes: &[u8],
) -> Result<String, Unconfirmed> {
    let reserved: Record = decode(reserved_bytes)?;
    let settled: Record = decode(settled_bytes)?;
    let Phase::OriginReserved { operation } = reserved.phase else {
        return Err(Unconfirmed);
    };
    if !reserved.valid(workspace, control, reserved_file)
        || !settled.valid(workspace, control, settled_file)
        || reserved.predecessor != ZERO_DIGEST
        || settled.predecessor != format!("{:x}", Sha256::digest(reserved_bytes))
        || settled.phase
            != (Phase::OriginSettled {
                operation,
                store: store.clone(),
            })
    {
        return Err(Unconfirmed);
    }
    Ok(format!("{:x}", Sha256::digest(settled_bytes)))
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn valid_operation(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122
}

#[cfg(test)]
pub(super) fn operation_name(name: &str) -> Result<Uuid, Unconfirmed> {
    let id = Uuid::parse_str(name).map_err(|_| Unconfirmed)?;
    if !valid_operation(id) || id.to_string() != name {
        return Err(Unconfirmed);
    }
    Ok(id)
}

pub(super) fn canonical<T: Serialize>(record: &T) -> Result<Vec<u8>, Unconfirmed> {
    let bytes = serde_json::to_vec(record).map_err(|_| Unconfirmed)?;
    if bytes.is_empty() || bytes.len() > MAX_RECORD {
        return Err(Unconfirmed);
    }
    Ok(bytes)
}

pub(super) fn decode<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<T, Unconfirmed> {
    if bytes.is_empty() || bytes.len() > MAX_RECORD {
        return Err(Unconfirmed);
    }
    let record = serde_json::from_slice(bytes).map_err(|_| Unconfirmed)?;
    if canonical(&record)? != bytes {
        return Err(Unconfirmed);
    }
    Ok(record)
}

/// The directory enumeration has no chronological meaning. Follow the actual
/// digest links from the settled origin and reject any fork, gap or extra group.
#[cfg(test)]
pub(super) fn ordered_head<'a>(
    origin: &'a str,
    links: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<String, Unconfirmed> {
    let mut remaining = BTreeMap::new();
    let mut outputs = BTreeSet::from([origin]);
    for (predecessor, terminal) in links {
        if remaining.insert(predecessor, terminal).is_some() || !outputs.insert(terminal) {
            return Err(Unconfirmed);
        }
    }
    let mut head = origin;
    while let Some(next) = remaining.remove(head) {
        head = next;
    }
    if !remaining.is_empty() {
        return Err(Unconfirmed);
    }
    Ok(head.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Fixture {
        version: u32,
        phase: String,
        operation: Uuid,
    }

    #[test]
    fn immutable_records_reject_ambiguous_or_excess_encodings() {
        let fixture = Fixture {
            version: 1,
            phase: "reserved".into(),
            operation: Uuid::new_v4(),
        };
        let bytes = canonical(&fixture).unwrap();
        assert_eq!(decode::<Fixture>(&bytes).unwrap(), fixture);
        let raw = String::from_utf8(bytes).unwrap();
        for variant in [
            raw.replacen("\"version\":1", "\"version\": 1", 1),
            raw.replacen("\"version\":1", "\"version\":1,\"version\":1", 1),
            raw.replacen("\"version\":1", "\"extra\":true,\"version\":1", 1),
            raw.replacen("\"version\":1,", "", 1),
            format!("{raw}\n"),
            format!("\u{feff}{raw}"),
            raw.replace(
                &fixture.operation.to_string(),
                &fixture.operation.simple().to_string(),
            ),
        ] {
            assert!(decode::<Fixture>(variant.as_bytes()).is_err());
        }
        assert!(decode::<Fixture>(&vec![0; MAX_RECORD + 1]).is_err());
        assert!(decode::<Fixture>(b"").is_err());
    }

    #[test]
    fn complete_operation_chain_requires_every_unique_predecessor() {
        // This is a structure-only fixture; physical custody is checked in the native guest.
        assert_eq!(
            ordered_head("origin", [("next", "final"), ("origin", "next")]).unwrap(),
            "final"
        );
        assert_eq!(ordered_head("origin", []).unwrap(), "origin");
        assert!(ordered_head("origin", [("next", "final")]).is_err());
        assert!(ordered_head("origin", [("origin", "next"), ("origin", "final")]).is_err());
        assert!(ordered_head("origin", [("origin", "next"), ("next", "origin")]).is_err());
        assert!(ordered_head("origin", [("origin", "next"), ("unrelated", "orphan")]).is_err());
        assert!(ordered_head("origin", [("origin", "next"), ("next", "next")]).is_err());
    }

    #[test]
    fn operation_directories_require_native_canonical_v4_names() {
        let id = Uuid::new_v4();
        assert_eq!(operation_name(&id.to_string()).unwrap(), id);
        assert!(operation_name(&id.simple().to_string()).is_err());
        assert!(operation_name("00000000-0000-0000-0000-000000000000").is_err());
        assert!(operation_name("origin-reserved.json").is_err());
    }
}
