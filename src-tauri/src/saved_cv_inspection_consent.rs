//! One confirmation per main document. Only the first held reservation may write.
use super::{Entries, InspectionOwner, ParentSeal, SavedBinding, Unconfirmed, Uuid, inspection};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

pub(super) const LIFETIME: Duration = Duration::from_secs(5 * 60);

#[derive(PartialEq)]
enum Phase {
    Offered,
    Claimed,
    ReservationStarted,
}

pub(super) struct Permission {
    born: Instant,
    live: AtomicBool,
    phase: Mutex<Phase>,
}

impl Permission {
    pub(super) fn new(born: Instant) -> Self {
        Self {
            born,
            live: AtomicBool::new(true),
            phase: Mutex::new(Phase::Offered),
        }
    }

    // Called by the writer with the reservation guard already held.
    pub(super) fn current(&self) -> bool {
        self.live.load(Ordering::Acquire) && self.born.elapsed() < LIFETIME
    }

    fn retire(&self) {
        self.live.store(false, Ordering::Release);
    }

    pub(super) fn claim(&self) -> bool {
        let Ok(mut phase) = self.phase.lock() else {
            return false;
        };
        if *phase != Phase::Offered || !self.current() {
            return false;
        }
        *phase = Phase::Claimed;
        true
    }

    pub(super) fn cancel(&self) -> bool {
        let Ok(phase) = self.phase.lock() else {
            return false;
        };
        if *phase == Phase::ReservationStarted || !self.current() {
            return false;
        }
        self.retire();
        true
    }

    pub(super) fn reserve(
        &self,
        is_owner: impl Fn() -> bool,
        write: &mut dyn FnMut() -> Result<(), Unconfirmed>,
    ) -> Result<(), Unconfirmed> {
        let mut phase = self.phase.lock().map_err(|_| Unconfirmed)?;
        if *phase != Phase::Claimed || !self.current() || !is_owner() {
            return Err(Unconfirmed);
        }
        *phase = Phase::ReservationStarted;
        // An unsuccessful or interrupted append may already be durable.
        let result = write();
        drop(phase);
        result
    }
}

pub(super) struct Proof {
    pub binding: SavedBinding,
    pub seal: ParentSeal,
}

pub(super) struct Proposal {
    pub id: Uuid,
    owner: InspectionOwner,
    key: String,
    pub permission: Permission,
    pub proof: OnceLock<Proof>,
    pub passages: OnceLock<inspection::passages::Offer>,
}

#[derive(Default)]
pub(crate) struct Offers {
    proposal: Mutex<Option<Arc<Proposal>>>,
    pub(super) pages: super::pages::Views,
}

impl Offers {
    pub(super) fn start(&self, owner: InspectionOwner, key: String) -> Option<Arc<Proposal>> {
        let mut slot = self.proposal.lock().ok()?;
        let next = Arc::new(Proposal {
            id: Uuid::new_v4(),
            owner,
            key,
            permission: Permission::new(Instant::now()),
            proof: OnceLock::new(),
            passages: OnceLock::new(),
        });
        if let Some(previous) = slot.replace(Arc::clone(&next)) {
            previous.permission.retire();
        }
        Some(next)
    }

    pub(super) fn matching(
        &self,
        owner: &InspectionOwner,
        key: &str,
        id: Uuid,
    ) -> Option<Arc<Proposal>> {
        let slot = self.proposal.lock().ok()?;
        let proposal = slot.as_ref()?;
        (&proposal.owner == owner
            && proposal.key == key
            && proposal.id == id
            && proposal.permission.current())
        .then(|| Arc::clone(proposal))
    }

    pub(super) fn finish(&self, proposal: &Arc<Proposal>) {
        if let Ok(mut slot) = self.proposal.lock()
            && slot
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, proposal))
        {
            proposal.permission.retire();
            *slot = None;
        }
    }

    pub(crate) fn retire(&self) {
        self.pages.retire();
        if let Ok(mut slot) = self.proposal.lock()
            && let Some(previous) = slot.take()
        {
            previous.permission.retire();
        }
    }
}

pub(super) struct Confirmation<'a> {
    pub proposal: &'a Proposal,
    pub entries: &'a Entries,
}

impl inspection::Consent for Confirmation<'_> {
    fn current(&self) -> bool {
        self.proposal.permission.current() && self.proposal.owner.current(self.entries)
    }

    fn reserve(
        &self,
        write: &mut dyn FnMut() -> Result<(), Unconfirmed>,
    ) -> Result<(), Unconfirmed> {
        self.proposal
            .permission
            .reserve(|| self.proposal.owner.current(self.entries), write)
    }
}
