//! Exact readback and checked writes inside the ordinary inspection child.
use super::super::{
    PassageAppend, PassageClaim, PassageConfirmation, PassagePositions, bound_publication,
    ledger_head, read_stored_entry,
};
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::workspace_birth::MaterialsOwner,
    saved_cv_inspection::contract::{
        AdmissionLockWitness, INSPECTION_LOCK_FILE, ReservationPhase, ReservedAdmission, valid_id,
    },
    store_file::Witness,
};
use crate::{
    campaign_materials::draft_order::{
        original_export::reservation_guard::FirstReservationProof,
        saved_binding::required_passages::{InspectionPassageEvidence, MatchedPassages},
    },
    saved_cv_inspection::contract::{
        AdmissionReservation, PassageCommitment, ReservationResult, sha256,
    },
};
use std::os::unix::fs::FileExt;

#[path = "recorded_snapshot.rs"]
pub(in crate::saved_cv_inspection::native_custody) mod publication;

#[path = "recorded_launch.rs"]
mod launch;
pub(crate) use launch::{LaunchConfiguration, claim_recorded_child};

#[cfg(all(
    target_arch = "aarch64",
    any(test, feature = "cv-inspection-workspace")
))]
#[path = "recorded_result.rs"]
mod pages;
#[cfg(all(
    target_arch = "aarch64",
    any(test, feature = "cv-inspection-workspace")
))]
pub(crate) use pages::read_recorded_page_child;
#[cfg(all(
    target_arch = "aarch64",
    any(test, feature = "cv-inspection-workspace")
))]
pub(crate) use pages::{PagePublication, WorkerPublication, publish_recorded_pages_child};

const LOCK: &CStr = c"saved-cv-inspection.lock";

struct Child<'a> {
    workspace: &'a File,
    path: &'a Path,
    parent: ObjectWitness,
    directory: &'a File,
    provision: &'a File,
    expected: &'a ChildWitnesses,
    profile: super::super::InspectionProfile,
    watch: Watch,
    live: &'a dyn Fn() -> bool,
    lost: Cell<bool>,
    lock_changes: Cell<bool>,
    ledger_changes: Cell<bool>,
    journal_open: Cell<bool>,
    publication_events: Cell<publication::Events>,
    publishing: Cell<bool>,
    launch_events: Cell<publication::LaunchEvents>,
    launching: Cell<bool>,
    #[cfg(all(
        target_arch = "aarch64",
        any(test, feature = "cv-inspection-workspace")
    ))]
    result_present: Cell<bool>,
    #[cfg(all(
        target_arch = "aarch64",
        any(test, feature = "cv-inspection-workspace")
    ))]
    result_moving: Cell<bool>,
    #[cfg(all(
        target_arch = "aarch64",
        any(test, feature = "cv-inspection-workspace")
    ))]
    result_cookie: Cell<Option<u32>>,
}

impl Child<'_> {
    fn current(&self) -> Result<()> {
        require(!self.lost.get() && (self.live)())?;
        let result = (|| {
            workspace_current(self.workspace, self.path, &self.parent)?;
            require(original(self.directory, true)? == self.expected.child)?;
            require(original(self.provision, false)? == self.expected.provision)?;
            named(self.workspace, CHILD_NAME, &self.expected.child, true)?;
            named(
                self.directory,
                PROVISION_NAME,
                &self.expected.provision,
                false,
            )?;
            named(self.directory, LEDGER_NAME, &self.expected.ledger, false)?;
            require(manifest(self.provision)? == self.profile.record)?;
            let events = |mask, cookie, name: &[u8]| {
                #[cfg(all(
                    target_arch = "aarch64",
                    any(test, feature = "cv-inspection-workspace")
                ))]
                if name == pages::RESULT_LEAF.to_bytes() && self.result_moving.get() {
                    if self.result_present.get() || !pages::arrival(mask, cookie) {
                        return false;
                    }
                    self.result_present.set(true);
                    self.result_cookie.set(Some(cookie));
                    return true;
                }
                if self.launching.get() && name == publication::LAUNCH_WITNESS.to_bytes() {
                    let mut events = self.launch_events.get();
                    let accepted = events.observe(mask, cookie);
                    self.launch_events.set(events);
                    return accepted;
                }
                if self.publishing.get()
                    && [
                        publication::WITNESS,
                        publication::SNAPSHOT,
                        publication::TEMPORARY,
                    ]
                    .iter()
                    .any(|leaf| leaf.to_bytes() == name)
                {
                    let mut events = self.publication_events.get();
                    let accepted = events.observe(mask, cookie, name);
                    self.publication_events.set(events);
                    return accepted;
                }
                if cookie != 0 {
                    return false;
                }
                if name == LOCK.to_bytes() && self.lock_changes.get() {
                    return matches!(
                        mask,
                        libc::IN_CREATE | libc::IN_MODIFY | libc::IN_CLOSE_WRITE
                    );
                }
                if !self.ledger_changes.get() {
                    return false;
                }
                if name == LEDGER_NAME.to_bytes() {
                    return matches!(mask, libc::IN_MODIFY | libc::IN_CLOSE_WRITE);
                }
                if name != JOURNAL {
                    return false;
                }
                match mask {
                    libc::IN_CREATE if !self.journal_open.get() => self.journal_open.set(true),
                    libc::IN_DELETE if self.journal_open.get() => self.journal_open.set(false),
                    libc::IN_MODIFY | libc::IN_CLOSE_WRITE | libc::IN_ATTRIB
                        if self.journal_open.get() => {}
                    _ => return false,
                }
                true
            };
            self.watch.drain(events)?;
            let root = self.profile.root();
            let lock = !super::super::leaf_absent(root, INSPECTION_LOCK_FILE);
            let journal = !super::super::leaf_absent(root, std::str::from_utf8(JOURNAL).checked()?);
            require(journal == self.journal_open.get())?;
            let mut leaves = vec![LEAF, PROVISION];
            if lock {
                leaves.push(INSPECTION_LOCK_FILE);
            }
            if journal && self.ledger_changes.get() {
                leaves.push(std::str::from_utf8(JOURNAL).checked()?);
            }
            let publication = self.publication_events.get();
            if publication.witness_present() {
                leaves.push(publication::WITNESS.to_str().checked()?);
            }
            if publication.temporary_present() {
                leaves.push(publication::TEMPORARY.to_str().checked()?);
            }
            if publication == publication::Events::Published {
                leaves.push(publication::SNAPSHOT.to_str().checked()?);
            }
            if self.launch_events.get() != publication::LaunchEvents::Absent {
                leaves.push(publication::LAUNCH_WITNESS.to_str().checked()?);
            }
            #[cfg(all(
                target_arch = "aarch64",
                any(test, feature = "cv-inspection-workspace")
            ))]
            if self.result_present.get() {
                leaves.push(pages::RESULT_LEAF.to_str().checked()?);
            }
            exact_names(self.directory, &leaves)?;
            require((self.live)())
        })();
        if result.is_err() {
            self.lost.set(true);
        }
        result
    }
}

