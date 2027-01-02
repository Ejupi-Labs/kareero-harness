//! Existing-only classification of the independently recorded company lifecycle.
//! This parser never creates an extension, grants write authority or accepts
//! the extension's claims as proof of the original applicant.
use super::{
    MAX_CONTROL_BYTES, ObjectWitness, Record, Unconfirmed, anchor::settlement::OriginalEnrollment,
    read_frame,
};
use crate::recorded_object::RecordedObject;
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::io::Read;
use uuid::Uuid;

mod write;
pub(super) use write::{CompanyAppend, RegistryTransition};

const DISCRIMINATOR: &[u8] = b"kareero-company-lifecycle-v1\n";
const MAX_EXTENSION: usize = 65_536;
const MAX_PAYLOAD: usize = 8192;
const CHAIN_FRAME: &[u8] = b"kareero-company-lifecycle-frame-v1\0";
const CHAIN_SEED: &[u8] = b"kareero-company-lifecycle-chain-v1\0";
const STORE_SCOPE: &[u8] = b"kareero-followed-companies-store-v1\0";
const SET_UP_AGAIN_INTENT: &[u8] = b"kareero-company-set-up-again-v1\0";
// An entry which abandons an attempt and the five which a follow adds after it,
// each at 4,096 bytes and its header.
const ROOM_FOR_ANOTHER_ATTEMPT: usize = 6 * (4096 + 36);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Hex<const N: usize>(pub(super) [u8; N]);

impl<const N: usize> Serialize for Hex<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use std::fmt::Write as _;
        let mut encoded = String::with_capacity(N * 2);
        for byte in self.0 {
            write!(encoded, "{byte:02x}").map_err(serde::ser::Error::custom)?;
        }
        serializer.serialize_str(&encoded)
    }
}

impl<'de, const N: usize> Deserialize<'de> for Hex<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let encoded = String::deserialize(deserializer)?;
        if encoded.len() != N * 2
            || !encoded
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(serde::de::Error::custom(
                "invalid lowercase hexadecimal field",
            ));
        }
        let mut decoded = [0; N];
        for (pair, byte) in encoded.as_bytes().chunks_exact(2).zip(&mut decoded) {
            let digit = |b: u8| {
                if b.is_ascii_digit() {
                    b - b'0'
                } else {
                    b - b'a' + 10
                }
            };
            *byte = digit(pair[0]) * 16 + digit(pair[1]);
        }
        if N == 16 && decoded.iter().all(|byte| *byte == 0) {
            return Err(serde::de::Error::custom("zero identifier"));
        }
        Ok(Self(decoded))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Event {
    MigrationStarted,
    MigrationSettled,
    ProvisioningStarted,
    DirectoryCreated,
    MainCreated,
    JournalCreated,
    Ready,
    /// Version 2: abandons the attempt before it and begins the next.
    SetUpAgain,
}

impl Event {
    /// The position of this entry within one attempt.
    fn stage(self) -> u8 {
        match self {
            Self::MigrationStarted => 1,
            Self::MigrationSettled | Self::SetUpAgain => 2,
            Self::ProvisioningStarted => 3,
            Self::DirectoryCreated => 4,
            Self::MainCreated => 5,
            Self::JournalCreated => 6,
            Self::Ready => 7,
        }
    }

    fn may_follow(self, prior: Self) -> bool {
        if self == Self::SetUpAgain {
            return (3..=6).contains(&prior.stage());
        }
        // `Ready` ends the log, and an attempt never starts a second time.
        self.stage() > 1 && self.stage() == prior.stage() + 1
    }

