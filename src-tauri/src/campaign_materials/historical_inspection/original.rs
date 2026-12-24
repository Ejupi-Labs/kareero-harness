//! A fresh legacy Start must exclude an older writer through the custody commit.
use super::*;
use crate::{
    career_document_db::{original_handle, reserved_byte_held},
    saved_cv_inspection::contract::ReservationResult,
};

impl OriginalMaterials {
    /// All other source reads are complete. The caller owns the inspection lock.
    /// The callback may enter only the separate custody ledger, never another source.
    pub(crate) fn reserve(
        &self,
        root: &Path,
        proof: &LegacySaveProof,
        commit: impl FnOnce(&dyn Fn() -> bool) -> ReservationResult,
    ) -> ReservationResult {
        use ReservationResult::*;

        if proof.binding.review != review_key(&self.review)
            || proof.binding.opportunity.goal_id != self.goal.to_string()
            || proof.binding.file_version_id != self.document.file_version_id
            || proof.binding.content_digest != self.document.content_digest
            || proof.binding.byte_length != u64::from(self.document.byte_length)
            || Uuid::parse_str(&self.stored.token).ok() != Some(proof.token)
            || StoreFile::bind(root, FILE, true)
                .and_then(|file| file.witness())
                .ok()
                != Some(proof.materials)
        {
            #[cfg(test)]
            crate::career_document_db::tests::reservation_probe::observed("identity refused");
            return Refused;
        }
        // A writable pager may recover a hot journal on its first query or
        // BEGIN. Acquire a real read transaction on the same original first.
        // A read-only pager refuses hot recovery. On the bundled Unix VFS its
        // SHARED lock excludes every EXCLUSIVE spill or recovery, including
        // from our own writable connection, until BEGIN IMMEDIATE succeeds.
        #[cfg(test)]
        crate::campaign_materials::draft_order::tests::pause_at(
            root,
            "before-original-shared-reader",
        );
        let Ok((mut reader, witness)) = career_document_db::open_initialized_read(root, FILE)
        else {
            #[cfg(test)]
            crate::career_document_db::tests::reservation_probe::observed("read refused");
            return Refused;
        };
        if witness.witness().ok() != Some(proof.materials) || !original_handle(&reader) {
            return Refused;
        }
        let Ok(shared) = reader.transaction() else {
            return Refused;
        };
        #[cfg(test)]
        crate::campaign_materials::draft_order::tests::pause_at(
            root,
            "before-original-shared-read",
        );
        if shared
            .query_row("SELECT 1 FROM sqlite_schema LIMIT 1", [], |_| Ok(()))
            .is_err()
            || shared.is_autocommit()
            || !original_handle(&shared)
            || career_document_db::check_read_snapshot(&witness, root, FILE).is_err()
        {
            return Refused;
        }
        let Ok(Some(mut bound)) =
            career_document_db::open_for_reservation(root, FILE, StoreKind::Materials)
        else {
            return Refused;
        };
        if bound.witness.witness().ok() != Some(proof.materials)
            || bound.recheck().is_err()
            || !original_handle(&bound.db)
        {
            return Refused;
        }
        #[cfg(test)]
        crate::campaign_materials::draft_order::tests::pause_at(
            root,
            "before-original-materials-begin",
        );
        let Ok(tx) = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
        else {
            #[cfg(test)]
            crate::career_document_db::tests::reservation_probe::observed(
                "materials transaction refused",
            );
            return Refused;
        };
        let entry = LegacyEntry {
            goal: self.goal,
            review: &self.review,
            document: &self.document,
        };
        let intact = || {
            bound.witness.witness().ok() == Some(proof.materials)
                && career_document_db::check_read_snapshot(&bound.witness, root, FILE).is_ok()
                && original_handle(&tx)
                && reserved_byte_held(proof.materials.1)
                && !tx.is_autocommit()
                && tx.total_changes() == 0
        };
        // The same SQLite VFS defers the reader's physical close as needed.
        // Confirm the writable handle still owns the kernel reservation below.
        let read_ended = shared.rollback().is_ok();
        let reader_closed = reader.close().is_ok();
        let result = if !read_ended || !reader_closed {
            Uncertain
        } else if intact()
            && material_in_snapshot(&tx, entry, true).is_ok_and(|stored| stored == self.stored)
            && intact()
        {
            #[cfg(test)]
            crate::career_document_db::tests::reservation_probe::observed("original verified");
            let reply = commit(&intact);
            if intact() { reply } else { Uncertain }
        } else {
            Refused
        };
        // No inspection witness or snapshot may be published until release succeeds.
        let rolled_back = tx.rollback().is_ok();
        let rechecked = bound.recheck().is_ok();
        let closed = bound.db.close().is_ok();
        if rolled_back && rechecked && closed {
            result
        } else {
            Uncertain
        }
    }
}

#[cfg(test)]
#[path = "reservation_tests.rs"]
mod reservation_tests;
