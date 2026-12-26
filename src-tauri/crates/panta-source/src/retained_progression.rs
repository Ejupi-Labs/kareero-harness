//! Derive a single later read from verified native evidence. This module has
//! no access to the ledger, network, authorization or application commands.
use super::{
    PAGE_BYTES, UNAVAILABLE,
    retained_outcome::{
        self, Binding, Encoded, Failure, Outcome,
        followup::{self, Repeat},
    },
    validate_collection_lengths,
};
use crate::{AccessError, ReviewedBrief, SearchPage};
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[path = "retained_next_read.rs"]
mod worker;
pub(super) use worker::{CompletedRead, IssuedRead};

const FORMAT: u8 = 2;
const ORIGINAL_DOMAIN: &[u8] = b"Panta retained continuation origin v2";

/// Private context kept by the original worker. It can recheck an opaque
/// surviving link after a removal without retaining the query or the rows.
struct ChargeProof {
    store: [u8; 32],
    charge: Continuation,
    prefix: Sha256,
}

impl ChargeProof {
    fn matches(&self, store: &[u8; 32], candidate: &Continuation) -> bool {
        &self.store == store
            && self.charge == *candidate
            && origin(self.prefix.clone(), candidate) == candidate.origin
    }
}

fn origin(prefix: Sha256, link: &Continuation) -> [u8; 32] {
    with_link(prefix, link).finalize().into()
}

fn with_link(prefix: Sha256, link: &Continuation) -> Sha256 {
    prefix
        .chain_update(link.predecessor.as_bytes())
        .chain_update(link.predecessor_digest)
        .chain_update(link.consent.as_bytes())
        .chain_update(link.operation)
        .chain_update([link.ordinal, link.page, u8::from(link.retry)])
        .chain_update(link.offset.to_be_bytes())
        .chain_update(link.started.to_be_bytes())
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct Continuation {
    pub consent: Uuid,
    pub predecessor: Uuid,
    pub predecessor_digest: [u8; 32],
    pub page: u8,
    pub offset: u16,
    pub retry: bool,
    pub ordinal: u8,
    pub operation: [u8; 32],
    pub started: i64,
    pub origin: [u8; 32],
}

#[derive(Clone, Copy)]
pub(super) struct Receipt<'a> {
    pub format: u8,
    pub observed: i64,
    pub bytes: &'a [u8],
    pub digest: [u8; 32],
}

struct Record {
    consent: Uuid,
    operation: [u8; 32],
    retry: bool,
    digest: [u8; 32],
    observed: i64,
    size: usize,
    outcome: Outcome,
    repeats: Vec<Repeat>,
}

impl Record {
    fn page(&self) -> Option<&SearchPage> {
        match &self.outcome {
            Outcome::Page { page, .. } => Some(page),
            Outcome::Failure { .. } => None,
        }
    }

    fn can_repeat(&self, started: i64) -> bool {
        if self.retry {
            return false;
        }
        let eligible = match &self.outcome {
            Outcome::Failure {
                failure: Failure::Dispatched { retry_at, .. } | Failure::Response { retry_at, .. },
                ..
            } => *retry_at,
            _ => None,
        };
        eligible.is_some_and(|at| at != i64::MAX && started >= at)
    }
}

/// A verified prefix of at most four charges. The first successful page can
/// belong to the second charge. Never replace that source on a later read.
pub(super) struct History<'a> {
    original: Binding<'a>,
    records: Vec<Record>,
}

impl<'a> History<'a> {
    pub fn open(
        original: Binding<'a>,
        bytes: &[u8],
        digest: [u8; 32],
    ) -> Result<Self, AccessError> {
        if [
            original.goal,
            original.collection,
            original.brief_id,
            original.consent,
        ]
        .iter()
        .any(Uuid::is_nil)
        {
            return Err(UNAVAILABLE);
        }
        let outcome = retained_outcome::decode(&original, bytes, &digest)?;
        let first = Record {
            consent: original.consent,
            operation: original.operation,
            retry: false,
            digest,
            observed: original.observed,
            size: bytes.len(),
            outcome,
            repeats: Vec::new(),
        };
        Ok(Self {
            original,
            records: vec![first],
        })
    }

    pub fn brief(&self) -> &ReviewedBrief {
        self.original.brief
    }

    pub fn first_page(&self) -> Option<&SearchPage> {
        self.records.iter().find_map(Record::page)
    }

    pub fn second_page(&self) -> Option<(&SearchPage, &[Repeat])> {
        let last = self.records.last()?;
        let page = last.page()?;
        (page.offset != 0).then_some((page, last.repeats.as_slice()))
    }