    fn begins_attempt(self) -> bool {
        matches!(self, Self::MigrationStarted | Self::SetUpAgain)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    version: u8,
    seq: u8,
    previous: Hex<32>,
    event: Event,
    applicant: Hex<16>,
    enrollment: Hex<16>,
    selection: Hex<16>,
    enrollment_operation: Hex<16>,
    original_control_digest: Hex<32>,
    settlement_digest: Hex<32>,
    registry_scope: Hex<32>,
    writing_child: Hex<16>,
    writing_root: ObjectWitness,
    namespace: Hex<16>,
    migration_operation: Hex<16>,
    migration_intent: Hex<32>,
    provisioning_operation: Option<Hex<16>>,
    provisioning_intent: Option<Hex<32>>,
    directory: Option<ObjectWitness>,
    main: Option<ObjectWitness>,
    journal: Option<ObjectWitness>,
    store_schema: Option<u8>,
    store_scope: Option<Hex<32>>,
}

impl Frame {
    fn shape_is_supported(&self) -> bool {
        let stage = self.event.stage();
        let version = if self.event == Event::SetUpAgain {
            2
        } else {
            1
        };
        let witness_valid = |w: &ObjectWitness| (1..=128).contains(&w.handle.len());
        self.version == version
            && self.provisioning_operation.is_some() == (stage >= 3)
            && self.provisioning_intent.is_some() == (stage >= 3)
            && self.directory.is_some() == (stage >= 4)
            && self.main.is_some() == (stage >= 5)
            && self.journal.is_some() == (stage >= 6)
            && self.store_schema == (stage >= 6).then_some(1)
            && self.store_scope.is_some() == (stage >= 6)
            && witness_valid(&self.writing_root)
            && [&self.directory, &self.main, &self.journal]
                .iter()
                .all(|value| value.as_ref().is_none_or(witness_valid))
            && self.objects_are_distinct()
    }

    // Frames written before and after a disk renumbering carry other device
    // numbers, which must not let one object pass as two.
    fn objects_are_distinct(&self) -> bool {
        let objects: Vec<_> = [&self.directory, &self.main, &self.journal]
            .into_iter()
            .flatten()
            .chain([&self.writing_root])
            .collect();
        objects.iter().enumerate().all(|(index, first)| {
            objects[index + 1..]
                .iter()
                .all(|second| !first.is_same_object(second))
        })
    }

    fn same_origin(&self, prior: &Self) -> bool {
        self.applicant == prior.applicant
            && self.enrollment == prior.enrollment
            && self.selection == prior.selection
            && self.enrollment_operation == prior.enrollment_operation
            && self.original_control_digest == prior.original_control_digest
            && self.settlement_digest == prior.settlement_digest
            && self.registry_scope == prior.registry_scope
            && self.writing_child == prior.writing_child
            && self.writing_root == prior.writing_root
    }

    /// The identifiers which this entry already uses.
    fn identifiers(&self) -> impl Iterator<Item = Hex<16>> {
        [self.namespace, self.migration_operation]
            .into_iter()
            .chain(self.provisioning_operation)
    }

    /// A new attempt keeps the origin, takes identifiers which no earlier
    /// entry used and binds them to the entry it follows.
    fn renews(&self, earlier: &[(Self, [u8; 32])]) -> bool {
        self.namespace != self.migration_operation
            && earlier
                .last()
                .is_some_and(|(prior, _)| self.same_origin(prior))
            && earlier.iter().all(|(entry, _)| {
                entry
                    .identifiers()
                    .all(|used| used != self.namespace && used != self.migration_operation)
            })
            && self.migration_intent
                == set_up_intent(self.previous, self.namespace, self.migration_operation)
    }

    fn continues(&self, prior: &Self) -> bool {
        self.same_origin(prior)
            && self.namespace == prior.namespace
            && self.migration_operation == prior.migration_operation
            && self.migration_intent == prior.migration_intent
            && prior
                .provisioning_operation
                .is_none_or(|id| self.provisioning_operation == Some(id))
            && prior
                .provisioning_intent
                .is_none_or(|hash| self.provisioning_intent == Some(hash))
            && prior
                .directory
                .as_ref()
                .is_none_or(|w| self.directory.as_ref() == Some(w))
            && prior
                .main
                .as_ref()
                .is_none_or(|w| self.main.as_ref() == Some(w))
            && prior
                .journal
                .as_ref()
                .is_none_or(|w| self.journal.as_ref() == Some(w))
            && prior
                .store_schema
                .is_none_or(|version| self.store_schema == Some(version))
            && prior
                .store_scope
                .is_none_or(|scope| self.store_scope == Some(scope))
    }
}

fn set_up_intent(previous: Hex<32>, namespace: Hex<16>, operation: Hex<16>) -> Hex<32> {
    let mut digest = Sha256::new();
    digest.update(SET_UP_AGAIN_INTENT);
    digest.update(previous.0);
    digest.update(namespace.0);
    digest.update(operation.0);
    Hex(digest.finalize().into())
}

/// A canonical internal chain remains only a format candidate until its first
/// seed is verified against the independently held original enrollment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Lifecycle {
    frames: Vec<(Frame, [u8; 32])>,
}

