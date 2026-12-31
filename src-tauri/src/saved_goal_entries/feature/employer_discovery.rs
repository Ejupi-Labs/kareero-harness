//! Join the original destination company's observations to the original policy.
use super::{ApplicantSelection, CompanyWritingRoot, HeldSavedGoal, Unavailable};
use crate::applicant_enrollment_bootstrap::linux::{
    Unconfirmed,
    anchor::{
        AssessmentWritingOwner, HeldWritingOwner,
        exclusion_store::transaction::{
            Entry,
            discovery::{ApplicationPolicy, ProposalEmployer, with_discovery_policy},
        },
    },
    company_consent::OwnerBinding,
    company_shelf::{
        DiscoveryCompanies, follow::VerifiedEmployerEvidence, with_discovery_companies,
    },
};
use provider_connections::company_source::CompanyJob;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs::File};
use uuid::Uuid;

pub(crate) type DiscoveryOwnerVisit<'a> = dyn FnMut(&HeldWritingOwner<'_>, &CompanyWritingRoot<'_>, &OwnerBinding) -> Result<(), Unavailable>
    + 'a;

pub(crate) type DeferredCompanyVisit<'a> =
    dyn FnMut(&CompanyWritingRoot<'_>, &OwnerBinding) -> Result<(), Unavailable> + 'a;

pub(crate) type DeferredDiscovery<'a> =
    dyn Fn(&mut DeferredCompanyVisit<'_>) -> Result<(), Unavailable> + 'a;

pub(crate) type AssessmentPublicationVisit<'a> = dyn for<'hold> FnMut(
        AssessmentWritingOwner<'hold>,
        &'hold DeferredDiscovery<'hold>,
    ) -> Result<(), Unavailable>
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
    destination: Uuid,
    companies: DiscoveryCompanies,
    excluded: BTreeSet<Uuid>,
}

impl DiscoveryEvidence {
    pub(crate) fn destination(&self) -> Uuid {
        self.destination
    }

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
        let Some(employer) =
            self.identified_employer(company_page, board_url, title, publisher, now)
        else {
            return DiscoveryMatch::Unresolved;
        };
        if self.excluded.contains(&employer.company) {
            DiscoveryMatch::Excluded(employer.company)
        } else {
            DiscoveryMatch::Clear(employer.company)
        }
    }

    /// Resolve the exact company observation for comparison by the native
    /// application policy, including when a current exclusion applies.
    pub(crate) fn proposal_employer(
        &self,
        company_page: &str,
        board_url: &str,
        title: &str,
        publisher: &str,
        now: i64,
    ) -> Option<ProposalEmployer> {
        let employer = self.identified_employer(company_page, board_url, title, publisher, now)?;
        Some(ProposalEmployer {
            company: employer.company,
            association: employer.association,
            observation: employer.observation,
            observed_at: employer.observed_at,
        })
    }

    fn identified_employer(
        &self,
        company_page: &str,
        board_url: &str,
        title: &str,
        publisher: &str,
        now: i64,
    ) -> Option<&VerifiedEmployerEvidence> {
        if !CompanyJob::canonical_fields(company_page, board_url, title) {
            return None;
        }
        let mut competitors = self
            .companies
            .rows
            .iter()
            .filter(|row| row.competes(company_page, board_url));
        let company = competitors.next()?;
        if competitors.next().is_some() {
            return None;
        }
        company.confirmed_employer(company_page, board_url, title, publisher, now)
    }
}

