//! Independent, bounded witness of every closed writing-store effect. It lives
//! under the original account control, outside the two SQLite objects.
use super::*;
use std::collections::BTreeMap;

const FRAME_VERSION: u8 = 1;
pub(super) const FRAME_BYTES: usize = 2 + 32 * 4 + 16;
const EMPTY_DIGEST: [u8; 32] = [0; 32];

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Phase {
    Genesis = 0,
    IntentStarted = 1,
    IntentClosed = 2,
    SuccessorStarted = 3,
    Settled = 4,
    Conflict = 5,
}

impl Phase {
    fn decode(value: u8) -> Result<Self, Unconfirmed> {
        match value {
            0 => Ok(Self::Genesis),
            1 => Ok(Self::IntentStarted),
            2 => Ok(Self::IntentClosed),
            3 => Ok(Self::SuccessorStarted),
            4 => Ok(Self::Settled),
            5 => Ok(Self::Conflict),
            _ => Err(Unconfirmed),
        }
    }

    fn closed(self) -> bool {
        matches!(
            self,
            Self::Genesis | Self::IntentClosed | Self::Settled | Self::Conflict
        )
    }
}

/// The last complete entry of a history and the length of the complete entries.
/// A save that stopped can leave a start entry last, or part of a next entry.
#[derive(Clone, Copy)]
pub(super) struct LastEntry {
    pub(super) phase: Phase,
    pub(super) ledger: [u8; 32],
    pub(super) operation: Uuid,
    pub(super) intent: [u8; 32],
    pub(super) complete: usize,
}

/// Read the complete entries. Trailing bytes are accepted only as the beginning
/// of an entry that could follow them, as far as its fixed fields reach.
fn last_entry(bytes: &[u8], scope: &[u8; 32]) -> Result<LastEntry, Unconfirmed> {
    let complete = bytes.len() - bytes.len() % FRAME_BYTES;
    let (entries, part) = bytes.split_at(complete);
    let last = Chain::read(entries, scope)?.last;
    if !part.is_empty() {
        let mut fixed = vec![FRAME_VERSION];
        fixed.extend(scope);
        fixed.extend(digest(&last.encode()));
        // The phase is the second byte and varies between possible entries.
        let version = part[..1] == fixed[..1];
        let phase = part
            .get(1)
            .is_none_or(|value| Phase::decode(*value).is_ok());
        let rest = part.get(2..).unwrap_or_default();
        let shared = rest.len().min(fixed.len() - 1);
        if !version || !phase || rest[..shared] != fixed[1..1 + shared] {
            return Err(Unconfirmed);
        }
    }
    Ok(LastEntry {
        phase: last.phase,
        ledger: last.ledger,
        operation: last.operation,
        intent: last.intent,
        complete,
    })
}

// Fixed-width canonical frames have a predictable capacity cost before either
// database transaction is admitted. No applicant wording is stored here.
#[derive(Clone, Copy)]
struct Frame {
    phase: Phase,
    scope: [u8; 32],
    previous: [u8; 32],
    ledger: [u8; 32],
    operation: Uuid,
    intent: [u8; 32],
}

impl Frame {
    fn encode(self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(FRAME_BYTES);
        bytes.extend([FRAME_VERSION, self.phase as u8]);
        bytes.extend(self.scope);
        bytes.extend(self.previous);
        bytes.extend(self.ledger);
        bytes.extend(self.operation.as_bytes());
        bytes.extend(self.intent);
        bytes
    }

    fn decode(bytes: &[u8]) -> Result<Self, Unconfirmed> {
        if bytes.len() != FRAME_BYTES || bytes[0] != FRAME_VERSION {
            return Err(Unconfirmed);
        }
        Ok(Self {
            phase: Phase::decode(bytes[1])?,
            scope: bytes[2..34].try_into().map_err(|_| Unconfirmed)?,
            previous: bytes[34..66].try_into().map_err(|_| Unconfirmed)?,
            ledger: bytes[66..98].try_into().map_err(|_| Unconfirmed)?,
            operation: Uuid::from_slice(&bytes[98..114]).map_err(|_| Unconfirmed)?,
            intent: bytes[114..146].try_into().map_err(|_| Unconfirmed)?,
        })
    }
}