impl Lifecycle {
    pub(super) fn matches_original_seed(
        &self,
        prefix_digest: [u8; 32],
        settlement_digest: [u8; 32],
        original_registry_scope: [u8; 32],
    ) -> bool {
        let seed = Self::seed(prefix_digest, settlement_digest, original_registry_scope);
        self.frames
            .first()
            .is_some_and(|(first, _)| first.previous == seed)
    }

    fn seed(prefix: [u8; 32], settlement: [u8; 32], registry: [u8; 32]) -> Hex<32> {
        let mut digest = Sha256::new();
        digest.update(CHAIN_SEED);
        digest.update(prefix);
        digest.update(settlement);
        digest.update(registry);
        Hex(digest.finalize().into())
    }

    /// Whether the last entry belongs to the applicant which holds the log.
    pub(super) fn names_original(
        &self,
        original: &OriginalEnrollment,
        original_control_digest: [u8; 32],
        settlement_digest: [u8; 32],
        registry_scope: [u8; 32],
        prefix_digest: [u8; 32],
    ) -> bool {
        self.matches_original_seed(prefix_digest, settlement_digest, registry_scope)
            && self.frames.last().is_some_and(|(last, _)| {
                last.original_control_digest.0 == original_control_digest
                    && last.settlement_digest.0 == settlement_digest
                    && last.registry_scope.0 == registry_scope
                    && last.applicant.0 == *original.receipt.applicant_id.as_bytes()
                    && last.enrollment.0 == *original.receipt.enrollment_generation.as_bytes()
                    && last.selection.0 == *original.receipt.selection_generation.as_bytes()
                    && last.enrollment_operation.0 == *original.receipt.operation_id.as_bytes()
                    && last.writing_child.0 == *original.writing_child.as_bytes()
                    && last.writing_root == original.writing_original
            })
    }

    /// The index of the entry which began the latest attempt.
    fn latest_attempt(&self) -> usize {
        self.frames
            .iter()
            .rposition(|(frame, _)| frame.event.begins_attempt())
            .unwrap_or(0)
    }

    fn entry_of(&self, range: std::ops::Range<usize>, event: Event) -> Option<&(Frame, [u8; 32])> {
        self.frames[range]
            .iter()
            .find(|(frame, _)| frame.event == event)
    }

    /// How far the latest attempt got: 1 for its migration to 7 for ready.
    pub(super) fn stage(&self) -> u8 {
        self.frames
            .last()
            .map_or(0, |(frame, _)| frame.event.stage())
    }

    /// Whether the latest attempt began with set up again.
    pub(super) fn set_up_last(&self) -> bool {
        self.frames
            .last()
            .is_some_and(|(frame, _)| frame.event == Event::SetUpAgain)
    }

    /// The company folders which this log names, the latest one last.
    pub(super) fn namespaces(&self) -> Vec<Uuid> {
        self.frames
            .iter()
            .filter(|(frame, _)| frame.event.begins_attempt())
            .map(|(frame, _)| Uuid::from_bytes(frame.namespace.0))
            .collect()
    }

    /// The recorded folder, database and journal of the latest attempt.
    pub(super) fn recorded_objects(&self) -> [Option<&ObjectWitness>; 3] {
        self.frames.last().map_or([None; 3], |(frame, _)| {
            [
                frame.directory.as_ref(),
                frame.main.as_ref(),
                frame.journal.as_ref(),
            ]
        })
    }

