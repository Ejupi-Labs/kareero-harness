//! Durable originals under the held account, independent of SQLite's two files.
use super::*;
use crate::employer_exclusion::native_decisions::{
    Account, DecisionScopeChoice, FrozenRequest, StoreAvailability,
    prepared::{LedgerHead, LedgerHistory, RequestFacts, inspect_original},
};
use private_sqlite::PreparedPairResult;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, os::unix::fs::FileExt};

const HEADER: &[u8] = b"kareero employer exclusion originals v1\n";
const HEADER_BYTES: usize = HEADER.len() + 16 * 4;
const ORDINARY_OPERATIONS: usize = 8_192;
const MAX_OPERATIONS: usize = ORDINARY_OPERATIONS * 2;
const MAX_REQUEST_BYTES: usize = 4_096;
const MAX_NAME_BYTES: usize = 256;
const MAX_DOMAIN_BYTES: usize = 253;
const PAGE_SIZE: usize = 32;
const DIGEST_BYTES: usize = 32;
const FRAME_PREFIX: usize = 1 + 4 + DIGEST_BYTES * 2 + 2 * 3;
const FRAME_BODY: usize = FRAME_PREFIX + MAX_REQUEST_BYTES + MAX_NAME_BYTES + MAX_DOMAIN_BYTES;
const FRAME_BYTES: usize = FRAME_BODY + DIGEST_BYTES;
// A fixed in-flight slot and one frame per committed operation, at most
// about 75 MiB. An interrupted or rolled-back request uses only the slot.
const HISTORY_START: usize = HEADER_BYTES + FRAME_BYTES;
const MAX_FILE_BYTES: usize = HISTORY_START + MAX_OPERATIONS * FRAME_BYTES;
const EMPTY_DIGEST: [u8; DIGEST_BYTES] = [0; DIGEST_BYTES];

#[derive(Clone, Copy)]
struct Binding {
    applicant: Uuid,
    enrollment: Uuid,
    workspace: Uuid,
    lineage: Uuid,
}

impl Binding {
    fn header(self) -> Vec<u8> {
        let mut bytes = HEADER.to_vec();
        for id in [
            self.applicant,
            self.enrollment,
            self.workspace,
            self.lineage,
        ] {
            bytes.extend(id.as_bytes());
        }
        bytes
    }

    fn of(account: Account) -> Self {
        Self {
            applicant: account.applicant,
            enrollment: account.enrollment,
            workspace: account.workspace,
            lineage: account.lineage,
        }
    }

    fn accepts(self, account: Account) -> bool {
        account.applicant == self.applicant
            && account.enrollment == self.enrollment
            && account.workspace == self.workspace
            && account.lineage == self.lineage
            && [account.selection, account.entry, account.goal]
                .iter()
                .all(|id| !id.is_nil())
    }
}

// Read only the fields needed to identify the exact retained request and
// enforce its scope. The native decision decoder still validates all bytes.
#[derive(Deserialize)]
struct RequestBinding {
    id: Uuid,
    entry: OriginalEntry,
}

#[derive(Deserialize)]
struct OriginalEntry {
    goal: OriginalGoal,
    enrollment: Uuid,
    selection: Uuid,
    entry: Uuid,
}

#[derive(Deserialize)]
struct OriginalGoal {
    goal: Uuid,
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct OriginalRequest {
    id: Uuid,
    goal: Uuid,
    scope: DecisionScopeChoice,
    closing: bool,
    rolled_back: bool,
    bytes: Vec<u8>,
    pub company_name: String,
    pub domain: String,
}

impl OriginalRequest {
    fn decode(
        binding: Binding,
        bytes: &[u8],
        company_name: &str,
        domain: &str,
    ) -> Result<Self, Unconfirmed> {
        if bytes.is_empty()
            || bytes.len() > MAX_REQUEST_BYTES
            || company_name.is_empty()
            || company_name.len() > MAX_NAME_BYTES
            || company_name != company_name.trim()
            || company_name.chars().any(char::is_control)
            || !valid_domain(domain)
        {
            return Err(Unconfirmed);
        }
        let origin: RequestBinding = serde_json::from_slice(bytes).map_err(|_| Unconfirmed)?;
        if origin.entry.enrollment != binding.enrollment {
            return Err(Unconfirmed);
        }
        let goal = origin.entry.goal.goal;
        let account = Account {
            applicant: binding.applicant,
            workspace: binding.workspace,
            lineage: binding.lineage,
            enrollment: binding.enrollment,
            selection: origin.entry.selection,
            entry: origin.entry.entry,
            goal,
            availability: StoreAvailability::Established,
        };
        let facts = inspect_original(bytes, account).map_err(|_| Unconfirmed)?;
        Ok(Self {
            id: origin.id,
            goal,
            scope: facts.scope,
            closing: facts.closing,
            rolled_back: false,
            bytes: bytes.to_vec(),
            company_name: company_name.to_owned(),
            domain: domain.to_owned(),
        })
    }