struct Chain {
    last: Frame,
    operations: BTreeMap<Uuid, ([u8; 32], Phase)>,
}

impl Chain {
    fn genesis(frame: Frame, scope: &[u8; 32]) -> Result<Self, Unconfirmed> {
        if frame.phase != Phase::Genesis
            || &frame.scope != scope
            || frame.previous != EMPTY_DIGEST
            || !frame.operation.is_nil()
            || frame.intent != EMPTY_DIGEST
        {
            return Err(Unconfirmed);
        }
        Ok(Self {
            last: frame,
            operations: BTreeMap::new(),
        })
    }

    fn advance(&mut self, frame: Frame) -> Result<(), Unconfirmed> {
        let prior = self.last;
        let same_change = frame.operation == prior.operation && frame.intent == prior.intent;
        let same_ledger = frame.ledger == prior.ledger;
        if frame.scope != prior.scope
            || frame.previous != digest(&prior.encode())
            || frame.operation.is_nil()
            || !match (prior.phase, frame.phase) {
                (Phase::Genesis | Phase::Settled | Phase::Conflict, Phase::IntentStarted) => {
                    same_ledger && !self.operations.contains_key(&frame.operation)
                }
                (Phase::IntentStarted, Phase::IntentClosed) => same_change && !same_ledger,
                (Phase::IntentClosed, Phase::SuccessorStarted) => same_change && same_ledger,
                (Phase::SuccessorStarted, Phase::Settled | Phase::Conflict) => {
                    same_change && !same_ledger
                }
                _ => false,
            }
        {
            return Err(Unconfirmed);
        }
        self.operations
            .insert(frame.operation, (frame.intent, frame.phase));
        self.last = frame;
        Ok(())
    }

    fn read(bytes: &[u8], scope: &[u8; 32]) -> Result<Self, Unconfirmed> {
        let mut frames = bytes.chunks_exact(FRAME_BYTES);
        if !frames.remainder().is_empty() {
            return Err(Unconfirmed);
        }
        let first = Frame::decode(frames.next().ok_or(Unconfirmed)?)?;
        let mut chain = Self::genesis(first, scope)?;
        for bytes in frames {
            chain.advance(Frame::decode(bytes)?)?;
        }
        Ok(chain)
    }

    fn qualify(
        &self,
        ledger: &Ledger,
        scope: &[u8; 32],
    ) -> Result<WritingStoreSnapshot, Unconfirmed> {
        if !self.last.phase.closed()
            || self.last.ledger != ledger.fingerprint(scope).map_err(|_| Unconfirmed)?
            || self.operations.len() != ledger.operation_count()
        {
            return Err(Unconfirmed);
        }
        for (operation, (intent, phase)) in &self.operations {
            let (exact_intent, outcome) = ledger
                .operation_proof(*operation, scope)
                .map_err(|_| Unconfirmed)?;
            if exact_intent != *intent
                || !matches!(
                    (*phase, outcome),
                    (Phase::IntentClosed, OperationOutcome::Pending)
                        | (Phase::Settled, OperationOutcome::Settled(_))
                        | (Phase::Conflict, OperationOutcome::Conflict(_))
                )
            {
                return Err(Unconfirmed);
            }
        }
        let (pending, recent) = match self.last.phase {
            Phase::Genesis => (None, None),
            Phase::IntentClosed => (Some(self.last.operation), None),
            Phase::Settled | Phase::Conflict => (None, Some(self.last.operation)),
            _ => return Err(Unconfirmed),
        };
        ledger.snapshot(pending, recent).map_err(|_| Unconfirmed)
    }
}