fn manifest(file: &File) -> Result<ProvisionRecord> {
    let mut bytes = vec![0; 1025];
    let length = file.read_at(&mut bytes, 0).checked()?;
    bytes.truncate(length);
    require(length <= 1024)?;
    let record: ProvisionRecord = serde_json::from_slice(&bytes).checked()?;
    require(serde_json::to_vec(&record).checked()? == bytes)?;
    Ok(record)
}

fn with_child<T>(
    workspace: &File,
    path: &Path,
    generation: Uuid,
    expected: &ChildWitnesses,
    current: &dyn Fn() -> bool,
    action: impl FnOnce(&Child<'_>) -> Result<T>,
) -> Result<T> {
    with_child_for_read(
        workspace, path, generation, expected, current, false, action,
    )
}

fn with_child_for_read<T>(
    workspace: &File,
    path: &Path,
    generation: Uuid,
    expected: &ChildWitnesses,
    current: &dyn Fn() -> bool,
    allow_recorded: bool,
    action: impl FnOnce(&Child<'_>) -> Result<T>,
) -> Result<T> {
    require(current() && v4(generation))?;
    let parent = original(workspace, true)?;
    let root = path.join(CHILD);
    let directory = open_at(workspace, CHILD_NAME, DIRECTORY).checked()?;
    with_file(directory, |directory| {
        let watch = Watch::new(directory)?;
        (|| {
            let provision = open_at(directory, PROVISION_NAME, libc::O_RDONLY).checked()?;
            with_file(provision, |provision| {
                let record = manifest(provision)?;
                let named_provision = StoreFile::bind(&root, PROVISION, true).checked()?;
                let named_ledger = StoreFile::bind(&root, LEAF, true).checked()?;
                let ledger = open_at(directory, LEDGER_NAME, libc::O_PATH).checked()?;
                with_file(ledger, |ledger| {
                    require(
                        original(ledger, false)? == expected.ledger
                            && ledger.metadata().checked()?.len() <= LEDGER_LIMIT
                            && matches!(record.version, VERSION | passages::VERSION)
                            && record.generation == generation
                            && named_provision.matches_handle(provision).checked()?
                            && named_provision.witness().checked()? == record.provision
                            && named_ledger.matches_handle(ledger).checked()?
                            && named_ledger.witness().checked()? == record.ledger
                            && record.provision.0 == record.ledger.0,
                    )
                })?;
                // The exact ledger's name and parent watches stay live. Close
                // this O_PATH descriptor before the actual SQLite pager is
                // entered: the kernel reservation probe must see its usable
                // data descriptor, not this observation-only descriptor.
                let published = allow_recorded
                    && record.version == passages::VERSION
                    && !super::super::leaf_absent(&root, publication::WITNESS.to_str().checked()?)
                    && !super::super::leaf_absent(&root, publication::SNAPSHOT.to_str().checked()?);
                let claimed = published
                    && !super::super::leaf_absent(
                        &root,
                        publication::LAUNCH_WITNESS.to_str().checked()?,
                    );
                #[cfg(all(
                    target_arch = "aarch64",
                    any(test, feature = "cv-inspection-workspace")
                ))]
                let result = claimed
                    && !super::super::leaf_absent(&root, pages::RESULT_LEAF.to_str().checked()?);
                let child = Child {
                    workspace,
                    path,
                    parent,
                    directory,
                    provision,
                    expected,
                    profile: super::super::InspectionProfile { root, record },
                    watch,
                    live: current,
                    lost: Cell::new(false),
                    lock_changes: Cell::new(false),
                    ledger_changes: Cell::new(false),
                    journal_open: Cell::new(false),
                    publication_events: Cell::new(if published {
                        publication::Events::Published
                    } else {
                        publication::Events::Empty
                    }),
                    publishing: Cell::new(false),
                    launching: Cell::new(false),
                    #[cfg(all(
                        target_arch = "aarch64",
                        any(test, feature = "cv-inspection-workspace")
                    ))]
                    result_present: Cell::new(result),
                    #[cfg(all(
                        target_arch = "aarch64",
                        any(test, feature = "cv-inspection-workspace")
                    ))]
                    result_moving: Cell::new(false),
                    #[cfg(all(
                        target_arch = "aarch64",
                        any(test, feature = "cv-inspection-workspace")
                    ))]
                    result_cookie: Cell::new(None),
                    launch_events: Cell::new(if claimed {
                        publication::LaunchEvents::Ready
                    } else {
                        publication::LaunchEvents::Absent
                    }),
                };
                let result = child.current().and_then(|_| action(&child));
                let checked = child.current();
                let closed = child.watch.close();
                result.and_then(|value| {
                    checked?;
                    closed?;
                    Ok(value)
                })
            })
        })()
    })
}

fn nonce(file: &File) -> Result<Uuid> {
    let mut bytes = [0; 17];
    require(file.read_at(&mut bytes, 0).checked()? == 16)?;
    let nonce = Uuid::from_slice(&bytes[..16]).checked()?;
    require(v4(nonce))?;
    Ok(nonce)
}

fn lock_identity(child: &Child<'_>, file: &File) -> Result<Witness> {
    let named = StoreFile::bind(child.profile.root(), INSPECTION_LOCK_FILE, true).checked()?;
    require(named.matches_handle(file).checked()?)?;
    let witness = named.witness().checked()?;
    require(witness.0 == child.profile.record.ledger.0)?;
    Ok(witness)
}

fn held_flock(file: &File) -> bool {
    // The FLOCK record belongs to this open file description, not another
    // process that could have acquired the same filename after a loss.
    let pid = std::process::id().to_string();
    fs::read_to_string(format!("/proc/self/fdinfo/{}", file.as_raw_fd())).is_ok_and(|info| {
        info.lines()
            .filter(|line| line.starts_with("lock:"))
            .any(|line| {
                let fields: Vec<_> = line.split_whitespace().collect();
                fields.len() == 9
                    && fields[2..6] == ["FLOCK", "ADVISORY", "WRITE", &pid]
                    && fields[7..] == ["0", "EOF"]
            })
    })
}