    /// The proposed consent and native start time cannot choose an operation,
    /// page or predecessor. Budget and provider admission are separate.
    pub fn derive(&self, consent: Uuid, started: i64) -> Result<Continuation, AccessError> {
        let previous = self.records.last().ok_or(UNAVAILABLE)?;
        if consent.is_nil()
            || self.records.len() >= 4
            || self.records.iter().any(|entry| entry.consent == consent)
            || started < previous.observed
            || self.second_page().is_some()
        {
            return Err(UNAVAILABLE);
        }
        let retry = previous.page().is_none();
        if retry && !previous.can_repeat(started) {
            return Err(UNAVAILABLE);
        }
        let (page, offset, operation) = if let Some(first) = self.first_page() {
            let url = first.next_page_url().ok_or(UNAVAILABLE)?;
            let offset = first.next_offset.ok_or(UNAVAILABLE)?;
            (2, offset, Sha256::digest(url.as_str().as_bytes()).into())
        } else {
            (1, 0, self.original.operation)
        };
        if (operation == previous.operation) != retry {
            return Err(UNAVAILABLE);
        }
        let mut link = Continuation {
            consent,
            predecessor: previous.consent,
            predecessor_digest: previous.digest,
            page,
            offset,
            retry,
            ordinal: self.records.len() as u8 + 1,
            operation,
            started,
            origin: [0; 32],
        };
        link.origin = origin(self.original_context(ORIGINAL_DOMAIN), &link);
        Ok(link)
    }

    fn original_context(&self, domain: &[u8]) -> Sha256 {
        let first = self.original;
        Sha256::new()
            .chain_update(domain)
            .chain_update(first.store)
            .chain_update(first.goal.as_bytes())
            .chain_update(first.collection.as_bytes())
            .chain_update(first.brief_id.as_bytes())
            .chain_update(Sha256::digest(first.header))
            .chain_update(first.origin)
    }

    fn context(&self, link: &Continuation, domain: &[u8]) -> Sha256 {
        with_link(self.original_context(domain), link)
    }

    fn binding(&self, link: &Continuation, observed: i64) -> Result<Binding<'a>, AccessError> {
        if observed < link.started || self.derive(link.consent, link.started)? != *link {
            return Err(UNAVAILABLE);
        }
        Ok(Binding {
            consent: link.consent,
            origin: link.origin,
            operation: link.operation,
            format: FORMAT,
            ordinal: link.ordinal,
            started: link.started,
            observed,
            ..self.original
        })
    }

    fn digest(&self, link: &Continuation, observed: i64, bytes: &[u8]) -> [u8; 32] {
        self.context(link, b"Panta retained continuation outcome v2")
            .chain_update(link.origin)
            .chain_update([FORMAT])
            .chain_update(observed.to_be_bytes())
            .chain_update(bytes)
            .finalize()
            .into()
    }

    pub fn seal(
        &self,
        link: &Continuation,
        observed: i64,
        completed: &CompletedRead,
    ) -> Result<Encoded, AccessError> {
        let binding = self.binding(link, observed)?;
        let data = completed.verified(&self.original.store, link, observed)?;
        let bytes = followup::encode(&binding, self.first_page(), data)?;
        let digest = self.digest(link, observed, &bytes);
        Ok(Encoded { bytes, digest })
    }

    /// Extend only after all charge, settlement and payload checks. A failed
    /// extension cannot replace the original independently verified page.
    pub fn reopen(&mut self, link: &Continuation, receipt: Receipt<'_>) -> Result<(), AccessError> {
        let Receipt {
            format,
            observed,
            bytes,
            digest,
        } = receipt;
        let binding = self.binding(link, observed)?;
        if format != FORMAT
            || !(1..=PAGE_BYTES).contains(&bytes.len())
            || self.digest(link, observed, bytes) != digest
        {
            return Err(UNAVAILABLE);
        }
        // A possible second page must fit with the one original successful
        // payload before decoding. Failures never spend successful page space.
        if let Some(first) = self.records.iter().find(|r| r.page().is_some()) {
            validate_collection_lengths(
                self.original.header.len(),
                &[(first.size, &[]), (bytes.len(), &[])],
            )?;
        }
        let data = followup::decode(&binding, self.first_page(), bytes)?;
        self.records.push(Record {
            consent: link.consent,
            operation: link.operation,
            retry: link.retry,
            digest,
            observed,
            size: bytes.len(),
            repeats: data.repeats().to_vec(),
            outcome: data.outcome,
        });
        Ok(())
    }
}
