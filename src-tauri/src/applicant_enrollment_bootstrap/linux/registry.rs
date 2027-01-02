//! Registry rows are admitted only through the original prepared pair.
use super::{
    ApplicantContext, ControlOrigin, ObjectWitness, ReviewedPreparation, Unconfirmed,
    anchor::{ExpectedDirectoryCreation, settlement::OriginalEnrollment},
    company_lifecycle::{CompanyContext, Lifecycle, RegistryTransition, ShelfAttestation},
    descriptor_path, open_child,
};
use crate::applicant_enrollment_commands::EnrollmentReceipt;
use crate::applicant_enrollment_review::ApplicantReviewPresentation;
use crate::recorded_object::RecordedObject;
use private_sqlite::{
    PreparedPair, PreparedPairCustody, PreparedPairResult, PreparedPairUse, PreparedRows,
    PrivateStore, PrivateStoreUnavailable, read_prepared_pair, write_prepared_pair,
};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    ffi::CString,
    fs::File,
    os::fd::{AsFd, AsRawFd},
    path::Path,
};
use uuid::Uuid;

mod binding;
mod intent;
mod schema;
mod selection;
pub(super) use selection::OwnedOperation;

pub(super) struct ReturningEnrollment {
    pub(super) presentation: ApplicantReviewPresentation,
    pub(super) active: EnrollmentReceipt,
    pub(super) active_child: Uuid,
    pub(super) active_root: ObjectWitness,
    pub(super) company: ShelfAttestation,
}

/// The physical preparation owner provides these already admitted objects.
/// `main` is an O_PATH handle. The journal is opened in the mode required by
/// the prepared-pair adapter before that adapter accepts the operation.
pub(super) struct OriginalRegistryPair<'a> {
    pub(super) control: &'a ControlOrigin,
    pub(super) parent_path: &'a Path,
    pub(super) parent: &'a File,
    pub(super) workspace_name: &'a str,
    pub(super) workspace: &'a File,
    pub(super) main: &'a File,
    pub(super) journal: &'a File,
    pub(super) recorded: RecordedPair<'a>,
}

/// The witnesses the preparation recorded for the objects which `control` does
/// not name. The registry scope is digested from these and `control`.
#[derive(Clone, Copy)]
pub(super) struct RecordedPair<'a> {
    pub(super) parent: &'a ObjectWitness,
    pub(super) main: &'a ObjectWitness,
    pub(super) journal: &'a ObjectWitness,
}

/// Only a freshly committed reservation from this running operation may create
/// a directory. The ability is single-use and has no recovery constructor.
pub(super) struct NewWritingNamespace {
    scope: [u8; 32],
    owner: [u8; 16],
    reviewed: ReviewedPreparation,
    child: Uuid,
}

impl NewWritingNamespace {
    pub(super) fn child_id(&self) -> Uuid {
        self.child
    }
}

/// A durable child of this reservation, with its original creation watch
/// still live. Merely reopening the same directory cannot recreate this proof.
pub(super) struct CreatedWritingNamespace {
    reservation: NewWritingNamespace,
    directory: File,
    original: ObjectWitness,
    creation: RefCell<ExpectedDirectoryCreation>,
}

impl CreatedWritingNamespace {
    pub(super) fn directory(&self) -> &File {
        &self.directory
    }

    pub(super) fn original(&self) -> &ObjectWitness {
        &self.original
    }

    fn custody<'a, C: PreparedPairCustody>(
        &'a self,
        caller: &'a C,
        workspace: &'a File,
    ) -> Result<CreatedWritingRoot<'a, C>, Unconfirmed> {
        let writing = WritingRootCustody::join(
            caller,
            workspace,
            self.reservation.child,
            &self.directory,
            true,
        )?;
        if writing.original != self.original {
            return Err(Unconfirmed);
        }
        Ok(CreatedWritingRoot {
            writing,
            creation: &self.creation,
        })
    }

    pub(super) fn original_is_current(
        &self,
        caller: &impl PreparedPairCustody,
        workspace: &File,
    ) -> bool {
        self.custody(caller, workspace)
            .is_ok_and(|custody| custody.originals_current(PreparedPairUse::AfterClose))
    }
}