    fn confirmed(
        account: Account,
        request: &FrozenRequest,
        company_name: &str,
        domain: &str,
    ) -> Result<Self, Unconfirmed> {
        let origin: RequestBinding =
            serde_json::from_slice(request.as_bytes()).map_err(|_| Unconfirmed)?;
        if origin.entry.enrollment != account.enrollment
            || origin.entry.selection != account.selection
            || origin.entry.entry != account.entry
            || origin.entry.goal.goal != account.goal
        {
            return Err(Unconfirmed);
        }
        Self::decode(
            Binding::of(account),
            request.as_bytes(),
            company_name,
            domain,
        )
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn rolled_back(&self) -> bool {
        self.rolled_back
    }

    pub(crate) fn facts(&self, account: Account) -> Result<RequestFacts, Unconfirmed> {
        inspect_original(&self.bytes, account).map_err(|_| Unconfirmed)
    }

    fn applies(&self, account: Account) -> bool {
        self.scope == DecisionScopeChoice::AllGoals || self.goal == account.goal
    }
}

pub(super) fn validate_confirmation(
    account: Account,
    request: &FrozenRequest,
    company_name: &str,
    domain: &str,
) -> Result<(), Unconfirmed> {
    let original = OriginalRequest::confirmed(account, request, company_name, domain)?;
    if account.availability == StoreAvailability::Fresh && original.closing {
        return Err(Unconfirmed);
    }
    Ok(())
}

fn valid_domain(domain: &str) -> bool {
    !domain.is_empty()
        && domain.len() <= MAX_DOMAIN_BYTES
        && domain.split('.').all(|label| {
            let bytes = label.as_bytes();
            let alphanumeric = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
            !bytes.is_empty()
                && bytes.len() <= 63
                && alphanumeric(bytes[0])
                && alphanumeric(bytes[bytes.len() - 1])
                && bytes.iter().all(|&byte| alphanumeric(byte) || byte == b'-')
        })
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum FrameKind {
    Pending = 1,
    Settled = 2,
    RolledBack = 3,
}

impl FrameKind {
    fn decode(value: u8) -> Result<Self, Unconfirmed> {
        match value {
            1 => Ok(Self::Pending),
            2 => Ok(Self::Settled),
            3 => Ok(Self::RolledBack),
            _ => Err(Unconfirmed),
        }
    }
}

struct Frame {
    kind: FrameKind,
    previous: [u8; DIGEST_BYTES],
    head: LedgerHead,
    original: OriginalRequest,
}

impl Frame {
    fn encode(&self) -> Result<Vec<u8>, Unconfirmed> {
        let mut bytes = Vec::with_capacity(FRAME_BYTES);
        bytes.push(self.kind as u8);
        bytes.extend(
            u32::try_from(self.head.operations)
                .map_err(|_| Unconfirmed)?
                .to_le_bytes(),
        );
        bytes.extend(self.head.digest);
        bytes.extend(self.previous);
        let fields = [
            self.original.bytes(),
            self.original.company_name.as_bytes(),
            self.original.domain.as_bytes(),
        ];
        for field in fields {
            bytes.extend(
                u16::try_from(field.len())
                    .map_err(|_| Unconfirmed)?
                    .to_le_bytes(),
            );
        }
        for field in fields {
            bytes.extend(field);
        }
        bytes.resize(FRAME_BODY, 0);
        let digest = frame_digest(&bytes);
        bytes.extend(digest);
        Ok(bytes)
    }

    fn decode(
        bytes: &[u8; FRAME_BYTES],
        binding: Binding,
    ) -> Result<(Self, [u8; 32]), Unconfirmed> {
        let digest = frame_digest(&bytes[..FRAME_BODY]);
        if bytes[FRAME_BODY..] != digest {
            return Err(Unconfirmed);
        }
        let request_size = usize::from(u16::from_le_bytes(
            bytes[69..71].try_into().map_err(|_| Unconfirmed)?,
        ));
        let name_size = usize::from(u16::from_le_bytes(
            bytes[71..73].try_into().map_err(|_| Unconfirmed)?,
        ));
        let domain_size = usize::from(u16::from_le_bytes(
            bytes[73..75].try_into().map_err(|_| Unconfirmed)?,
        ));
        if request_size > MAX_REQUEST_BYTES
            || name_size > MAX_NAME_BYTES
            || domain_size > MAX_DOMAIN_BYTES
        {
            return Err(Unconfirmed);
        }
        let name_at = FRAME_PREFIX + request_size;
        let domain_at = name_at + name_size;
        let end = domain_at + domain_size;
        if bytes[end..FRAME_BODY].iter().any(|&byte| byte != 0) {
            return Err(Unconfirmed);
        }
        let kind = FrameKind::decode(bytes[0])?;
        let mut original = OriginalRequest::decode(
            binding,
            &bytes[FRAME_PREFIX..name_at],
            std::str::from_utf8(&bytes[name_at..domain_at]).map_err(|_| Unconfirmed)?,
            std::str::from_utf8(&bytes[domain_at..end]).map_err(|_| Unconfirmed)?,
        )?;
        original.rolled_back = kind == FrameKind::RolledBack;
        let operations =
            u32::from_le_bytes(bytes[1..5].try_into().map_err(|_| Unconfirmed)?) as usize;
        Ok((
            Self {
                kind,
                head: LedgerHead {
                    operations,
                    digest: bytes[5..37].try_into().map_err(|_| Unconfirmed)?,
                },
                previous: bytes[37..69].try_into().map_err(|_| Unconfirmed)?,
                original,
            },
            digest,
        ))
    }
}

fn frame_digest(bytes: &[u8]) -> [u8; DIGEST_BYTES] {
    Sha256::new()
        .chain_update(b"kareero employer exclusion request frame v1\0")
        .chain_update(bytes)
        .finalize()
        .into()
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct Position {
    head: LedgerHead,
    tip: [u8; DIGEST_BYTES],
    slot: [u8; DIGEST_BYTES],
}

struct State {
    position: Position,
    originals: Vec<OriginalRequest>,
    indices: BTreeMap<Uuid, usize>,
    pending: Option<OriginalRequest>,
    disposed: Option<OriginalRequest>,
}

impl State {
    fn empty() -> Self {
        Self {
            position: Position {
                head: LedgerHead::empty(),
                tip: EMPTY_DIGEST,
                slot: EMPTY_DIGEST,
            },
            originals: Vec::new(),
            indices: BTreeMap::new(),
            pending: None,
            disposed: None,
        }
    }

    fn read(
        file: &File,
        binding: Binding,
        allow_empty: bool,
    ) -> Result<(Self, usize), Unconfirmed> {
        let size = usize::try_from(file.metadata()?.len()).map_err(|_| Unconfirmed)?;
        let mut state = Self::empty();
        if size == 0 && allow_empty {
            return Ok((state, size));
        }
        if !(HISTORY_START..=MAX_FILE_BYTES).contains(&size)
            || !(size - HISTORY_START).is_multiple_of(FRAME_BYTES)
        {
            return Err(Unconfirmed);
        }
        let mut header = [0; HEADER_BYTES];
        file.read_exact_at(&mut header, 0)?;
        if header.as_slice() != binding.header() {
            return Err(Unconfirmed);
        }
        let mut frame_bytes = [0; FRAME_BYTES];
        file.read_exact_at(&mut frame_bytes, HEADER_BYTES as u64)?;
        // Every initialized witness has a staged, settled, or disposed
        // original in this slot. An erased slot cannot prove a settled head.
        let slot = Frame::decode(&frame_bytes, binding)?;

        let mut previous = state.position;
        for offset in (HISTORY_START..size).step_by(FRAME_BYTES) {
            file.read_exact_at(&mut frame_bytes, offset as u64)?;
            let (frame, digest) = Frame::decode(&frame_bytes, binding)?;
            previous = state.position;
            if frame.kind != FrameKind::Settled
                || frame.previous != previous.tip
                || frame.head.operations != previous.head.operations + 1
                || frame.head.digest == previous.head.digest
                || (previous.head.operations >= ORDINARY_OPERATIONS && !frame.original.closing)
                || state
                    .indices
                    .insert(frame.original.id, state.originals.len())
                    .is_some()
            {
                return Err(Unconfirmed);
            }
            state.position.head = frame.head;
            state.position.tip = digest;
            state.originals.push(frame.original);
        }
        let (frame, digest) = slot;
        state.position.slot = digest;
        match frame.kind {
            FrameKind::Settled => return Err(Unconfirmed),
            FrameKind::RolledBack
                if frame.head == state.position.head
                    && frame.previous == state.position.tip
                    && !state.indices.contains_key(&frame.original.id) =>
            {
                state.disposed = Some(frame.original);
            }
            FrameKind::Pending
                if frame.head == state.position.head && frame.previous == state.position.tip =>
            {
                if state.indices.contains_key(&frame.original.id)
                    || state.originals.len() >= MAX_OPERATIONS
                    || (state.originals.len() >= ORDINARY_OPERATIONS && !frame.original.closing)
                {
                    return Err(Unconfirmed);
                }
                state.pending = Some(frame.original);
            }
            FrameKind::Pending
                if frame.head == previous.head
                    && frame.previous == previous.tip
                    && state.originals.last() == Some(&frame.original) => {}
            _ => return Err(Unconfirmed),
        }
        if file.metadata()?.len() != size as u64 {
            return Err(Unconfirmed);
        }
        Ok((state, size))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Recovery {
    Settled,
    Pending,
    CommittedPending,
}

pub(crate) struct RequestPage<'a> {
    pub originals: Vec<&'a OriginalRequest>,
    pub next: Option<usize>,
}

pub(crate) struct Requests<'a> {
    custody: &'a ReportCustody<'a>,
    parent: &'a File,
    original: &'a ObjectWitness,
    file: File,
    objects: OriginalContinuity,
    contents: OriginalContinuity,
    binding: Binding,
    state: State,
    size: usize,
    staged: Option<Uuid>,
    disputed: bool,
}

impl<'a> Requests<'a> {
    pub(super) fn open(
        custody: &'a ReportCustody<'a>,
        identity: ExclusionIdentity,
        first: bool,
    ) -> Result<Self, Unconfirmed> {
        let Phase::Complete {
            requests: Some(original),
            ..
        } = &custody.record.identity.phase
        else {
            return Err(Unconfirmed);
        };
        if !custody.current() {
            return Err(Unconfirmed);
        }
        let owner = custody.record.owner;
        let parent = owner.control_parent;
        let pin = open_child(
            parent,
            EXCLUSIONS.requests.ok_or(Unconfirmed)?,
            libc::O_PATH,
        )?;
        if !matches(&pin, false, original) {
            return Err(Unconfirmed);
        }
        let objects = OriginalContinuity::new()?;
        objects.observe(&pin, false)?;
        let contents = OriginalContinuity::new()?;
        contents.observe_database(&pin)?;
        let file = File::open(descriptor_path(&pin))?;
        let binding = Binding {
            applicant: owner.receipt.applicant_id,
            enrollment: owner.receipt.enrollment_generation,
            workspace: identity.workspace,
            lineage: identity.lineage,
        };
        let (state, size) = State::read(
            &file,
            binding,
            first && matches!(owner.access, WritingAccess::Write),
        )?;
        let held = Self {
            custody,
            parent,
            original,
            file,
            objects,
            contents,
            binding,
            state,
            size,
            staged: None,
            disputed: false,
        };
        held.current().then_some(held).ok_or(Unconfirmed)
    }

    fn original_current(&self) -> bool {
        self.object_current() && self.custody.current()
    }

    fn object_current(&self) -> bool {
        self.objects.current() && matches(&self.file, false, self.original)
    }

    fn contents_current(&self) -> bool {
        !self.disputed
            && self.contents.current()
            && self
                .file
                .metadata()
                .is_ok_and(|info| info.len() == self.size as u64)
    }

    pub(crate) fn current(&self) -> bool {
        self.contents_current() && self.original_current() && self.contents.current()
    }

    /// Everything the request file proves, for a guard whose store verifies
    /// its own objects and the applicant route around this call.
    pub(super) fn own_facts_current(&self) -> bool {
        self.contents_current() && self.object_current() && self.contents.current()
    }

    fn accepts(&self, account: Account) -> bool {
        self.belongs_to(account) && self.current()
    }

    fn belongs_to(&self, account: Account) -> bool {
        self.binding.accepts(account)
            && account.selection == self.custody.record.owner.receipt.selection_generation
    }

    /// Whether this account's exact original is still retained. Use it only
    /// between two calls of `own_facts_current`.
    pub(super) fn retains_original(&self, account: Account, bytes: &[u8]) -> bool {
        self.belongs_to(account)
            && self
                .exact(account, bytes)
                .is_ok_and(|found| found.is_some())
    }

    pub(super) fn position(&self) -> Position {
        self.state.position
    }

    pub(crate) fn settled_head(&self) -> LedgerHead {
        self.state.position.head
    }

    #[cfg(feature = "protected-employer-discovery")]
    pub(super) fn discovery_binding(&self) -> [u8; DIGEST_BYTES] {
        self.state.position.tip
    }

    pub(super) fn discovery_current(&self) -> bool {
        !self.disputed
            && self.objects.current()
            && self.contents.current()
            && self
                .file
                .metadata()
                .is_ok_and(|info| info.len() == self.size as u64)
    }

    pub(crate) fn pending(&self) -> Option<&OriginalRequest> {
        self.current()
            .then_some(self.state.pending.as_ref())
            .flatten()
    }

    pub(super) fn first_original(&self) -> Result<&OriginalRequest, Unconfirmed> {
        if self.settled_head() != LedgerHead::empty() || !self.current() {
            return Err(Unconfirmed);
        }
        self.state
            .pending
            .as_ref()
            .or(self.state.disposed.as_ref())
            .filter(|original| !original.closing)
            .ok_or(Unconfirmed)
    }

    pub(crate) fn qualify(&self, history: &LedgerHistory) -> Result<Recovery, Unconfirmed> {
        if !self.current() {
            return Err(Unconfirmed);
        }
        let head = self.settled_head();
        match self.state.pending.as_ref() {
            None if history.head == head => Ok(Recovery::Settled),
            Some(_) if history.head == head => Ok(Recovery::Pending),
            Some(request) if history.is_successor_of(head, request.bytes()) => {
                Ok(Recovery::CommittedPending)
            }
            _ => Err(Unconfirmed),
        }
    }

    pub(crate) fn find(
        &self,
        account: Account,
        bytes: &[u8],
    ) -> Result<Option<&OriginalRequest>, Unconfirmed> {
        if !self.accepts(account) {
            return Err(Unconfirmed);
        }
        let found = self.exact(account, bytes)?;
        self.current().then_some(found).ok_or(Unconfirmed)
    }

    fn exact(
        &self,
        account: Account,
        bytes: &[u8],
    ) -> Result<Option<&OriginalRequest>, Unconfirmed> {
        if bytes.is_empty() || bytes.len() > MAX_REQUEST_BYTES {
            return Err(Unconfirmed);
        }
        let identity: RequestBinding = serde_json::from_slice(bytes).map_err(|_| Unconfirmed)?;
        Ok(self
            .state
            .indices
            .get(&identity.id)
            .map(|&index| &self.state.originals[index])
            .or_else(|| {
                self.state
                    .pending
                    .as_ref()
                    .or(self.state.disposed.as_ref())
                    .filter(|found| found.id == identity.id)
            })
            .filter(|found| found.bytes() == bytes && found.applies(account)))
    }

    pub(crate) fn applicable(
        &self,
        account: Account,
        before: Option<usize>,
    ) -> Result<RequestPage<'_>, Unconfirmed> {
        if !self.accepts(account) {
            return Err(Unconfirmed);
        }
        let slot = self.state.pending.as_ref().or(self.state.disposed.as_ref());
        let count = self.state.originals.len() + usize::from(slot.is_some());
        let limit = before.unwrap_or(count);
        if limit > count {
            return Err(Unconfirmed);
        }
        let mut entries = (0..limit).rev().filter_map(|index| {
            let original = self.state.originals.get(index).or(slot)?;
            original.applies(account).then_some((index, original))
        });
        let mut selected: Vec<_> = entries.by_ref().take(PAGE_SIZE + 1).collect();
        let next = if selected.len() > PAGE_SIZE {
            selected.pop();
            selected.last().map(|(index, _)| *index)
        } else {
            None
        };
        let originals = selected.into_iter().map(|(_, original)| original).collect();
        self.current()
            .then_some(RequestPage { originals, next })
            .ok_or(Unconfirmed)
    }

    pub(crate) fn stage(
        &mut self,
        account: Account,
        request: &FrozenRequest,
        company_name: &str,
        domain: &str,
    ) -> Result<(), Unconfirmed> {
        let count = self.settled_head().operations;
        if !self.accepts(account) || self.state.pending.is_some() || count >= MAX_OPERATIONS {
            return Err(Unconfirmed);
        }
        let original = OriginalRequest::confirmed(account, request, company_name, domain)?;
        let id = original.id;
        if self.state.indices.contains_key(&id)
            || self
                .state
                .disposed
                .as_ref()
                .is_some_and(|prior| prior.id == id)
            || (count >= ORDINARY_OPERATIONS && !original.closing)
            || (count == 0 && original.closing)
        {
            return Err(Unconfirmed);
        }
        let mut expected = self.state.position;
        let frame = Frame {
            kind: FrameKind::Pending,
            previous: expected.tip,
            head: expected.head,
            original,
        }
        .encode()?;
        expected.slot = frame_digest(&frame[..FRAME_BODY]);
        let (offset, bytes) = if self.size == 0 {
            let mut initial = self.binding.header();
            initial.extend(frame);
            (0, initial)
        } else {
            (HEADER_BYTES, frame)
        };
        self.write(offset, &bytes, expected)?;
        self.staged = Some(id);
        Ok(())
    }

    pub(crate) fn settle(&mut self, history: &LedgerHistory) -> Result<(), Unconfirmed> {
        if self.qualify(history)? != Recovery::CommittedPending {
            return Err(Unconfirmed);
        }
        let mut expected = self.state.position;
        let original = self.state.pending.clone().ok_or(Unconfirmed)?;
        let frame = Frame {
            kind: FrameKind::Settled,
            previous: expected.tip,
            head: history.head,
            original,
        }
        .encode()?;
        expected.head = history.head;
        expected.tip = frame_digest(&frame[..FRAME_BODY]);
        // The identical slot is now covered by the settled frame. Preserving
        // it until the next deliberate stage avoids a second write on settlement.
        self.write(self.size, &frame, expected)?;
        self.staged = None;
        Ok(())
    }

    /// Dispose only a request staged by this writer after verifying the
    /// predecessor under the same held originals.
    pub(crate) fn discard_rolled_back<T>(
        &mut self,
        verified_head: LedgerHead,
        disposition: &PreparedPairResult<T>,
    ) -> Result<(), Unconfirmed> {
        if !matches!(disposition, PreparedPairResult::RolledBack)
            || !self.current()
            || verified_head != self.settled_head()
            || self.state.pending.as_ref().map(|request| request.id) != self.staged
            || self.staged.is_none()
        {
            return Err(Unconfirmed);
        }
        let mut expected = self.state.position;
        let original = self.state.pending.clone().ok_or(Unconfirmed)?;
        let frame = Frame {
            kind: FrameKind::RolledBack,
            previous: expected.tip,
            head: expected.head,
            original,
        }
        .encode()?;
        expected.slot = frame_digest(&frame[..FRAME_BODY]);
        self.write(HEADER_BYTES, &frame, expected)?;
        self.staged = None;
        Ok(())
    }

    fn write(
        &mut self,
        offset: usize,
        bytes: &[u8],
        expected: Position,
    ) -> Result<(), Unconfirmed> {
        if !matches!(self.custody.record.owner.access, WritingAccess::Write)
            || !self.current()
            || offset
                .checked_add(bytes.len())
                .is_none_or(|end| end > MAX_FILE_BYTES)
        {
            return Err(Unconfirmed);
        }
        let writable = OpenOptions::new()
            .write(true)
            .open(descriptor_path(&self.file))?;
        if !matches(&writable, false, self.original) || !self.current() {
            return Err(Unconfirmed);
        }
        self.disputed = true;
        writable.write_all_at(bytes, offset as u64)?;
        // Refresh the content watch for the expressly authorized interval.
        // The exact name and original object stay watched through both syncs.
        let contents = OriginalContinuity::new()?;
        contents.observe_database(&self.file)?;
        writable.sync_all()?;
        self.parent.sync_all()?;
        drop(writable);
        let (state, size) = State::read(&self.file, self.binding, false)?;
        if state.position != expected || !self.original_current() || !contents.current() {
            return Err(Unconfirmed);
        }
        self.state = state;
        self.size = size;
        self.contents = contents;
        self.disputed = false;
        self.current().then_some(()).ok_or(Unconfirmed)
    }
}