fn with_lock_mode<T>(
    child: &Child<'_>,
    create: bool,
    action: impl FnOnce(AdmissionLockWitness, &dyn Fn() -> bool, bool) -> Result<T>,
) -> Result<T> {
    child.current()?;
    let absent = super::super::leaf_absent(child.profile.root(), INSPECTION_LOCK_FILE);
    require(!absent || create)?;
    child.lock_changes.set(absent);
    // An existing nonce needs only read access. Opening a competing lock
    // write-capable would emit CLOSE_WRITE when its failed flock is closed,
    // falsely poisoning the real winner's continuity watch.
    let flags = if absent {
        libc::O_RDWR | libc::O_CREAT | libc::O_EXCL
    } else {
        libc::O_RDONLY
    };
    let mut file = open_at(child.directory, LOCK, flags).checked()?;
    let outcome = (|| {
        let identity = lock_identity(child, &file)?;
        file.try_lock().checked()?;
        require(held_flock(&file))?;
        if absent {
            require(file.metadata().checked()?.len() == 0)?;
            file.write_all(Uuid::new_v4().as_bytes()).checked()?;
            file.sync_all().checked()?;
            child.directory.sync_all().checked()?;
        }
        let witness = AdmissionLockWitness {
            file: identity,
            nonce: nonce(&file)?,
        };
        child.current()?;
        child.lock_changes.set(false);
        let current = || {
            child.current().is_ok()
                && lock_identity(child, &file) == Ok(identity)
                && nonce(&file) == Ok(witness.nonce)
                && held_flock(&file)
        };
        require(current())?;
        let value = action(witness, &current, absent);
        let checked = current();
        let released = file.unlock().checked();
        require(checked)?;
        released?;
        value
    })();
    // Closing a write-capable guard emits CLOSE_WRITE without changing bytes.
    let checked = child.current();
    let closed = close(file);
    let watch = child.watch.drain(|mask, cookie, name| {
        cookie == 0 && name == LOCK.to_bytes() && mask == libc::IN_CLOSE_WRITE
    });
    child.lock_changes.set(false);
    let final_check = child.current();
    outcome.and_then(|value| {
        checked?;
        closed?;
        watch?;
        final_check?;
        Ok(value)
    })
}

/// Every component is rejoined when the enclosing workspace seal is released.
#[derive(Eq, PartialEq)]
#[cfg_attr(test, derive(Clone, Debug))]
pub(crate) struct UnpublishedReservation {
    child: ChildWitnesses,
    provision: ProvisionRecord,
    entry: ReservedAdmission,
}

impl UnpublishedReservation {
    pub(crate) fn reservation(&self) -> &AdmissionReservation {
        &self.entry.reservation
    }
}

fn read_unpublished_ledger(
    child: &Child<'_>,
    saved: &VerifiedSavedVersion,
    locked: (AdmissionLockWitness, Option<&MatchedPassages>),
    retained: Option<&[passages::StoredPassage]>,
    intact: &dyn Fn() -> bool,
) -> Result<SettledInspection> {
    let root = child.profile.root();
    let provision = &child.profile.record;
    let (lock, matched) = locked;
    let mut bound = career_document_db::open_inspection_custody_read(root, LEAF)
        .checked()?
        .ok_or(CustodyUnavailable)?;
    let result = (|| {
        require(bound.witness.witness().checked()? == provision.ledger && intact())?;
        let tx = bound.db.transaction().checked()?;
        require(career_document_db::original_handle(&tx))?;
        let (count, first) = ledger_head(&tx, provision)?;
        let passages = if provision.version == passages::VERSION {
            passage_state(&tx, child, Some(lock), false)?.1
        } else {
            Vec::new()
        };
        require(retained.is_none_or(|rows| rows == passages.as_slice()))?;
        if provision.version == passages::VERSION && count == 0 && !passages.is_empty() {
            require(first.is_none() && career_document_db::original_handle(&tx) && intact())?;
            tx.commit().checked()?;
            career_document_db::check_read_snapshot(&bound.witness, root, LEAF).checked()?;
            bound.recheck().checked()?;
            return Ok(SettledInspection::Uninspected);
        }
        let first = first
            .filter(|first| valid_id(first))
            .ok_or(CustodyUnavailable)?;
        require(count == 1)?;
        let entry = read_stored_entry::<()>(&tx, "ordinal=1 AND operation=?1", &first, provision)?
            .ok_or(CustodyUnavailable)?;
        require(entry.proof.is_none())?;
        if let Some(expected) = &entry.value.reservation.passage_commitment {
            let matched = matched
                .filter(|matched| matched.binds_saved(saved))
                .ok_or(CustodyUnavailable)?;
            require(current_commitment(matched, provision.generation, &passages)? == *expected)?;
        }
        let integrity: String = tx
            .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
            .checked()?;
        require(integrity == "ok")?;
        InspectionStore::new(root, None)
            .check_unpublished_first(saved, &entry.value, lock)
            .checked()?;
        require(career_document_db::original_handle(&tx) && intact())?;
        tx.commit().checked()?;
        career_document_db::check_read_snapshot(&bound.witness, root, LEAF).checked()?;
        bound.recheck().checked()?;
        Ok(SettledInspection::Reserved(Box::new(
            UnpublishedReservation {
                child: child.expected.clone(),
                provision: provision.clone(),
                entry: entry.value,
            },
        )))
    })();
    let closed = bound.db.close().checked();
    let value = result?;
    closed?;
    Ok(value)
}

#[derive(Clone, Eq, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct RecordedReservation {
    child: ChildWitnesses,
    provision: ProvisionRecord,
    reservation: AdmissionReservation,
    completion: bound_publication::Completion<ObjectWitness>,
    claim: Option<bound_publication::LaunchClaim<ObjectWitness>>,
    #[cfg(all(
        target_arch = "aarch64",
        any(test, feature = "cv-inspection-workspace")
    ))]
    pub(crate) passages: InspectionPassageEvidence,
    #[cfg(all(
        target_arch = "aarch64",
        any(test, feature = "cv-inspection-workspace")
    ))]
    result: Option<pages::ResultEnvelope>,
}

impl RecordedReservation {
    pub(crate) fn reservation(&self) -> &AdmissionReservation {
        &self.reservation
    }

    pub(crate) fn is_launch_claimed(&self) -> bool {
        self.claim.is_some()
    }

    #[cfg(all(
        target_arch = "aarch64",
        any(test, feature = "cv-inspection-workspace")
    ))]
    pub(crate) fn has_verified_result(&self) -> bool {
        self.result.is_some()
    }

    #[cfg(all(
        target_arch = "aarch64",
        any(test, feature = "cv-inspection-workspace")
    ))]
    pub(crate) fn verified_text(
        &self,
    ) -> Option<&crate::saved_cv_inspection::contract::TextEvidence> {
        self.result.as_ref().map(|result| &result.text)
    }

    #[cfg(all(
        target_arch = "aarch64",
        any(test, feature = "cv-inspection-workspace")
    ))]
    pub(crate) fn verified_pages(&self) -> Option<&crate::saved_cv_inspection::contract::PageSet> {
        self.result.as_ref().map(|result| &result.pages)
    }
}

fn first_snapshot(reservation: &AdmissionReservation) -> Result<Vec<u8>> {
    InspectionStore::confirmed_first_snapshot(reservation).checked()
}