impl OriginalRegistryPair<'_> {
    pub(super) fn identity(&self) -> Result<[u8; 32], Unconfirmed> {
        let native_objects = (
            "kareero-applicant-registry-original-v1",
            self.control,
            self.workspace_name,
            self.recorded.parent.rejoin(self.parent, true)?,
            self.control.workspace.rejoin(self.workspace, true)?,
            self.recorded.main.rejoin(self.main, false)?,
            self.recorded.journal.rejoin(self.journal, false)?,
        );
        let bytes = serde_json::to_vec(&native_objects).map_err(|_| Unconfirmed)?;
        Ok(Sha256::digest(bytes).into())
    }

    pub(super) fn prepared(&self) -> PreparedPair<'_> {
        PreparedPair {
            main: PrivateStore {
                root_path: self.parent_path,
                root: self.parent.as_fd(),
                directory_name: self.workspace_name,
                directory: self.workspace.as_fd(),
                leaf_name: "applicant-registry.sqlite3",
                leaf: self.main.as_fd(),
            },
            journal: self.journal.as_fd(),
        }
    }

    /// Read the registry row of followed companies. `extended` is false while
    /// its table does not exist.
    pub(super) fn read_company_rows<T>(
        &self,
        custody: &impl PreparedPairCustody,
        read: impl FnOnce(&PreparedRows<'_>, bool) -> Result<T, PrivateStoreUnavailable>,
    ) -> Result<T, Unconfirmed> {
        let scope = self.identity()?;
        read_prepared_pair(self.prepared(), custody, |rows| {
            let extended = schema::require_reader_schema(rows, &scope)?;
            read(rows, extended)
        })
        .map_err(|_| Unconfirmed)
    }

    pub(super) fn write_company_transition(
        &self,
        custody: &impl PreparedPairCustody,
        journal: &File,
        chain: &Lifecycle,
        transition: RegistryTransition,
    ) -> Result<(), Unconfirmed> {
        let scope = self.identity()?;
        if ObjectWitness::original(journal, false)? != ObjectWitness::original(self.journal, false)?
        {
            return Err(Unconfirmed);
        }
        let writable = PreparedPair {
            journal: journal.as_fd(),
            ..self.prepared()
        };
        let changed = write_prepared_pair(writable, custody, |rows| {
            let extended = schema::require_reader_schema(rows, &scope)?;
            if extended == matches!(transition, RegistryTransition::Migrate) {
                return Err(PrivateStoreUnavailable);
            }
            transition.apply(chain, rows, || {
                rows.execute(schema::COMPANY_EXTENSION, [])?;
                Ok(())
            })?;
            if !schema::require_reader_schema(rows, &scope)? {
                return Err(PrivateStoreUnavailable);
            }
            Ok(())
        });
        if !matches!(changed, PreparedPairResult::CommittedCandidate(())) {
            return Err(Unconfirmed);
        }
        read_prepared_pair(self.prepared(), custody, |rows| {
            if !schema::require_reader_schema(rows, &scope)? {
                return Err(PrivateStoreUnavailable);
            }
            transition.require_target(chain, rows)
        })
        .map_err(|_| Unconfirmed)
    }

    /// Use only after the native owner has rejoined a prepared, never
    /// initialized original and holds its consent and namespace through close.
    /// A possibly committed initialization must use a separate passive read.
    pub(super) fn initialize(&self, custody: &impl PreparedPairCustody) -> PreparedPairResult<()> {
        let Ok(scope) = self.identity() else {
            return PreparedPairResult::CheckOriginal;
        };
        if [self.main, self.journal]
            .iter()
            .any(|file| file.metadata().map_or(true, |entry| entry.len() != 0))
        {
            return PreparedPairResult::CheckOriginal;
        }
        write_prepared_pair(self.prepared(), custody, |rows| {
            schema::initialize(rows, &scope)
        })
    }

    /// Reserve one new native child. An unproved or replayed result supplies no creation ability.
    pub(super) fn reserve_writing_namespace(
        &self,
        custody: &impl PreparedPairCustody,
        owner: &[u8; 16],
        reviewed: &ReviewedPreparation,
    ) -> PreparedPairResult<NewWritingNamespace> {
        let Ok(scope) = self.identity() else {
            return PreparedPairResult::CheckOriginal;
        };
        write_prepared_pair(self.prepared(), custody, |rows| {
            schema::require_original_schema(rows, &scope)?;
            let child = intent::reserve(rows, owner, reviewed)?;
            Ok(NewWritingNamespace {
                scope,
                owner: *owner,
                reviewed: reviewed.clone(),
                child,
            })
        })
    }

    /// Join the durable original reservation and current selection on the exact
    /// inactive pair before creating or syncing anything in the writing namespace.
    pub(super) fn create_writing_namespace(
        &self,
        custody: &impl PreparedPairCustody,
        read_journal: &File,
        reservation: NewWritingNamespace,
    ) -> PreparedPairResult<CreatedWritingNamespace> {
        let Ok(scope) = self.identity() else {
            return PreparedPairResult::CheckOriginal;
        };
        let read_objects = OriginalRegistryPair {
            journal: read_journal,
            ..*self
        };
        if reservation.scope != scope || read_objects.identity().ok() != Some(scope) {
            return PreparedPairResult::CheckOriginal;
        }
        let original_intent = read_prepared_pair(read_objects.prepared(), custody, |rows| {
            schema::require_original_schema(rows, &scope)?;
            binding::require_current_selection(rows, &reservation.reviewed.expected)?;
            intent::require_uncreated_original(
                rows,
                &reservation.owner,
                &reservation.reviewed,
                reservation.child,
            )
        });
        if original_intent.is_err() {
            return PreparedPairResult::CheckOriginal;
        }
        let Ok(name) = writing_child_name(reservation.child) else {
            return PreparedPairResult::CheckOriginal;
        };
        let Ok(creation) = ExpectedDirectoryCreation::observe(self.workspace, &name) else {
            return PreparedPairResult::CheckOriginal;
        };
        if !custody.originals_current(PreparedPairUse::OriginalObjects)
            || unsafe { libc::mkdirat(self.workspace.as_raw_fd(), name.as_ptr(), 0o700) } != 0
        {
            return PreparedPairResult::CheckOriginal;
        }
        let Ok(child) = open_child(self.workspace, &name, libc::O_DIRECTORY | libc::O_RDONLY)
        else {
            return PreparedPairResult::CheckOriginal;
        };
        let Ok(writing) =
            WritingRootCustody::join(custody, self.workspace, reservation.child, &child, true)
        else {
            return PreparedPairResult::CheckOriginal;
        };
        let creation = RefCell::new(creation);
        let admitted = CreatedWritingRoot {
            writing,
            creation: &creation,
        };
        if !admitted.originals_current(PreparedPairUse::OriginalObjects)
            || child.sync_all().is_err()
            || !admitted.originals_current(PreparedPairUse::OriginalObjects)
            || self.workspace.sync_all().is_err()
        {
            return PreparedPairResult::CheckOriginal;
        }
        let original = admitted.writing.original.clone();
        let Ok(witness) = serde_json::to_vec(&original) else {
            return PreparedPairResult::CheckOriginal;
        };
        let recorded = write_prepared_pair(self.prepared(), &admitted, |rows| {
            schema::require_original_schema(rows, &scope)?;
            binding::record_original_child(
                rows,
                &reservation.owner,
                &reservation.reviewed,
                reservation.child,
                &witness,
            )
        });
        let releasable = admitted.originals_current(PreparedPairUse::AfterClose);
        drop(admitted);
        match recorded {
            PreparedPairResult::CommittedCandidate(()) if releasable => {
                PreparedPairResult::CommittedCandidate(CreatedWritingNamespace {
                    reservation,
                    directory: child,
                    original,
                    creation,
                })
            }
            // The namespace effect may already be durable even if SQL rolled back.
            _ => PreparedPairResult::CheckOriginal,
        }
    }

    /// The caller retains the original reviewed person, consent and operation
    /// across all adapter callbacks. Release only the adapter's committed candidate.
    pub(super) fn commit_enrollment(
        &self,
        custody: &impl PreparedPairCustody,
        created: &CreatedWritingNamespace,
        display_name: &str,
        local_cue: &str,
    ) -> PreparedPairResult<EnrollmentReceipt> {
        let Ok(scope) = self.identity() else {
            return PreparedPairResult::CheckOriginal;
        };
        let reservation = &created.reservation;
        if reservation.scope != scope {
            return PreparedPairResult::CheckOriginal;
        }
        let Ok(admitted) = created.custody(custody, self.workspace) else {
            return PreparedPairResult::CheckOriginal;
        };
        if !admitted.originals_current(PreparedPairUse::OriginalObjects) {
            return PreparedPairResult::CheckOriginal;
        }
        let Ok(witness) = serde_json::to_vec(&created.original) else {
            return PreparedPairResult::CheckOriginal;
        };
        let result = write_prepared_pair(self.prepared(), &admitted, |rows| {
            schema::require_original_schema(rows, &scope)?;
            binding::commit_original(
                rows,
                &reservation.owner,
                &reservation.reviewed,
                reservation.child,
                &witness,
                display_name,
                local_cue,
            )
        });
        if !admitted.originals_current(PreparedPairUse::AfterClose) {
            return PreparedPairResult::CheckOriginal;
        }
        result
    }

    #[cfg(test)]
    pub(super) fn select_applicant(
        &self,
        custody: &impl PreparedPairCustody,
        operation: &OwnedOperation<'_>,
        current: &ApplicantContext,
        reserved_child: Uuid,
        child: &File,
    ) -> PreparedPairResult<EnrollmentReceipt> {
        let Ok(scope) = self.identity() else {
            return PreparedPairResult::CheckOriginal;
        };
        let Ok(writing) =
            WritingRootCustody::join(custody, self.workspace, reserved_child, child, false)
        else {
            return PreparedPairResult::CheckOriginal;
        };
        let Ok(witness) = serde_json::to_vec(&writing.original) else {
            return PreparedPairResult::CheckOriginal;
        };
        write_prepared_pair(self.prepared(), &writing, |rows| {
            schema::require_original_schema(rows, &scope)?;
            selection::commit(rows, operation, current, &witness)
        })
    }

    #[cfg(test)]
    pub(super) fn read_owned_receipt(
        &self,
        custody: &impl PreparedPairCustody,
        original: &OwnedOperation<'_>,
        reserved_child: Uuid,
        child: &File,
    ) -> Result<EnrollmentReceipt, PrivateStoreUnavailable> {
        self.read_receipt(custody, original, reserved_child, child, false, |_, _| {
            Ok(())
        })
    }

    fn read_receipt(
        &self,
        custody: &impl PreparedPairCustody,
        original: &OwnedOperation<'_>,
        reserved_child: Uuid,
        child: &File,
        compatible_reader: bool,
        verify: impl FnOnce(
            &private_sqlite::PreparedRows<'_>,
            &EnrollmentReceipt,
        ) -> Result<(), PrivateStoreUnavailable>,
    ) -> Result<EnrollmentReceipt, PrivateStoreUnavailable> {
        let scope = self.identity().map_err(|_| PrivateStoreUnavailable)?;
        let writing =
            WritingRootCustody::join(custody, self.workspace, reserved_child, child, false)
                .map_err(|_| PrivateStoreUnavailable)?;
        let witness = serde_json::to_vec(&writing.original).map_err(|_| PrivateStoreUnavailable)?;
        read_prepared_pair(self.prepared(), &writing, |rows| {
            if compatible_reader {
                schema::require_reader_schema(rows, &scope)?;
            } else {
                schema::require_original_schema(rows, &scope)?;
            }
            let receipt = selection::read_receipt(rows, original, &witness)?;
            verify(rows, &receipt)?;
            Ok(receipt)
        })
    }

    pub(super) fn read_first_enrollment(
        &self,
        custody: &impl PreparedPairCustody,
        original: &OwnedOperation<'_>,
        reserved_child: Uuid,
        child: &File,
        cues: (&str, &str),
    ) -> Result<EnrollmentReceipt, PrivateStoreUnavailable> {
        self.read_receipt(
            custody,
            original,
            reserved_child,
            child,
            true,
            |rows, receipt| {
                let matches: bool = rows.query_row(
                    "SELECT EXISTS (
                    SELECT 1 FROM applicant_bindings AS binding
                    JOIN applicant_receipts AS receipt
                        ON receipt.applicant = binding.applicant
                        AND receipt.enrollment = binding.enrollment
                    WHERE receipt.operation = ?1 AND receipt.kind = 'enrollment'
                        AND receipt.outcome = 'selected'
                        AND binding.display_name = ?2 COLLATE BINARY
                        AND binding.local_cue = ?3 COLLATE BINARY
                )",
                    rusqlite::params![receipt.operation_id.as_bytes().as_slice(), cues.0, cues.1],
                    |row| row.get(0),
                )?;
                if !matches {
                    return Err(PrivateStoreUnavailable);
                }
                binding::require_current_selection(
                    rows,
                    &ApplicantContext::Existing {
                        applicant: *receipt.applicant_id.as_bytes(),
                        enrollment: *receipt.enrollment_generation.as_bytes(),
                        selection: *receipt.selection_generation.as_bytes(),
                    },
                )
            },
        )
    }

    pub(super) fn read_returning_enrollment(
        &self,
        custody: &impl PreparedPairCustody,
        reviewed: &ReviewedPreparation,
        evidence: &OriginalEnrollment,
        watch: impl Fn(&File) -> Result<(), Unconfirmed>,
        first_only: bool,
        company: Option<CompanyContext<'_>>,
    ) -> Result<ReturningEnrollment, PrivateStoreUnavailable> {
        let scope = self.identity().map_err(|_| PrivateStoreUnavailable)?;
        let child = self
            .open_writing_root(evidence.writing_child, &evidence.writing_original)
            .map_err(|_| PrivateStoreUnavailable)?;
        watch(&child).map_err(|_| PrivateStoreUnavailable)?;
        let writing = WritingRootCustody::join(
            custody,
            self.workspace,
            evidence.writing_child,
            &child,
            false,
        )
        .map_err(|_| PrivateStoreUnavailable)?;
        if !evidence.writing_original.is_same_object(&writing.original) {
            return Err(PrivateStoreUnavailable);
        }
        let witness =
            serde_json::to_vec(&evidence.writing_original).map_err(|_| PrivateStoreUnavailable)?;
        let operation = OwnedOperation {
            operation: Uuid::from_bytes(reviewed.operation),
            owner: &self.control.owner,
            intent: &reviewed.intent_digest,
            applicant: Uuid::from_bytes(reviewed.applicant),
        };
        // `identity` rejoined this record with the held folder above. The
        // frozen intent was digested from it.
        let data_parent = self.recorded.parent;
        read_prepared_pair(self.prepared(), &writing, |rows| {
            let extended = schema::require_reader_schema(rows, &scope)?;
            intent::require_created_original(
                rows,
                operation.owner,
                reviewed,
                evidence.writing_child,
                &witness,
            )?;
            if selection::read_receipt(rows, &operation, &witness)? != evidence.receipt {
                return Err(PrivateStoreUnavailable);
            }
            let (name, code) = rows.query_row(
                "SELECT binding.display_name, binding.local_cue FROM applicant_bindings AS binding
                 JOIN applicant_receipts AS receipt
                   ON (receipt.applicant, receipt.enrollment) = (binding.applicant, binding.enrollment)
                 WHERE receipt.operation = ?1 AND receipt.kind = 'enrollment'
                   AND receipt.outcome = 'selected' AND binding.namespace_operation = receipt.operation
                   AND 1 = (SELECT count(*) FROM applicant_bindings WHERE local_cue = binding.local_cue)",
                [reviewed.operation.as_slice()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let presentation =
                ApplicantReviewPresentation::from_original(evidence.presentation, name, code)
                    .filter(|p| {
                        p.original_intent(reviewed, self.control.principal, data_parent)
                            == Some(reviewed.intent_digest)
                    })
                    .ok_or(PrivateStoreUnavailable)?;
            let (active, active_child, active_root) = selection::read_active(rows)?;
            if first_only {
                let single: bool = rows.query_row(
                    "SELECT (SELECT count(*) FROM applicant_namespace_intents) = 1
                         AND (SELECT count(*) FROM applicant_bindings) = 1
                         AND (SELECT count(*) FROM applicant_receipts) = 1
                         AND (SELECT count(*) FROM applicant_selection) = 1",
                    [],
                    |row| row.get(0),
                )?;
                if !single
                    || active != evidence.receipt
                    || active_child != evidence.writing_child
                    || !active_root.is_same_object(&evidence.writing_original)
                    || active.applicant_id.is_nil()
                    || active.enrollment_generation.is_nil()
                    || active.selection_generation.is_nil()
                {
                    return Err(PrivateStoreUnavailable);
                }
            }
            let active_directory = self
                .open_writing_root(active_child, &active_root)
                .map_err(|_| PrivateStoreUnavailable)?;
            watch(&active_directory).map_err(|_| PrivateStoreUnavailable)?;
            Ok(ReturningEnrollment {
                presentation,
                active,
                active_child,
                active_root,
                company: company.map_or(ShelfAttestation::Unavailable, |context| {
                    context.reconcile(rows, extended, evidence, scope)
                }),
            })
        })
    }

    pub(super) fn open_writing_root(
        &self,
        child: Uuid,
        witness: &ObjectWitness,
    ) -> Result<File, Unconfirmed> {
        let file = open_child(
            self.workspace,
            &writing_child_name(child)?,
            libc::O_DIRECTORY | libc::O_RDONLY,
        )?;
        witness.rejoin(&file, true)?;
        Ok(file)
    }

    /// Returns only whether all four enrollment record sets are empty. Neither
    /// state confers applicant authority or identifies a returning person.
    #[cfg(test)]
    pub(super) fn read_initialized_empty(
        &self,
        custody: &impl PreparedPairCustody,
    ) -> Result<bool, PrivateStoreUnavailable> {
        let scope = self.identity().map_err(|_| PrivateStoreUnavailable)?;
        read_prepared_pair(self.prepared(), custody, |rows| {
            schema::require_original_schema(rows, &scope)?;
            schema::has_no_enrollment_records(rows)
        })
    }
}

/// Rejoin the reserved child by its actual name and held object, including near
/// the journal's irreversible cut. A different empty directory cannot qualify.
struct WritingRootCustody<'a, C> {
    caller: &'a C,
    workspace: &'a File,
    child: &'a File,
    name: CString,
    original: ObjectWitness,
    require_empty: bool,
}

