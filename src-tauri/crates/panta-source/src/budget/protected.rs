use super::{Rows, Settlement, check_admission, settle_rows};
use crate::{
    AccessError, AttemptKind,
    budget_file::linux::{ProtectedHistory, ProviderDirectoryGuard, ReviewRoot},
    retained_search::{
        RetainedAdmission,
        retained_settlement::{
            FirstCharge, FirstSendRead, FirstSettlement, RetainedForgetReview,
            RetainedForgetStatus, checked_first_send, has_removed_charge, prepare_forget,
            prepare_removed_settlement, settle_first_rows, validate_first_structure,
            validate_links, verify_first_settled, verify_forgotten, verify_removed_settlement,
        },
    },
};
use private_sqlite::{
    PreparedPairResult, PrivateStoreUnavailable, forget_panta_first, initialize_panta_history,
    read_panta_history, settle_removed_panta_first, write_panta_history,
};
use rusqlite::params;
use std::{
    cell::Cell,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use uuid::Uuid;

const UNAVAILABLE: AccessError = AccessError::LocalStateUnavailable;

pub(crate) struct ProtectedBudget {
    history: ProtectedHistory,
    disputed: AtomicBool,
    writable: bool,
}

impl ProtectedBudget {
    pub(crate) fn open(
        profile: &Path,
        root: Arc<ReviewRoot>,
        writable: bool,
    ) -> Result<Self, AccessError> {
        let (history, guard) = ProtectedHistory::open_ordered(profile, root, writable)?;
        let budget = Self {
            history,
            disputed: AtomicBool::new(false),
            writable,
        };
        budget.read_ordered(&guard, |_| Ok(()))?;
        Ok(budget)
    }

    pub(crate) fn create(profile: &Path, root: Arc<ReviewRoot>) -> Result<Self, AccessError> {
        Ok(Self {
            history: ProtectedHistory::create(profile, root)?,
            disputed: AtomicBool::new(false),
            writable: true,
        })
    }

    pub(crate) fn enable_writes(&mut self) -> Result<(), AccessError> {
        self.verify()?;
        if !self.writable {
            let guard = self.history.order(true)?;
            self.history = self.history.reopen_writable(&guard)?;
            self.writable = true;
        }
        Ok(())
    }

    pub(crate) fn binding(&self) -> [u8; 32] {
        self.history.binding()
    }

    pub(crate) fn verify(&self) -> Result<(), AccessError> {
        if self.disputed.load(Ordering::Acquire) {
            return Err(UNAVAILABLE);
        }
        self.history.verify()
    }

    pub(crate) fn verify_profile(&self, profile: &Path) -> Result<(), AccessError> {
        self.verify()?;
        self.history.verify_profile(profile)
    }

    pub(crate) fn read<T>(
        &self,
        read: impl FnOnce(&Rows<'_>) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        let guard = self.order(false)?;
        self.read_ordered(&guard, read)
    }

    fn order(&self, exclusive: bool) -> Result<ProviderDirectoryGuard, AccessError> {
        if self.disputed.load(Ordering::Acquire) {
            return Err(UNAVAILABLE);
        }
        self.history.order(exclusive)
    }

    fn read_ordered<T>(
        &self,
        guard: &ProviderDirectoryGuard,
        read: impl FnOnce(&Rows<'_>) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        self.verify()?;
        read_panta_history(
            self.history.read_pair(guard)?,
            &self.history,
            &self.binding(),
            |rows| {
                let rows = Rows::Protected(rows);
                Ok(validate_first_structure(&rows).and_then(|()| read(&rows)))
            },
        )?
    }

    fn read_accounting<T>(
        &self,
        read: impl FnOnce(&Rows<'_>) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        self.read(|rows| {
            validate_links(rows, self.binding())?;
            read(rows)
        })
    }

    pub(crate) fn validate_for_retention(&self) -> Result<(), AccessError> {
        self.read_accounting(|_| Ok(()))
    }

    pub(crate) fn check_start(
        &self,
        brief: Uuid,
        operation: &[u8; 32],
        now: i64,
        capacity: impl FnOnce(&Rows<'_>) -> Result<(), AccessError>,
    ) -> Result<(), AccessError> {
        self.read_accounting(|rows| {
            check_admission(rows, brief, operation, AttemptKind::Initial, now)?;
            capacity(rows)
        })
    }

    fn write<T>(
        &self,
        initialize: Option<Uuid>,
        change: impl FnOnce(&Rows<'_>) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        let guard = self.order(true)?;
        self.write_ordered(&guard, initialize, change)
    }

    fn write_ordered<T>(
        &self,
        guard: &ProviderDirectoryGuard,
        initialize: Option<Uuid>,
        change: impl FnOnce(&Rows<'_>) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        self.verify()?;
        if !self.writable {
            return Err(UNAVAILABLE);
        }
        let pair = self.history.write_pair(guard)?;
        let binding = self.binding();
        let mut refusal = None;
        let change = |rows: &private_sqlite::PreparedRows<'_>| {
            let rows = Rows::Protected(rows);
            (|| {
                if initialize.is_none() {
                    validate_links(&rows, binding)?;
                }
                let value = change(&rows)?;
                validate_links(&rows, binding)?;
                Ok(value)
            })()
            .map_err(|error| {
                refusal = Some(error);
                PrivateStoreUnavailable
            })
        };
        let result = if let Some(first) = initialize {
            initialize_panta_history(pair, &self.history, &binding, &first, change)
        } else {
            write_panta_history(pair, &self.history, &binding, change)
        };
        match result {
            PreparedPairResult::CommittedCandidate(value) => self.verify().map(|()| value),
            PreparedPairResult::RolledBack => Err(refusal.unwrap_or(UNAVAILABLE)),
            PreparedPairResult::CheckOriginal => {
                self.disputed.store(true, Ordering::Release);
                Err(UNAVAILABLE)
            }
        }
    }

    fn charge(
        rows: &Rows<'_>,
        consent: Uuid,
        brief: Uuid,
        operation: &[u8; 32],
        now: i64,
    ) -> Result<(), AccessError> {
        rows.execute(
            "INSERT INTO attempts(consent,brief,operation,started,state,retry_at,admission_version)
                VALUES (?1,?2,?3,?4,'in_flight',0,3)",
            params![consent.to_string(), brief.to_string(), &operation[..], now],
        )?;
        rows.execute("UPDATE provider SET last_clock=?1 WHERE singleton=1", [now])?;
        Ok(())
    }

    pub(crate) fn reserve(
        &self,
        consent: Uuid,
        brief: Uuid,
        operation: &[u8; 32],
        kind: AttemptKind,
        now: i64,
    ) -> Result<(), AccessError> {
        self.write(None, |rows| {
            check_admission(rows, brief, operation, kind, now)?;
            Self::charge(rows, consent, brief, operation, now)
        })
    }

    pub(crate) fn reserve_retained(
        &self,
        fresh: bool,
        consent: Uuid,
        brief: Uuid,
        operation: &[u8; 32],
        now: i64,
        retained: &RetainedAdmission,
    ) -> Result<(), AccessError> {
        self.write(fresh.then_some(consent), |rows| {
            check_admission(rows, brief, operation, AttemptKind::Initial, now)?;
            let origin = retained.admit(rows, consent, brief, operation, now)?;
            Self::charge(rows, consent, brief, operation, now)?;
            rows.execute(
                "INSERT INTO collection_attempts(collection,consent,ordinal,origin) VALUES (?1,?2,1,?3)",
                params![retained.collection.to_string(), consent.to_string(), &origin[..]],
            )?;
            Ok(())
        })
    }

    pub(crate) fn verify_before_transport(
        &self,
        consent: Uuid,
        brief: Uuid,
        operation: &[u8; 32],
    ) -> Result<(), AccessError> {
        self.read_accounting(|rows| {
            let committed: bool = rows.query_row(
                "SELECT EXISTS(SELECT 1 FROM attempts WHERE consent=?1 AND brief=?2 AND operation=?3
                    AND state='in_flight' AND admission_version=3
                    AND NOT EXISTS(SELECT 1 FROM collection_attempts WHERE consent=?1))",
                params![consent.to_string(), brief.to_string(), &operation[..]],
                |row| row.get(0),
            )?;
            if !committed {
                return Err(UNAVAILABLE);
            }
            Ok(())
        })
    }

    /// Keep the validated original snapshot through one synchronous handoff.
    /// The callback neither receives rows nor waits for a response.
    pub(crate) fn with_retained_send_read(
        &self,
        charge: &FirstCharge,
        wall_now: impl FnOnce() -> Result<i64, AccessError>,
        decide: impl FnOnce(&FirstSendRead) -> Result<(), AccessError>,
    ) -> Result<FirstSendRead, AccessError> {
        self.read_accounting(|rows| {
            let decision = checked_first_send(rows, self.binding(), charge, wall_now()?)?;
            decide(&decision)?;
            Ok(decision)
        })
    }

    pub(crate) fn forget_first(
        &self,
        review: &RetainedForgetReview,
    ) -> Result<RetainedForgetStatus, AccessError> {
        let guard = self.order(true)?;
        let writer = self.history.reopen_writable(&guard)?;
        let pair = writer.write_pair(&guard)?;
        let binding = self.binding();
        let result = forget_panta_first(
            pair,
            &writer,
            &binding,
            |rows| {
                let rows = Rows::Protected(rows);
                validate_links(&rows, binding).map_err(|_| PrivateStoreUnavailable)?;
                prepare_forget(&rows, binding, review).map_err(|_| PrivateStoreUnavailable)
            },
            |rows| {
                let rows = Rows::Protected(rows);
                validate_links(&rows, binding).map_err(|_| PrivateStoreUnavailable)?;
                verify_forgotten(&rows, binding, review).map_err(|_| PrivateStoreUnavailable)?;
                #[cfg(test)]
                crate::retained_search::retained_dispatch_tests::forget_transaction_barrier();
                Ok(())
            },
        );
        match result {
            PreparedPairResult::CommittedCandidate(()) | PreparedPairResult::CheckOriginal => Ok(
                if self
                    .read_ordered(&guard, |rows| verify_forgotten(rows, binding, review))
                    .is_ok()
                {
                    RetainedForgetStatus::Confirmed
                } else {
                    RetainedForgetStatus::Uncertain
                },
            ),
            PreparedPairResult::RolledBack => Err(UNAVAILABLE),
        }
    }

    pub(crate) fn settle_first(
        &self,
        charge: &FirstCharge,
        evidence: FirstSettlement,
        now: i64,
    ) -> Result<(), AccessError> {
        let guard = self.order(true)?;
        let binding = self.binding();
        let removed =
            self.read_ordered(&guard, |rows| has_removed_charge(rows, binding, charge))?;
        if removed {
            return self.settle_removed_first(&guard, charge, evidence, now);
        }
        let expected = self.write_ordered(&guard, None, |rows| {
            settle_first_rows(rows, binding, charge, evidence, now)
        })?;
        self.read_ordered(&guard, |rows| {
            verify_first_settled(rows, binding, charge, expected)
        })
    }

    fn settle_removed_first(
        &self,
        guard: &ProviderDirectoryGuard,
        charge: &FirstCharge,
        evidence: FirstSettlement,
        now: i64,
    ) -> Result<(), AccessError> {
        self.verify()?;
        let pair = self.history.write_pair(guard)?;
        let binding = self.binding();
        let expected = Cell::new(None);
        let result = settle_removed_panta_first(
            pair,
            &self.history,
            &binding,
            |rows| {
                let rows = Rows::Protected(rows);
                validate_links(&rows, binding).map_err(|_| PrivateStoreUnavailable)?;
                let (payload, proof) =
                    prepare_removed_settlement(&rows, binding, charge, evidence, now)
                        .map_err(|_| PrivateStoreUnavailable)?;
                expected.set(Some(proof));
                Ok(payload)
            },
            |rows| {
                let rows = Rows::Protected(rows);
                validate_links(&rows, binding).map_err(|_| PrivateStoreUnavailable)?;
                verify_removed_settlement(
                    &rows,
                    binding,
                    charge,
                    expected.get().ok_or(PrivateStoreUnavailable)?,
                )
                .map_err(|_| PrivateStoreUnavailable)
            },
        );
        match result {
            PreparedPairResult::CommittedCandidate(()) => {
                let expected = expected.get().ok_or(UNAVAILABLE)?;
                self.read_ordered(guard, |rows| {
                    verify_removed_settlement(rows, binding, charge, expected)
                })
            }
            PreparedPairResult::RolledBack => Err(UNAVAILABLE),
            PreparedPairResult::CheckOriginal => {
                self.disputed.store(true, Ordering::Release);
                Err(UNAVAILABLE)
            }
        }
    }

    pub(crate) fn settle(
        &self,
        consent: Uuid,
        settlement: Settlement,
        now: i64,
    ) -> Result<(), AccessError> {
        self.write(None, |rows| {
            let retained: bool = rows.query_row(
                "SELECT EXISTS(SELECT 1 FROM collection_attempts WHERE consent=?1)",
                [consent.to_string()],
                |row| row.get(0),
            )?;
            if retained {
                return Err(UNAVAILABLE);
            }
            settle_rows(rows, consent, settlement, now)
        })
    }
}
