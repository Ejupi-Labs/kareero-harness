//! Independent Materials origin and per-export records. Every write borrows
//! the original workspace owner while it remains exclusively held.
use super::{ClaimBinding, FileBinding};
use crate::applicant_enrollment_bootstrap::linux::{
    ObjectWitness, Unconfirmed,
    anchor::workspace_birth::{MaterialsOwner, MaterialsWorkspace},
};
use std::{collections::BTreeMap, ffi::CString};
use std::{ffi::CStr, fs::File};
use uuid::Uuid;

mod records;
pub(crate) use records::verify_materials_origin;
mod storage;
use records::{ExportBinding, MAX_OPERATIONS, operation_name, ordered_head};
use records::{Phase, Publication, ZERO_DIGEST};
use storage::{CLAIMED, COMPLETED, RESERVED, names};
use storage::{
    CONTROL, Names, ORIGIN_RESERVED, ORIGIN_SETTLED, directory_current, exact_names, named_witness,
    new_directory, open_directory, publish, read_publication, sidecars_absent, store_absent,
};

pub(super) use storage::{checked_close, store_current};

pub(super) fn create_store(owner: &MaterialsOwner<'_>) -> Result<File, Unconfirmed> {
    require_writer(owner)?;
    store_absent(owner.directory())?;
    Ok(storage::open_child(
        owner.directory(),
        storage::STORE,
        libc::O_RDWR | libc::O_CREAT | libc::O_EXCL,
    )?)
}

pub(super) fn identify_store(owner: &MaterialsOwner<'_>) -> Result<ObjectWitness, Unconfirmed> {
    let original = named_witness(owner.directory(), storage::STORE, false)?;
    store_current(owner, &original)?;
    Ok(original)
}

struct Control<'a, 'scope> {
    owner: &'a MaterialsOwner<'scope>,
    directory: File,
    witness: ObjectWitness,
}

impl<'a, 'scope> Control<'a, 'scope> {
    fn open(
        owner: &'a MaterialsOwner<'scope>,
        expected: Option<&ObjectWitness>,
    ) -> Result<Self, Unconfirmed> {
        owner.recheck()?;
        let (directory, witness) = open_directory(owner.configuration(), CONTROL)?;
        if expected.is_some_and(|expected| expected != &witness) {
            return Err(Unconfirmed);
        }
        owner.observe_materials_original(&directory, false)?;
        let control = Self {
            owner,
            directory,
            witness,
        };
        control.current()?;
        Ok(control)
    }

    fn create(owner: &'a MaterialsOwner<'scope>) -> Result<Self, Unconfirmed> {
        require_writer(owner)?;
        store_absent(owner.directory())?;
        let (directory, witness) = new_directory(owner.configuration(), CONTROL)?;
        owner.observe_materials_original(&directory, false)?;
        let control = Self {
            owner,
            directory,
            witness,
        };
        control.current()?;
        Ok(control)
    }

    fn current(&self) -> Result<(), Unconfirmed> {
        self.owner.recheck()?;
        directory_current(
            self.owner.configuration(),
            CONTROL,
            &self.directory,
            &self.witness,
        )?;
        self.owner.recheck()
    }

    fn writer(&self) -> Result<(), Unconfirmed> {
        require_writer(self.owner)?;
        self.current()
    }

    fn store(&self, witness: &ObjectWitness) -> Result<(), Unconfirmed> {
        self.current()?;
        store_current(self.owner, witness)
    }

    fn read(&self, directory: &File, name: Names) -> Result<Publication, Unconfirmed> {
        read_publication(directory, name.final_name, self.owner, &self.witness)
    }

    fn write(
        &self,
        directory: &File,
        name: Names,
        predecessor: &str,
        phase: Phase,
        guard: impl Fn() -> Result<(), Unconfirmed>,
    ) -> Result<Publication, Unconfirmed> {
        self.writer()?;
        publish(
            directory,
            name,
            self.owner,
            &self.witness,
            predecessor,
            phase,
            guard,
        )
    }