fn read_recorded_ledger(
    child: &Child<'_>,
    saved: &VerifiedSavedVersion,
    lock: AdmissionLockWitness,
    matched: Option<&MatchedPassages>,
    intact: &dyn Fn() -> bool,
    observe: &dyn Fn(&File) -> bool,
) -> Result<SettledInspection> {
    let root = child.profile.root();
    let provision = &child.profile.record;
    let matched = matched
        .filter(|matched| matched.binds_saved(saved))
        .ok_or(CustodyUnavailable)?;
    let mut bound = career_document_db::open_inspection_custody_read(root, LEAF)
        .checked()?
        .ok_or(CustodyUnavailable)?;
    let result = (|| {
        require(
            provision.version == passages::VERSION
                && bound.witness.witness().checked()? == provision.ledger
                && intact(),
        )?;
        let tx = bound.db.transaction().checked()?;
        require(career_document_db::original_handle(&tx))?;
        let (count, first) = ledger_head(&tx, provision)?;
        require(count == 1)?;
        let first = first
            .filter(|first| valid_id(first))
            .ok_or(CustodyUnavailable)?;
        let reservation = bound_publication::recorded_reservation(&tx, &first)?;
        require(
            super::super::valid_reservation(&reservation, provision)
                && reservation.request.binding == *saved.binding()
                && reservation.lock == lock,
        )?;
        let rows = passages::read_ledger(&tx, provision.generation)?;
        require(rows.iter().all(|row| row.lock == lock))?;
        let evidence = current_passage_evidence(matched, provision.generation, &rows)?;
        require(Some(evidence.commitment().checked()?) == reservation.passage_commitment)?;
        let publication = bound_publication::read_publication::<ObjectWitness>(
            &tx,
            provision.generation,
            &reservation,
        )?
        .ok_or(CustodyUnavailable)?;
        let snapshot = first_snapshot(&reservation)?;
        let digest = sha256(&serde_json::to_vec(&reservation).checked()?);
        publication::check_first_snapshot_observed(
            child.directory,
            &publication.completion,
            reservation.store_witness,
            &digest,
            &snapshot,
            observe,
        )?;
        match &publication.claim {
            Some(claim) => {
                require(child.launch_events.get() == publication::LaunchEvents::Ready)?;
                publication::check_launch_witness(child.directory, claim, observe)?;
            }
            None => require(child.launch_events.get() == publication::LaunchEvents::Absent)?,
        }
        #[cfg(not(all(
            target_arch = "aarch64",
            any(test, feature = "cv-inspection-workspace")
        )))]
        require(publication.result.is_none())?;
        #[cfg(all(
            target_arch = "aarch64",
            any(test, feature = "cv-inspection-workspace")
        ))]
        let result = match &publication.result {
            Some(result) => {
                require(child.result_present.get())?;
                Some(pages::read_result(
                    child,
                    provision.generation,
                    &reservation,
                    &publication.completion,
                    publication.claim.as_ref().ok_or(CustodyUnavailable)?,
                    result,
                    observe,
                )?)
            }
            None => {
                require(!child.result_present.get())?;
                None
            }
        };
        let integrity: String = tx
            .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
            .checked()?;
        require(integrity == "ok" && career_document_db::original_handle(&tx) && intact())?;
        tx.commit().checked()?;
        career_document_db::check_read_snapshot(&bound.witness, root, LEAF).checked()?;
        bound.recheck().checked()?;
        Ok(RecordedReservation {
            child: child.expected.clone(),
            provision: provision.clone(),
            reservation,
            completion: publication.completion,
            claim: publication.claim,
            #[cfg(all(
                target_arch = "aarch64",
                any(test, feature = "cv-inspection-workspace")
            ))]
            passages: evidence,
            #[cfg(all(
                target_arch = "aarch64",
                any(test, feature = "cv-inspection-workspace")
            ))]
            result,
        })
    })();
    let closed = bound.db.close().checked();
    let proof = result?;
    closed?;
    require(intact())?;
    Ok(SettledInspection::Recorded(Box::new(proof)))
}

pub(super) fn read_unpublished_child(
    workspace: &File,
    path: &Path,
    generation: Uuid,
    expected: &ChildWitnesses,
    (saved, matched): (&VerifiedSavedVersion, Option<&MatchedPassages>),
    current: &dyn Fn() -> bool,
    observe_lock: &dyn Fn(&File) -> bool,
) -> Result<SettledInspection> {
    with_child_for_read(
        workspace,
        path,
        generation,
        expected,
        current,
        matched.is_some(),
        |child| {
            with_file(
                open_at(child.directory, LOCK, libc::O_RDONLY).checked()?,
                |lock| {
                    let file = lock_identity(child, lock)?;
                    lock.try_lock().checked()?;
                    let witness = AdmissionLockWitness {
                        file,
                        nonce: nonce(lock)?,
                    };
                    let intact = || {
                        child.current().is_ok()
                            && held_flock(lock)
                            && lock_identity(child, lock) == Ok(witness.file)
                            && nonce(lock) == Ok(witness.nonce)
                    };
                    let result = (|| {
                        require(observe_lock(lock) && intact())?;
                        if child.publication_events.get() == publication::Events::Published {
                            read_recorded_ledger(
                                child,
                                saved,
                                witness,
                                matched,
                                &intact,
                                observe_lock,
                            )
                        } else {
                            read_unpublished_ledger(child, saved, (witness, matched), None, &intact)
                        }
                    })();
                    let held = intact();
                    let released = lock.unlock().checked();
                    let proof = result?;
                    require(held)?;
                    released?;
                    Ok(proof)
                },
            )
        },
    )
}

#[cfg(test)]
fn exact_custody(
    child: &Child<'_>,
    binding: &SavedBinding,
    operation: &str,
) -> Result<AdmissionCustody> {
    use super::super::{latest_for_file, ledger_state, read_entry, reservation_store};
    require(valid_id(operation))?;
    let mut bound = child.profile.connect(false)?;
    let outcome = (|| {
        let tx = bound.db.transaction().checked()?;
        require(career_document_db::original_handle(&tx))?;
        let state = ledger_state(&tx, &child.profile.record)?;
        require(state.count <= 1)?;
        let current_lock = |witness: AdmissionLockWitness| -> Result<()> {
            with_file(
                open_at(child.directory, LOCK, libc::O_RDONLY).checked()?,
                |lock| {
                    require(
                        lock_identity(child, lock)? == witness.file
                            && nonce(lock)? == witness.nonce,
                    )
                },
            )
        };
        if child.profile.record.version == passages::VERSION {
            let lock = if super::super::leaf_absent(child.profile.root(), INSPECTION_LOCK_FILE) {
                None
            } else {
                Some(with_file(
                    open_at(child.directory, LOCK, libc::O_RDONLY).checked()?,
                    |file| {
                        Ok(AdmissionLockWitness {
                            file: lock_identity(child, file)?,
                            nonce: nonce(file)?,
                        })
                    },
                )?)
            };
            passage_state(&tx, child, lock, false)?;
        } else if let Some(store) = state.store {
            current_lock(store.lock)?;
        } else if !super::super::leaf_absent(child.profile.root(), INSPECTION_LOCK_FILE) {
            with_file(
                open_at(child.directory, LOCK, libc::O_RDONLY).checked()?,
                |lock| {
                    lock_identity(child, lock)?;
                    nonce(lock)?;
                    Ok(())
                },
            )?;
        }
        // The one retained row must still be the original unpublished first
        // reservation even when the requested operation or binding differs.
        if state.count == 1 {
            let first: String = tx
                .query_row(
                    "SELECT first_operation FROM inspection_profile WHERE singleton=1",
                    [],
                    |row| row.get(0),
                )
                .checked()?;
            let first = read_entry(
                &tx,
                "ordinal=1 AND operation=?1",
                &first,
                &child.profile.record,
            )?
            .ok_or(CustodyUnavailable)?;
            require(
                first.proof.is_none()
                    && first.value.reservation.passage_commitment.is_none()
                    && first.value.phase == ReservationPhase::Unpublished
                    && first.value.reservation.first_snapshot
                    && Some(reservation_store(&first.value.reservation)) == state.store,
            )?;
        }
        let entry = read_entry(&tx, "operation=?1", operation, &child.profile.record)?;
        let latest = latest_for_file(&tx, &binding.file_version_id, &child.profile.record, &state)?;
        if let Some(latest) = &latest {
            require(&latest.value.reservation.request.binding == binding)?;
        }
        let result = AdmissionCustody {
            store: state.store,
            operation: entry.map(|entry| entry.value),
            latest_for_binding: latest.map(|entry| entry.value),
        };
        require(career_document_db::original_handle(&tx) && child.current().is_ok())?;
        tx.commit().checked()?;
        child.profile.check_provision(&bound)?;
        Ok(result)
    })();
    let closed = bound.db.close().checked();
    outcome.and_then(|value| {
        closed?;
        child.current()?;
        Ok(value)
    })
}

