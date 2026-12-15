//! Deliberate selection and passive historical receipt use different authority.
#[cfg(test)]
use super::{ApplicantContext, binding};
use crate::applicant_enrollment_commands::EnrollmentReceipt;
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use rusqlite::params;
use uuid::Uuid;

pub(in super::super) struct OwnedOperation<'a> {
    pub(in super::super) operation: Uuid,
    pub(in super::super) owner: &'a [u8; 16],
    pub(in super::super) intent: &'a [u8; 32],
    pub(in super::super) applicant: Uuid,
}

#[cfg(test)]
pub(super) fn commit(
    rows: &PreparedRows<'_>,
    operation: &OwnedOperation<'_>,
    expected: &ApplicantContext,
    root_witness: &[u8],
) -> Result<EnrollmentReceipt, PrivateStoreUnavailable> {
    let ApplicantContext::Existing {
        applicant,
        enrollment,
        selection,
    } = expected
    else {
        return Err(PrivateStoreUnavailable);
    };
    binding::require_current_selection(rows, expected)?;
    if operation.operation.is_nil()
        || operation.applicant.is_nil()
        || *operation.owner == [0; 16]
        || *operation.intent == [0; 32]
    {
        return Err(PrivateStoreUnavailable);
    }
    let target: [u8; 16] = rows.query_row(
        "SELECT enrollment FROM applicant_bindings WHERE applicant = ?1 AND writing_root = ?2
            AND NOT EXISTS (SELECT 1 FROM applicant_namespace_intents WHERE operation = ?3)",
        params![
            operation.applicant.as_bytes().as_slice(),
            root_witness,
            operation.operation.as_bytes().as_slice()
        ],
        |row| row.get(0),
    )?;
    let target_enrollment = Uuid::from_bytes(target);
    let already_current = (operation.applicant.as_bytes(), &target) == (applicant, enrollment);
    let (generation, outcome) = if already_current {
        (Uuid::from_bytes(*selection), "already_current")
    } else {
        let generation = Uuid::new_v4();
        binding::write_selection(
            rows,
            operation.applicant.as_bytes(),
            target_enrollment,
            generation,
        )?;
        (generation, "selected")
    };
    rows.execute(
        "INSERT INTO applicant_receipts (
            operation, version, kind, outcome, owner, intent, applicant, enrollment, selection
        ) VALUES (?1, 1, 'selection', ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            operation.operation.as_bytes().as_slice(),
            outcome,
            operation.owner.as_slice(),
            operation.intent.as_slice(),
            operation.applicant.as_bytes().as_slice(),
            target_enrollment.as_bytes().as_slice(),
            generation.as_bytes().as_slice()
        ],
    )?;
    Ok(EnrollmentReceipt {
        operation_id: operation.operation,
        applicant_id: operation.applicant,
        enrollment_generation: target_enrollment,
        selection_generation: generation,
    })
}

pub(super) fn read_receipt(
    rows: &PreparedRows<'_>,
    original: &OwnedOperation<'_>,
    root_witness: &[u8],
) -> Result<EnrollmentReceipt, PrivateStoreUnavailable> {
    // The independently re-proved original owner supplies these coordinates.
    // There is no join to the active selection or fallback by operation alone.
    let (enrollment, selection) = rows.query_row(
        "SELECT stored.enrollment, stored.selection FROM applicant_receipts AS stored
        JOIN applicant_bindings AS original
            ON original.applicant = stored.applicant AND original.enrollment = stored.enrollment
        WHERE stored.operation = ?1 AND stored.version = 1 AND stored.owner = ?2
            AND stored.intent = ?3 AND stored.applicant = ?4 AND original.writing_root = ?5",
        params![
            original.operation.as_bytes().as_slice(),
            original.owner.as_slice(),
            original.intent.as_slice(),
            original.applicant.as_bytes().as_slice(),
            root_witness
        ],
        |row| Ok((row.get::<_, [u8; 16]>(0)?, row.get::<_, [u8; 16]>(1)?)),
    )?;
    Ok(EnrollmentReceipt {
        operation_id: original.operation,
        applicant_id: original.applicant,
        enrollment_generation: Uuid::from_bytes(enrollment),
        selection_generation: Uuid::from_bytes(selection),
    })
}

/// Require an exact, attributed transition for the active slot, independently
/// of the immutable receipt requested by the returning owner.
pub(super) fn read_active(
    rows: &PreparedRows<'_>,
) -> Result<(EnrollmentReceipt, Uuid, super::ObjectWitness), PrivateStoreUnavailable> {
    let (operation, applicant, enrollment, generation, child, witness) = rows.query_row(
        "SELECT selected.operation, active.applicant, active.enrollment, active.generation,
                namespace.child_name, binding.writing_root
         FROM applicant_selection AS active
         JOIN applicant_bindings AS binding
           ON (binding.applicant, binding.enrollment) = (active.applicant, active.enrollment)
         JOIN applicant_namespace_intents AS namespace
           ON (namespace.operation, namespace.applicant, namespace.child_identity) =
              (binding.namespace_operation, binding.applicant, binding.writing_root)
         JOIN applicant_receipts AS enrollment
           ON (enrollment.operation, enrollment.applicant, enrollment.enrollment,
               enrollment.owner, enrollment.intent) =
              (namespace.operation, binding.applicant, binding.enrollment,
               namespace.owner, namespace.intent)
         JOIN applicant_receipts AS selected
           ON (selected.applicant, selected.enrollment, selected.selection) =
              (active.applicant, active.enrollment, active.generation)
         WHERE active.slot = 1 AND selected.version = 1 AND selected.outcome = 'selected'
           AND enrollment.version = 1 AND enrollment.kind = 'enrollment' AND enrollment.outcome = 'selected'
           AND selected.owner <> ?1 AND selected.intent <> ?2
           AND enrollment.owner <> ?1 AND enrollment.intent <> ?2
           AND (
               (selected.kind = 'enrollment' AND selected.operation = enrollment.operation)
               OR (selected.kind = 'selection' AND selected.operation <> enrollment.operation)
           )
           AND 1 = (
               SELECT count(*) FROM applicant_receipts AS original
               WHERE (original.applicant, original.enrollment, original.selection) =
                     (active.applicant, active.enrollment, active.generation)
                 AND original.outcome = 'selected'
           )",
        params![[0u8; 16].as_slice(), [0u8; 32].as_slice()],
        |r| {
            Ok((
                r.get::<_, [u8; 16]>(0)?,
                r.get::<_, [u8; 16]>(1)?,
                r.get::<_, [u8; 16]>(2)?,
                r.get::<_, [u8; 16]>(3)?,
                r.get::<_, [u8; 16]>(4)?,
                r.get::<_, Vec<u8>>(5)?,
            ))
        },
    )?;
    if [operation, applicant, enrollment, generation, child].contains(&[0; 16]) {
        return Err(PrivateStoreUnavailable);
    }
    let witness = serde_json::from_slice(&witness).map_err(|_| PrivateStoreUnavailable)?;
    Ok((
        EnrollmentReceipt {
            operation_id: Uuid::from_bytes(operation),
            applicant_id: Uuid::from_bytes(applicant),
            enrollment_generation: Uuid::from_bytes(enrollment),
            selection_generation: Uuid::from_bytes(generation),
        },
        Uuid::from_bytes(child),
        witness,
    ))
}