    fn operation_current(
        &self,
        name: &CStr,
        directory: &File,
        witness: &ObjectWitness,
    ) -> Result<(), Unconfirmed> {
        self.current()?;
        directory_current(&self.directory, name, directory, witness)
    }

    fn with_operation<T>(
        &self,
        id: Uuid,
        create: bool,
        action: impl FnOnce(&CStr, &File, &ObjectWitness) -> Result<T, Unconfirmed>,
    ) -> Result<T, Unconfirmed> {
        self.current()?;
        let name = id.to_string();
        operation_name(&name)?;
        let name = CString::new(name).map_err(|_| Unconfirmed)?;
        let (directory, witness) = if create {
            self.writer()?;
            new_directory(&self.directory, &name)?
        } else {
            open_directory(&self.directory, &name)?
        };
        let result = self
            .owner
            .observe_materials_original(&directory, false)
            .and_then(|_| action(&name, &directory, &witness));
        let current = self.operation_current(&name, &directory, &witness);
        let closed = checked_close(directory);
        let result = result?;
        current?;
        closed?;
        if named_witness(&self.directory, &name, true)? != witness {
            return Err(Unconfirmed);
        }
        self.current()?;
        Ok(result)
    }

    fn finish<T>(self, result: Result<T, Unconfirmed>) -> Result<T, Unconfirmed> {
        let current = self.current();
        let closed = checked_close(self.directory);
        let result = result?;
        current?;
        closed?;
        if named_witness(self.owner.configuration(), CONTROL, true)? != self.witness {
            return Err(Unconfirmed);
        }
        self.owner.recheck()?;
        Ok(result)
    }
}

fn require_writer(owner: &MaterialsOwner<'_>) -> Result<(), Unconfirmed> {
    if !owner.writable() {
        return Err(Unconfirmed);
    }
    owner.recheck()
}

/// The reservation is made before the exclusive creation of the actual store.
/// Its originating process alone can settle it after SQLite is closed and synced.
pub(super) struct OriginReservation {
    control: ObjectWitness,
    reserved: Publication,
}

impl OriginReservation {
    pub(super) fn reserve(owner: &MaterialsOwner<'_>) -> Result<Self, Unconfirmed> {
        let control = Control::create(owner)?;
        let result = (|| {
            let guard = || {
                control.writer()?;
                store_absent(owner.directory())
            };
            guard()?;
            let reserved = control.write(
                &control.directory,
                ORIGIN_RESERVED,
                ZERO_DIGEST,
                Phase::OriginReserved {
                    operation: Uuid::new_v4(),
                },
                guard,
            )?;
            exact_names(&control.directory, &[ORIGIN_RESERVED])?;
            if control.read(&control.directory, ORIGIN_RESERVED)? != reserved {
                return Err(Unconfirmed);
            }
            guard()?;
            Ok(Self {
                control: control.witness.clone(),
                reserved,
            })
        })();
        control.finish(result)
    }