#[cfg(test)]
pub(crate) fn read_first_child(
    owner: &MaterialsOwner<'_>,
    expected: &ChildWitnesses,
    generation: Uuid,
    saved: &VerifiedSavedVersion,
    operation: &str,
    current: &dyn Fn() -> bool,
) -> Result<AdmissionCustody> {
    with_child(
        owner.directory(),
        owner.workspace(),
        generation,
        expected,
        current,
        |child| exact_custody(child, saved.binding(), operation),
    )
}

#[cfg(test)]
fn commit_first(
    child: &Child<'_>,
    saved: &VerifiedSavedVersion,
    reservation: &AdmissionReservation,
    intact: &dyn Fn() -> bool,
    boundary: &dyn Fn(&str),
    priming: bool,
) -> ReservationResult {
    use super::super::{ledger_state, read_entry, reservation_store, valid_reservation};
    use ReservationResult::*;
    if !intact() || !valid_reservation(reservation, &child.profile.record) {
        return Refused;
    }
    let supplier = child.profile.supplier(saved, None);
    child.ledger_changes.set(true);
    let result = (|| {
        let Ok(mut bound) = child.profile.reservation_connection(true) else {
            return Refused;
        };
        let result = (|| {
            let Ok(tx) = bound
                .db
                .transaction_with_behavior(TransactionBehavior::Immediate)
            else {
                return Refused;
            };
            let reserved = || {
                intact()
                    && child.current().is_ok()
                    && career_document_db::check_binding(&bound.witness, child.profile.root(), LEAF)
                        .is_ok()
                    && career_document_db::original_handle(&tx)
                    && career_document_db::reserved_byte_held(child.profile.record.ledger.1)
                    && !tx.is_autocommit()
            };
            if !reserved()
                || (child.profile.record.version == passages::VERSION
                    && !passage_state(&tx, child, Some(reservation.lock), priming)
                        .is_ok_and(|(attempts, _)| attempts == 0))
                || !ledger_state(&tx, &child.profile.record)
                    .is_ok_and(|state| state.count == 0 && state.store.is_none())
                || supplier.reserve_record(&tx, reservation) != Ok(true)
            {
                return if tx.rollback().is_ok() {
                    Refused
                } else {
                    Uncertain
                };
            }
            let passages_intact = child.profile.record.version != passages::VERSION
                || passage_state(&tx, child, Some(reservation.lock), false)
                    .is_ok_and(|(attempts, _)| attempts == 1);
            let exact = passages_intact
                && ledger_state(&tx, &child.profile.record).is_ok_and(|state| {
                    state.count == 1
                        && state.store == Some(reservation_store(reservation))
                        && read_entry(
                            &tx,
                            "ordinal=1 AND operation=?1",
                            &reservation.request.operation_id,
                            &child.profile.record,
                        )
                        .is_ok_and(|entry| {
                            entry.is_some_and(|entry| {
                                entry.proof.is_none()
                                    && entry.value.phase == ReservationPhase::Unpublished
                                    && &entry.value.reservation == reservation
                            })
                        })
                });
            boundary("reservation-before-commit");
            if !exact || !reserved() {
                return if tx.rollback().is_ok() {
                    Refused
                } else {
                    Uncertain
                };
            }
            if tx.commit().is_err() {
                return Uncertain;
            }
            boundary("reservation-after-commit");
            if !intact()
                || child.current().is_err()
                || child.profile.check_provision(&bound).is_err()
                || !career_document_db::original_handle(&bound.db)
            {
                Uncertain
            } else {
                Confirmed
            }
        })();
        let closed = bound.db.close().is_ok();
        if !closed || !intact() || child.current().is_err() {
            Uncertain
        } else {
            result
        }
    })();
    child.ledger_changes.set(false);
    if child.current().is_err() || !intact() {
        Uncertain
    } else {
        result
    }
}

#[cfg(test)]
pub(crate) fn reserve_first_child(
    owner: &MaterialsOwner<'_>,
    (expected, generation): (&ChildWitnesses, Uuid),
    saved: &VerifiedSavedVersion,
    proof: &FirstReservationProof,
    current: &dyn Fn() -> bool,
    proposal: impl FnOnce(&SavedBinding, AdmissionLockWitness) -> AdmissionReservation,
    boundary: &dyn Fn(&str),
) -> ReservationResult {
    use ReservationResult::*;
    let entered = Cell::new(false);
    let result = with_child(
        owner.directory(),
        owner.workspace(),
        generation,
        expected,
        current,
        |child| {
            let v2 = child.profile.record.version == passages::VERSION;
            if v2 && super::super::leaf_absent(child.profile.root(), INSPECTION_LOCK_FILE) {
                read_passage_state(
                    child,
                    None,
                    false,
                    &|| child.current().is_ok(),
                    |attempts, _| require(attempts == 0),
                )?;
            }
            with_lock_mode(child, true, |lock, live, priming| {
                if v2 {
                    read_passage_state(child, Some(lock), priming, live, |attempts, _| {
                        require(attempts == 0)
                    })?;
                }
                let reservation = proposal(saved.binding(), lock);
                if reservation.lock != lock
                    || reservation.request.binding != *saved.binding()
                    || reservation.passage_commitment.is_some()
                {
                    return Ok(Refused);
                }
                Ok(proof.reserve(owner, &reservation, live, |intact| {
                    entered.set(true);
                    commit_first(child, saved, &reservation, intact, boundary, priming)
                }))
            })
        },
    );
    result.unwrap_or_else(|_| if entered.get() { Uncertain } else { Refused })
}

