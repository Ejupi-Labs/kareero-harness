//! Rejoin the original assessed publication while holding the Campaign reservation.
use super::{
    OfficialObservation, Positive, Publications, employer_search::qualify_current_group,
    publication_groups,
};
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::OriginalContinuity,
    campaign::{Error, FILE, Result, database_error, ids, matching, now, open, worker},
    career_document_db::{check_read_snapshot, open_bound_initialized_read},
    saved_goal_entries::{DiscoveryEvidence, ProposalEmployer},
    store_file::StoreFile,
    vacancy_assessment::matching::{AssessmentBinding, Eligibility},
};
use provider_connections::greenhouse::publication_identity;
use rusqlite::{Transaction, TransactionBehavior};
use std::{
    fs::{File, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use uuid::Uuid;

struct OriginalCampaign {
    witness: StoreFile,
    continuity: OriginalContinuity,
    _directory: File,
    _main: File,
}

impl OriginalCampaign {
    fn bind(root: &Path) -> Result<Self> {
        let witness = StoreFile::bind(root, FILE, true).map_err(|_| Error::ReviewUnavailable)?;
        let continuity = OriginalContinuity::new().map_err(|_| Error::ReviewUnavailable)?;
        let pin = |path: &Path, flags| {
            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_NOFOLLOW | flags)
                .open(path)
                .map_err(|_| Error::ReviewUnavailable)
        };
        let directory = pin(root, libc::O_DIRECTORY)?;
        continuity
            .observe(&directory, false)
            .map_err(|_| Error::ReviewUnavailable)?;
        let main = pin(&root.join(FILE), 0)?;
        continuity
            .observe_database(&main)
            .map_err(|_| Error::ReviewUnavailable)?;
        let actual = directory.metadata().map_err(|_| Error::ReviewUnavailable)?;
        let expected = witness.witness().map_err(|_| Error::ReviewUnavailable)?;
        if expected.0 != (actual.dev(), actual.ino())
            || !witness
                .matches_handle(&main)
                .map_err(|_| Error::ReviewUnavailable)?
        {
            return Err(Error::ReviewUnavailable);
        }
        let held = Self {
            witness,
            continuity,
            _directory: directory,
            _main: main,
        };
        held.current(root)?;
        Ok(held)
    }

    fn current(&self, root: &Path) -> Result<()> {
        if !self.continuity.current() {
            return Err(Error::ReviewUnavailable);
        }
        // The Unix witness uses metadata only. Opening and closing a second
        // normal descriptor here could release the pager's POSIX reservation.
        check_read_snapshot(&self.witness, root, FILE).map_err(|_| Error::ReviewUnavailable)?;
        self.continuity
            .current()
            .then_some(())
            .ok_or(Error::ReviewUnavailable)
    }
}

pub(crate) struct ReviewedApplication<'a> {
    root: &'a Path,
    original: &'a OriginalCampaign,
    transaction: &'a Transaction<'a>,
    evidence: &'a DiscoveryEvidence,
    binding: AssessmentBinding,
    plan_expires_at: i64,
    eligibility: Eligibility,
    observation: OfficialObservation,
    group: Publications,
}

impl ReviewedApplication<'_> {
    fn current(&self) -> Result<()> {
        if self.transaction.is_autocommit() {
            return Err(Error::ReviewUnavailable);
        }
        self.original.current(self.root)
    }

    fn qualify(&self, at: i64) -> Result<ProposalEmployer> {
        let (company, association, observation, observed_at) = qualified_employer(
            &self.group,
            &self.binding,
            &self.observation,
            at,
            self.plan_expires_at,
            |candidate, now| {
                let source = &candidate.observation;
                let employer = self.evidence.proposal_employer(
                    candidate.employer_page.as_ref()?.company_url(),
                    &source.source_url,
                    &source.title,
                    source.organization.as_deref()?,
                    now,
                )?;
                Some((
                    employer.company,
                    employer.association,
                    employer.observation,
                    employer.observed_at,
                ))
            },
        )?;
        Ok(ProposalEmployer {
            company,
            association,
            observation,
            observed_at,
        })
    }

    /// Repeat the plan deadline, age and publication checks after any slower
    /// material or history checks, with the original reservation still held.
    pub(crate) fn confirm_current(&self, employer: ProposalEmployer, at: i64) -> Result<()> {
        self.current()?;
        if self.qualify(at)? != employer {
            return Err(Error::StaleEvidence);
        }
        self.current()
    }

    /// The caller compares this exact positive identity against its retained
    /// application policy. The Campaign reservation supplies no contact grant.
    pub(crate) fn employer(&self, verification_id: Uuid, now: i64) -> Result<ProposalEmployer> {
        if verification_id != self.binding.verification_id {
            return Err(Error::StaleEvidence);
        }
        self.current()?;
        // Campaign rows are reserved, but eligibility also depends on the
        // current goal, selected facts and deadline. Qualify those again.
        let (eligibility, observation) = matching::eligible_source(
            self.root,
            self.transaction,
            self.binding.campaign_id,
            self.eligibility.assessment_id,
            now,
        )?;
        if eligibility != self.eligibility || observation != self.observation {
            return Err(Error::StaleEvidence);
        }
        let employer = self.qualify(now)?;
        self.current()?;
        Ok(employer)
    }
}

