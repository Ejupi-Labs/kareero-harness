//! Reserve a writing namespace as a registry transaction before any filesystem effect.
use super::{ApplicantContext, ReviewedPreparation};
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use rusqlite::params;
use uuid::Uuid;

pub(super) fn reserve(
    rows: &PreparedRows<'_>,
    owner: &[u8; 16],
    reviewed: &ReviewedPreparation,
) -> Result<Uuid, PrivateStoreUnavailable> {
    if *owner == [0; 16]
        || reviewed.operation == [0; 16]
        || reviewed.applicant == [0; 16]
        || reviewed.intent_digest == [0; 32]
    {
        return Err(PrivateStoreUnavailable);
    }
    let (active_applicant, active_enrollment, active_selection, new_scope) =
        expected_values(&reviewed.expected)?;
    let child = Uuid::new_v4();
    let inserted = rows.execute(
        "INSERT INTO applicant_namespace_intents (
            operation, applicant, owner, intent, expected_applicant, expected_enrollment,
            expected_selection, new_scope, child_name
        )
        SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9
        WHERE NOT EXISTS (
            SELECT 1 FROM applicant_namespace_intents AS pending
            WHERE NOT EXISTS (
                SELECT 1 FROM applicant_bindings AS binding
                WHERE binding.namespace_operation = pending.operation
            )
        ) AND NOT EXISTS (SELECT 1 FROM applicant_bindings WHERE applicant = ?2)
        AND NOT EXISTS (SELECT 1 FROM applicant_receipts WHERE operation = ?1)
        AND (
            (?8 IS NOT NULL AND NOT EXISTS (SELECT 1 FROM applicant_selection)
                AND NOT EXISTS (SELECT 1 FROM applicant_bindings))
            OR EXISTS (
                SELECT 1 FROM applicant_selection
                WHERE slot = 1 AND applicant = ?5 AND enrollment = ?6 AND generation = ?7
            )
        )",
        params![
            reviewed.operation.as_slice(),
            reviewed.applicant.as_slice(),
            owner.as_slice(),
            reviewed.intent_digest.as_slice(),
            active_applicant,
            active_enrollment,
            active_selection,
            new_scope,
            child.as_bytes().as_slice(),
        ],
    )?;
    if inserted != 1 {
        return Err(PrivateStoreUnavailable);
    }
    Ok(child)
}

type StoredExpectedSelection<'a> = (
    Option<&'a [u8]>,
    Option<&'a [u8]>,
    Option<&'a [u8]>,
    Option<&'a [u8]>,
);

fn expected_values(
    expected: &ApplicantContext,
) -> Result<StoredExpectedSelection<'_>, PrivateStoreUnavailable> {
    match expected {
        ApplicantContext::DistinctNew { proof_generation } if *proof_generation != [0; 16] => {
            Ok((None, None, None, Some(proof_generation.as_slice())))
        }
        ApplicantContext::Existing {
            applicant,
            enrollment,
            selection,
        } if [applicant, enrollment, selection]
            .iter()
            .all(|id| **id != [0; 16]) =>
        {
            Ok((
                Some(applicant.as_slice()),
                Some(enrollment.as_slice()),
                Some(selection.as_slice()),
                None,
            ))
        }
        _ => Err(PrivateStoreUnavailable),
    }
}

pub(super) fn require_original_intent(
    rows: &PreparedRows<'_>,
    owner: &[u8; 16],
    reviewed: &ReviewedPreparation,
    reserved_child: Uuid,
) -> Result<(), PrivateStoreUnavailable> {
    let (applicant, enrollment, selection, new_scope) = expected_values(&reviewed.expected)?;
    let matches: bool = rows.query_row(
        "SELECT EXISTS (SELECT 1 FROM applicant_namespace_intents WHERE operation = ?1
            AND applicant = ?2 AND owner = ?3 AND intent = ?4 AND child_name = ?5
            AND expected_applicant IS ?6 AND expected_enrollment IS ?7
            AND expected_selection IS ?8 AND new_scope IS ?9)",
        params![
            reviewed.operation.as_slice(),
            reviewed.applicant.as_slice(),
            owner.as_slice(),
            reviewed.intent_digest.as_slice(),
            reserved_child.as_bytes().as_slice(),
            applicant,
            enrollment,
            selection,
            new_scope
        ],
        |row| row.get(0),
    )?;
    if matches {
        Ok(())
    } else {
        Err(PrivateStoreUnavailable)
    }
}

pub(super) fn require_uncreated_original(
    rows: &PreparedRows<'_>,
    owner: &[u8; 16],
    reviewed: &ReviewedPreparation,
    child: Uuid,
) -> Result<(), PrivateStoreUnavailable> {
    require_original_intent(rows, owner, reviewed, child)?;
    let uncreated: bool = rows.query_row(
        "SELECT child_identity IS NULL FROM applicant_namespace_intents WHERE operation = ?1",
        [reviewed.operation.as_slice()],
        |row| row.get(0),
    )?;
    if uncreated {
        Ok(())
    } else {
        Err(PrivateStoreUnavailable)
    }
}

pub(super) fn require_created_original(
    rows: &PreparedRows<'_>,
    owner: &[u8; 16],
    reviewed: &ReviewedPreparation,
    reserved_child: Uuid,
    witness: &[u8],
) -> Result<(), PrivateStoreUnavailable> {
    require_original_intent(rows, owner, reviewed, reserved_child)?;
    let matches: bool = rows.query_row(
        "SELECT child_identity IS ?2 FROM applicant_namespace_intents WHERE operation = ?1",
        params![reviewed.operation.as_slice(), witness],
        |row| row.get(0),
    )?;
    matches.then_some(()).ok_or(PrivateStoreUnavailable)
}