fn passage_state(
    db: &Connection,
    child: &Child<'_>,
    lock: Option<AdmissionLockWitness>,
    priming: bool,
) -> Result<(i64, Vec<passages::StoredPassage>)> {
    let profile = &child.profile.record;
    require(profile.version == passages::VERSION)?;
    let (attempts, first) = ledger_head(db, profile)?;
    let records = passages::read_ledger(db, profile.generation)?;
    require(records.iter().all(|record| Some(record.lock) == lock))?;
    match (attempts, first) {
        (0, None) => require(lock.is_some() != records.is_empty() || priming)?,
        (1, Some(first)) => {
            let entry = read_stored_entry::<()>(db, "ordinal=1 AND operation=?1", &first, profile)?
                .ok_or(CustodyUnavailable)?;
            require(
                entry.proof.is_none()
                    && entry.value.phase == ReservationPhase::Unpublished
                    && entry.value.reservation.first_snapshot
                    && Some(entry.value.reservation.lock) == lock,
            )?;
        }
        _ => return Err(CustodyUnavailable),
    }
    let integrity: String = db
        .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
        .checked()?;
    require(integrity == "ok")?;
    Ok((attempts, records))
}

fn current_commitment(
    matched: &MatchedPassages,
    generation: Uuid,
    rows: &[passages::StoredPassage],
) -> Result<PassageCommitment> {
    current_passage_evidence(matched, generation, rows)?
        .commitment()
        .checked()
}

fn current_passage_evidence(
    matched: &MatchedPassages,
    generation: Uuid,
    rows: &[passages::StoredPassage],
) -> Result<InspectionPassageEvidence> {
    let confirmation = passages::exact_record(rows, &matched.claim, None)?;
    matched
        .current_inspection_evidence(generation, None, confirmation)
        .checked()?
        .ok_or(CustodyUnavailable)
}

fn commit_bound_first(
    child: &Child<'_>,
    saved: &VerifiedSavedVersion,
    matched: &MatchedPassages,
    proposed: &AdmissionReservation,
    intact: &dyn Fn() -> bool,
) -> ReservationResult {
    use ReservationResult::*;
    let profile = &child.profile.record;
    let Some(expected) = &proposed.passage_commitment else {
        return Refused;
    };
    let lock = proposed.lock;
    let store = InspectionStore::new(child.profile.root(), None);
    let entry = ReservedAdmission {
        reservation: proposed.clone(),
        phase: ReservationPhase::Unpublished,
    };
    if !super::super::valid_reservation(proposed, profile)
        || store.check_unpublished_first(saved, &entry, lock).is_err()
    {
        return Refused;
    }
    let written = write_passage_ledger(child, intact, |tx, reserved| {
        require(reserved())?;
        let (attempts, before) = passage_state(tx, child, Some(lock), false)?;
        require(attempts == 0)?;
        let current = current_commitment(matched, profile.generation, &before)?;
        #[cfg(test)]
        if current != *expected {
            require(reserved())?;
            super::super::bound_reservation_actor::compared_stale(proposed, &current);
            require(reserved())?;
            super::super::bound_reservation_actor::rechecked_stale();
        }
        require(current == *expected)?;
        require(super::super::insert_reservation::<()>(
            tx, profile, 0, proposed, None,
        )?)?;
        let (attempts, after) = passage_state(tx, child, Some(lock), false)?;
        let stored = read_stored_entry::<()>(
            tx,
            "ordinal=1 AND operation=?1",
            &proposed.request.operation_id,
            profile,
        )?
        .ok_or(CustodyUnavailable)?;
        require(
            attempts == 1
                && before == after
                && stored.proof.is_none()
                && stored.value == entry
                && current_commitment(matched, profile.generation, &after)? == *expected
                && store.check_unpublished_first(saved, &entry, lock).is_ok()
                && reserved(),
        )?;
        #[cfg(test)]
        super::super::bound_reservation_actor::observe("before-commit", Some(proposed));
        Ok(before)
    });
    let retained = match written {
        Ok(rows) => rows,
        Err(outcome) => return outcome,
    };
    #[cfg(test)]
    super::super::bound_reservation_actor::observe("after-commit", Some(proposed));
    match read_unpublished_ledger(child, saved, (lock, Some(matched)), Some(&retained), intact) {
        Ok(SettledInspection::Reserved(proof)) if proof.entry == entry && intact() => Confirmed,
        _ => Uncertain,
    }
}

/// A distinct internal admission seam. It cannot prime a new lock or publish a result.
pub(crate) fn reserve_bound_first_child(
    owner: &MaterialsOwner<'_>,
    (expected, generation): (&ChildWitnesses, Uuid),
    (saved, matched): (&VerifiedSavedVersion, &MatchedPassages),
    proof: &FirstReservationProof,
    current: &dyn Fn() -> bool,
    proposal: impl FnOnce(AdmissionLockWitness) -> AdmissionReservation,
) -> ReservationResult {
    use ReservationResult::*;
    if !matched.binds_saved(saved) {
        return Refused;
    }
    let entered = Cell::new(false);
    let result = with_child(
        owner.directory(),
        owner.workspace(),
        generation,
        expected,
        current,
        |child| {
            require(child.profile.record.version == passages::VERSION)?;
            with_lock_mode(child, false, |lock, live, _| {
                let reservation = proposal(lock);
                if reservation.lock != lock
                    || reservation.request.binding != *saved.binding()
                    || reservation.passage_commitment.is_none()
                {
                    return Ok(Refused);
                }
                Ok(proof.reserve(owner, &reservation, live, |intact| {
                    entered.set(true);
                    commit_bound_first(child, saved, matched, &reservation, intact)
                }))
            })
        },
    );
    result.unwrap_or_else(|_| if entered.get() { Uncertain } else { Refused })
}