pub(super) struct HistoryWitness {
    pub(super) file: File,
    pub(super) contents: OriginalContinuity,
    bytes: Vec<u8>,
    chain: Option<Chain>,
}

impl HistoryWitness {
    pub(super) fn open(file: File, scope: &[u8; 32]) -> Result<Self, Unconfirmed> {
        let contents = OriginalContinuity::new()?;
        contents.observe_database(&file)?;
        let bytes = read_bytes(&file)?;
        let chain = Chain::read(&bytes, scope)?;
        let witness = Self {
            file,
            contents,
            bytes,
            chain: Some(chain),
        };
        witness.current().then_some(witness).ok_or(Unconfirmed)
    }

    pub(super) fn fresh(file: File) -> Result<Self, Unconfirmed> {
        let contents = OriginalContinuity::new()?;
        contents.observe_database(&file)?;
        let witness = Self {
            file,
            contents,
            bytes: Vec::new(),
            chain: None,
        };
        witness.current().then_some(witness).ok_or(Unconfirmed)
    }

    /// Hold whatever an unfinished creation left, without accepting its frames.
    pub(super) fn held(file: File) -> Result<Self, Unconfirmed> {
        let contents = OriginalContinuity::new()?;
        contents.observe_database(&file)?;
        let bytes = read_bytes(&file)?;
        let witness = Self {
            file,
            contents,
            bytes,
            chain: None,
        };
        witness.current().then_some(witness).ok_or(Unconfirmed)
    }

    pub(super) fn last_entry(&self, scope: &[u8; 32]) -> Result<LastEntry, Unconfirmed> {
        last_entry(&self.bytes, scope)
    }

    pub(super) fn length(&self) -> usize {
        self.bytes.len()
    }

    /// Remove an unfinished end: part of an entry, or a start entry whose
    /// database change never happened. The caller has established which.
    pub(super) fn cut(
        &mut self,
        parent: &File,
        length: usize,
        scope: &[u8; 32],
    ) -> Result<(), Unconfirmed> {
        if length >= self.bytes.len() || !self.current() || read_bytes(&self.file)? != self.bytes {
            return Err(Unconfirmed);
        }
        let chain = Chain::read(&self.bytes[..length], scope)?;
        let identity = ObjectWitness::original(&self.file, false)?;
        let writable = OpenOptions::new()
            .write(true)
            .open(descriptor_path(&self.file))?;
        if !matches(&writable, false, &identity) || !self.current() {
            return Err(Unconfirmed);
        }
        writable.set_len(length as u64)?;
        let contents = OriginalContinuity::new()?;
        contents.observe_database(&self.file)?;
        writable.sync_all()?;
        parent.sync_all()?;
        drop(writable);
        let expected = self.bytes[..length].to_vec();
        if read_bytes(&self.file)? != expected || !contents.current() {
            return Err(Unconfirmed);
        }
        self.bytes = expected;
        self.contents = contents;
        self.chain = Some(chain);
        Ok(())
    }

    pub(super) fn current(&self) -> bool {
        self.contents.current()
            && self
                .file
                .metadata()
                .is_ok_and(|meta| meta.len() == self.bytes.len() as u64)
            && self.contents.current()
    }

    pub(super) fn qualify(
        &self,
        ledger: &Ledger,
        scope: &[u8; 32],
    ) -> Result<WritingStoreSnapshot, Unconfirmed> {
        if !self.current() {
            return Err(Unconfirmed);
        }
        let snapshot = self
            .chain
            .as_ref()
            .ok_or(Unconfirmed)?
            .qualify(ledger, scope)?;
        self.current().then_some(snapshot).ok_or(Unconfirmed)
    }

    pub(super) fn room_for_change(&self) -> bool {
        self.current()
            && self
                .bytes
                .len()
                .checked_add(4 * FRAME_BYTES)
                .is_some_and(|size| size as u64 <= MAX_PAIR_BYTES)
    }

