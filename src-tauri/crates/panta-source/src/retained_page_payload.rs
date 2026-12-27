//! Private follow-up frames. The retained chain verifies context and settlement digest.
use super::{
    Binding, Failure, Outcome, PAGE_BYTES, REFUSED, decode_body, encode_body, require,
    split_frames, valid_page,
};
use crate::request::PAGE_SIZE;
use crate::response::{LeadPosition, RepeatObservation, RepeatOrigin};
use crate::{AccessError, ProviderFailure, Response, ReviewedBrief, SearchPage};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

const VERSION: u8 = 2;
const PREFIX_BYTES: usize = 2;
const REPEAT_BYTES: usize = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(in crate::retained_search) enum RepeatSource {
    OriginalMatch = 0,
    OriginalUnresolved = 1,
    CurrentMatch = 2,
    CurrentUnresolved = 3,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::retained_search) struct Repeat {
    pub position: u8,
    pub source: RepeatSource,
    pub index: u8,
}

impl Repeat {
    fn observed(item: &RepeatObservation<'_>) -> Option<Self> {
        use LeadPosition::{Matched, Unresolved};
        use RepeatOrigin::{First, Later};
        use RepeatSource::*;
        let (source, index) = match item.earlier {
            First(Matched(index)) => (OriginalMatch, index),
            First(Unresolved(index)) => (OriginalUnresolved, index),
            Later(Matched(index)) => (CurrentMatch, index),
            Later(Unresolved(index)) => (CurrentUnresolved, index),
        };
        Some(Self {
            position: u8::try_from(item.position).ok()?,
            source,
            index: u8::try_from(index).ok()?,
        })
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self, AccessError> {
        let [position, source, index] = bytes else {
            return Err(REFUSED);
        };
        let source = match source {
            0 => RepeatSource::OriginalMatch,
            1 => RepeatSource::OriginalUnresolved,
            2 => RepeatSource::CurrentMatch,
            3 => RepeatSource::CurrentUnresolved,
            _ => return Err(REFUSED),
        };
        require(usize::from(*position) < PAGE_SIZE && usize::from(*index) < PAGE_SIZE)?;
        Ok(Self {
            position: *position,
            source,
            index: *index,
        })
    }

    fn resolve<'a>(self, first: &'a SearchPage, current: &'a SearchPage) -> Option<&'a str> {
        let index = usize::from(self.index);
        match self.source {
            RepeatSource::OriginalMatch => first.leads.get(index).map(|row| row.id()),
            RepeatSource::OriginalUnresolved => {
                first.unresolved_leads.get(index).map(|row| row.lead.id())
            }
            RepeatSource::CurrentMatch => current.leads.get(index).map(|row| row.id()),
            RepeatSource::CurrentUnresolved => {
                current.unresolved_leads.get(index).map(|row| row.lead.id())
            }
        }
    }

    fn bytes(self) -> [u8; REPEAT_BYTES] {
        [self.position, self.source as u8, self.index]
    }
}

pub(in crate::retained_search) struct Observation {
    pub outcome: Outcome,
    repeats: Vec<Repeat>,
    // Detect a substituted referenced owner before encoding without retaining
    // raw repeated IDs. The chain's settlement digest binds the stored bytes.
    identity_witness: Option<[u8; 32]>,
}

impl Observation {
    pub fn read(
        first: Option<&SearchPage>,
        brief: &ReviewedBrief,
        response: &Response<'_>,
        request_id: Option<String>,
    ) -> Result<Self, ProviderFailure> {
        let Some(first) = first else {
            let page = brief.read_first_page(response)?;
            return Ok(Self {
                outcome: Outcome::Page {
                    page: Box::new(page),
                    request_id,
                },
                repeats: Vec::new(),
                identity_witness: None,
            });
        };
        valid_page(brief, first, 0).map_err(|_| ProviderFailure::InvalidResponse)?;
        let mut observed = Vec::new();
        let page = first.read_next_page_with_overlap(response, |item| {
            observed.push((Repeat::observed(&item), item.listing_id.to_owned()));
        })?;
        let mut repeats = Vec::with_capacity(observed.len());
        for (repeat, id) in observed {
            let repeat = repeat.ok_or(ProviderFailure::InvalidResponse)?;
            if repeat.resolve(first, &page) != Some(id.as_str()) {
                return Err(ProviderFailure::InvalidResponse);
            }
            repeats.push(repeat);
        }
        let outcome = Outcome::Page {
            page: Box::new(page),
            request_id,
        };
        let identity_witness = validate_repeats(Some(first), &outcome, &repeats)
            .map_err(|_| ProviderFailure::InvalidResponse)?;
        Ok(Self {
            outcome,
            repeats,
            identity_witness,
        })
    }

    pub fn failure(failure: Failure, request_id: Option<String>) -> Self {
        Self {
            outcome: Outcome::Failure {
                failure,
                request_id,
            },
            repeats: Vec::new(),
            identity_witness: None,
        }
    }

