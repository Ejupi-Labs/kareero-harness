//! Compare the exact protected approval under the original settled policy reader.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::exclusion_store::transaction::discovery::ApplicationPolicy;
use serde::{Deserializer, Serializer, de, ser};
use std::fmt;

const STAMP_VERSION: u8 = 1;
const MAX_STAMP_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ProposalEmployer {
    pub(crate) company: Uuid,
    pub(crate) association: Uuid,
    pub(crate) observation: Uuid,
    pub(crate) observed_at: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ApplicationDecision {
    Held,
    Excluded,
    FreshProposalRequired,
    Clear,
}

/// Private durable evidence, accepted only with its original native approval.
/// The format carries no navigation generation or authority to contact anyone.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct ApplicationStamp(StampFields);

impl ApplicationStamp {
    /// Recover original linkage without interpreting a historical stamp as
    /// permission. A live policy comparison is still required for every use.
    pub(crate) fn belongs_to(
        &self,
        applicant: Uuid,
        enrollment: Uuid,
        goal: Uuid,
        application: Uuid,
        authority: Uuid,
    ) -> bool {
        let binding = self.0.policy.original;
        self.0.valid()
            && self.0.enrollment == EnrollmentGeneration(enrollment)
            && binding.target.goal.owner.applicant == ApplicantId(applicant)
            && binding.target.goal.goal == GoalId(goal)
            && binding.proposal == ProposalId(application)
            && binding.authorization == AuthorizationId(authority)
    }

    /// The new mandate may be issued after unrelated policy revisions. It
    /// cannot authorize a different review, owner or employer observation.
    pub(crate) fn follows_review(&self, review: &Self) -> bool {
        let newer = &self.0;
        let prior = &review.0;
        newer.policy.original.proposal == prior.policy.original.proposal
            && newer.policy.original.authorization != prior.policy.original.authorization
            && newer.policy.original.target == prior.policy.original.target
            && newer.policy.lineage == prior.policy.lineage
            && newer.policy.revision >= prior.policy.revision
            && newer.enrollment == prior.enrollment
            && newer.observation == prior.observation
            && newer.observed_at == prior.observed_at
    }
}

#[derive(Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct StampFields {
    version: u8,
    enrollment: EnrollmentGeneration,
    observation: VerificationId,
    observed_at: i64,
    policy: ProposalStamp,
}

fn evidence_time(seconds: i64) -> NativeResult<OffsetDateTime> {
    if seconds <= 0 {
        return Err(DecisionUnavailable);
    }
    OffsetDateTime::from_unix_timestamp(seconds).map_err(|_| DecisionUnavailable)
}

impl StampFields {
    fn valid(&self) -> bool {
        let original = self.policy.original;
        let target = original.target;
        self.version == STAMP_VERSION
            && self.enrollment.valid()
            && self.observation.valid()
            && evidence_time(self.observed_at).is_ok()
            && original.valid()
            && target.goal.valid()
            && target.source.valid()
            && target.employer.valid()
            && self.policy.lineage.valid()
            && self.policy.revision.0 <= MAX_OPERATIONS as u64
    }
}

impl Serialize for ApplicationStamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let raw = serde_json::to_string(&self.0)
            .map_err(|_| <S::Error as ser::Error>::custom("invalid application policy stamp"))?;
        if !self.0.valid() || raw.len() > MAX_STAMP_BYTES {
            return Err(ser::Error::custom("invalid application policy stamp"));
        }
        serializer.serialize_str(&raw)
    }
}

impl<'de> Deserialize<'de> for ApplicationStamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct CanonicalStamp;

        impl<'de> de::Visitor<'de> for CanonicalStamp {
            type Value = ApplicationStamp;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a bounded canonical application policy stamp")
            }

            fn visit_str<E: de::Error>(self, raw: &str) -> std::result::Result<Self::Value, E> {
                let invalid = || E::custom("invalid application policy stamp");
                if raw.len() > MAX_STAMP_BYTES {
                    return Err(invalid());
                }
                let stamp: StampFields = serde_json::from_str(raw).map_err(|_| invalid())?;
                if !stamp.valid() || !serde_json::to_string(&stamp).is_ok_and(|value| value == raw)
                {
                    return Err(invalid());
                }
                Ok(ApplicationStamp(stamp))
            }
        }

        deserializer.deserialize_str(CanonicalStamp)
    }
}

struct ApplicationBinding {
    original: OriginalProposal,
    enrollment: EnrollmentGeneration,
    observation: VerificationId,
    observed_at: i64,
}