    pub(super) fn establish_genesis(
        &mut self,
        parent: &File,
        scope: &[u8; 32],
        ledger: &Ledger,
    ) -> Result<(), Unconfirmed> {
        if self.chain.is_some() || !self.bytes.is_empty() || ledger.operation_count() != 0 {
            return Err(Unconfirmed);
        }
        let frame = Frame {
            phase: Phase::Genesis,
            scope: *scope,
            previous: EMPTY_DIGEST,
            ledger: ledger.fingerprint(scope).map_err(|_| Unconfirmed)?,
            operation: Uuid::nil(),
            intent: EMPTY_DIGEST,
        };
        let chain = Chain::genesis(frame, scope)?;
        self.append(parent, frame)?;
        self.chain = Some(chain);
        self.qualify(ledger, scope)?;
        Ok(())
    }

    pub(super) fn record(
        &mut self,
        parent: &File,
        phase: Phase,
        state: Option<[u8; 32]>,
        intent: &DirectionIntent,
    ) -> Result<(), Unconfirmed> {
        let chain = self.chain.as_mut().ok_or(Unconfirmed)?;
        let prior = chain.last;
        let frame = Frame {
            phase,
            scope: prior.scope,
            previous: digest(&prior.encode()),
            ledger: state.unwrap_or(prior.ledger),
            operation: intent.operation,
            intent: intent.digest(&prior.scope).map_err(|_| Unconfirmed)?,
        };
        chain.advance(frame)?;
        self.append(parent, frame)
    }

    fn append(&mut self, parent: &File, frame: Frame) -> Result<(), Unconfirmed> {
        let line = frame.encode();
        let end = self.bytes.len();
        if end
            .checked_add(line.len())
            .is_none_or(|size| size as u64 > MAX_PAIR_BYTES)
            || !self.current()
            || read_bytes(&self.file)? != self.bytes
        {
            return Err(Unconfirmed);
        }
        let identity = ObjectWitness::original(&self.file, false)?;
        let writable = OpenOptions::new()
            .write(true)
            .open(descriptor_path(&self.file))?;
        if !matches(&writable, false, &identity) || !self.current() {
            return Err(Unconfirmed);
        }
        writable.write_all_at(&line, end as u64)?;
        // Refresh only the expressly permitted content interval. Independent
        // namespace and original-object watches remain live throughout.
        let contents = OriginalContinuity::new()?;
        contents.observe_database(&self.file)?;
        let mut expected = self.bytes.clone();
        expected.extend(line);
        if read_bytes(&self.file)? != expected || !contents.current() {
            return Err(Unconfirmed);
        }
        writable.sync_all()?;
        parent.sync_all()?;
        drop(writable);
        if read_bytes(&self.file)? != expected || !contents.current() {
            return Err(Unconfirmed);
        }
        self.bytes = expected;
        self.contents = contents;
        Ok(())
    }
}

fn read_bytes(file: &File) -> Result<Vec<u8>, Unconfirmed> {
    let size = file.metadata()?.len();
    if size > MAX_PAIR_BYTES {
        return Err(Unconfirmed);
    }
    let mut bytes = vec![0; usize::try_from(size).map_err(|_| Unconfirmed)?];
    file.read_exact_at(&mut bytes, 0)?;
    if file.metadata()?.len() != size {
        return Err(Unconfirmed);
    }
    Ok(bytes)
}

/// Whether these bytes are at most the first entry of this store's history, so
/// that no change was ever started. A cut-short entry is compared as far as its
/// fixed fields reach.
pub(super) fn holds_at_most_genesis(bytes: &[u8], scope: &[u8; 32]) -> bool {
    if bytes.len() >= FRAME_BYTES {
        return bytes.len() == FRAME_BYTES && Chain::read(bytes, scope).is_ok();
    }
    let mut start = vec![FRAME_VERSION, Phase::Genesis as u8];
    start.extend(scope);
    start.extend(EMPTY_DIGEST);
    let shared = bytes.len().min(start.len());
    bytes[..shared] == start[..shared]
}