    pub(super) fn has_room_for_another_attempt(&self) -> bool {
        let used = self
            .frames
            .iter()
            .try_fold(DISCRIMINATOR.len(), |used, (frame, _)| {
                serde_json::to_vec(frame)
                    .ok()
                    .map(|payload| used + 36 + payload.len())
            });
        used.is_some_and(|used| MAX_EXTENSION.saturating_sub(used) >= ROOM_FOR_ANOTHER_ATTEMPT)
    }

    /// Which entry of this log the registry row repeats.
    pub(super) fn registry_row(
        &self,
        rows: &PreparedRows<'_>,
        extended: bool,
    ) -> Result<CompanyRow, PrivateStoreUnavailable> {
        if !extended {
            return Ok(CompanyRow::Missing);
        }
        let latest = self.latest_attempt();
        let end = self.frames.len();
        let (start, start_head) = &self.frames[latest];
        if start.matches_row(rows, "never_used", start_head)? {
            return Ok(CompanyRow::NeverUsed);
        }
        if let Some((frame, head)) = self.entry_of(latest..end, Event::ProvisioningStarted)
            && frame.matches_row(rows, "provisioning", head)?
        {
            return Ok(CompanyRow::Provisioning);
        }
        if let Some((frame, head)) = self.entry_of(latest..end, Event::JournalCreated)
            && frame.matches_row(rows, "ready", head)?
        {
            return Ok(CompanyRow::Ready);
        }
        if self.abandoned_row(rows)? {
            return Ok(CompanyRow::Abandoned);
        }
        Ok(CompanyRow::Other)
    }

    /// Whether the row still belongs to the attempt which the latest
    /// set up again abandoned.
    fn abandoned_row(&self, rows: &PreparedRows<'_>) -> Result<bool, PrivateStoreUnavailable> {
        let latest = self.latest_attempt();
        if latest == 0 {
            return Ok(false);
        }
        let earlier = self.frames[..latest]
            .iter()
            .rposition(|(frame, _)| frame.event.begins_attempt())
            .unwrap_or(0);
        let (start, head) = &self.frames[earlier];
        if start.matches_row(rows, "never_used", head)? {
            return Ok(true);
        }
        match self.entry_of(earlier..latest, Event::ProvisioningStarted) {
            Some((frame, head)) => frame.matches_row(rows, "provisioning", head),
            None => Ok(false),
        }
    }

    fn parse(extension: &[u8]) -> Result<Option<Self>, Unconfirmed> {
        if extension.is_empty() {
            return Ok(None);
        }
        if extension.len() > MAX_EXTENSION {
            return Err(Unconfirmed);
        }
        let mut tail = extension.strip_prefix(DISCRIMINATOR).ok_or(Unconfirmed)?;
        let mut frames: Vec<(Frame, [u8; 32])> = Vec::new();
        while !tail.is_empty() {
            let (payload, rest) = read_frame(tail)?;
            if payload.is_empty() || payload.len() > MAX_PAYLOAD {
                return Err(Unconfirmed);
            }
            let frame: Frame = serde_json::from_slice(payload).map_err(|_| Unconfirmed)?;
            if serde_json::to_vec(&frame).map_err(|_| Unconfirmed)? != payload
                || !frame.shape_is_supported()
                || usize::from(frame.seq) != frames.len() + 1
                || match frames.last() {
                    None => frame.event != Event::MigrationStarted,
                    Some((prior, head)) => {
                        frame.previous.0 != *head
                            || !frame.event.may_follow(prior.event)
                            || !if frame.event == Event::SetUpAgain {
                                frame.renews(&frames)
                            } else {
                                frame.continues(prior)
                            }
                    }
                }
            {
                return Err(Unconfirmed);
            }
            let mut digest = Sha256::new();
            digest.update(CHAIN_FRAME);
            digest.update(frame.previous.0);
            digest.update(&tail[..tail.len() - rest.len()]);
            frames.push((frame, digest.finalize().into()));
            tail = rest;
        }
        let lifecycle = Self { frames };
        if lifecycle.frames.is_empty() {
            return Err(Unconfirmed);
        }
        Ok(Some(lifecycle))
    }
}