pub(crate) fn with_reviewed_application<T>(
    root: &Path,
    goal_id: Uuid,
    campaign_id: Uuid,
    assessment_id: Uuid,
    evidence: &DiscoveryEvidence,
    operation: impl FnOnce(&ReviewedApplication<'_>) -> T,
) -> Result<T> {
    ids(1, &[goal_id, campaign_id, assessment_id])?;
    if evidence.destination() != goal_id {
        return Err(Error::StaleEvidence);
    }
    let original = OriginalCampaign::bind(root)?;
    // Establish a real SHARED pager lock before the ordinary write-capable
    // opener can inspect the database. A hot journal must hold this visit;
    // it must never be repaired by the application check. Both connections
    // stay alive until their transactions have been released.
    let mut passive = open_bound_initialized_read(&original.witness, root, FILE)
        .map_err(|_| Error::ReviewUnavailable)?;
    let snapshot = passive.transaction().map_err(database_error)?;
    let _: i64 = snapshot
        .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))
        .map_err(database_error)?;
    original.current(root)?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    original.current(root)?;
    let transaction = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    transaction
        .pragma_update(None, "query_only", true)
        .map_err(database_error)?;
    original.current(root)?;
    let assessed = matching::read_receipt(&transaction, campaign_id, assessment_id)?.assessment;
    // Semantic eligibility may initialize a model catalog through its ordinary
    // provider opener. The controlled mail check has no such authority.
    if assessed.interpretation.is_some() {
        return Err(Error::ReviewUnavailable);
    }
    let binding = assessed.binding;
    if binding.goal_id != goal_id {
        return Err(Error::StaleEvidence);
    }
    let control = worker::settings(&transaction, &campaign_id.to_string(), binding.revision)?;
    if control.paused || control.revoked {
        return Err(Error::ReviewUnavailable);
    }
    let mut groups = publication_groups(&transaction)?;
    let at = now();
    // The reservation keeps this exact plan revision stable. Its deadline
    // still advances against the clock while the caller checks its materials.
    let plan = matching::active_plan(&transaction, campaign_id, binding.revision, at)?;
    if plan.goal_id != goal_id {
        return Err(Error::StaleEvidence);
    }
    let (eligibility, observation) =
        matching::eligible_source(root, &transaction, campaign_id, assessment_id, at)?;
    if eligibility.goal_id != goal_id || eligibility.assessment_id != assessment_id {
        return Err(Error::StaleEvidence);
    }
    let key = publication_identity(&observation.source_url).ok_or(Error::StaleEvidence)?;
    let group = groups.remove(&key).ok_or(Error::StaleEvidence)?;
    drop(groups);
    let review = ReviewedApplication {
        root,
        original: &original,
        transaction: &transaction,
        evidence,
        binding,
        plan_expires_at: plan.expires_at,
        eligibility,
        observation,
        group,
    };
    review.qualify(at)?;
    review.current()?;
    let result = operation(&review);
    review.current()?;
    drop(review);
    transaction.rollback().map_err(database_error)?;
    snapshot.rollback().map_err(database_error)?;
    original.current(root)?;
    Ok(result)
}

pub(super) fn qualified_employer<T: PartialEq>(
    group: &Publications,
    binding: &AssessmentBinding,
    observation: &OfficialObservation,
    at: i64,
    plan_expires_at: i64,
    identify: impl FnMut(&Positive, i64) -> Option<T>,
) -> Result<T> {
    if plan_expires_at <= at
        || binding.verification_id != observation.verification_id
        || observation.identity.authority != "greenhouse"
    {
        return Err(Error::StaleEvidence);
    }
    let mut candidates = group
        .verified
        .iter()
        .filter(|row| row.observation.verification_id == binding.verification_id);
    let chosen = candidates.next().ok_or(Error::StaleEvidence)?;
    if candidates.next().is_some()
        || !chosen.current_campaign
        || chosen.origin.goal_id != binding.goal_id
        || chosen.origin.campaign_id != binding.campaign_id
        || chosen.origin.operation_id != binding.operation_id
        || chosen.origin.revision != binding.revision
        || &chosen.observation != observation
    {
        return Err(Error::StaleEvidence);
    }
    let (current, employer) =
        qualify_current_group(group, at, identify).map_err(|_| Error::StaleEvidence)?;
    if chosen.observation.observed_at != current.observation.observed_at {
        return Err(Error::StaleEvidence);
    }
    Ok(employer)
}