/// Continue only the exact, still unpublished, confirmed reservation under its original lock.
pub(crate) fn publish_bound_first_child(
    owner: &MaterialsOwner<'_>,
    (expected, generation): (&ChildWitnesses, Uuid),
    (saved, matched): (&VerifiedSavedVersion, &MatchedPassages),
    proof: &FirstReservationProof,
    reservation: &AdmissionReservation,
    current: &dyn Fn() -> bool,
    #[cfg(test)] observe: &dyn Fn(&str, &AdmissionReservation),
) -> ReservationResult {
    use ReservationResult::*;
    if !matched.binds_saved(saved)
        || reservation.request.binding != *saved.binding()
        || reservation.passage_commitment.is_none()
    {
        return Refused;
    }
    let Ok(snapshot) = first_snapshot(reservation) else {
        return Refused;
    };
    let entered = Cell::new(false);
    let result = with_child(
        owner.directory(),
        owner.workspace(),
        generation,
        expected,
        current,
        |child| {
            require(child.profile.record.version == passages::VERSION)?;
            with_lock_mode(child, false, |lock, live, _| {
                require(lock == reservation.lock)?;
                Ok(proof.reserve(owner, reservation, live, |intact| {
                    let profile = &child.profile.record;
                    if !super::super::valid_reservation(reservation, profile)
                        || InspectionStore::new(child.profile.root(), None)
                            .check_unpublished_first(
                                saved,
                                &ReservedAdmission {
                                    reservation: reservation.clone(),
                                    phase: ReservationPhase::Unpublished,
                                },
                                lock,
                            )
                            .is_err()
                    {
                        return Refused;
                    }
                    entered.set(true);
                    let held_commitment = |rows: &[passages::StoredPassage]| {
                        require(
                            rows.iter().all(|row| row.lock == lock)
                                && Some(current_commitment(matched, generation, rows)?)
                                    == reservation.passage_commitment,
                        )
                    };
                    let retained = match write_passage_ledger(child, intact, |tx, reserved| {
                        require(reserved())?;
                        let (count, rows) = passage_state(tx, child, Some(lock), false)?;
                        require(count == 1)?;
                        held_commitment(&rows)?;
                        #[cfg(test)]
                        {
                            observe("publication-held", reservation);
                            require(reserved())?;
                        }
                        bound_publication::advance(
                            tx,
                            generation,
                            reservation,
                            ReservationPhase::Unpublished,
                        )?;
                        require(reserved())?;
                        Ok(rows)
                    }) {
                        Ok(rows) => rows,
                        Err(outcome) => return outcome,
                    };
                    #[cfg(test)]
                    observe("publication-fenced", reservation);
                    let retained_current = |tx: &Transaction<'_>| {
                        let rows = passages::read_ledger(tx, generation)?;
                        require(rows == retained)?;
                        held_commitment(&rows)
                    };
                    child.publishing.set(true);
                    let published = (|| {
                        let witness = publication::write_store_witness(
                            child.directory,
                            reservation.store_witness,
                            intact,
                        )?;
                        require(
                            child.publication_events.get() == publication::Events::WitnessReady
                                && intact(),
                        )?;
                        #[cfg(test)]
                        observe("publication-witnessed", reservation);
                        write_passage_ledger(child, intact, |tx, reserved| {
                            require(reserved())?;
                            retained_current(tx)?;
                            bound_publication::advance(
                                tx,
                                generation,
                                reservation,
                                ReservationPhase::PublicationFenced,
                            )?;
                            require(reserved())
                        })
                        .map_err(|_| CustodyUnavailable)?;
                        #[cfg(test)]
                        observe("publication-claimed", reservation);
                        let digest = sha256(&serde_json::to_vec(reservation).checked()?);
                        let completion = publication::publish_first_snapshot(
                            child.directory,
                            &witness,
                            reservation.store_witness,
                            &digest,
                            &snapshot,
                            intact,
                        )?;
                        require(
                            child.publication_events.get() == publication::Events::Published
                                && intact(),
                        )?;
                        write_passage_ledger(child, intact, |tx, reserved| {
                            require(reserved())?;
                            retained_current(tx)?;
                            publication::check_first_snapshot(
                                child.directory,
                                &completion,
                                reservation.store_witness,
                                &digest,
                                &snapshot,
                            )?;
                            bound_publication::complete(tx, generation, reservation, &completion)?;
                            require(reserved())
                        })
                        .map_err(|_| CustodyUnavailable)?;
                        match read_recorded_ledger(
                            child,
                            saved,
                            lock,
                            Some(matched),
                            intact,
                            &|_| true,
                        )? {
                            SettledInspection::Recorded(record)
                                if record.reservation == *reservation
                                    && record.completion == completion
                                    && !record.is_launch_claimed() =>
                            {
                                #[cfg(test)]
                                observe("publication-completed", reservation);
                                Ok(())
                            }
                            _ => Err(CustodyUnavailable),
                        }
                    })();
                    child.publishing.set(false);
                    if published.is_ok() && intact() {
                        Confirmed
                    } else {
                        Uncertain
                    }
                }))
            })
        },
    );
    result.unwrap_or_else(|_| if entered.get() { Uncertain } else { Refused })
}

fn read_passage_state<T>(
    child: &Child<'_>,
    lock: Option<AdmissionLockWitness>,
    priming: bool,
    intact: &dyn Fn() -> bool,
    action: impl FnOnce(i64, &[passages::StoredPassage]) -> Result<T>,
) -> Result<T> {
    require(intact() && child.profile.record.version == passages::VERSION)?;
    let root = child.profile.root();
    let mut bound = career_document_db::open_inspection_custody_read(root, LEAF)
        .checked()?
        .ok_or(CustodyUnavailable)?;
    let result = (|| {
        require(bound.witness.witness().checked()? == child.profile.record.ledger && intact())?;
        let tx = bound.db.transaction().checked()?;
        require(career_document_db::original_handle(&tx))?;
        let (attempts, rows) = passage_state(&tx, child, lock, priming)?;
        let value = action(attempts, &rows)?;
        require(intact() && career_document_db::original_handle(&tx))?;
        tx.commit().checked()?;
        career_document_db::check_read_snapshot(&bound.witness, root, LEAF).checked()?;
        bound.recheck().checked()?;
        require(intact())?;
        Ok(value)
    })();
    let closed = bound.db.close().checked();
    result.and_then(|value| {
        closed?;
        require(intact())?;
        Ok(value)
    })
}

pub(crate) fn read_required_passages(
    owner: &MaterialsOwner<'_>,
    identity: (&ChildWitnesses, Uuid),
    claim: &PassageClaim,
    operation: Option<Uuid>,
    intact: &dyn Fn() -> bool,
) -> Result<Option<PassageConfirmation>> {
    read_passages_child(
        owner.directory(),
        owner.workspace(),
        identity,
        claim,
        operation,
        &|| owner.recheck().is_ok() && intact(),
    )
}

pub(in super::super) fn read_passages_child(
    workspace: &File,
    path: &Path,
    (expected, generation): (&ChildWitnesses, Uuid),
    claim: &PassageClaim,
    operation: Option<Uuid>,
    intact: &dyn Fn() -> bool,
) -> Result<Option<PassageConfirmation>> {
    with_child(workspace, path, generation, expected, intact, |child| {
        let read = |lock, current: &dyn Fn() -> bool| {
            read_passage_state(child, lock, false, current, |_, rows| {
                Ok(passages::exact_record(rows, claim, operation)?.cloned())
            })
        };
        if super::super::leaf_absent(child.profile.root(), INSPECTION_LOCK_FILE) {
            read(None, &|| child.current().is_ok())
        } else {
            with_lock_mode(child, false, |lock, live, _| read(Some(lock), live))
        }
    })
}

