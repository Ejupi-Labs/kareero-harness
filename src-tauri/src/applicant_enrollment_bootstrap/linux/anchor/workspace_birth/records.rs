//! Exact independent prospective birth publication. No inspection generation.
use super::*;
use serde::de::DeserializeOwned;

#[cfg(test)]
pub(super) const PURPOSE: &str = "saved-cv-inspection-workspace-birth";
pub(super) const MAX_PAYLOAD: usize = 8192;
#[cfg(test)]
pub(super) const MAX_LOG: usize = 16404;
pub(super) const MAX_ORIGIN: usize = 8192;
pub(super) const ZERO_DIGEST: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    BirthReserved,
    BirthSettled,
}

#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Origin {
    version: u32,
    purpose: String,
    account_uid: u32,
    operation_id: Uuid,
    config_parent: ObjectWitness,
    control_directory: ObjectWitness,
    data_parent: ObjectWitness,
    workspace_path: String,
    chain_file: ObjectWitness,
    terminal_file: ObjectWitness,
    birth_digest: String,
}
#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Chain {
    version: u32,
    purpose: String,
    ordinal: u32,
    previous_digest: String,
    account_uid: u32,
    operation_id: Uuid,
    config_parent: ObjectWitness,
    control_directory: ObjectWitness,
    data_parent: ObjectWitness,
    workspace_path: String,
    phase: Phase,
    workspace: Option<ObjectWitness>,
}
#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Terminal {
    version: u32,
    purpose: String,
    ordinal: u32,
    previous_digest: String,
    operation_id: Uuid,
    birth_digest: String,
    chain_length: u32,
    chain_digest: String,
    phase: Phase,
    workspace: Option<ObjectWitness>,
    origin_file: Option<ObjectWitness>,
}

#[cfg(test)]
pub(super) struct Publication {
    pub origin: Origin,
    pub chain: Vec<u8>,
    pub terminal: Vec<u8>,
}

#[cfg(test)]
pub(super) struct VerifiedBirth {
    pub operation_id: Uuid,
    pub birth_digest: String,
    pub chain_digest: String,
    pub terminal_digest: String,
}

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(super) fn canonical<T: Serialize>(record: &T) -> Result<Vec<u8>, Unconfirmed> {
    let bytes = serde_json::to_vec(record).map_err(|_| Unconfirmed)?;
    if bytes.is_empty() || bytes.len() > MAX_PAYLOAD {
        return Err(Unconfirmed);
    }
    Ok(bytes)
}
pub(super) fn decode<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<T, Unconfirmed> {
    if bytes.is_empty() || bytes.len() > MAX_PAYLOAD {
        return Err(Unconfirmed);
    }
    let record: T = serde_json::from_slice(bytes).map_err(|_| Unconfirmed)?;
    if canonical(&record)? != bytes {
        return Err(Unconfirmed);
    }
    Ok(record)
}
pub(super) fn frame<T: Serialize>(record: &T) -> Result<Vec<u8>, Unconfirmed> {
    let payload = canonical(record)?;
    let mut bytes = format!("{:08x}\n", payload.len()).into_bytes();
    bytes.extend(payload);
    bytes.push(b'\n');
    Ok(bytes)
}
pub(super) fn frame_payload(bytes: &[u8]) -> Result<(&[u8], &[u8]), Unconfirmed> {
    let header = bytes.get(..9).ok_or(Unconfirmed)?;
    if header[8] != b'\n'
        || !header[..8]
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(*b, b'a'..=b'f'))
    {
        return Err(Unconfirmed);
    }
    let length = usize::from_str_radix(
        std::str::from_utf8(&header[..8]).map_err(|_| Unconfirmed)?,
        16,
    )
    .map_err(|_| Unconfirmed)?;
    if length == 0 || length > MAX_PAYLOAD {
        return Err(Unconfirmed);
    }
    let end = 9 + length;
    if bytes.get(end) != Some(&b'\n') {
        return Err(Unconfirmed);
    }
    Ok((
        bytes.get(9..end).ok_or(Unconfirmed)?,
        bytes.get(end + 1..).ok_or(Unconfirmed)?,
    ))
}
#[cfg(test)]
fn frame_at<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<(T, &[u8]), Unconfirmed> {
    let (payload, rest) = frame_payload(bytes)?;
    Ok((decode(payload)?, rest))
}
#[cfg(test)]
fn pair<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<(T, T), Unconfirmed> {
    if bytes.len() > MAX_LOG {
        return Err(Unconfirmed);
    }
    let (a, rest) = frame_at(bytes)?;
    let (b, trailing) = frame_at(rest)?;
    if !trailing.is_empty() {
        return Err(Unconfirmed);
    }
    Ok((a, b))
}

