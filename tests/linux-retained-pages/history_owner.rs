//! Native-test host for an original protected fourth-layout history.
use super::*;
use crate::budget_file::linux::HistoryLayout;
use private_sqlite::{
    PantaFollowupCharge, PantaFollowupForget, PantaLateSettlement, PantaLiveSettlement,
    PreparedPair, PreparedRows, charge_panta_followup_fixture, forget_panta_followups_fixture,
    initialize_followup_panta_history_fixture, read_followup_panta_history_fixture,
    settle_panta_live_fixture, settle_removed_panta_followup_fixture,
};

pub(crate) struct HistoryOwner(ProtectedBudget);

fn finish<T>(
    result: PreparedPairResult<T>,
    refusal: Option<AccessError>,
    disputed: &AtomicBool,
) -> Result<T, AccessError> {
    match result {
        PreparedPairResult::CommittedCandidate(value) => Ok(value),
        PreparedPairResult::RolledBack => Err(refusal.unwrap_or(UNAVAILABLE)),
        PreparedPairResult::CheckOriginal => {
            disputed.store(true, Ordering::Release);
            Err(UNAVAILABLE)
        }
    }
}

fn domain<T>(
    rows: &PreparedRows<'_>,
    refusal: &Cell<Option<AccessError>>,
    callback: impl FnOnce(&Rows<'_>) -> Result<T, AccessError>,
) -> Result<T, PrivateStoreUnavailable> {
    callback(&Rows::Protected(rows)).map_err(|error| {
        refusal.set(Some(error));
        PrivateStoreUnavailable
    })
}

macro_rules! change_method {
    ($method:ident, $payload:ty, $adapter:ident) => {
        pub(crate) fn $method<T>(
            &self,
            before: impl FnOnce(&Rows<'_>) -> Result<$payload, AccessError>,
            after: impl FnOnce(&Rows<'_>) -> Result<T, AccessError>,
        ) -> Result<T, AccessError> {
            self.change(|pair, history, binding, refusal| {
                $adapter(
                    pair,
                    history,
                    binding,
                    |rows| domain(rows, refusal, before),
                    |rows| domain(rows, refusal, after),
                )
            })
        }
    };
}

impl HistoryOwner {
    pub(crate) fn create(
        profile: &Path,
        consent: Uuid,
        brief: Uuid,
        operation: &[u8; 32],
        now: i64,
        retained: &RetainedAdmission,
    ) -> Result<Self, AccessError> {
        let (root, layout) = ReviewRoot::pin_protected_review(profile)?;
        if layout != HistoryLayout::Missing {
            return Err(UNAVAILABLE);
        }
        let owner = Self(ProtectedBudget::create(profile, Arc::new(root))?);
        owner.change(|pair, history, binding, refusal| {
            initialize_followup_panta_history_fixture(pair, history, binding, &consent, |rows| {
                domain(rows, refusal, |rows| {
                    check_admission(rows, brief, operation, AttemptKind::Initial, now)?;
                    let origin = retained.admit(rows, consent, brief, operation, now)?;
                    ProtectedBudget::charge(rows, consent, brief, operation, now)?;
                    rows.execute(
                        "INSERT INTO collection_attempts(collection,consent,ordinal,origin) VALUES (?1,?2,1,?3)",
                        params![retained.collection.to_string(), consent.to_string(), &origin[..]],
                    )?;
                    validate_links(rows, *binding)
                })
            })
        })?;
        Ok(owner)
    }

    pub(crate) fn open(
        profile: &Path,
        binding: [u8; 32],
        writable: bool,
    ) -> Result<Self, AccessError> {
        let (root, layout) = ReviewRoot::pin_protected_review(profile)?;
        if layout != HistoryLayout::Protected {
            return Err(UNAVAILABLE);
        }
        let (history, guard) = ProtectedHistory::open_ordered(profile, Arc::new(root), writable)?;
        let owner = Self(ProtectedBudget {
            history,
            disputed: AtomicBool::new(false),
            writable,
        });
        if owner.binding() != binding {
            return Err(UNAVAILABLE);
        }
        owner.read_ordered(&guard, |_| Ok(()))?;
        Ok(owner)
    }

    pub(crate) fn binding(&self) -> [u8; 32] {
        self.0.binding()
    }

    fn read_ordered<T>(
        &self,
        guard: &ProviderDirectoryGuard,
        callback: impl FnOnce(&Rows<'_>) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        self.0.verify()?;
        let result = read_followup_panta_history_fixture(
            self.0.history.read_pair(guard)?,
            &self.0.history,
            &self.binding(),
            |rows| Ok(callback(&Rows::Protected(rows))),
        )
        .map_err(|_| UNAVAILABLE)?;
        self.0.history.read_pair(guard)?;
        result
    }

    pub(crate) fn read<T>(
        &self,
        callback: impl FnOnce(&Rows<'_>) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        let guard = self.0.order(false)?;
        self.read_ordered(&guard, callback)
    }

    fn change<T>(
        &self,
        change: impl FnOnce(
            PreparedPair<'_>,
            &ProtectedHistory,
            &[u8; 32],
            &Cell<Option<AccessError>>,
        ) -> PreparedPairResult<T>,
    ) -> Result<T, AccessError> {
        let guard = self.0.order(true)?;
        if !self.0.writable {
            return Err(UNAVAILABLE);
        }
        let refusal = Cell::new(None);
        let pair = self.0.history.write_pair(&guard)?;
        let result = change(pair, &self.0.history, &self.binding(), &refusal);
        // Keep the original close result decisive. An unsuccessful post-close
        // witness cannot release a candidate or permit a second use of this owner.
        if self.0.history.read_pair(&guard).is_err() {
            self.0.disputed.store(true, Ordering::Release);
            return Err(UNAVAILABLE);
        }
        finish(result, refusal.into_inner(), &self.0.disputed)
    }

    change_method!(charge, PantaFollowupCharge, charge_panta_followup_fixture);
    change_method!(settle, PantaLiveSettlement, settle_panta_live_fixture);
    change_method!(forget, PantaFollowupForget, forget_panta_followups_fixture);
    change_method!(
        settle_removed,
        PantaLateSettlement,
        settle_removed_panta_followup_fixture
    );

    /// The caller owns its one-use worker claim and performs exactly one
    /// immediate poll here. It must carry that same future outside this guard
    /// if pending. No response wait or second poll belongs in the callback.
    pub(crate) fn first_poll<T>(
        &self,
        check: impl FnOnce(&Rows<'_>) -> Result<(), AccessError>,
        poll: impl FnOnce() -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        let guard = self.0.order(false)?;
        self.read_ordered(&guard, |rows| {
            let outstanding: i64 = rows.query_row(
                "SELECT count(*) FROM attempts WHERE state='in_flight'",
                [],
                |row| row.get(0),
            )?;
            if outstanding != 1 {
                return Err(UNAVAILABLE);
            }
            check(rows)
        })?;
        let result = poll();
        self.0.history.read_pair(&guard)?;
        result
    }
}

#[cfg(test)]
#[path = "history_owner_tests.rs"]
mod tests;