fn write_passage_ledger<T>(
    child: &Child<'_>,
    intact: &dyn Fn() -> bool,
    prepare: impl FnOnce(&Transaction<'_>, &dyn Fn() -> bool) -> Result<T>,
) -> std::result::Result<T, ReservationResult> {
    use ReservationResult::{Refused, Uncertain};
    let root = child.profile.root();
    let profile = &child.profile.record;
    if !intact()
        || require_absent(
            child.directory,
            c"saved-cv-inspection-custody.sqlite3-journal",
        )
        .is_err()
    {
        return Err(Refused);
    }
    child.ledger_changes.set(true);
    let result = (|| {
        let Some(mut bound) = career_document_db::open_inspection_custody_write(root, LEAF)
            .ok()
            .flatten()
        else {
            return Err(Refused);
        };
        let observed = (|| {
            if !intact()
                || bound.witness.witness().ok() != Some(profile.ledger)
                || career_document_db::check_read_snapshot(&bound.witness, root, LEAF).is_err()
                || !career_document_db::original_handle(&bound.db)
            {
                return Err(Refused);
            }
            let Ok(page_size) = bound
                .db
                .query_row("PRAGMA page_size", [], |row| row.get::<_, u32>(0))
            else {
                return Err(Refused);
            };
            let Some(limit) = LEDGER_LIMIT.checked_div(u64::from(page_size)) else {
                return Err(Refused);
            };
            let Ok(actual_limit) = bound.db.query_row(
                format!("PRAGMA max_page_count={limit}").as_str(),
                [],
                |row| row.get::<_, u32>(0),
            ) else {
                return Err(Refused);
            };
            if u64::from(actual_limit) != limit || !intact() {
                return Err(Refused);
            }
            let Ok(tx) = bound
                .db
                .transaction_with_behavior(TransactionBehavior::Immediate)
            else {
                return Err(Refused);
            };
            let reserved = || {
                intact()
                    && career_document_db::check_binding(&bound.witness, root, LEAF).is_ok()
                    && career_document_db::original_handle(&tx)
                    && career_document_db::reserved_byte_held(profile.ledger.1)
                    && !tx.is_autocommit()
            };
            let prepared = prepare(&tx, &reserved);
            let Ok(record) = prepared else {
                return if tx.rollback().is_ok() {
                    Err(Refused)
                } else {
                    Err(Uncertain)
                };
            };
            if tx.commit().is_err()
                || !intact()
                || bound.recheck().is_err()
                || !career_document_db::original_handle(&bound.db)
            {
                return Err(Uncertain);
            }
            Ok(record)
        })();
        if bound.db.close().is_err() || !intact() {
            Err(Uncertain)
        } else {
            observed
        }
    })();
    child.ledger_changes.set(false);
    if !intact() {
        return Err(Uncertain);
    }
    result
}

fn commit_passages(
    child: &Child<'_>,
    claim: &PassageClaim,
    request: (Uuid, Option<Uuid>, PassagePositions),
    lock: AdmissionLockWitness,
    priming: bool,
    intact: &dyn Fn() -> bool,
) -> PassageAppend {
    use PassageAppend::*;
    let profile = &child.profile.record;
    let operation = request.0;
    let admitted = read_passage_state(child, Some(lock), priming, intact, |attempts, rows| {
        require(attempts == 0)?;
        let latest = passages::exact_record(rows, claim, None)?;
        require(
            latest.map(|old| old.operation) == request.1
                && passages::exact_record(rows, claim, Some(operation))?.is_none(),
        )?;
        require(
            !rows
                .iter()
                .any(|entry| entry.confirmation.operation == operation),
        )
    });
    if admitted.is_err() {
        return Refused;
    }
    let result = match write_passage_ledger(child, intact, |tx, reserved| {
        require(reserved() && passage_state(tx, child, Some(lock), priming)?.0 == 0)?;
        let record = passages::append_record(tx, profile.generation, claim, request, lock)?;
        let (attempts, rows) = passage_state(tx, child, Some(lock), false)?;
        require(
            attempts == 0
                && passages::exact_record(&rows, claim, Some(operation))? == Some(&record)
                && reserved(),
        )?;
        Ok(record)
    }) {
        Ok(record) => Confirmed(record),
        Err(ReservationResult::Refused) => Refused,
        Err(_) => Uncertain,
    };
    if let Confirmed(record) = &result {
        let recaptured = read_passage_state(child, Some(lock), false, intact, |attempts, rows| {
            require(
                attempts == 0
                    && passages::exact_record(rows, claim, Some(operation))? == Some(record),
            )
        });
        if recaptured.is_err() {
            return Uncertain;
        }
    }
    result
}

pub(crate) fn append_required_passages(
    owner: &MaterialsOwner<'_>,
    identity: (&ChildWitnesses, Uuid),
    claim: &PassageClaim,
    request: (Uuid, Option<Uuid>, PassagePositions),
    intact: &dyn Fn() -> bool,
    exclusion: impl FnOnce(
        &dyn Fn() -> bool,
        &mut dyn FnMut(&dyn Fn() -> bool) -> PassageAppend,
    ) -> PassageAppend,
) -> PassageAppend {
    append_passages_child(
        owner.directory(),
        owner.workspace(),
        identity,
        claim,
        request,
        &|| owner.recheck().is_ok() && intact(),
        exclusion,
    )
}

pub(in super::super) fn append_passages_child(
    workspace: &File,
    path: &Path,
    (expected, generation): (&ChildWitnesses, Uuid),
    claim: &PassageClaim,
    request: (Uuid, Option<Uuid>, PassagePositions),
    intact: &dyn Fn() -> bool,
    exclusion: impl FnOnce(
        &dyn Fn() -> bool,
        &mut dyn FnMut(&dyn Fn() -> bool) -> PassageAppend,
    ) -> PassageAppend,
) -> PassageAppend {
    use PassageAppend::*;
    if !claim.valid() || !v4(request.0) || request.1.is_some_and(|id| !v4(id)) || !request.2.valid()
    {
        return Refused;
    }
    let entered = Cell::new(false);
    let result = with_child(workspace, path, generation, expected, intact, |child| {
        require(child.profile.record.version == passages::VERSION)?;
        if super::super::leaf_absent(child.profile.root(), INSPECTION_LOCK_FILE) {
            read_passage_state(
                child,
                None,
                false,
                &|| child.current().is_ok(),
                |attempts, rows| require(attempts == 0 && rows.is_empty() && request.1.is_none()),
            )?;
        }
        with_lock_mode(child, true, |lock, live, priming| {
            let mut request = Some(request);
            let mut committed = None;
            let response = exclusion(live, &mut |original| {
                let Some(request) = request.take() else {
                    return Refused;
                };
                entered.set(true);
                let result = commit_passages(child, claim, request, lock, priming, &|| {
                    live() && original()
                });
                if let Confirmed(record) = &result {
                    committed = Some(record.clone());
                }
                result
            });
            Ok(match (response, committed) {
                (Confirmed(record), Some(exact)) if record == exact => Confirmed(record),
                (Confirmed(_), _) | (_, Some(_)) => Uncertain,
                (other, None) => other,
            })
        })
    });
    result.unwrap_or_else(|_| if entered.get() { Uncertain } else { Refused })
}