impl<'a, C: PreparedPairCustody> WritingRootCustody<'a, C> {
    fn join(
        caller: &'a C,
        workspace: &'a File,
        reserved_child: Uuid,
        child: &'a File,
        require_empty: bool,
    ) -> Result<Self, Unconfirmed> {
        let name = writing_child_name(reserved_child)?;
        let guard = Self {
            caller,
            workspace,
            child,
            name,
            original: ObjectWitness::original(child, true)?,
            require_empty,
        };
        guard.check_child()?;
        Ok(guard)
    }

    fn check_child(&self) -> Result<(), Unconfirmed> {
        let named = open_child(
            self.workspace,
            &self.name,
            libc::O_DIRECTORY | libc::O_RDONLY,
        )?;
        if ObjectWitness::original(&named, true)? != self.original
            || ObjectWitness::original(self.child, true)? != self.original
            || (self.require_empty
                && std::fs::read_dir(descriptor_path(self.child))?
                    .next()
                    .is_some())
        {
            return Err(Unconfirmed);
        }
        Ok(())
    }
}

impl<C: PreparedPairCustody> PreparedPairCustody for WritingRootCustody<'_, C> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        self.caller.originals_current(at) && self.check_child().is_ok()
    }

    fn admit_content_writes(&self) -> bool {
        self.check_child().is_ok()
            && self.caller.admit_content_writes()
            && self.check_child().is_ok()
    }
}

#[cfg(test)]
mod tests;

pub(super) fn writing_child_name(child: Uuid) -> Result<CString, Unconfirmed> {
    if child.is_nil() {
        return Err(Unconfirmed);
    }
    CString::new(format!("applicant-writing-{}", child.simple())).map_err(|_| Unconfirmed)
}

struct CreatedWritingRoot<'a, C> {
    writing: WritingRootCustody<'a, C>,
    creation: &'a RefCell<ExpectedDirectoryCreation>,
}

impl<C: PreparedPairCustody> PreparedPairCustody for CreatedWritingRoot<'_, C> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        self.writing.originals_current(at)
            && self
                .creation
                .try_borrow_mut()
                .is_ok_and(|mut creation| creation.confirm().is_ok())
    }

    fn admit_content_writes(&self) -> bool {
        self.originals_current(PreparedPairUse::OriginalObjects)
            && self.writing.admit_content_writes()
            && self.originals_current(PreparedPairUse::OriginalObjects)
    }
}
