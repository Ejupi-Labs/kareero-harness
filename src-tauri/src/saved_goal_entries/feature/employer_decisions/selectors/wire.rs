//! Controlled renderer projections. Native selector payloads never serialize.
use super::{
    DecisionRowKey, EmployerLabel, ExclusionReviewKey, NoteRowKey, OriginalKey,
    ReinstatementReviewKey, Result, ShelfPageKey, Unavailable,
};
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::exclusion_store::transaction::CheckOutcome,
    employer_exclusion::native_decisions::{
        DecisionRow, DecisionScopeChoice, ReceiptOutcome, RemainingCoverage,
    },
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(in super::super) struct OwnerLabel {
    pub account: String,
    pub applicant: String,
    pub goal: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in super::super) struct Employer {
    pub name: String,
    pub official_domain: String,
    pub official_cue: String,
}

impl Employer {
    pub(in super::super) fn from_label(label: &EmployerLabel, cue: &str) -> Self {
        Self {
            name: label.company_name.clone(),
            official_domain: label.domain.clone(),
            official_cue: cue.to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in super::super) enum Scope {
    ThisGoal,
    AllGoals,
}

impl From<DecisionScopeChoice> for Scope {
    fn from(value: DecisionScopeChoice) -> Self {
        match value {
            DecisionScopeChoice::ThisGoal => Self::ThisGoal,
            DecisionScopeChoice::AllGoals => Self::AllGoals,
        }
    }
}

impl From<Scope> for DecisionScopeChoice {
    fn from(value: Scope) -> Self {
        match value {
            Scope::ThisGoal => Self::ThisGoal,
            Scope::AllGoals => Self::AllGoals,
        }
    }
}

fn scopes(coverage: RemainingCoverage) -> Vec<Scope> {
    [
        coverage.this_goal.then_some(Scope::ThisGoal),
        coverage.all_goals.then_some(Scope::AllGoals),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in super::super) struct DecisionFacts {
    employer: Employer,
    scope: Scope,
    committed_at: String,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub(in super::super) enum Decision {
    Active {
        #[serde(flatten)]
        facts: DecisionFacts,
    },
    Closed {
        #[serde(flatten)]
        facts: DecisionFacts,
        #[serde(rename = "closedAt")]
        closed_at: String,
    },
}

impl Decision {
    pub(super) fn from_row(row: &DecisionRow, employer: &EmployerLabel) -> Result<Self> {
        let facts = DecisionFacts {
            employer: Employer::from_label(employer, &row.cue),
            scope: row.scope.into(),
            committed_at: row.excluded_at.clone(),
        };
        match (row.active, &row.reinstated_at) {
            (true, None) => Ok(Self::Active { facts }),
            (false, Some(closed_at)) => Ok(Self::Closed {
                facts,
                closed_at: closed_at.clone(),
            }),
            _ => Err(Unavailable),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ExclusionRow {
    #[serde(flatten)]
    decision: Decision,
    applicable_coverage: Vec<Scope>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selector: Option<DecisionRowKey>,
    note: NoteRowKey,
    #[cfg(feature = "protected-employer-discovery")]
    history: super::ApplicationHistoryKey,
}

impl ExclusionRow {
    pub(super) fn new(
        decision: Decision,
        coverage: RemainingCoverage,
        selector: Option<DecisionRowKey>,
        note: NoteRowKey,
        #[cfg(feature = "protected-employer-discovery")] history: super::ApplicationHistoryKey,
    ) -> Self {
        Self {
            decision,
            selector,
            note,
            #[cfg(feature = "protected-employer-discovery")]
            history,
            applicable_coverage: scopes(coverage),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
enum OperationKind {
    Exclusion,
    Reinstatement,
}

#[derive(Serialize)]
pub(in super::super) struct OriginalOperation {
    kind: OperationKind,
    employer: Employer,
    scope: Scope,
    pub selector: OriginalKey,
}

impl OriginalOperation {
    pub(super) fn new(
        employer: Employer,
        scope: DecisionScopeChoice,
        closing: bool,
        selector: OriginalKey,
    ) -> Self {
        Self {
            kind: if closing {
                OperationKind::Reinstatement
            } else {
                OperationKind::Exclusion
            },
            employer,
            scope: scope.into(),
            selector,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in super::super) struct ReadyExclusion {
    applicable_coverage: Vec<Scope>,
    status: &'static str,
    owner: OwnerLabel,
    employer: Employer,
    pub review: ExclusionReviewKey,
    pub original: OriginalKey,
}

impl ReadyExclusion {
    pub(super) fn new(
        owner: OwnerLabel,
        employer: Employer,
        review: ExclusionReviewKey,
        original: OriginalKey,
        coverage: RemainingCoverage,
    ) -> Self {
        Self {
            applicable_coverage: scopes(coverage),
            status: "ready",
            owner,
            employer,
            review,
            original,
        }
    }
}

#[derive(Serialize)]
pub(in super::super) struct ReadyReinstatement {
    status: &'static str,
    owner: OwnerLabel,
    decision: Decision,
    remaining: Vec<Scope>,
    pub review: ReinstatementReviewKey,
    pub original: OriginalKey,
}

impl ReadyReinstatement {
    pub(super) fn new(
        owner: OwnerLabel,
        decision: Decision,
        remaining: RemainingCoverage,
        review: ReinstatementReviewKey,
        original: OriginalKey,
    ) -> Self {
        Self {
            status: "ready",
            owner,
            decision,
            remaining: scopes(remaining),
            review,
            original,
        }
    }
}

#[derive(Serialize)]
pub(in super::super) struct ShelfPage {
    status: &'static str,
    owner: OwnerLabel,
    #[serde(skip_serializing_if = "Option::is_none")]
    decisions: Option<Vec<ExclusionRow>>,
    pub originals: Vec<OriginalOperation>,
    pub next: Option<ShelfPageKey>,
}

impl ShelfPage {
    pub(super) fn new(
        owner: OwnerLabel,
        decisions: Option<Vec<ExclusionRow>>,
        originals: Vec<OriginalOperation>,
        next: Option<ShelfPageKey>,
    ) -> Self {
        Self {
            status: if decisions.is_some() {
                "available"
            } else {
                "unresolved"
            },
            owner,
            decisions,
            originals,
            next,
        }
    }
}

#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub(in super::super) enum Outcome {
    NotConfirmed,
    NotApplied,
    Refused,
    Excluded {
        decision: Decision,
        applicable_coverage: Vec<Scope>,
    },
    AlreadyExcluded {
        decision: Decision,
        applicable_coverage: Vec<Scope>,
    },
    Reinstated {
        decision: Decision,
        applicable_coverage: Vec<Scope>,
    },
}

pub(in super::super) fn project_outcome(result: CheckOutcome) -> Outcome {
    let (receipt, employer) = match result {
        CheckOutcome::Recorded {
            receipt, employer, ..
        } => (receipt, employer),
        CheckOutcome::NoEffect => return Outcome::NotApplied,
        CheckOutcome::Unconfirmed => return Outcome::NotConfirmed,
    };
    if receipt.outcome == ReceiptOutcome::Superseded {
        return Outcome::NotApplied;
    }
    let Ok(decision) = Decision::from_row(&receipt.decision, &employer) else {
        return Outcome::NotConfirmed;
    };
    let applicable_coverage = scopes(receipt.decision.coverage);
    match receipt.outcome {
        ReceiptOutcome::Excluded => Outcome::Excluded {
            decision,
            applicable_coverage,
        },
        ReceiptOutcome::AlreadyExcluded => Outcome::AlreadyExcluded {
            decision,
            applicable_coverage,
        },
        ReceiptOutcome::Reinstated if matches!(decision, Decision::Closed { .. }) => {
            Outcome::Reinstated {
                decision,
                applicable_coverage,
            }
        }
        ReceiptOutcome::Reinstated | ReceiptOutcome::Superseded => Outcome::NotConfirmed,
    }
}
