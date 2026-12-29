//! Resolve one complete followed-company set and its original citations.
//! No lookup leaves the admitted shelf transaction.
use super::super::{
    follow::{CompanyCheckStatus, SourceEvidence, read_observation, sources_for_review},
    projection::ScopedAssociation,
};
use super::*;
use crate::company_priorities::{OfficialEvidence, OfficialOutcome};
use std::collections::BTreeMap;

fn outcome(value: CompanyCheckStatus) -> OfficialOutcome {
    match value {
        CompanyCheckStatus::Confirmed => OfficialOutcome::Confirmed,
        CompanyCheckStatus::Unchanged => OfficialOutcome::Unchanged,
        CompanyCheckStatus::Changed => OfficialOutcome::Changed,
        CompanyCheckStatus::Unavailable => OfficialOutcome::Unavailable,
        CompanyCheckStatus::WrongPublisher => OfficialOutcome::WrongPublisher,
    }
}

fn citation(
    id: Uuid,
    digest: [u8; 32],
    data: &crate::applicant_enrollment_bootstrap::linux::company_consent::ReviewedObservation,
    status: OfficialOutcome,
) -> OfficialEvidence {
    OfficialEvidence {
        observation: id,
        digest,
        publisher: data.publisher.clone(),
        excerpt: data.excerpt.clone(),
        final_url: data.final_url.clone(),
        observed_at: data.observed_at,
        publisher_date: data.publisher_date.clone(),
        outcome: status,
    }
}

/// A repeated name and even a repeated website are not identities. When the
/// displayed details coincide, keep their original positions visible.
fn label(source: &SourceEvidence) -> String {
    let identity = source.saved().label();
    match &identity.qualifier {
        Some(qualifier) => format!("{} · {qualifier}", identity.name),
        None => identity.name.clone(),
    }
}

fn companies(links: &[(ScopedAssociation, SourceEvidence)]) -> Vec<CompanyEvidence> {
    let mut duplicates = BTreeMap::new();
    for (_, source) in links {
        *duplicates
            .entry((label(source), source.current().final_url.as_str()))
            .or_insert(0_u32) += 1;
    }
    links
        .iter()
        .enumerate()
        .map(|(index, (row, source))| {
            let mut name = label(source);
            let url = source.current().final_url.as_str();
            if duplicates
                .get(&(name.clone(), url))
                .is_some_and(|count| *count > 1)
            {
                name = format!("{name} · Saved company {}", index + 1);
            }
            let receipt = source.saved().original_receipt().receipt();
            CompanyEvidence {
                association: row.id,
                company: row.company,
                follow_request: receipt.request,
                label: name,
                authority_url: url.to_owned(),
                official: Some(citation(
                    source.observation_id(),
                    source.evidence_digest(),
                    source.current(),
                    outcome(source.status()),
                )),
            }
        })
        .collect()
}

pub(super) fn qualify(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    expected: &SourceEvidence,
    events: &[Event],
) -> Result<Vec<CompanyEvidence>> {
    let links = sources_for_review(rows, ready, goal)?;
    ensure(
        links
            .iter()
            .any(|(_, source)| source.saved() == expected.saved()),
    )?;
    let mut originals = BTreeMap::new();
    for (linked, source) in &links {
        let request = source.saved().original_receipt().receipt().request;
        ensure(
            originals
                .insert((linked.id, linked.company, request), linked)
                .is_none(),
        )?;
    }
    let mut archive = BTreeMap::new();
    for event in events {
        event
            .verify_associations(|association, company, receipt| {
                originals.contains_key(&(association, company, receipt))
            })
            .map_err(|_| PrivateStoreUnavailable)?;
        event
            .verify_sources(|association, company, receipt, id| {
                let linked = *originals.get(&(association, company, receipt))?;
                let key = (association, id);
                if let std::collections::btree_map::Entry::Vacant(slot) = archive.entry(key) {
                    let saved = read_observation(rows, ready, goal, linked, id).ok()?;
                    // Only the immutable key and words are checked here. Historical
                    // eligibility belongs to the reviewed event, never today's row.
                    slot.insert(citation(
                        id,
                        saved.evidence_digest(),
                        saved.observation(),
                        OfficialOutcome::Unavailable,
                    ));
                }
                archive.get(&key).cloned()
            })
            .map_err(|_| PrivateStoreUnavailable)?;
    }
    Ok(companies(&links))
}