    pub fn repeats(&self) -> &[Repeat] {
        &self.repeats
    }
}

fn expected_offset(binding: &Binding<'_>, first: Option<&SearchPage>) -> Result<u16, AccessError> {
    require(
        binding.format == VERSION
            && (2..=4).contains(&binding.ordinal)
            && binding.started >= 0
            && binding.observed >= binding.started,
    )?;
    match first {
        Some(page) => {
            valid_page(binding.brief, page, 0)?;
            page.next_offset.ok_or(REFUSED)
        }
        None => {
            require(binding.ordinal == 2)?;
            Ok(0)
        }
    }
}

fn validate_repeats(
    first: Option<&SearchPage>,
    outcome: &Outcome,
    repeats: &[Repeat],
) -> Result<Option<[u8; 32]>, AccessError> {
    let (Some(first), Outcome::Page { page, .. }) = (first, outcome) else {
        require(repeats.is_empty())?;
        return Ok(None);
    };
    require(repeats.len() == page.duplicates && repeats.len() <= PAGE_SIZE)?;
    let original_ids: HashSet<_> = first
        .leads
        .iter()
        .map(|lead| lead.id())
        .chain(first.unresolved_leads.iter().map(|row| row.lead.id()))
        .collect();
    require(
        page.leads
            .iter()
            .map(|lead| lead.id())
            .chain(page.unresolved_leads.iter().map(|row| row.lead.id()))
            .all(|id| !original_ids.contains(id)),
    )?;

    let mut last_position = None;
    let (mut matched, mut unresolved) = (0, 0);
    let mut witness = Sha256::new().chain_update(b"Panta retained repeat identities v1");
    for (prior_repeats, repeat) in repeats.iter().enumerate() {
        let position = usize::from(repeat.position);
        require(position < page.loaded && last_position.is_none_or(|last| position > last))?;
        let index = usize::from(repeat.index);
        match repeat.source {
            RepeatSource::CurrentMatch => matched = matched.max(index + 1),
            RepeatSource::CurrentUnresolved => unresolved = unresolved.max(index + 1),
            RepeatSource::OriginalMatch | RepeatSource::OriginalUnresolved => {}
        }
        require(matched + unresolved <= position.checked_sub(prior_repeats).ok_or(REFUSED)?)?;
        let id = repeat.resolve(first, page).ok_or(REFUSED)?;
        let bytes = u16::try_from(id.len()).map_err(|_| REFUSED)?;
        witness.update(repeat.bytes());
        witness.update(bytes.to_be_bytes());
        witness.update(id.as_bytes());
        last_position = Some(position);
    }
    Ok(Some(witness.finalize().into()))
}

pub(in crate::retained_search) fn encode(
    binding: &Binding<'_>,
    first: Option<&SearchPage>,
    observation: &Observation,
) -> Result<Vec<u8>, AccessError> {
    let offset = expected_offset(binding, first)?;
    let repeats = observation.repeats();
    require(repeats.len() <= PAGE_SIZE)?;
    let prefix_size = PREFIX_BYTES + REPEAT_BYTES * repeats.len();
    let body = encode_body(
        binding,
        &observation.outcome,
        offset,
        PAGE_BYTES - prefix_size,
    )?;
    require(
        validate_repeats(first, &observation.outcome, repeats)? == observation.identity_witness,
    )?;
    let mut bytes = Vec::with_capacity(prefix_size + body.len());
    bytes.extend([VERSION, repeats.len() as u8]);
    for repeat in repeats {
        bytes.extend(repeat.bytes());
    }
    bytes.extend(body);
    Ok(bytes)
}

pub(in crate::retained_search) fn decode(
    binding: &Binding<'_>,
    first: Option<&SearchPage>,
    bytes: &[u8],
) -> Result<Observation, AccessError> {
    require(bytes.len() <= PAGE_BYTES)?;
    let (prefix, rest) = bytes.split_at_checked(PREFIX_BYTES).ok_or(REFUSED)?;
    let repeat_count = usize::from(prefix[1]);
    require(prefix[0] == VERSION && repeat_count <= PAGE_SIZE)?;
    let (raw_repeats, body) = rest
        .split_at_checked(REPEAT_BYTES * repeat_count)
        .ok_or(REFUSED)?;
    let frames = split_frames(body)?;
    let offset = expected_offset(binding, first)?;
    let mut repeats: Vec<Repeat> = Vec::with_capacity(repeat_count);
    for record in raw_repeats.chunks_exact(REPEAT_BYTES) {
        let repeat = Repeat::from_bytes(record)?;
        require(
            repeats
                .last()
                .is_none_or(|last| last.position < repeat.position),
        )?;
        repeats.push(repeat);
    }
    require(repeats.is_empty() || (offset > 0 && frames.tag == super::PAGE))?;
    let outcome = decode_body(binding, frames, offset)?;
    let identity_witness = validate_repeats(first, &outcome, &repeats)?;
    let observation = Observation {
        outcome,
        repeats,
        identity_witness,
    };
    require(encode(binding, first, &observation)? == bytes)?;
    Ok(observation)
}