impl ApplicationBinding {
    fn stamp(&self, evidence: &CurrentEvidence<'_>) -> NativeResult<ApplicationStamp> {
        let policy = stamp(
            FreshAuthorization {
                original: self.original,
                entry: *evidence.requested,
            },
            evidence,
        )
        .map_err(|_| DecisionUnavailable)?;
        Ok(ApplicationStamp(StampFields {
            version: STAMP_VERSION,
            enrollment: self.enrollment,
            observation: self.observation,
            observed_at: self.observed_at,
            policy,
        }))
    }

    fn check(
        &self,
        stamp: Option<&ApplicationStamp>,
        evidence: &CurrentEvidence<'_>,
    ) -> ApplicationDecision {
        let Some(ApplicationStamp(stamp)) = stamp else {
            return ApplicationDecision::Held;
        };
        if stamp.enrollment != self.enrollment
            || stamp.observation != self.observation
            || stamp.observed_at != self.observed_at
            || !evidence
                .policy
                .is_some_and(|policy| matches_proposal_stamp(&self.original, &stamp.policy, policy))
        {
            return ApplicationDecision::Held;
        }
        match queued(&self.original, Some(&stamp.policy), evidence) {
            ProposalPolicy::Held => ApplicationDecision::Held,
            ProposalPolicy::Excluded => ApplicationDecision::Excluded,
            ProposalPolicy::FreshProposalRequired => ApplicationDecision::FreshProposalRequired,
            ProposalPolicy::Clear => ApplicationDecision::Clear,
        }
    }
}

fn project_application<T>(
    account: Account,
    history: Option<&LedgerHistory>,
    employer: ProposalEmployer,
    application: Uuid,
    mandate: Uuid,
    project: impl FnOnce(&ApplicationBinding, &CurrentEvidence<'_>) -> T,
) -> NativeResult<T> {
    let empty = Ledger::default();
    let ledger = match (account.availability, history) {
        (StoreAvailability::Fresh, None) => &empty,
        (StoreAvailability::Established, Some(history)) if history.head.operations > 0 => {
            history.ledger.as_ref().ok_or(DecisionUnavailable)?
        }
        _ => return Err(DecisionUnavailable),
    };
    let custody = account.custody();
    let source = SourceId(employer.association);
    let observation = VerificationId(employer.observation);
    let resolution = EmployerResolution::Verified(VerifiedEmployer {
        employer: EmployerId(employer.company),
        source,
        verification: observation,
        _observed_at: evidence_time(employer.observed_at)?,
    });
    let verified = verified_for(source, &resolution)?;
    let binding = ApplicationBinding {
        original: OriginalProposal {
            proposal: ProposalId(application),
            authorization: AuthorizationId(mandate),
            target: Target {
                goal: custody.entry.goal,
                employer: verified.employer,
                source,
            },
        },
        enrollment: custody.entry.enrollment,
        observation,
        observed_at: employer.observed_at,
    };
    Ok(project_history(
        custody,
        ledger,
        source,
        &resolution,
        verified,
        |evidence| project(&binding, evidence),
    )?)
}

fn with_held_application<T>(
    policy: &ApplicationPolicy<'_>,
    employer: ProposalEmployer,
    application: Uuid,
    mandate: Uuid,
    project: impl FnOnce(&ApplicationBinding, &CurrentEvidence<'_>) -> T,
) -> NativeResult<T> {
    let (account, history) = policy.evidence().ok_or(DecisionUnavailable)?;
    let result = project_application(account, history, employer, application, mandate, project)?;
    policy
        .evidence()
        .is_some()
        .then_some(result)
        .ok_or(DecisionUnavailable)
}

pub(crate) fn stamp_application(
    policy: &ApplicationPolicy<'_>,
    employer: ProposalEmployer,
    application: Uuid,
    mandate: Uuid,
) -> NativeResult<ApplicationStamp> {
    with_held_application(
        policy,
        employer,
        application,
        mandate,
        ApplicationBinding::stamp,
    )?
}

pub(crate) fn check_application(
    policy: &ApplicationPolicy<'_>,
    employer: ProposalEmployer,
    application: Uuid,
    mandate: Uuid,
    stamp: Option<&ApplicationStamp>,
) -> ApplicationDecision {
    with_held_application(
        policy,
        employer,
        application,
        mandate,
        |binding, evidence| binding.check(stamp, evidence),
    )
    .unwrap_or(ApplicationDecision::Held)
}

#[cfg(test)]
mod tests;
