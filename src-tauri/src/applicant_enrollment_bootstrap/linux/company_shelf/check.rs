//! Read an exact committed outcome under two independently acquired owners.
//! Neither a missing row nor an interrupted setup authorizes another write.
use super::super::company_consent::ConfirmedFollow;
use super::{
    CompanyPair, CompanyReader, DomainContinuity, NamespaceContinuity, PendingCompanyRead,
    ReadyShelf, ShelfAttestation, follow, only_abandoned_company_namespaces,
};
use crate::saved_goal_entries::{CompanyWritingRoot, Unavailable};
use private_sqlite::{PreparedRows, PrivateStoreUnavailable, read_prepared_pair};
use uuid::Uuid;

/// Only an already committed Ready namespace can answer a receipt or detail
/// query. The original owner and child are independently reacquired on release.
pub(super) struct PendingValue<T> {
    goal: Uuid,
    attestation: ShelfAttestation,
    value: T,
    continuity: DomainContinuity,
}

impl<T: Eq> PendingValue<T> {
    pub(super) fn read(
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        reader: &dyn CompanyReader,
        project: impl FnOnce(&PreparedRows<'_>, &ReadyShelf) -> Result<T, PrivateStoreUnavailable>,
    ) -> Result<Self, Unavailable> {
        reader.check()?;
        let ShelfAttestation::Ready(ready) = &root.attestation else {
            return Err(Unavailable);
        };
        if goal.is_nil() {
            return Err(Unavailable);
        }
        let original = CompanyPair::open(root, ready, reader).map_err(|_| Unavailable)?;
        // Keep the domain refusal distinct from a failed pager close. Never
        // publish either result until the original pair has actually closed.
        let result = read_prepared_pair(
            original.prepared().map_err(|_| Unavailable)?,
            &original,
            |rows| Ok(project(rows, ready)),
        )
        .map_err(|_| Unavailable)?;
        if !original.current() {
            return Err(Unavailable);
        }
        reader.check()?;
        let value = result.map_err(|_| Unavailable)?;
        if !original.continuity.current() {
            return Err(Unavailable);
        }
        Ok(Self {
            goal,
            attestation: root.attestation.clone(),
            value,
            continuity: original.continuity.clone(),
        })
    }

    pub(super) fn release(
        self,
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        reader: &dyn CompanyReader,
        project: impl FnOnce(&PreparedRows<'_>, &ReadyShelf) -> Result<T, PrivateStoreUnavailable>,
    ) -> Result<ReleasedValue<T>, Unavailable> {
        if self.goal != goal || self.attestation != root.attestation || !self.continuity.current() {
            return Err(Unavailable);
        }
        let fresh = Self::read(root, goal, reader, project)?;
        if self.attestation != fresh.attestation
            || self.value != fresh.value
            || !fresh.continuity.current()
            || !self.continuity.current()
        {
            return Err(Unavailable);
        }
        Ok(ReleasedValue {
            value: self.value,
            first: self.continuity,
            second: fresh.continuity,
        })
    }
}

pub(super) struct ReleasedValue<T> {
    value: T,
    first: DomainContinuity,
    second: DomainContinuity,
}

impl<T> ReleasedValue<T> {
    pub(super) fn finish(self) -> Result<T, Unavailable> {
        if !self.first.current() || !self.second.current() {
            return Err(Unavailable);
        }
        Ok(self.value)
    }
}

pub(crate) struct PendingFollowCheck(PendingValue<follow::ColdReceipt>);
pub(crate) struct ReleasedFollowCheck(ReleasedValue<follow::ColdReceipt>);

fn exact_follow(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    follow: &ConfirmedFollow,
) -> Result<follow::ColdReceipt, PrivateStoreUnavailable> {
    if follow.goal() != goal || &ready.first_provisioning().owner != follow.owner() {
        return Err(PrivateStoreUnavailable);
    }
    let stored = follow::cold(rows, ready, goal, follow.request())?;
    if stored.intent_digest() != follow.intent_for_store(rows)? {
        return Err(PrivateStoreUnavailable);
    }
    let receipt = if stored.is_first_save() {
        follow::confirm_first(rows, ready, follow)?
    } else {
        follow::confirm(rows, ready, follow)?
    };
    if stored.receipt() != &receipt {
        return Err(PrivateStoreUnavailable);
    }
    Ok(stored)
}

impl PendingFollowCheck {
    pub(crate) fn read(
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        owner_current: &dyn Fn() -> Result<(), Unavailable>,
        follow: &ConfirmedFollow,
    ) -> Result<Self, Unavailable> {
        if follow.goal() != goal {
            return Err(Unavailable);
        }
        PendingValue::read(root, goal, &owner_current, |rows, ready| {
            exact_follow(rows, ready, goal, follow)
        })
        .map(Self)
    }

    pub(crate) fn release(
        self,
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        owner_current: &dyn Fn() -> Result<(), Unavailable>,
        follow: &ConfirmedFollow,
    ) -> Result<ReleasedFollowCheck, Unavailable> {
        if follow.goal() != goal {
            return Err(Unavailable);
        }
        self.0
            .release(root, goal, &owner_current, |rows, ready| {
                exact_follow(rows, ready, goal, follow)
            })
            .map(ReleasedFollowCheck)
    }
}

impl ReleasedFollowCheck {
    pub(crate) fn finish(self) -> Result<follow::FollowReceipt, Unavailable> {
        Ok(*self.0.finish()?.receipt())
    }
}

pub(crate) struct PendingFollowRetry(RetryRead);

enum RetryRead {
    Ready(PendingValue<bool>),
    First(PendingCompanyRead, NamespaceContinuity, bool),
}

pub(crate) struct ReleasedFollowRetry(RetryRelease);

enum RetryRelease {
    Ready(ReleasedValue<bool>),
    First(super::ReleasedCompanyRead, [NamespaceContinuity; 2], bool),
}

fn empty_namespace(root: &CompanyWritingRoot<'_>) -> Result<NamespaceContinuity, Unavailable> {
    let names = NamespaceContinuity::observe_all(root.directory).map_err(|_| Unavailable)?;
    if !only_abandoned_company_namespaces(root.directory, &root.attestation)
        .map_err(|_| Unavailable)?
        || !names.current()
    {
        return Err(Unavailable);
    }
    Ok(names)
}

impl PendingFollowRetry {
    pub(crate) fn read(
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        owner_current: &dyn Fn() -> Result<(), Unavailable>,
        follow: &ConfirmedFollow,
    ) -> Result<Self, Unavailable> {
        if goal != follow.goal() {
            return Err(Unavailable);
        }
        let eligible = match &root.attestation {
            ShelfAttestation::Ready(_) => {
                return PendingValue::read(root, goal, &owner_current, |rows, ready| {
                    follow::retry_available(rows, ready, follow)
                })
                .map(|ready| Self(RetryRead::Ready(ready)));
            }
            ShelfAttestation::Unextended => true,
            ShelfAttestation::NeverUsed {
                namespace,
                migration_operation,
                migration_intent,
                ..
            } => {
                follow
                    .migration_digest(*namespace, *migration_operation)
                    .map_err(|_| Unavailable)?
                    != *migration_intent
            }
            ShelfAttestation::Unavailable => return Err(Unavailable),
        };
        let names = empty_namespace(root)?;
        let empty = PendingCompanyRead::read(root, goal, owner_current);
        (empty.review_eligible() && names.current())
            .then_some(Self(RetryRead::First(empty, names, eligible)))
            .ok_or(Unavailable)
    }

    pub(crate) fn release(
        self,
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        owner_current: &dyn Fn() -> Result<(), Unavailable>,
        follow: &ConfirmedFollow,
    ) -> Result<ReleasedFollowRetry, Unavailable> {
        if goal != follow.goal() {
            return Err(Unavailable);
        }
        let released = match self.0 {
            RetryRead::Ready(prior) => {
                RetryRelease::Ready(prior.release(root, goal, &owner_current, |rows, ready| {
                    follow::retry_available(rows, ready, follow)
                })?)
            }
            RetryRead::First(prior, names, eligible) => {
                let fresh = empty_namespace(root)?;
                RetryRelease::First(
                    prior.release(root, goal, owner_current),
                    [names, fresh],
                    eligible,
                )
            }
        };
        Ok(ReleasedFollowRetry(released))
    }
}

impl ReleasedFollowRetry {
    pub(crate) fn finish(self) -> Result<bool, Unavailable> {
        match self.0 {
            RetryRelease::Ready(ready) => ready.finish(),
            RetryRelease::First(first, names, eligible) => {
                let first_use = first.finish_review()?;
                (first_use && names.iter().all(NamespaceContinuity::current))
                    .then_some(eligible)
                    .ok_or(Unavailable)
            }
        }
    }
}

/// Each query starts with a native receipt or a previously released original
/// row. No SQL, label, request ID or selected goal can come from the webview.
pub(crate) enum CompanyRead<'a> {
    Detail(&'a follow::SavedCompany),
    Employer(&'a follow::SavedCompany),
    History(&'a follow::SavedCompany, &'a follow::CompanyObservation),
    Original(&'a follow::SavedCompany),
    Result(&'a follow::FollowReceipt),
}

#[derive(Eq, PartialEq)]
pub(crate) enum CompanyAnswer {
    Detail(Box<follow::CompanyDetail>),
    Employer(Box<(follow::SourceEvidence, follow::VerifiedEmployerEvidence)>),
    History(Vec<follow::CompanyObservation>),
    Original(Box<follow::SavedCompany>),
}

pub(crate) struct PendingAnswer(PendingValue<CompanyAnswer>);
pub(crate) struct ReleasedAnswer(ReleasedValue<CompanyAnswer>);

impl CompanyRead<'_> {
    fn project(
        &self,
        rows: &PreparedRows<'_>,
        ready: &ReadyShelf,
        goal: Uuid,
    ) -> Result<CompanyAnswer, PrivateStoreUnavailable> {
        match self {
            Self::Detail(saved) => Ok(CompanyAnswer::Detail(Box::new(follow::read_company(
                rows, ready, goal, saved,
            )?))),
            Self::Employer(saved) => Ok(CompanyAnswer::Employer(Box::new(
                follow::read_verified_employer(rows, ready, goal, saved)?,
            ))),
            Self::History(saved, after) => Ok(CompanyAnswer::History(
                follow::read_company_history(rows, ready, goal, saved, Some(after))?,
            )),
            Self::Original(saved) => {
                let saved = follow::saved_companies(rows, ready, goal)?
                    .into_iter()
                    .find(|row| row == *saved)
                    .ok_or(PrivateStoreUnavailable)?;
                Ok(CompanyAnswer::Original(Box::new(saved)))
            }
            Self::Result(verified) => {
                if verified.goal != goal
                    || follow::cold(rows, ready, goal, verified.request)?.receipt() != *verified
                {
                    return Err(PrivateStoreUnavailable);
                }
                // A duplicate refers to the first saved reason and evidence.
                // Only its own receipt can confirm the duplicate decision.
                let saved = follow::saved_companies(rows, ready, goal)?
                    .into_iter()
                    .find(|row| {
                        let first = row.original_receipt().receipt();
                        first.association == verified.association
                            && first.company == verified.company
                            && first.observation == verified.observation
                            && first.goal == verified.goal
                            && match verified.outcome {
                                follow::FollowOutcome::Saved => first.request == verified.request,
                                follow::FollowOutcome::AlreadyFollowed => {
                                    first.request != verified.request
                                }
                            }
                    })
                    .ok_or(PrivateStoreUnavailable)?;
                Ok(CompanyAnswer::Original(Box::new(saved)))
            }
        }
    }

    pub(crate) fn read(
        &self,
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        owner_current: &dyn Fn() -> Result<(), Unavailable>,
    ) -> Result<PendingAnswer, Unavailable> {
        PendingValue::read(root, goal, &owner_current, |rows, ready| {
            self.project(rows, ready, goal)
        })
        .map(PendingAnswer)
    }

    pub(crate) fn release(
        &self,
        prior: PendingAnswer,
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        owner_current: &dyn Fn() -> Result<(), Unavailable>,
    ) -> Result<ReleasedAnswer, Unavailable> {
        prior
            .0
            .release(root, goal, &owner_current, |rows, ready| {
                self.project(rows, ready, goal)
            })
            .map(ReleasedAnswer)
    }
}

/// A read may veto a later source update but cannot authorize a write.
/// Both independent views of the original files must still be current.
pub(crate) struct EvidenceWatch {
    first: DomainContinuity,
    second: DomainContinuity,
}

impl EvidenceWatch {
    pub(crate) fn current(&self) -> bool {
        self.first.current() && self.second.current()
    }
}

impl ReleasedAnswer {
    pub(crate) fn finish(self) -> Result<(CompanyAnswer, EvidenceWatch), Unavailable> {
        let ReleasedValue {
            first,
            second,
            value,
        } = self.0;
        let watch = EvidenceWatch { first, second };
        watch.current().then_some((value, watch)).ok_or(Unavailable)
    }
}