impl HeldSavedGoal<'_> {
    /// Lend the original policy and company rows while the enrolled child,
    /// exact destination and both read-only domain holds remain current.
    pub(crate) fn with_employer_decisions<T>(
        &self,
        action: impl FnOnce(&DiscoveryEvidence) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        self.with_current_employer_decisions(|evidence, _| action(evidence))
    }

    pub(crate) fn with_current_employer_decisions<T>(
        &self,
        action: impl FnOnce(
            &DiscoveryEvidence,
            &dyn Fn() -> Result<(), Unavailable>,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        let selected = self.discovery_selection.ok_or(Unavailable)?;
        self.with_shared_company_policy(
            |visit| selected.with_discovery_owner(visit),
            |evidence, _, current| action(evidence, current),
        )
    }

    /// History can rejoin a previously claimed attempt without granting
    /// another contact. It still belongs to this typed native child.
    pub(crate) fn check_campaign_application(&self) -> Result<(), Unavailable> {
        self.application_selection.ok_or(Unavailable)?;
        self.check_current()
    }

    /// Expose settled proposal history only under the current Campaign child.
    pub(crate) fn with_campaign_employer<T>(
        &self,
        action: impl FnOnce(
            &DiscoveryEvidence,
            &ApplicationPolicy<'_>,
            &dyn Fn() -> Result<(), Unavailable>,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        let selected = self.application_selection.ok_or(Unavailable)?;
        self.with_shared_company_policy(
            |visit| selected.with_campaign_application_owner(visit),
            action,
        )
    }

    fn with_shared_company_policy<T>(
        &self,
        lend: impl FnOnce(&mut DiscoveryOwnerVisit<'_>) -> Result<(), Unavailable>,
        action: impl FnOnce(
            &DiscoveryEvidence,
            &ApplicationPolicy<'_>,
            &dyn Fn() -> Result<(), Unavailable>,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        let destination = DiscoveryDestination::from_goal(self)?;
        let mut action = Some(action);
        let mut result = None;
        lend(&mut |owner, company_root, enrollment| {
            result = Some(destination.with_decisions(
                owner,
                company_root,
                enrollment,
                action.take().ok_or(Unavailable)?,
            )?);
            Ok(())
        })?;
        self.check_current()?;
        result.ok_or(Unavailable)
    }

    pub(crate) fn with_assessment_publication<T>(
        &self,
        action: impl FnOnce(&HeldAssessmentPublication<'_>) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        let selected = self.publication_selection.ok_or(Unavailable)?;
        let destination = DiscoveryDestination::from_goal(self)?;
        let mut action = Some(action);
        let mut result = None;
        selected.with_assessment_writer(&mut |owner, deferred| {
            let publication = HeldAssessmentPublication {
                owner: owner.original(),
                deferred,
                destination,
            };
            if !publication.current() {
                return Err(Unavailable);
            }
            result = Some(action.take().ok_or(Unavailable)?(&publication)?);
            publication.current().then_some(()).ok_or(Unavailable)
        })?;
        self.check_current()?;
        result.ok_or(Unavailable)
    }
}

/// A one-operation loan of the original locked file description.
pub(crate) struct HeldAssessmentPublication<'a> {
    owner: &'a HeldWritingOwner<'a>,
    deferred: &'a DeferredDiscovery<'a>,
    destination: DiscoveryDestination<'a>,
}

impl HeldAssessmentPublication<'_> {
    pub(crate) fn directory(&self) -> &File {
        self.owner.directory
    }

    pub(crate) fn current(&self) -> bool {
        self.destination.check(self.owner).is_ok()
    }

    pub(crate) fn matches(&self, applicant: Uuid, enrollment: Uuid, goal: Uuid) -> bool {
        self.destination.applicant.applicant_id == applicant
            && self.destination.applicant.enrollment_generation == enrollment
            && self.destination.entry.goal == goal
            && self.current()
    }

    pub(crate) fn with_decisions<T>(
        &self,
        action: impl FnOnce(
            &DiscoveryEvidence,
            &dyn Fn() -> Result<(), Unavailable>,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        if !self.current() {
            return Err(Unavailable);
        }
        let passive = self.owner.discovery_reader();
        let mut action = Some(action);
        let mut result = None;
        (self.deferred)(&mut |company, enrollment| {
            let action = action.take().ok_or(Unavailable)?;
            result = Some(self.destination.with_decisions(
                &passive,
                company,
                enrollment,
                |evidence, _, current| action(evidence, current),
            )?);
            Ok(())
        })?;
        result.ok_or(Unavailable)
    }
}

#[derive(Clone, Copy)]
struct DiscoveryDestination<'a> {
    entry: Entry,
    parent: Uuid,
    applicant: ApplicantSelection,
    recheck: &'a dyn Fn() -> Result<(), Unavailable>,
}

impl<'a> DiscoveryDestination<'a> {
    fn from_goal(held: &'a HeldSavedGoal<'_>) -> Result<Self, Unavailable> {
        held.check_current()?;
        Ok(Self {
            entry: Entry {
                goal: Uuid::parse_str(&held.goal.id).map_err(|_| Unavailable)?,
                entry: held.child_generation,
            },
            parent: held.parent_generation,
            applicant: held.applicant,
            recheck: held.checks.full,
        })
    }

    fn check(&self, owner: &HeldWritingOwner<'_>) -> Result<(), Unavailable> {
        (self.recheck)()?;
        let receipt = owner.receipt;
        (owner.discovery_current()
            && receipt.applicant_id == self.applicant.applicant_id
            && receipt.enrollment_generation == self.applicant.enrollment_generation
            && receipt.selection_generation == self.applicant.selection_generation)
            .then_some(())
            .ok_or(Unavailable)
    }

    fn with_decisions<T>(
        &self,
        owner: &HeldWritingOwner<'_>,
        company_root: &CompanyWritingRoot<'_>,
        enrollment: &OwnerBinding,
        action: impl FnOnce(
            &DiscoveryEvidence,
            &ApplicationPolicy<'_>,
            &dyn Fn() -> Result<(), Unavailable>,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        self.check(owner)?;
        company_root.check()?;
        if company_root.original != owner.original {
            return Err(Unavailable);
        }
        let enrollment = enrollment.discovery_binding().map_err(|_| Unavailable)?;
        let check = || self.check(owner);
        with_discovery_companies(
            company_root,
            self.entry.goal,
            &check,
            |companies, company_current| {
                let live = || check().is_ok() && company_current();
                let employers = companies
                    .rows
                    .iter()
                    .map(|row| row.company())
                    .collect::<Vec<_>>();
                with_discovery_policy(
                    owner,
                    self.entry,
                    &live,
                    employers,
                    |policy, application, policy_current| {
                        let current = || {
                            (live() && policy_current())
                                .then_some(())
                                .ok_or(Unavailable)
                        };
                        let binding = Sha256::new()
                            .chain_update(b"saved goal employer discovery v1\0")
                            .chain_update(self.entry.goal.as_bytes())
                            .chain_update(self.entry.entry.as_bytes())
                            .chain_update(self.parent.as_bytes())
                            .chain_update(enrollment)
                            .chain_update(companies.binding)
                            .chain_update(policy.binding)
                            .finalize();
                        let evidence = DiscoveryEvidence {
                            binding: format!("{binding:x}"),
                            destination: self.entry.goal,
                            companies,
                            excluded: policy.excluded,
                        };
                        action(&evidence, application, &current).map_err(|_| Unconfirmed)
                    },
                )
                .map_err(|_| Unavailable)
            },
        )
    }
}
