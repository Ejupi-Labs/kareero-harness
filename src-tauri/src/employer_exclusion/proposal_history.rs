//! Storage-free applicability and proposal history. All evidence is private
//! until its native owners can supply the held entry and complete policy read.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use time::OffsetDateTime;
use uuid::Uuid;

const MAX_INTERVALS: usize = 256;

// Distinct owner identities cannot be interchanged even if their underlying
// identifiers happen to have the same value.
macro_rules! identity {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
        struct $name(Uuid);

        impl $name {
            fn valid(self) -> bool {
                !self.0.is_nil()
            }
        }
    };
}

identity!(ApplicantId);
identity!(WorkspaceId);
identity!(GoalId);
identity!(EnrollmentGeneration);
identity!(SelectionGeneration);
identity!(EntryGeneration);
identity!(EmployerId);
identity!(SourceId);
identity!(VerificationId);
identity!(LineageId);
identity!(DecisionId);
identity!(ProposalId);
identity!(AuthorizationId);

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct Owner {
    applicant: ApplicantId,
    workspace: WorkspaceId,
}

impl Owner {
    fn valid(self) -> bool {
        self.applicant.valid() && self.workspace.valid()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct OwnedGoal {
    owner: Owner,
    goal: GoalId,
}

impl OwnedGoal {
    fn valid(self) -> bool {
        self.owner.valid() && self.goal.valid()
    }
}

/// Native enrollment and navigation checks have a different lifetime from
/// durable policy ownership. The owner must hold the actual current entry.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct LiveEntry {
    goal: OwnedGoal,
    enrollment: EnrollmentGeneration,
    selection: SelectionGeneration,
    entry: EntryGeneration,
}

impl LiveEntry {
    fn valid(self) -> bool {
        self.goal.valid() && self.enrollment.valid() && self.selection.valid() && self.entry.valid()
    }
}

/// The identity owner binds a particular source to a stable organization.
/// A confirmed alias can use a different verification and date.
struct VerifiedEmployer {
    employer: EmployerId,
    source: SourceId,
    verification: VerificationId,
    _observed_at: OffsetDateTime,
}

impl VerifiedEmployer {
    fn valid_for(&self, source: SourceId) -> bool {
        self.employer.valid()
            && self.source == source
            && source.valid()
            && self.verification.valid()
    }
}

enum EmployerResolution {
    Unavailable,
    Unconfirmed,
    Verified(VerifiedEmployer),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Target {
    goal: OwnedGoal,
    employer: EmployerId,
    source: SourceId,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
enum Scope {
    ApplicantWide,
    Goal(GoalId),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct DecisionScope {
    owner: Owner,
    employer: EmployerId,
    scope: Scope,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct Revision(u64);

/// Positive policy readability, specifically under the held native entry.
/// The floor describes proven retained ordering, not a time threshold.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct PolicyRead {
    entry: LiveEntry,
    lineage: LineageId,
    floor: Revision,
    current: Revision,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Closure {
    decision: DecisionId,
    scope: DecisionScope,
    revision: Revision,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Interval {
    decision: DecisionId,
    scope: DecisionScope,
    opened: Revision,
    closure: Option<Closure>,
}

impl Interval {
    fn closed(self) -> Option<Revision> {
        self.closure.map(|closure| closure.revision)
    }

    fn includes(self, revision: Revision) -> bool {
        self.opened <= revision && self.closed().is_none_or(|closed| revision < closed)
    }
}

/// Each slice carries positive coverage from the policy owner for the exact
/// target scope and ordering range, even when it contains zero decisions.
enum Coverage<'a> {
    Complete {
        read: &'a PolicyRead,
        scope: DecisionScope,
        intervals: &'a [Interval],
    },
    Unavailable,
}

struct ApplicableHistory<'a> {
    applicant: Coverage<'a>,
    goal: Coverage<'a>,
}

struct CurrentEvidence<'a> {
    requested: &'a LiveEntry,
    held: Option<&'a LiveEntry>,
    source: SourceId,
    employer: &'a EmployerResolution,
    policy: Option<&'a PolicyRead>,
    history: Option<&'a ApplicableHistory<'a>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DiscoveryPolicy {
    Unavailable,
    IdentityConfirmation,
    Excluded,
    Clear,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ProposalPolicy {
    Held,
    Excluded,
    FreshProposalRequired,
    Clear,
}

struct Current<'a> {
    target: Target,
    policy: PolicyRead,
    intervals: [&'a [Interval]; 2],
}

impl Current<'_> {
    fn excluded(&self) -> bool {
        self.intervals
            .iter()
            .flat_map(|intervals| intervals.iter())
            .any(|interval| interval.includes(self.policy.current))
    }
}

fn covered<'a>(
    coverage: &Coverage<'a>,
    policy: &PolicyRead,
    scope: DecisionScope,
) -> Option<&'a [Interval]> {
    match coverage {
        Coverage::Complete {
            read,
            scope: actual,
            intervals,
        } if *read == policy && *actual == scope => Some(*intervals),
        _ => None,
    }
}

fn valid_scope(
    intervals: &[Interval],
    scope: DecisionScope,
    current: Revision,
    decisions: &mut BTreeSet<DecisionId>,
) -> bool {
    let mut ordered: Vec<_> = intervals.iter().collect();
    ordered.sort_unstable_by_key(|interval| interval.opened);
    for interval in &ordered {
        if interval.scope != scope
            || !interval.decision.valid()
            || interval.opened == Revision(0)
            || interval.opened > current
            || !decisions.insert(interval.decision)
        {
            return false;
        }
        if let Some(closure) = interval.closure
            && (closure.decision != interval.decision
                || closure.scope != scope
                || closure.revision <= interval.opened
                || closure.revision > current)
        {
            return false;
        }
    }
    ordered.windows(2).all(|pair| {
        pair[0]
            .closed()
            .is_some_and(|closed| closed <= pair[1].opened)
    })
}

fn current<'a>(evidence: &'a CurrentEvidence<'a>) -> Result<Current<'a>, DiscoveryPolicy> {
    use DiscoveryPolicy::*;
    let requested = evidence.requested;
    if !requested.valid() || evidence.held != Some(requested) || !evidence.source.valid() {
        return Err(Unavailable);
    }
    let policy = *evidence.policy.ok_or(Unavailable)?;
    if policy.entry != *requested || !policy.lineage.valid() || policy.floor > policy.current {
        return Err(Unavailable);
    }
    let employer = match evidence.employer {
        EmployerResolution::Unavailable => return Err(Unavailable),
        EmployerResolution::Unconfirmed => return Err(IdentityConfirmation),
        EmployerResolution::Verified(employer) if employer.valid_for(evidence.source) => {
            employer.employer
        }
        EmployerResolution::Verified(_) => return Err(Unavailable),
    };
    let history = evidence.history.ok_or(Unavailable)?;
    let target = Target {
        goal: requested.goal,
        employer,
        source: evidence.source,
    };
    let applicant_scope = DecisionScope {
        owner: target.goal.owner,
        employer,
        scope: Scope::ApplicantWide,
    };
    let goal_scope = DecisionScope {
        scope: Scope::Goal(target.goal.goal),
        ..applicant_scope
    };
    let applicant = covered(&history.applicant, &policy, applicant_scope).ok_or(Unavailable)?;
    let goal = covered(&history.goal, &policy, goal_scope).ok_or(Unavailable)?;
    // Refuse an over-limit history before sorting or examining any interval.
    if applicant.len().saturating_add(goal.len()) > MAX_INTERVALS {
        return Err(Unavailable);
    }
    let mut decisions = BTreeSet::new();
    if !valid_scope(applicant, applicant_scope, policy.current, &mut decisions)
        || !valid_scope(goal, goal_scope, policy.current, &mut decisions)
    {
        return Err(Unavailable);
    }
    Ok(Current {
        target,
        policy,
        intervals: [applicant, goal],
    })
}

fn discovery(evidence: &CurrentEvidence<'_>) -> DiscoveryPolicy {
    match current(evidence) {
        Ok(current) if current.excluded() => DiscoveryPolicy::Excluded,
        Ok(_) => DiscoveryPolicy::Clear,
        Err(status) => status,
    }
}

/// Exact original delivery-owned authorization, distinct from the policy stamp.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct OriginalProposal {
    proposal: ProposalId,
    authorization: AuthorizationId,
    target: Target,
}

impl OriginalProposal {
    fn valid(self) -> bool {
        self.proposal.valid() && self.authorization.valid()
    }
}

/// A fresh admission belongs to the delivery owner, and is consumed to stamp
/// once. The native integration must establish that it is genuinely new;
/// retained proposal bindings are never converted to this type on resume.
struct FreshAuthorization {
    original: OriginalProposal,
    entry: LiveEntry,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct ProposalStamp {
    original: OriginalProposal,
    lineage: LineageId,
    revision: Revision,
}

fn matches_proposal_stamp(
    original: &OriginalProposal,
    stamp: &ProposalStamp,
    policy: &PolicyRead,
) -> bool {
    stamp.original == *original
        && stamp.lineage == policy.lineage
        && stamp.revision >= policy.floor
        && stamp.revision <= policy.current
}

fn stamp(
    authorization: FreshAuthorization,
    evidence: &CurrentEvidence<'_>,
) -> Result<ProposalStamp, ProposalPolicy> {
    let current = current(evidence).map_err(|_| ProposalPolicy::Held)?;
    if !authorization.original.valid()
        || authorization.entry != *evidence.requested
        || authorization.original.target != current.target
    {
        return Err(ProposalPolicy::Held);
    }
    if current.excluded() {
        return Err(ProposalPolicy::Excluded);
    }
    Ok(ProposalStamp {
        original: authorization.original,
        lineage: current.policy.lineage,
        revision: current.policy.current,
    })
}

fn queued(
    original: &OriginalProposal,
    stamp: Option<&ProposalStamp>,
    evidence: &CurrentEvidence<'_>,
) -> ProposalPolicy {
    use ProposalPolicy::*;
    let Ok(current) = current(evidence) else {
        return Held;
    };
    if !original.valid() || original.target != current.target {
        return Held;
    }
    if current.excluded() {
        return Excluded;
    }
    let Some(stamp) = stamp else {
        return Held;
    };
    if !matches_proposal_stamp(original, stamp, &current.policy) {
        return Held;
    }
    let mut intervening = false;
    for interval in current.intervals.iter().flat_map(|items| items.iter()) {
        // A claim of clearance while an applicable rule was open contradicts
        // the complete retained history; it cannot be treated as a valid stamp.
        if interval.includes(stamp.revision) {
            return Held;
        }
        if interval.opened > stamp.revision {
            intervening = true;
        }
    }
    if intervening {
        FreshProposalRequired
    } else {
        Clear
    }
}

mod decisions;
#[cfg(target_os = "linux")]
pub(crate) use decisions::bridge as native_decisions;

#[cfg(test)]
mod tests;