/// The original eight frames are retained separately from an optional known
/// extension. The original prefix and complete bytes have distinct digests.
pub(super) struct ExistingPreparation {
    pub(super) records: Vec<Record>,
    pub(super) prefix_digest: [u8; 32],
    pub(super) complete_digest: [u8; 32],
    // Retain only the bounded input from the verified read. A writer
    // replaces the preparation after its independent durable reread.
    pub(super) complete_bytes: Vec<u8>,
    pub(super) lifecycle: Option<Lifecycle>,
}

pub(super) fn read_existing_preparation(
    mut input: impl Read,
) -> Result<ExistingPreparation, Unconfirmed> {
    let bound = MAX_CONTROL_BYTES + MAX_EXTENSION as u64;
    let mut bytes = Vec::new();
    input.by_ref().take(bound + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > bound {
        return Err(Unconfirmed);
    }
    let mut tail = bytes.as_slice();
    let mut records = Vec::with_capacity(8);
    for _ in 0..8 {
        let (payload, rest) = read_frame(tail)?;
        records.push(serde_json::from_slice(payload).map_err(|_| Unconfirmed)?);
        tail = rest;
    }
    let prefix = &bytes[..bytes.len() - tail.len()];
    if prefix.len() as u64 > MAX_CONTROL_BYTES {
        return Err(Unconfirmed);
    }
    let lifecycle = Lifecycle::parse(tail)?;
    Ok(ExistingPreparation {
        records,
        prefix_digest: Sha256::digest(prefix).into(),
        complete_digest: Sha256::digest(&bytes).into(),
        complete_bytes: bytes,
        lifecycle,
    })
}

/// The length of the log before an entry which was only partly written, as a
/// stop or a full disk leaves it. `None` when every entry is whole, or when
/// what precedes the partial one is not a log this application wrote.
pub(super) fn length_of_whole_entries(bytes: &[u8]) -> Option<usize> {
    fn partial(tail: &[u8]) -> bool {
        tail.get(..36).is_none_or(|header| {
            let length = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
            tail.len() - 36 < length as usize
        })
    }
    let mut tail = bytes;
    for _ in 0..8 {
        tail = read_frame(tail).ok()?.1;
    }
    let prefix = bytes.len() - tail.len();
    let mut length = prefix;
    let cut = match tail.strip_prefix(DISCRIMINATOR) {
        None => (!tail.is_empty() && DISCRIMINATOR.starts_with(tail)).then_some(prefix),
        Some(mut entries) => loop {
            if entries.is_empty() {
                // A discriminator without an entry is not a readable log.
                break (length == prefix).then_some(prefix);
            }
            if partial(entries) {
                break Some(length);
            }
            entries = read_frame(entries).ok()?.1;
            length = bytes.len() - entries.len();
        },
    }?;
    read_existing_preparation(&bytes[..cut]).ok()?;
    Some(cut)
}

/// Independent input facts come from the physical original enrollment owner,
/// not from the extension or the new company's own database.
pub(super) struct CompanyContext<'a> {
    pub(super) lifecycle: Option<&'a Lifecycle>,
    pub(super) prefix_digest: [u8; 32],
    pub(super) original_control_digest: [u8; 32],
    pub(super) settlement_digest: [u8; 32],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CompanyRow {
    /// The company table does not exist.
    Missing,
    NeverUsed,
    Provisioning,
    Ready,
    /// Still the row of an attempt which was abandoned.
    Abandoned,
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ShelfAttestation {
    Unavailable,
    Unextended,
    NeverUsed {
        namespace: Uuid,
        migration_operation: Uuid,
        migration_intent: [u8; 32],
        /// The attempts which set up abandoned. Their folders may stay.
        abandoned: Vec<Uuid>,
    },
    Ready(Box<ReadyShelf>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ReadyShelf {
    pub(super) namespace: Uuid,
    pub(super) applicant: Uuid,
    pub(super) enrollment: Uuid,
    pub(super) directory: ObjectWitness,
    pub(super) main: ObjectWitness,
    pub(super) journal: ObjectWitness,
    pub(super) scope: [u8; 32],
    original: FirstProvisioning,
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct FirstProvisioning {
    pub(crate) owner: super::company_consent::OwnerBinding,
    pub(crate) namespace: Uuid,
    pub(crate) migration_operation: Uuid,
    pub(crate) migration_intent: [u8; 32],
    pub(crate) provisioning_operation: Uuid,
    pub(crate) provisioning_intent: [u8; 32],
}

impl std::fmt::Debug for FirstProvisioning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FirstProvisioning").finish_non_exhaustive()
    }
}

impl ReadyShelf {
    pub(crate) fn first_provisioning(&self) -> &FirstProvisioning {
        &self.original
    }
}

impl CompanyContext<'_> {
    pub(super) fn reconcile(
        &self,
        rows: &PreparedRows<'_>,
        extended: bool,
        original: &OriginalEnrollment,
        registry_scope: [u8; 32],
    ) -> ShelfAttestation {
        self.reconcile_exact(rows, extended, original, registry_scope)
            .unwrap_or(ShelfAttestation::Unavailable)
    }

    fn reconcile_exact(
        &self,
        rows: &PreparedRows<'_>,
        extended: bool,
        original: &OriginalEnrollment,
        registry_scope: [u8; 32],
    ) -> Result<ShelfAttestation, PrivateStoreUnavailable> {
        let lifecycle = match (extended, self.lifecycle) {
            (false, None) => return Ok(ShelfAttestation::Unextended),
            (true, Some(lifecycle)) => lifecycle,
            _ => return Ok(ShelfAttestation::Unavailable),
        };
        let (last, _) = lifecycle.frames.last().ok_or(PrivateStoreUnavailable)?;
        if !lifecycle.names_original(
            original,
            self.original_control_digest,
            self.settlement_digest,
            registry_scope,
            self.prefix_digest,
        ) {
            return Ok(ShelfAttestation::Unavailable);
        }
        match last.event {
            Event::MigrationSettled | Event::SetUpAgain => {
                if lifecycle.registry_row(rows, true)? != CompanyRow::NeverUsed {
                    return Ok(ShelfAttestation::Unavailable);
                }
                let mut abandoned = lifecycle.namespaces();
                abandoned.pop();
                Ok(ShelfAttestation::NeverUsed {
                    abandoned,
                    namespace: Uuid::from_bytes(last.namespace.0),
                    migration_operation: Uuid::from_bytes(last.migration_operation.0),
                    migration_intent: last.migration_intent.0,
                })
            }
            Event::Ready => {
                if lifecycle.registry_row(rows, true)? != CompanyRow::Ready {
                    return Ok(ShelfAttestation::Unavailable);
                }
                let ready = last.ready_pair()?;
                if last.store_scope != Some(Hex(ready.scope)) {
                    return Ok(ShelfAttestation::Unavailable);
                }
                Ok(ShelfAttestation::Ready(Box::new(ready)))
            }
            _ => Ok(ShelfAttestation::Unavailable),
        }
    }
}

impl Frame {
    fn ready_pair(&self) -> Result<ReadyShelf, PrivateStoreUnavailable> {
        let directory = self.directory.clone().ok_or(PrivateStoreUnavailable)?;
        let main = self.main.clone().ok_or(PrivateStoreUnavailable)?;
        let journal = self.journal.clone().ok_or(PrivateStoreUnavailable)?;
        let canonical = serde_json::to_vec(&(
            self.original_control_digest,
            self.settlement_digest,
            self.registry_scope,
            self.applicant,
            self.enrollment,
            self.writing_child,
            &self.writing_root,
            self.namespace,
            &directory,
            &main,
            &journal,
        ))
        .map_err(|_| PrivateStoreUnavailable)?;
        let mut scope = Sha256::new();
        scope.update(STORE_SCOPE);
        scope.update(canonical);
        Ok(ReadyShelf {
            namespace: Uuid::from_bytes(self.namespace.0),
            applicant: Uuid::from_bytes(self.applicant.0),
            enrollment: Uuid::from_bytes(self.enrollment.0),
            directory,
            main,
            journal,
            scope: scope.finalize().into(),
            // These inputs come from the independently settled control
            // chain. The company's SQLite files cannot choose them.
            original: FirstProvisioning {
                owner: super::company_consent::OwnerBinding {
                    applicant: Uuid::from_bytes(self.applicant.0),
                    enrollment: Uuid::from_bytes(self.enrollment.0),
                    selection: Uuid::from_bytes(self.selection.0),
                    enrollment_operation: Uuid::from_bytes(self.enrollment_operation.0),
                    original_control_digest: self.original_control_digest.0,
                    settlement_digest: self.settlement_digest.0,
                    registry_scope: self.registry_scope.0,
                    writing_child: Uuid::from_bytes(self.writing_child.0),
                },
                namespace: Uuid::from_bytes(self.namespace.0),
                migration_operation: Uuid::from_bytes(self.migration_operation.0),
                migration_intent: self.migration_intent.0,
                provisioning_operation: Uuid::from_bytes(
                    self.provisioning_operation
                        .ok_or(PrivateStoreUnavailable)?
                        .0,
                ),
                provisioning_intent: self.provisioning_intent.ok_or(PrivateStoreUnavailable)?.0,
            },
        })
    }

    fn matches_row(
        &self,
        rows: &PreparedRows<'_>,
        phase: &str,
        head: &[u8; 32],
    ) -> Result<bool, PrivateStoreUnavailable> {
        let count: u32 = rows.query_row(
            "SELECT count(*) FROM applicant_followed_companies",
            [],
            |row| row.get(0),
        )?;
        if count != 1 {
            return Ok(false);
        }
        let witness =
            |value: &ObjectWitness| serde_json::to_vec(value).map_err(|_| PrivateStoreUnavailable);
        let optional_witness =
            |value: &Option<ObjectWitness>| value.as_ref().map(witness).transpose();
        let writing = witness(&self.writing_root)?;
        let directory = optional_witness(&self.directory)?;
        let main = optional_witness(&self.main)?;
        let journal = optional_witness(&self.journal)?;
        Ok(rows.query_row(
            "SELECT EXISTS(SELECT 1 FROM applicant_followed_companies
             WHERE slot = 1 AND version = 1 AND phase = ?1 AND chain_head = ?2
               AND applicant = ?3 AND enrollment = ?4 AND selection = ?5 AND enrollment_operation = ?6
               AND original_control_digest = ?7 AND settlement_digest = ?8 AND registry_scope = ?9
               AND writing_child = ?10 AND writing_root = ?11 AND namespace = ?12
               AND migration_operation = ?13 AND migration_intent = ?14
               AND provisioning_operation IS ?15 AND provisioning_intent IS ?16
               AND directory IS ?17 AND main IS ?18 AND journal IS ?19 AND store_schema IS ?20 AND store_scope IS ?21)",
            rusqlite::params![
                phase, head.as_slice(), self.applicant.0.as_slice(), self.enrollment.0.as_slice(),
                self.selection.0.as_slice(), self.enrollment_operation.0.as_slice(),
                self.original_control_digest.0.as_slice(), self.settlement_digest.0.as_slice(),
                self.registry_scope.0.as_slice(), self.writing_child.0.as_slice(), writing,
                self.namespace.0.as_slice(), self.migration_operation.0.as_slice(), self.migration_intent.0.as_slice(),
                self.provisioning_operation.as_ref().map(|value| value.0.as_slice()),
                self.provisioning_intent.as_ref().map(|value| value.0.as_slice()),
                directory, main, journal, self.store_schema,
                self.store_scope.as_ref().map(|value| value.0.as_slice()),
            ],
            |row| row.get(0),
        )?)
    }
}
