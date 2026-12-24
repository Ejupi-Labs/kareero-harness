//! Read an exact committed outcome under two independently acquired owners.
//! Neither a missing row nor an interrupted setup authorizes another write.
use super::super::company_consent::ConfirmedFollow;
use super::{CompanyPair, DomainContinuity, ReadyShelf, ShelfAttestation, follow};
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
        owner_current: &dyn Fn() -> Result<(), Unavailable>,
        project: impl FnOnce(&PreparedRows<'_>, &ReadyShelf) -> Result<T, PrivateStoreUnavailable>,
    ) -> Result<Self, Unavailable> {
        owner_current()?;
        let ShelfAttestation::Ready(ready) = &root.attestation else {
            return Err(Unavailable);
        };
        if goal.is_nil() {
            return Err(Unavailable);
        }
        let original = CompanyPair::open(root, ready, owner_current).map_err(|_| Unavailable)?;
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
        owner_current()?;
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
        owner_current: &dyn Fn() -> Result<(), Unavailable>,
        project: impl FnOnce(&PreparedRows<'_>, &ReadyShelf) -> Result<T, PrivateStoreUnavailable>,
    ) -> Result<ReleasedValue<T>, Unavailable> {
        if self.goal != goal || self.attestation != root.attestation || !self.continuity.current() {
            return Err(Unavailable);
        }
        let fresh = Self::read(root, goal, owner_current, project)?;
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
    if stored.intent_digest() != follow.intent_digest() {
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
        PendingValue::read(root, goal, owner_current, |rows, ready| {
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
            .release(root, goal, owner_current, |rows, ready| {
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
