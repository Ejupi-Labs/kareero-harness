use super::{Identity, Unavailable};
use sha2::{Digest, Sha256};
use uuid::{Uuid, Variant};

const MAGIC: &[u8; 8] = b"KARROW\0\x01";
pub(super) const SIZE: usize = 281;
const BODY: usize = SIZE - 32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in super::super) enum Target {
    Match(String),
    Source {
        collection: Uuid,
        consent: Uuid,
        row: String,
        tuple: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in super::super) struct Binding {
    pub(in super::super) profile: Identity,
    pub(in super::super) goal: Uuid,
    pub(in super::super) operation: Uuid,
    pub(in super::super) target: Target,
}

pub(super) fn version_four(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == Variant::RFC4122
}

fn hash_text(text: &[u8]) -> Result<&str, Unavailable> {
    if text.len() != 64
        || !text
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(*b, b'a'..=b'f'))
    {
        return Err(Unavailable);
    }
    std::str::from_utf8(text).map_err(|_| Unavailable)
}

impl Binding {
    pub(super) fn encode(
        &self,
        directory: Identity,
        file: Identity,
    ) -> Result<[u8; SIZE], Unavailable> {
        if !version_four(self.operation) || self.goal.is_nil() {
            return Err(Unavailable);
        }
        let mut bytes = [0; SIZE];
        bytes[..8].copy_from_slice(MAGIC);
        for (pair, slot) in [self.profile, directory, file]
            .into_iter()
            .zip(bytes[8..56].chunks_exact_mut(16))
        {
            slot[..8].copy_from_slice(&pair.0.to_be_bytes());
            slot[8..].copy_from_slice(&pair.1.to_be_bytes());
        }
        bytes[56..72].copy_from_slice(self.goal.as_bytes());
        bytes[72..88].copy_from_slice(self.operation.as_bytes());
        match &self.target {
            Target::Match(id) => {
                bytes[88] = 1;
                bytes[89..153].copy_from_slice(hash_text(id.as_bytes())?.as_bytes());
            }
            Target::Source {
                collection,
                consent,
                row,
                tuple,
            } => {
                if !version_four(*collection) || !version_four(*consent) || collection == consent {
                    return Err(Unavailable);
                }
                bytes[88] = 2;
                bytes[89..153].copy_from_slice(hash_text(row.as_bytes())?.as_bytes());
                bytes[153..217].copy_from_slice(hash_text(tuple.as_bytes())?.as_bytes());
                bytes[217..233].copy_from_slice(collection.as_bytes());
                bytes[233..249].copy_from_slice(consent.as_bytes());
            }
        }
        let digest = Sha256::digest(&bytes[..BODY]);
        bytes[BODY..].copy_from_slice(&digest);
        Ok(bytes)
    }

    pub(super) fn decode(
        bytes: &[u8; SIZE],
        profile: Identity,
        directory: Identity,
        file: Identity,
        operation: Uuid,
    ) -> Result<Self, Unavailable> {
        let uuid_at = |start| Uuid::from_slice(&bytes[start..start + 16]).map_err(|_| Unavailable);
        let id = hash_text(&bytes[89..153])?.to_owned();
        let target = match bytes[88] {
            1 => Target::Match(id),
            2 => Target::Source {
                row: id,
                tuple: hash_text(&bytes[153..217])?.to_owned(),
                collection: uuid_at(217)?,
                consent: uuid_at(233)?,
            },
            _ => return Err(Unavailable),
        };
        let binding = Self {
            profile,
            goal: uuid_at(56)?,
            operation,
            target,
        };
        // Re-encoding checks the tag, zero padding, canonical IDs, physical
        // identities and digest with one exact comparison to the original bytes.
        if binding.encode(directory, file)? != *bytes {
            return Err(Unavailable);
        }
        Ok(binding)
    }
}
