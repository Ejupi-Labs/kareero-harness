//! Intersect the current Campaign publications with a single native employer snapshot.
//! No applicant identifiers, exclusions or private company information cross the wire.
use super::{
    Goal, OpeningIdentity, PageOwner, Positive, Publications, Result, SourceHold, Uuid,
    latest_eligible, proof_key,
};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Eq, PartialEq, Serialize)]
pub(super) struct EmployerMatch {
    pub(super) employer: Uuid,
    pub(super) excluded: bool,
}

pub(super) trait EmployerDecisions {
    fn binding(&self) -> &str;
    fn resolve(
        &self,
        page: &str,
        board: &str,
        title: &str,
        publisher: &str,
        now: i64,
    ) -> Option<EmployerMatch>;
}

#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
impl EmployerDecisions for crate::saved_goal_entries::DiscoveryEvidence {
    fn binding(&self) -> &str {
        self.binding()
    }

    fn resolve(
        &self,
        page: &str,
        board: &str,
        title: &str,
        publisher: &str,
        now: i64,
    ) -> Option<EmployerMatch> {
        use crate::saved_goal_entries::DiscoveryMatch;
        match self.resolve(page, board, title, publisher, now) {
            DiscoveryMatch::Clear(employer) => Some(EmployerMatch {
                employer,
                excluded: false,
            }),
            DiscoveryMatch::Excluded(employer) => Some(EmployerMatch {
                employer,
                excluded: true,
            }),
            DiscoveryMatch::Unresolved => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Discovery<'a> {
    pub(super) owner: PageOwner,
    pub(super) policy: &'a dyn EmployerDecisions,
}

#[derive(Clone, Copy, Serialize)]
pub(super) enum Admission {
    SourceHeld(SourceHold),
    Unconfirmed,
    Matched(EmployerMatch),
}

pub(super) struct Protection {
    pub(super) binding: String,
    pub(super) outcomes: BTreeMap<OpeningIdentity, Admission>,
}

fn company_page(candidate: &Positive) -> Option<&str> {
    candidate
        .employer_page
        .as_ref()
        .map(|page| page.company_url())
}

/// A tied publication must independently identify the same employer and
/// reciprocal page before its particular verification can be used.
pub(super) fn qualify_current_group<T: PartialEq>(
    group: &Publications,
    now: i64,
    mut identify: impl FnMut(&Positive, i64) -> Option<T>,
) -> std::result::Result<(&Positive, T), SourceHold> {
    let current = latest_eligible(group, now)?;
    let employer = identify(current, now).ok_or(SourceHold::EmployerUnconfirmed)?;
    let current_page = company_page(current);
    for other in group.verified.iter().filter(|candidate| {
        candidate.current_campaign
            && candidate.origin != current.origin
            && candidate.observation.observed_at == current.observation.observed_at
    }) {
        if identify(other, now).as_ref() != Some(&employer) || company_page(other) != current_page {
            return Err(SourceHold::EmployerUnconfirmed);
        }
    }
    Ok((current, employer))
}

impl Discovery<'_> {
    fn identify(&self, candidate: &Positive, now: i64) -> Option<EmployerMatch> {
        let facts = &candidate.observation;
        self.policy.resolve(
            candidate.employer_page.as_ref()?.company_url(),
            &facts.source_url,
            &facts.title,
            facts.organization.as_deref()?,
            now,
        )
    }

    fn admission(&self, group: &Publications, now: i64) -> Admission {
        match qualify_current_group(group, now, |candidate, at| self.identify(candidate, at)) {
            Ok((_, employer)) => Admission::Matched(employer),
            Err(SourceHold::EmployerUnconfirmed) => Admission::Unconfirmed,
            Err(reason) => Admission::SourceHeld(reason),
        }
    }

    pub(super) fn qualify(
        &self,
        destination: &Goal,
        groups: &BTreeMap<OpeningIdentity, Publications>,
        now: i64,
    ) -> Result<Protection> {
        let mut outcomes = BTreeMap::new();
        let mut dependencies = Vec::with_capacity(groups.len());
        for (identity, group) in groups {
            let admission = self.admission(group, now);
            let proofs = group
                .verified
                .iter()
                .map(|row| {
                    let current = &row.observation;
                    (
                        &row.origin,
                        row.current_campaign,
                        current.verification_id,
                        current.observed_at,
                        &current.response_sha256,
                        &current.content_sha256,
                        &current.source_url,
                        &current.api_url,
                        row.employer_page.as_ref().map(|page| page.company_url()),
                    )
                })
                .collect::<Vec<_>>();
            dependencies.push((identity, group.incomplete, proofs, admission));
            outcomes.insert(identity.clone(), admission);
        }
        let binding = proof_key(&(
            "verified-employer-discovery-v1",
            self.owner,
            destination,
            self.policy.binding(),
            dependencies,
        ))?;
        Ok(Protection { binding, outcomes })
    }
}