    pub(super) fn settle(
        self,
        owner: &MaterialsOwner<'_>,
        store: &ObjectWitness,
    ) -> Result<(), Unconfirmed> {
        require_writer(owner)?;
        let control = Control::open(owner, Some(&self.control))?;
        let result = (|| {
            exact_names(&control.directory, &[ORIGIN_RESERVED])?;
            let Phase::OriginReserved { operation } = &self.reserved.record.phase else {
                return Err(Unconfirmed);
            };
            let guard = || {
                control.writer()?;
                control.store(store)?;
                sidecars_absent(owner.directory())?;
                if control.read(&control.directory, ORIGIN_RESERVED)? != self.reserved {
                    return Err(Unconfirmed);
                }
                Ok(())
            };
            guard()?;
            let settled = control.write(
                &control.directory,
                ORIGIN_SETTLED,
                &self.reserved.digest,
                Phase::OriginSettled {
                    operation: *operation,
                    store: store.clone(),
                },
                guard,
            )?;
            exact_names(&control.directory, &[ORIGIN_RESERVED, ORIGIN_SETTLED])?;
            if Origin::read(&control, store)?
                != (Origin {
                    reserved: self.reserved.clone(),
                    settled,
                })
            {
                return Err(Unconfirmed);
            }
            guard()
        })();
        control.finish(result)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Origin {
    reserved: Publication,
    settled: Publication,
}

impl Origin {
    fn read(control: &Control<'_, '_>, store: &ObjectWitness) -> Result<Self, Unconfirmed> {
        let reserved = control.read(&control.directory, ORIGIN_RESERVED)?;
        let settled = control.read(&control.directory, ORIGIN_SETTLED)?;
        let Phase::OriginReserved { operation } = &reserved.record.phase else {
            return Err(Unconfirmed);
        };
        if reserved.record.predecessor != ZERO_DIGEST
            || settled.record.predecessor != reserved.digest
            || settled.record.phase
                != (Phase::OriginSettled {
                    operation: *operation,
                    store: store.clone(),
                })
        {
            return Err(Unconfirmed);
        }
        Ok(Self { reserved, settled })
    }
}

/// The first ordinary publication accepts exactly the two original Materials
/// records. Later checks also verify any settled export operations.
pub(super) fn check_initial_origin(
    owner: &MaterialsOwner<'_>,
    store: &ObjectWitness,
) -> Result<(), Unconfirmed> {
    let control = Control::open(owner, None)?;
    let result = (|| {
        exact_names(&control.directory, &[ORIGIN_RESERVED, ORIGIN_SETTLED])?;
        control.store(store)?;
        let origin = Origin::read(&control, store)?;
        exact_names(&control.directory, &[ORIGIN_RESERVED, ORIGIN_SETTLED])?;
        if Origin::read(&control, store)? != origin {
            return Err(Unconfirmed);
        }
        control.store(store)
    })();
    control.finish(result)
}

#[derive(Clone, Copy)]
enum Stage {
    Reserved,
    Claimed,
    Completed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct OperationEvidence {
    binding: ExportBinding,
    reserved: Publication,
    claimed: Option<Publication>,
    completed: Option<Publication>,
}

impl OperationEvidence {
    fn id(&self) -> Uuid {
        self.binding.claim.operation()
    }

    fn stage(&self) -> Stage {
        if self.completed.is_some() {
            Stage::Completed
        } else if self.claimed.is_some() {
            Stage::Claimed
        } else {
            Stage::Reserved
        }
    }

    fn terminal(&self) -> Result<&Publication, Unconfirmed> {
        self.completed.as_ref().ok_or(Unconfirmed)
    }

    fn read(
        control: &Control<'_, '_>,
        store: &ObjectWitness,
        id: Uuid,
        stage: Stage,
    ) -> Result<Self, Unconfirmed> {
        control.with_operation(id, false, |_, directory, witness| {
            let wanted: &[Names] = match stage {
                Stage::Reserved => &[RESERVED],
                Stage::Claimed => &[RESERVED, CLAIMED],
                Stage::Completed => &[RESERVED, CLAIMED, COMPLETED],
            };
            exact_names(directory, wanted)?;
            let reserved = control.read(directory, RESERVED)?;
            let Phase::ExportReserved { binding } = &reserved.record.phase else {
                return Err(Unconfirmed);
            };
            if &binding.store != store
                || &binding.directory != witness
                || binding.claim.operation() != id
            {
                return Err(Unconfirmed);
            }
            let mut proof = Self {
                binding: binding.clone(),
                reserved,
                claimed: None,
                completed: None,
            };
            if matches!(stage, Stage::Claimed | Stage::Completed) {
                let claimed = control.read(directory, CLAIMED)?;
                if claimed.record.predecessor != proof.reserved.digest
                    || claimed.record.phase
                        != (Phase::ExportClaimed {
                            binding: proof.binding.clone(),
                        })
                {
                    return Err(Unconfirmed);
                }
                proof.claimed = Some(claimed);
            }
            if matches!(stage, Stage::Completed) {
                let completed = control.read(directory, COMPLETED)?;
                let Phase::ExportCompleted { binding, .. } = &completed.record.phase else {
                    return Err(Unconfirmed);
                };
                if completed.record.predecessor != proof.claimed.as_ref().ok_or(Unconfirmed)?.digest
                    || binding != &proof.binding
                {
                    return Err(Unconfirmed);
                }
                proof.completed = Some(completed);
            }
            exact_names(directory, wanted)?;
            Ok(proof)
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Snapshot {
    origin: Origin,
    head: String,
    completed: BTreeMap<Uuid, OperationEvidence>,
}

impl Snapshot {
    fn read(
        control: &Control<'_, '_>,
        store: &ObjectWitness,
        active: Option<&OperationEvidence>,
    ) -> Result<Self, Unconfirmed> {
        control.store(store)?;
        let origin = Origin::read(control, store)?;
        let inventory = names(&control.directory, MAX_OPERATIONS + 2)?;
        let mut operations = inventory.clone();
        if !operations.remove(
            ORIGIN_RESERVED
                .final_name
                .to_str()
                .map_err(|_| Unconfirmed)?,
        ) || !operations.remove(
            ORIGIN_SETTLED
                .final_name
                .to_str()
                .map_err(|_| Unconfirmed)?,
        ) {
            return Err(Unconfirmed);
        }
        let mut completed = BTreeMap::new();
        let mut observed_active = false;
        for name in operations {
            let id = operation_name(&name)?;
            if let Some(active) = active.filter(|active| active.id() == id) {
                if active.completed.is_some()
                    || OperationEvidence::read(control, store, id, active.stage())? != *active
                {
                    return Err(Unconfirmed);
                }
                observed_active = true;
            } else {
                let proof = OperationEvidence::read(control, store, id, Stage::Completed)?;
                completed.insert(id, proof);
            }
        }
        if observed_active != active.is_some() {
            return Err(Unconfirmed);
        }
        let links = completed
            .values()
            .map(|proof| {
                Ok((
                    proof.reserved.record.predecessor.as_str(),
                    proof.terminal()?.digest.as_str(),
                ))
            })
            .collect::<Result<Vec<_>, Unconfirmed>>()?;
        let head = ordered_head(&origin.settled.digest, links)?;
        if active.is_some_and(|proof| proof.reserved.record.predecessor != head)
            || names(&control.directory, MAX_OPERATIONS + 2)? != inventory
            || Origin::read(control, store)? != origin
        {
            return Err(Unconfirmed);
        }
        control.store(store)?;
        Ok(Self {
            origin,
            head,
            completed,
        })
    }

    fn verify_head(
        &self,
        control: &Control<'_, '_>,
        store: &ObjectWitness,
    ) -> Result<(), Unconfirmed> {
        control.store(store)?;
        if Origin::read(control, store)? != self.origin {
            return Err(Unconfirmed);
        }
        if self.head != self.origin.settled.digest {
            let prior = self
                .completed
                .values()
                .find(|proof| {
                    proof
                        .completed
                        .as_ref()
                        .is_some_and(|terminal| terminal.digest == self.head)
                })
                .ok_or(Unconfirmed)?;
            if OperationEvidence::read(control, store, prior.id(), Stage::Completed)? != *prior {
                return Err(Unconfirmed);
            }
        }
        Ok(())
    }
}

/// An existing-only ledger holds no file or lock beyond the borrow supplied on
/// each call. Only this live instance can advance its own independently reserved
/// operation. Opening a partial or unexpected inventory never recovers it.
pub(super) struct ExportLedger {
    store: ObjectWitness,
    control: ObjectWitness,
    snapshot: Snapshot,
    active: Option<OperationEvidence>,
    poisoned: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum ExportUse {
    Pristine,
    Existing,
    NewSave,
}

impl ExportUse {
    fn admitted(self, completed: usize, writable: bool) -> bool {
        match self {
            Self::Pristine => completed == 0,
            Self::Existing => completed <= MAX_OPERATIONS,
            Self::NewSave => completed < MAX_OPERATIONS && writable,
        }
    }
}

#[test]
fn an_exhausted_export_ledger_is_still_readable_but_cannot_witness_a_new_save() {
    assert!(ExportUse::NewSave.admitted(MAX_OPERATIONS - 1, true));
    assert!(!ExportUse::NewSave.admitted(MAX_OPERATIONS, true));
    assert!(!ExportUse::NewSave.admitted(0, false));
    assert!(ExportUse::Existing.admitted(MAX_OPERATIONS, false));
    assert!(!ExportUse::Existing.admitted(MAX_OPERATIONS + 1, true));
    assert!(ExportUse::Pristine.admitted(0, true));
    assert!(!ExportUse::Pristine.admitted(1, true));
}

impl ExportLedger {
    pub(super) fn open(
        owner: &MaterialsOwner<'_>,
        store: &ObjectWitness,
    ) -> Result<Self, Unconfirmed> {
        Self::open_for(owner, store, ExportUse::Existing)
    }

    pub(super) fn open_for(
        owner: &MaterialsOwner<'_>,
        store: &ObjectWitness,
        purpose: ExportUse,
    ) -> Result<Self, Unconfirmed> {
        use std::os::fd::AsRawFd;

        let control = Control::open(owner, None)?;
        let result = Snapshot::read(&control, store, None).and_then(|snapshot| {
            // Preserve ordinary Save when a healthy ledger cannot accept a
            // new operation. This can only decline a witness. Reservation
            // still requires every check under the actual transaction.
            let writable = purpose == ExportUse::NewSave && owner.writable() && {
                // SAFETY: the live directory is pinned and "." is a native literal.
                unsafe {
                    libc::faccessat(
                        control.directory.as_raw_fd(),
                        c".".as_ptr(),
                        libc::W_OK | libc::X_OK,
                        libc::AT_EACCESS,
                    ) == 0
                }
            };
            if !purpose.admitted(snapshot.completed.len(), writable) {
                return Err(Unconfirmed);
            }
            Ok(Self {
                store: store.clone(),
                control: control.witness.clone(),
                snapshot,
                active: None,
                poisoned: false,
            })
        });
        control.finish(result)
    }

    fn refresh(
        &self,
        control: &Control<'_, '_>,
        active: Option<&OperationEvidence>,
    ) -> Result<(), Unconfirmed> {
        if Snapshot::read(control, &self.store, active)? != self.snapshot {
            return Err(Unconfirmed);
        }
        Ok(())
    }

    pub(super) fn reserve(
        &mut self,
        owner: &MaterialsOwner<'_>,
        claim: &ClaimBinding,
    ) -> Result<(), Unconfirmed> {
        require_writer(owner)?;
        let id = claim.operation();
        operation_name(&id.to_string())?;
        if self.poisoned
            || self.active.is_some()
            || !claim.valid()
            || self.snapshot.completed.contains_key(&id)
            || !ExportUse::NewSave.admitted(self.snapshot.completed.len(), owner.writable())
        {
            return Err(Unconfirmed);
        }
        self.poisoned = true;
        let control = Control::open(owner, Some(&self.control))?;
        let result = (|| {
            self.refresh(&control, None)?;
            let active = control.with_operation(id, true, |name, directory, witness| {
                let binding = ExportBinding {
                    store: self.store.clone(),
                    directory: witness.clone(),
                    claim: claim.clone(),
                };
                let guard = || {
                    control.writer()?;
                    control.operation_current(name, directory, witness)?;
                    self.snapshot.verify_head(&control, &self.store)
                };
                exact_names(directory, &[])?;
                #[cfg(test)]
                super::super::tests::reservation_file_directory(owner.workspace());
                let reserved = control.write(
                    directory,
                    RESERVED,
                    &self.snapshot.head,
                    Phase::ExportReserved {
                        binding: binding.clone(),
                    },
                    guard,
                )?;
                exact_names(directory, &[RESERVED])?;
                Ok(OperationEvidence {
                    binding,
                    reserved,
                    claimed: None,
                    completed: None,
                })
            })?;
            self.refresh(&control, Some(&active))?;
            Ok(active)
        })();
        self.active = Some(control.finish(result)?);
        self.poisoned = false;
        Ok(())
    }

    pub(super) fn claimed(
        &mut self,
        owner: &MaterialsOwner<'_>,
        claim: &ClaimBinding,
    ) -> Result<(), Unconfirmed> {
        require_writer(owner)?;
        let old = self.active.as_ref().ok_or(Unconfirmed)?;
        if self.poisoned || old.claimed.is_some() || &old.binding.claim != claim || !claim.valid() {
            return Err(Unconfirmed);
        }
        self.poisoned = true;
        let control = Control::open(owner, Some(&self.control))?;
        let result = (|| {
            self.refresh(&control, Some(old))?;
            let claimed = control.with_operation(old.id(), false, |name, directory, witness| {
                let guard = || {
                    control.writer()?;
                    control.operation_current(name, directory, witness)?;
                    self.snapshot.verify_head(&control, &self.store)?;
                    if witness != &old.binding.directory
                        || control.read(directory, RESERVED)? != old.reserved
                    {
                        return Err(Unconfirmed);
                    }
                    Ok(())
                };
                control.write(
                    directory,
                    CLAIMED,
                    &old.reserved.digest,
                    Phase::ExportClaimed {
                        binding: old.binding.clone(),
                    },
                    guard,
                )
            })?;
            let mut active = old.clone();
            active.claimed = Some(claimed);
            self.refresh(&control, Some(&active))?;
            Ok(active)
        })();
        self.active = Some(control.finish(result)?);
        self.poisoned = false;
        Ok(())
    }

    pub(super) fn complete(
        &mut self,
        owner: &MaterialsOwner<'_>,
        claim: &ClaimBinding,
        file: &FileBinding,
    ) -> Result<(), Unconfirmed> {
        require_writer(owner)?;
        let old = self.active.as_ref().ok_or(Unconfirmed)?;
        let claimed = old.claimed.as_ref().ok_or(Unconfirmed)?;
        if self.poisoned || &old.binding.claim != claim || !claim.valid() || !file.valid_for(claim)
        {
            return Err(Unconfirmed);
        }
        self.poisoned = true;
        let control = Control::open(owner, Some(&self.control))?;
        let result = (|| {
            self.refresh(&control, Some(old))?;
            let completed =
                control.with_operation(old.id(), false, |name, directory, witness| {
                    let guard = || {
                        control.writer()?;
                        control.operation_current(name, directory, witness)?;
                        self.snapshot.verify_head(&control, &self.store)?;
                        if witness != &old.binding.directory
                            || control.read(directory, RESERVED)? != old.reserved
                            || control.read(directory, CLAIMED)? != *claimed
                        {
                            return Err(Unconfirmed);
                        }
                        Ok(())
                    };
                    control.write(
                        directory,
                        COMPLETED,
                        &claimed.digest,
                        Phase::ExportCompleted {
                            binding: old.binding.clone(),
                            file: Box::new(file.clone()),
                        },
                        guard,
                    )
                })?;
            let mut expected = self.snapshot.clone();
            let mut operation = old.clone();
            expected.head = completed.digest.clone();
            operation.completed = Some(completed);
            if expected
                .completed
                .insert(operation.id(), operation)
                .is_some()
                || Snapshot::read(&control, &self.store, None)? != expected
            {
                return Err(Unconfirmed);
            }
            Ok(expected)
        })();
        self.snapshot = control.finish(result)?;
        self.active = None;
        self.poisoned = false;
        Ok(())
    }

    pub(super) fn verify(
        &self,
        owner: &MaterialsOwner<'_>,
        claim: &ClaimBinding,
        file: &FileBinding,
    ) -> Result<(), Unconfirmed> {
        if self.poisoned || self.active.is_some() || !claim.valid() || !file.valid_for(claim) {
            return Err(Unconfirmed);
        }
        let control = Control::open(owner, Some(&self.control))?;
        let result = (|| {
            self.refresh(&control, None)?;
            let proof = self
                .snapshot
                .completed
                .get(&claim.operation())
                .ok_or(Unconfirmed)?;
            let Phase::ExportCompleted {
                binding,
                file: saved,
            } = &proof.terminal()?.record.phase
            else {
                return Err(Unconfirmed);
            };
            if &binding.claim != claim || saved.as_ref() != file {
                return Err(Unconfirmed);
            }
            Ok(())
        })();
        control.finish(result)
    }
}