pub(super) struct Originals<'a> {
    pub account_uid: u32,
    pub config: &'a ObjectWitness,
    pub control: &'a ObjectWitness,
    pub data: &'a ObjectWitness,
    pub path: &'a str,
    pub chain: &'a ObjectWitness,
    pub terminal: &'a ObjectWitness,
}
#[cfg(test)]
impl Originals<'_> {
    fn origin(&self, operation: Uuid, birth_digest: String) -> Origin {
        Origin {
            version: 1,
            purpose: PURPOSE.into(),
            account_uid: self.account_uid,
            operation_id: operation,
            config_parent: self.config.clone(),
            control_directory: self.control.clone(),
            data_parent: self.data.clone(),
            workspace_path: self.path.into(),
            chain_file: self.chain.clone(),
            terminal_file: self.terminal.clone(),
            birth_digest,
        }
    }
}
#[cfg(test)]
impl Origin {
    fn chain(
        &self,
        ordinal: u32,
        previous_digest: String,
        workspace: Option<ObjectWitness>,
    ) -> Chain {
        Chain {
            version: 1,
            purpose: PURPOSE.into(),
            ordinal,
            previous_digest,
            account_uid: self.account_uid,
            operation_id: self.operation_id,
            config_parent: self.config_parent.clone(),
            control_directory: self.control_directory.clone(),
            data_parent: self.data_parent.clone(),
            workspace_path: self.workspace_path.clone(),
            phase: if workspace.is_some() {
                Phase::BirthSettled
            } else {
                Phase::BirthReserved
            },
            workspace,
        }
    }
    fn terminal(
        &self,
        ordinal: u32,
        previous_digest: String,
        chain_bytes: &[u8],
        workspace: Option<ObjectWitness>,
        origin_file: Option<ObjectWitness>,
    ) -> Terminal {
        Terminal {
            version: 1,
            purpose: PURPOSE.into(),
            ordinal,
            previous_digest,
            operation_id: self.operation_id,
            birth_digest: self.birth_digest.clone(),
            chain_length: chain_bytes.len() as u32,
            chain_digest: digest(chain_bytes),
            phase: if workspace.is_some() {
                Phase::BirthSettled
            } else {
                Phase::BirthReserved
            },
            workspace,
            origin_file,
        }
    }
    pub fn bytes(&self) -> Result<Vec<u8>, Unconfirmed> {
        canonical(self)
    }
}
#[cfg(test)]
impl Publication {
    pub fn reserve(originals: &Originals<'_>, operation: Uuid) -> Result<Self, Unconfirmed> {
        if operation.get_version_num() != 4 || originals.path.len() > 4096 {
            return Err(Unconfirmed);
        }
        let mut origin = originals.origin(operation, String::new());
        let chain = frame(&origin.chain(0, ZERO_DIGEST.into(), None))?;
        origin.birth_digest = digest(&chain);
        let terminal = frame(&origin.terminal(0, ZERO_DIGEST.into(), &chain, None, None))?;
        Ok(Self {
            origin,
            chain,
            terminal,
        })
    }
    pub fn settlement(
        &self,
        workspace: &ObjectWitness,
        origin_file: &ObjectWitness,
    ) -> Result<(Vec<u8>, Vec<u8>), Unconfirmed> {
        let next = frame(
            &self
                .origin
                .chain(1, digest(&self.chain), Some(workspace.clone())),
        )?;
        let mut complete = self.chain.clone();
        complete.extend(&next);
        let terminal = frame(&self.origin.terminal(
            1,
            digest(&self.terminal),
            &complete,
            Some(workspace.clone()),
            Some(origin_file.clone()),
        ))?;
        Ok((next, terminal))
    }
    pub fn verify(
        originals: &Originals<'_>,
        origin_bytes: &[u8],
        chain: &[u8],
        terminal: &[u8],
        workspace: &ObjectWitness,
        origin_file: &ObjectWitness,
    ) -> Result<VerifiedBirth, Unconfirmed> {
        let origin: Origin = decode(origin_bytes)?;
        let _: (Chain, Chain) = pair(chain)?;
        let (_, settled): (Terminal, Terminal) = pair(terminal)?;
        let expected_origin = settled.origin_file.as_ref().ok_or(Unconfirmed)?;
        if expected_origin != origin_file {
            return Err(Unconfirmed);
        }
        let reserved = Self::reserve(originals, origin.operation_id)?;
        if reserved.origin != origin {
            return Err(Unconfirmed);
        }
        let (next, commit) = reserved.settlement(workspace, expected_origin)?;
        if [reserved.chain, next].concat() != chain
            || [reserved.terminal, commit].concat() != terminal
        {
            return Err(Unconfirmed);
        }
        Ok(VerifiedBirth {
            operation_id: origin.operation_id,
            birth_digest: origin.birth_digest,
            chain_digest: digest(chain),
            terminal_digest: digest(terminal),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn witness(inode: u64) -> ObjectWitness {
        ObjectWitness {
            device: 1,
            inode,
            handle_type: 1,
            handle: vec![inode as u8],
        }
    }

    #[test]
    fn canonical_frames_and_terminal_commitments_reject_conflicting_values() {
        // Serialization-only fixture with explicit synthetic witnesses. It is not
        // evidence of physical custody; that is the separate native control.
        let config = witness(1);
        let control = witness(2);
        let data = witness(3);
        let chain_file = witness(4);
        let terminal_file = witness(5);
        let workspace = witness(6);
        let origin_file = witness(7);
        let originals = Originals {
            account_uid: 1000,
            config: &config,
            control: &control,
            data: &data,
            path: "/synthetic/data/com.ejupilabs.kareero",
            chain: &chain_file,
            terminal: &terminal_file,
        };
        let reserved = Publication::reserve(&originals, Uuid::new_v4()).unwrap();
        let origin = reserved.origin.bytes().unwrap();
        let (chain_next, terminal_next) = reserved.settlement(&workspace, &origin_file).unwrap();
        let chain = [reserved.chain.clone(), chain_next].concat();
        let terminal = [reserved.terminal.clone(), terminal_next].concat();
        let verify = |o: &[u8], c: &[u8], t: &[u8]| {
            Publication::verify(&originals, o, c, t, &workspace, &origin_file)
        };
        assert!(verify(&origin, &chain, &terminal).is_ok());
        assert!(verify(&origin, &reserved.chain, &terminal).is_err());
        assert!(verify(&origin, &chain, &reserved.terminal).is_err());
        assert!(verify(&origin, &chain, &vec![0; MAX_LOG + 1]).is_err());
        let mut malformed = chain.clone();
        malformed[8] = b'\r';
        assert!(verify(&origin, &malformed, &terminal).is_err());
        let mut trailing = terminal.clone();
        trailing.push(0);
        assert!(verify(&origin, &chain, &trailing).is_err());
        let raw = String::from_utf8(origin.clone()).unwrap();
        for variant in [
            raw.replacen("\"version\":1", "\"version\":2", 1),
            raw.replacen("\"version\":1", "\"version\":1,\"version\":1", 1),
            raw.replacen("\"version\":1", "\"version\":1,\"extra\":true", 1),
            raw.replacen("\"version\":1", "\"version\": 1", 1),
        ] {
            assert!(verify(variant.as_bytes(), &chain, &terminal).is_err());
        }
        let (mut first_terminal, mut final_terminal): (Terminal, Terminal) =
            pair(&terminal).unwrap();
        assert!(first_terminal.origin_file.is_none());
        assert_eq!(final_terminal.origin_file, Some(origin_file.clone()));
        first_terminal.origin_file = Some(origin_file.clone());
        let changed_first = frame(&first_terminal).unwrap();
        let mut changed_final = final_terminal.clone();
        changed_final.previous_digest = digest(&changed_first);
        assert!(
            verify(
                &origin,
                &chain,
                &[changed_first, frame(&changed_final).unwrap()].concat()
            )
            .is_err()
        );
        let payload = String::from_utf8(canonical(&final_terminal).unwrap()).unwrap();
        let offset = payload.rfind(",\"originFile\":").unwrap();
        let missing = format!("{}}}", &payload[..offset]);
        let missing_frame = format!("{:08x}\n{}\n", missing.len(), missing).into_bytes();
        assert!(
            verify(
                &origin,
                &chain,
                &[reserved.terminal.clone(), missing_frame].concat()
            )
            .is_err()
        );
        final_terminal.origin_file = None;
        let replacement = [reserved.terminal.clone(), frame(&final_terminal).unwrap()].concat();
        assert!(verify(&origin, &chain, &replacement).is_err());
        final_terminal.origin_file = Some(witness(8));
        let replacement = [reserved.terminal, frame(&final_terminal).unwrap()].concat();
        assert!(verify(&origin, &chain, &replacement).is_err());
        assert!(
            Publication::verify(
                &originals,
                &origin,
                &chain,
                &terminal,
                &workspace,
                &witness(8)
            )
            .is_err()
        );
    }
}
