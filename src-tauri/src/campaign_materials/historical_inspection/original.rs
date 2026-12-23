//! A fresh legacy Start must exclude an older writer through the custody commit.
use super::*;
use crate::saved_cv_inspection::contract::ReservationResult;
use rusqlite::{Connection, ffi};
use std::{fs, mem::MaybeUninit, os::fd::RawFd};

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

pub(in crate::campaign_materials) fn original_handle(db: &Connection) -> bool {
    let mut moved: std::ffi::c_int = -1;
    // SQLite owns the main file for this entire borrow. The control writes one int.
    let rc = unsafe {
        ffi::sqlite3_file_control(
            db.handle(),
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_HAS_MOVED,
            std::ptr::addr_of_mut!(moved).cast(),
        )
    };
    rc == ffi::SQLITE_OK && moved == 0
}

/// SQLite's Unix VFS owns a process lock on the byte following PENDING_BYTE.
/// The device printed for a lock can differ from a subvolume's file device.
/// Ask the kernel about the exact file directly, without acquiring a lock.
pub(in crate::campaign_materials) fn reserved_byte_held(identity: (u64, u64)) -> bool {
    const RESERVED_BYTE: libc::off_t = 0x4000_0001;
    // The descriptor number is observed, never borrowed as a Rust file or closed.
    // A descriptor disappearing or changing files during a check invalidates that check.
    let same_original = |fd: RawFd| {
        let mut metadata = MaybeUninit::<libc::stat>::uninit();
        // SAFETY: fstat checks the numeric descriptor and initializes this record on success.
        if unsafe { libc::fstat(fd, metadata.as_mut_ptr()) } != 0 {
            return false;
        }
        // SAFETY: the successful fstat above initialized the metadata.
        let metadata = unsafe { metadata.assume_init() };
        let inode = metadata.st_ino;
        // Some 32-bit Linux ABIs expose a narrower ino_t.
        #[cfg(target_pointer_width = "32")]
        let inode = u64::from(inode);
        (metadata.st_dev, inode) == identity
    };
    let Ok(entries) = fs::read_dir("/proc/self/fd") else {
        return false;
    };
    for entry in entries.take(4096).flatten() {
        let Some(fd) = entry.file_name().to_str().and_then(|s| s.parse().ok()) else {
            continue;
        };
        if !same_original(fd) {
            continue;
        }
        // An OFD conflict query sees even our own POSIX lock. F_GETLK would
        // ignore it. The first matching descriptor must pass every check.
        // SAFETY: Linux flock consists of integer fields. Input l_pid must be zero.
        let mut lock: libc::flock = unsafe { std::mem::zeroed() };
        lock.l_type = libc::F_WRLCK as _;
        lock.l_whence = libc::SEEK_SET as _;
        lock.l_start = RESERVED_BYTE;
        lock.l_len = 1;
        // SAFETY: the kernel checks fd and writes only the supplied flock.
        let rc = unsafe { libc::fcntl(fd, libc::F_OFD_GETLK, &mut lock) };
        return same_original(fd)
            && rc == 0
            && i32::from(lock.l_type) == libc::F_WRLCK
            && i32::from(lock.l_whence) == libc::SEEK_SET
            && lock.l_start == RESERVED_BYTE
            && lock.l_len == 1
            && lock.l_pid > 0
            && lock.l_pid as u32 == std::process::id();
    }
    false
}

#[cfg(test)]
#[path = "reservation_tests.rs"]
mod reservation_tests;
