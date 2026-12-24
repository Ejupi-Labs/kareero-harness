//! Present-only coverage and the exact policy cut for a deliberate saved employer review.
use super::*;

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct ReviewCoverage {
    account: Account,
    employer: IdentityEvidence,
    history: ApplicableCut,
}

impl ReviewCoverage {
    /// A review never outlives a decision change, even if a later
    /// reinstatement currently permits a fresh application.
    pub(crate) fn clear_for_draft(&self) -> bool {
        let coverage = self.active();
        !coverage.this_goal && !coverage.all_goals
    }

    pub(crate) fn active(&self) -> RemainingCoverage {
        self.history.active
    }

    pub(crate) fn allows(&self, scope: DecisionScopeChoice) -> bool {
        match scope {
            DecisionScopeChoice::ThisGoal => !self.active().this_goal,
            DecisionScopeChoice::AllGoals => !self.active().all_goals,
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
struct ApplicableCut {
    floor: Revision,
    revision: Revision,
    applicant: Vec<Interval>,
    goal: Vec<Interval>,
    active: RemainingCoverage,
}

impl ApplicableCut {
    fn project(evidence: &CurrentEvidence<'_>) -> NativeResult<Self> {
        let proof = current(evidence).map_err(|_| DecisionUnavailable)?;
        let revision = proof.policy.current;
        let [applicant, goal] = proof.intervals;
        let active = RemainingCoverage {
            all_goals: applicant.iter().any(|interval| interval.includes(revision)),
            this_goal: goal.iter().any(|interval| interval.includes(revision)),
        };
        let expected = if active.all_goals || active.this_goal {
            DiscoveryPolicy::Excluded
        } else {
            DiscoveryPolicy::Clear
        };
        if discovery(evidence) != expected {
            return Err(DecisionUnavailable);
        }
        Ok(Self {
            floor: proof.policy.floor,
            revision,
            applicant: applicant.to_vec(),
            goal: goal.to_vec(),
            active,
        })
    }

    fn still_allows(&self, now: &Self, scope: DecisionScopeChoice) -> bool {
        if now.revision < self.revision || now.floor < self.floor || now.floor > self.revision {
            return false;
        }
        self.matches_scope(
            &self.applicant,
            &now.applicant,
            now.floor,
            scope == DecisionScopeChoice::AllGoals,
        ) && self.matches_scope(
            &self.goal,
            &now.goal,
            now.floor,
            scope == DecisionScopeChoice::ThisGoal,
        )
    }

    fn matches_scope(
        &self,
        reviewed: &[Interval],
        observed: &[Interval],
        floor: Revision,
        selected: bool,
    ) -> bool {
        let split = observed.partition_point(|interval| interval.opened <= self.revision);
        let (old, intervening) = observed.split_at(split);
        // The coverage floor may omit closed intervals at or before it. Every
        // earlier interval still promised by this snapshot must be exact.
        let retained = reviewed
            .iter()
            .filter(|interval| interval.closed().is_none_or(|closed| closed > floor));
        if !retained.eq(old) {
            return false;
        }
        match intervening {
            [] => true,
            // A sole same-scope winner still active is attributed by the
            // writer's ordinary AlreadyExcluded transition.
            [winner] => selected && winner.closure.is_none(),
            _ => false,
        }
    }
}

fn current_cut(
    rows: Option<&PreparedRows<'_>>,
    account: Account,
    source: SourceId,
    employer: &EmployerResolution,
) -> NativeResult<ApplicableCut> {
    project_prepared_history(
        rows,
        account,
        source,
        employer,
        true,
        ApplicableCut::project,
    )?
}

fn resolution(evidence: &IdentityEvidence, observed_at: OffsetDateTime) -> EmployerResolution {
    EmployerResolution::Verified(VerifiedEmployer {
        employer: evidence.employer,
        source: evidence.source,
        verification: evidence.verification,
        _observed_at: observed_at,
    })
}

/// Take an opaque one-use review comparison from the currently held company
/// and account. A missing pair is supported only under proved fresh custody.
pub(crate) fn review_coverage(
    rows: Option<&PreparedRows<'_>>,
    owner: &(impl HeldAccount + ?Sized),
    facts: &VerifiedEmployerEvidence,
) -> NativeResult<ReviewCoverage> {
    let account = held_account(owner)?;
    if facts.account != account {
        return Err(DecisionUnavailable);
    }
    let source = SourceId(facts.association);
    let verified = EmployerResolution::Verified(VerifiedEmployer {
        employer: EmployerId(facts.company),
        source,
        verification: VerificationId(facts.observation),
        _observed_at: facts.observed_at,
    });
    let employer = IdentityEvidence::freeze(&verified, source, &facts.cue)?;
    let history = match rows {
        Some(rows) if account.availability == StoreAvailability::Established => {
            let custody = account.custody();
            with_history(rows, owner, source, &verified, |evidence| {
                if evidence.requested != &custody.entry
                    || evidence
                        .policy
                        .is_none_or(|policy| policy.lineage != custody.lineage)
                {
                    return Err(DecisionUnavailable);
                }
                ApplicableCut::project(evidence)
            })??
        }
        Some(rows) if !passive(rows)? => return Err(DecisionUnavailable),
        rows => current_cut(rows, account, source, &verified)?,
    };
    if revalidate(owner, account, None)? != account {
        return Err(DecisionUnavailable);
    }
    Ok(ReviewCoverage {
        account,
        employer,
        history,
    })
}

/// Compare the reviewed applicable ordering again within the owner's current
/// protected read or exclusive write. The comparison conveys no live intent.
pub(crate) fn recheck_opening(
    rows: Option<&PreparedRows<'_>>,
    owner: &(impl HeldAccount + ?Sized),
    review: &ReviewCoverage,
    frozen: &FrozenRequest,
) -> NativeResult<()> {
    let account = revalidate(owner, review.account, None)?;
    let custody = account.custody();
    let request = &frozen.request;
    let scope = DecisionScopeChoice::from_scope(request.scope);
    if request.action != Action::Open
        || !request.valid()
        || request.entry != custody.entry
        || request.lineage != custody.lineage
        || request.evidence != review.employer
        || !review.allows(scope)
    {
        return Err(DecisionUnavailable);
    }
    let observed_at = OffsetDateTime::parse(&request.evidence.observed_at, &Rfc3339)
        .map_err(|_| DecisionUnavailable)?;
    let verified = resolution(&review.employer, observed_at);
    let now = current_cut(rows, account, review.employer.source, &verified)?;
    if revalidate(owner, account, None)? != account || !review.history.still_allows(&now, scope) {
        return Err(DecisionUnavailable);
    }
    Ok(())
}
