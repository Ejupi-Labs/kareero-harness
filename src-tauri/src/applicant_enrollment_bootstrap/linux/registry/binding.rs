//! Publish the first binding, active selection and original receipt together.
use super::{ApplicantContext, ReviewedPreparation, intent};
use crate::applicant_enrollment_commands::EnrollmentReceipt;
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use rusqlite::params;
use uuid::Uuid;

pub(super) fn record_original_child(
    rows: &PreparedRows<'_>,
    owner: &[u8; 16],
    reviewed: &ReviewedPreparation,
    reserved_child: Uuid,
    original_child: &[u8],
) -> Result<(), PrivateStoreUnavailable> {
    require_current_selection(rows, &reviewed.expected)?;
    intent::require_original_intent(rows, owner, reviewed, reserved_child)?;
    if rows.execute(
        "UPDATE applicant_namespace_intents SET child_identity = ?1
        WHERE operation = ?2 AND owner = ?3 AND applicant = ?4 AND intent = ?5
            AND child_name = ?6 AND child_identity IS NULL",
        params![
            original_child,
            reviewed.operation.as_slice(),
            owner.as_slice(),
            reviewed.applicant.as_slice(),
            reviewed.intent_digest.as_slice(),
            reserved_child.as_bytes().as_slice(),
        ],
    )? != 1
    {
        return Err(PrivateStoreUnavailable);
    }
    Ok(())
}

pub(super) fn commit_original(
    rows: &PreparedRows<'_>,
    owner: &[u8; 16],
    reviewed: &ReviewedPreparation,
    reserved_child: Uuid,
    original_child: &[u8],
    display_name: &str,
    local_cue: &str,
) -> Result<EnrollmentReceipt, PrivateStoreUnavailable> {
    require_current_selection(rows, &reviewed.expected)?;
    intent::require_original_intent(rows, owner, reviewed, reserved_child)?;
    let enrollment = Uuid::new_v4();
    let selection = Uuid::new_v4();
    if rows.execute(
        "INSERT INTO applicant_bindings (
            applicant, enrollment, namespace_operation, writing_root, display_name, local_cue
        )
        SELECT applicant, ?1, operation, child_identity, ?2, ?3
        FROM applicant_namespace_intents
        WHERE operation = ?4 AND owner = ?5 AND applicant = ?6 AND intent = ?7
            AND child_name = ?8 AND child_identity = ?9",
        params![
            enrollment.as_bytes().as_slice(),
            display_name,
            local_cue,
            reviewed.operation.as_slice(),
            owner.as_slice(),
            reviewed.applicant.as_slice(),
            reviewed.intent_digest.as_slice(),
            reserved_child.as_bytes().as_slice(),
            original_child,
        ],
    )? != 1
    {
        return Err(PrivateStoreUnavailable);
    }
    write_selection(rows, &reviewed.applicant, enrollment, selection)?;
    rows.execute(
        "INSERT INTO applicant_receipts (
            operation, version, kind, outcome, owner, intent, applicant, enrollment, selection
        ) VALUES (?1, 1, 'enrollment', 'selected', ?2, ?3, ?4, ?5, ?6)",
        params![
            reviewed.operation.as_slice(),
            owner.as_slice(),
            reviewed.intent_digest.as_slice(),
            reviewed.applicant.as_slice(),
            enrollment.as_bytes().as_slice(),
            selection.as_bytes().as_slice(),
        ],
    )?;
    Ok(EnrollmentReceipt {
        operation_id: Uuid::from_bytes(reviewed.operation),
        applicant_id: Uuid::from_bytes(reviewed.applicant),
        enrollment_generation: enrollment,
        selection_generation: selection,
    })
}

pub(super) fn require_current_selection(
    rows: &PreparedRows<'_>,
    expected: &ApplicantContext,
) -> Result<(), PrivateStoreUnavailable> {
    let matches: bool = match expected {
        ApplicantContext::DistinctNew { proof_generation } if *proof_generation != [0; 16] => rows
            .query_row(
                "SELECT NOT EXISTS (SELECT 1 FROM applicant_selection)
                    AND NOT EXISTS (SELECT 1 FROM applicant_bindings)",
                [],
                |row| row.get(0),
            )?,
        ApplicantContext::Existing {
            applicant,
            enrollment,
            selection,
        } => rows.query_row(
            "SELECT EXISTS (SELECT 1 FROM applicant_selection
                WHERE slot = 1 AND applicant = ?1 AND enrollment = ?2 AND generation = ?3)",
            params![
                applicant.as_slice(),
                enrollment.as_slice(),
                selection.as_slice()
            ],
            |row| row.get(0),
        )?,
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(PrivateStoreUnavailable)
    }
}

pub(super) fn write_selection(
    rows: &PreparedRows<'_>,
    applicant: &[u8; 16],
    enrollment: Uuid,
    selection: Uuid,
) -> Result<(), PrivateStoreUnavailable> {
    rows.execute(
        "INSERT INTO applicant_selection (slot, applicant, enrollment, generation)
        VALUES (1, ?1, ?2, ?3)
        ON CONFLICT(slot) DO UPDATE SET applicant = excluded.applicant,
            enrollment = excluded.enrollment, generation = excluded.generation",
        params![
            applicant.as_slice(),
            enrollment.as_bytes().as_slice(),
            selection.as_bytes().as_slice()
        ],
    )?;
    Ok(())
}
