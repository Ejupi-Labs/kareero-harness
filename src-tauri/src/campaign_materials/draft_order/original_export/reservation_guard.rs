//! Protect the original Materials claim during one inspection ledger transaction.
use super::*;
use crate::saved_cv_inspection::contract::{AdmissionReservation, ReservationResult, SavedBinding};

pub(crate) enum OriginalHoldError {
    Refused,
    Uncertain,
}

pub(crate) struct FirstReservationProof {
    original: Original,
    claimed: ClaimedDraft,
    claim: ClaimBinding,
    binding: SavedBinding,
}

impl FirstReservationProof {
    pub(crate) fn open(
        owner: &MaterialsOwner<'_>,
        entry: SavedCvEntry<'_>,
    ) -> Result<(Self, HistoricalSavedCv), Unconfirmed> {
        let original = Original::open(owner)?;
        let ledger = ExportLedger::open(owner, &original.object)?;
        let (claim, file, saved, claimed) = resolve(owner, &original, entry)?;
        ledger.verify(owner, &claim, &file)?;
        original.settled(owner)?;
        let proof = Self {
            original,
            claimed,
            claim,
            binding: saved.version.binding().clone(),
        };
        Ok((proof, saved))
    }

    /// The caller holds the actual inspection lock and checks other original
    /// identities without opening any source database. This callback is the
    /// single synchronous custody transaction, including its checked release.
    pub(crate) fn reserve(
        &self,
        owner: &MaterialsOwner<'_>,
        reservation: &AdmissionReservation,
        live: &dyn Fn() -> bool,
        commit: impl FnOnce(&dyn Fn() -> bool) -> ReservationResult,
    ) -> ReservationResult {
        if !reservation.request.valid()
            || !reservation.first_snapshot
            || reservation.request.intent.predecessor().is_some()
        {
            return ReservationResult::Refused;
        }
        match self.with_unchanged_materials(owner, &reservation.request.binding, live, commit) {
            Ok(reply) => reply,
            Err(OriginalHoldError::Refused) => ReservationResult::Refused,
            Err(OriginalHoldError::Uncertain) => ReservationResult::Uncertain,
        }
    }

    /// Keep a verified original under writer exclusion without ever changing Materials.
    /// The caller already owns the physical inspection lock. It must not open another
    /// handle to the Materials database while this critical section is live.
    pub(crate) fn with_unchanged_materials<T>(
        &self,
        owner: &MaterialsOwner<'_>,
        binding: &SavedBinding,
        live: &dyn Fn() -> bool,
        commit: impl FnOnce(&dyn Fn() -> bool) -> T,
    ) -> std::result::Result<T, OriginalHoldError> {
        use OriginalHoldError::*;
        if binding != &self.binding || !live() || self.original.settled(owner).is_err() {
            return Err(Refused);
        }
        let root = owner.workspace();
        // A writable pager can recover a hot journal during its initial reads.
        // Establish a real SHARED lock on this original before giving it a
        // chance to open, then keep that lock until our RESERVED byte is held.
        let Ok((mut reader, witness)) = career_document_db::open_initialized_read(root, FILE)
        else {
            return Err(Refused);
        };
        if self.original.binding(owner, &witness).is_err() || !original_handle(&reader) {
            return Err(Refused);
        }
        let Ok(shared) = reader.transaction() else {
            return Err(Refused);
        };
        if shared
            .query_row("SELECT 1 FROM sqlite_schema LIMIT 1", [], |_| Ok(()))
            .is_err()
            || shared.is_autocommit()
            || !original_handle(&shared)
            || career_document_db::check_read_snapshot(&witness, root, FILE).is_err()
        {
            return Err(Refused);
        }
        let Ok(Some(mut bound)) =
            career_document_db::open_for_reservation(root, FILE, StoreKind::Materials)
        else {
            return Err(Refused);
        };
        if self.original.binding(owner, &bound.witness).is_err()
            || bound.recheck().is_err()
            || !original_handle(&bound.db)
            || !live()
        {
            return Err(Refused);
        }
        #[cfg(test)]
        materials_progress("BEGIN");
        let Ok(tx) = bound
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        else {
            #[cfg(test)]
            materials_progress("REFUSED");
            return Err(Refused);
        };
        let intact = || {
            live()
                && self.original.binding(owner, &bound.witness).is_ok()
                && career_document_db::check_read_snapshot(&bound.witness, root, FILE).is_ok()
                && original_handle(&tx)
                && reserved_byte_held(self.original.current.1)
                && !tx.is_autocommit()
                && tx.total_changes() == 0
        };
        let reader_ended = shared.rollback().is_ok();
        let reader_closed = reader.close().is_ok();
        let held = reader_ended && reader_closed && intact();
        #[cfg(test)]
        if held {
            materials_progress("HELD");
        }
        let result = if !reader_ended || !reader_closed {
            Err(Uncertain)
        } else if held
            && storage_schema::recognize(&tx).is_ok_and(|schema| schema.has_cv_drafts())
            && historical_file::claimed_in_snapshot(&tx, &self.claimed.input).is_ok_and(|claim| {
                claim.is_some_and(|claim| {
                    claim == self.claimed
                        && ClaimBinding::new(&claim.input, &claim.material)
                            .is_ok_and(|identity| identity == self.claim)
                })
            })
            && intact()
        {
            let reply = commit(&intact);
            if intact() { Ok(reply) } else { Err(Uncertain) }
        } else {
            Err(Refused)
        };
        let rolled_back = tx.rollback().is_ok();
        let bound_current = bound.recheck().is_ok();
        let closed = bound.db.close().is_ok();
        if rolled_back && bound_current && closed && live() && self.original.settled(owner).is_ok()
        {
            result
        } else {
            Err(Uncertain)
        }
    }
}

#[cfg(test)]
fn materials_progress(point: &str) {
    use std::io::Write;
    println!("RESERVATION MATERIALS {point}");
    std::io::stdout().flush().unwrap();
    #[cfg(target_os = "linux")]
    crate::saved_cv_inspection::native_custody::bound_reservation_actor::observe(point, None);
}
