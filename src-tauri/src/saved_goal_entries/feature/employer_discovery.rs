//! Join the original destination company's observations to the original policy.
use super::{CompanyWritingRoot, HeldSavedGoal, Unavailable};
use crate::applicant_enrollment_bootstrap::linux::{
    Unconfirmed,
    anchor::{
        HeldWritingOwner,
        exclusion_store::transaction::{Entry, discovery::with_discovery_policy},
    },
    company_consent::OwnerBinding,
    company_shelf::{DiscoveryCompanies, with_discovery_companies},
};
use provider_connections::company_source::CompanyJob;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use uuid::Uuid;

pub(crate) type DiscoveryOwnerVisit<'a> = dyn FnMut(&HeldWritingOwner<'_>, &CompanyWritingRoot<'_>, &OwnerBinding) -> Result<(), Unavailable>
    + 'a;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DiscoveryMatch {
    Clear(Uuid),
    Excluded(Uuid),
    Unresolved,
}

/// A frozen native projection. Only the current synchronous authority can
/// build it and it carries no writer, renderer fields or underlying guards.
pub(crate) struct DiscoveryEvidence {
    binding: String,
    companies: DiscoveryCompanies,
    excluded: BTreeSet<Uuid>,
}

impl DiscoveryEvidence {
    pub(crate) fn binding(&self) -> &str {
        &self.binding
    }

    /// Compare the producer's already qualified reverse link to the current
    /// original company-page observation using the connector's exact spelling.
    pub(crate) fn resolve(
        &self,
        company_page: &str,
        board_url: &str,
        title: &str,
        publisher: &str,
        now: i64,
    ) -> DiscoveryMatch {
        if !CompanyJob::canonical_fields(company_page, board_url, title) {
            return DiscoveryMatch::Unresolved;
        }
        let mut competitors = self
            .companies
            .rows
            .iter()
            .filter(|row| row.competes(company_page, board_url));
        let Some(company) = competitors.next() else {
            return DiscoveryMatch::Unresolved;
        };
        if competitors.next().is_some()
            || !company.confirms(company_page, board_url, title, publisher, now)
        {
            return DiscoveryMatch::Unresolved;
        }
        let company = company.company();
        if self.excluded.contains(&company) {
            DiscoveryMatch::Excluded(company)
        } else {
            DiscoveryMatch::Clear(company)
        }
    }
}

impl HeldSavedGoal<'_> {
    /// Lend the original policy and company rows while the enrolled child,
    /// exact destination and both read-only domain holds remain current.
    pub(crate) fn with_employer_decisions<T>(
        &self,
        action: impl FnOnce(&DiscoveryEvidence) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        let selected = self.discovery_selection.ok_or(Unavailable)?;
        let goal = Uuid::parse_str(&self.goal.id).map_err(|_| Unavailable)?;
        self.check_current()?;
        let mut action = Some(action);
        let mut result = None;
        selected.with_discovery_owner(&mut |owner, company_root, enrollment| {
            let check = || {
                self.check_current()?;
                company_root.check()?;
                (owner.current() && company_root.original == owner.original)
                    .then_some(())
                    .ok_or(Unavailable)
            };
            let action = action.take().ok_or(Unavailable)?;
            let entry = Entry {
                goal,
                entry: self.child_generation,
            };
            let enrollment = enrollment.discovery_binding().map_err(|_| Unavailable)?;
            result = Some(with_discovery_companies(
                company_root,
                goal,
                &check,
                |companies, company_current| {
                    let live = || check().is_ok() && company_current();
                    let employers = companies
                        .rows
                        .iter()
                        .map(|row| row.company())
                        .collect::<Vec<_>>();
                    with_discovery_policy(owner, entry, &live, employers, |policy| {
                        let binding = Sha256::new()
                            .chain_update(b"saved goal employer discovery v1\0")
                            .chain_update(goal.as_bytes())
                            .chain_update(self.child_generation.as_bytes())
                            .chain_update(self.parent_generation.as_bytes())
                            .chain_update(enrollment)
                            .chain_update(companies.binding)
                            .chain_update(policy.binding)
                            .finalize();
                        action(&DiscoveryEvidence {
                            binding: format!("{binding:x}"),
                            companies,
                            excluded: policy.excluded,
                        })
                        .map_err(|_| Unconfirmed)
                    })
                    .map_err(|_| Unavailable)
                },
            )?);
            check()
        })?;
        self.check_current()?;
        result.ok_or(Unavailable)
    }
}
