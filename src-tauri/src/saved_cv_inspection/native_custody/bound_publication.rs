//! The first bound publication advances exactly one canonical custody row.
use super::*;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Completion<W> {
    pub(super) witness: W,
    pub(super) snapshot: W,
    pub(super) reservation_digest: Hash,
    pub(super) snapshot_digest: Hash,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CompletedRow<W> {
    generation: Uuid,
    reservation: AdmissionReservation,
    legacy: (),
    publication_completion: Completion<W>,
}

fn require(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or(CustodyUnavailable)
}

fn unpublished_payload(generation: Uuid, reservation: &AdmissionReservation) -> Result<String> {
    require(
        v4(generation)
            && reservation.first_snapshot
            && reservation.passage_commitment.is_some()
            && reservation.request.valid()
            && reservation.request.intent.predecessor().is_none()
            && valid_id(&reservation.attempt_id)
            && valid_hash(&reservation.requested_configuration)
            && v4(reservation.store_witness)
            && v4(reservation.lock.nonce),
    )?;
    let payload = serde_json::to_string(&DurableReservation::<()> {
        generation,
        reservation: reservation.clone(),
        legacy: None,
    })
    .checked()?;
    require(payload.len() <= MAX_RECORD_BYTES)?;
    Ok(payload)
}

fn anchored(db: &Connection, generation: Uuid, operation: &str) -> Result<()> {
    let (profiles, rows, anchored): (i64, i64, i64) = db
        .query_row(
            "SELECT (SELECT count(*) FROM inspection_profile),
                (SELECT count(*) FROM inspection_reservations),
                (SELECT count(*) FROM inspection_profile WHERE singleton=1
                 AND generation=?1 AND reservations=1 AND first_operation=?2)",
            params![generation.to_string(), operation],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .checked()?;
    require((profiles, rows, anchored) == (1, 1, 1))
}

fn update(
    tx: &Transaction<'_>,
    generation: Uuid,
    reservation: &AdmissionReservation,
    old: i64,
    new: i64,
    next_payload: Option<&str>,
) -> Result<()> {
    anchored(tx, generation, &reservation.request.operation_id)?;
    let payload = unpublished_payload(generation, reservation)?;
    let destination = next_payload.unwrap_or(&payload);
    require(destination.len() <= MAX_RECORD_BYTES)?;
    let changed = tx
        .execute(
            "UPDATE inspection_reservations SET phase=?1,payload=?2,digest=?3
         WHERE ordinal=1 AND operation=?4 AND file_version=?5 AND attempt=?6
           AND phase=?7 AND payload=?8 AND digest=?9",
            params![
                new,
                destination,
                sha256(destination.as_bytes()),
                reservation.request.operation_id,
                reservation.request.binding.file_version_id,
                reservation.attempt_id,
                old,
                payload,
                sha256(payload.as_bytes())
            ],
        )
        .checked()?;
    require(changed == 1)
}

pub(super) fn advance(
    tx: &Transaction<'_>,
    generation: Uuid,
    reservation: &AdmissionReservation,
    old: ReservationPhase,
) -> Result<()> {
    let phase = match old {
        ReservationPhase::Unpublished => 0,
        ReservationPhase::PublicationFenced => 1,
        ReservationPhase::SnapshotPublicationClaimed => return Err(CustodyUnavailable),
    };
    update(tx, generation, reservation, phase, phase + 1, None)
}

fn validate<W: Eq>(reservation: &AdmissionReservation, proof: &Completion<W>) -> Result<()> {
    require(
        proof.witness != proof.snapshot
            && valid_hash(&proof.snapshot_digest)
            && sha256(&serde_json::to_vec(reservation).checked()?) == proof.reservation_digest,
    )
}

pub(super) fn complete<W: Clone + Eq + Serialize>(
    tx: &Transaction<'_>,
    generation: Uuid,
    reservation: &AdmissionReservation,
    proof: &Completion<W>,
) -> Result<()> {
    validate(reservation, proof)?;
    let payload = serde_json::to_string(&CompletedRow {
        generation,
        reservation: reservation.clone(),
        legacy: (),
        publication_completion: proof.clone(),
    })
    .checked()?;
    update(tx, generation, reservation, 2, 2, Some(&payload))
}

pub(super) fn read_completion<W: Eq + Serialize + serde::de::DeserializeOwned>(
    db: &Connection,
    generation: Uuid,
    reservation: &AdmissionReservation,
) -> Result<Option<Completion<W>>> {
    anchored(db, generation, &reservation.request.operation_id)?;
    let original = unpublished_payload(generation, reservation)?;
    let (phase, payload, digest): (i64, String, String) = db
        .query_row(
            "SELECT phase,payload,digest FROM inspection_reservations
         WHERE ordinal=1 AND operation=?1 AND file_version=?2 AND attempt=?3
           AND length(CAST(payload AS BLOB))<=?4",
            params![
                reservation.request.operation_id,
                reservation.request.binding.file_version_id,
                reservation.attempt_id,
                i64::try_from(MAX_RECORD_BYTES).checked()?
            ],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .checked()?;
    require(sha256(payload.as_bytes()) == digest)?;
    if payload == original {
        require((0..=2).contains(&phase))?;
        return Ok(None);
    }
    let record: CompletedRow<W> = serde_json::from_str(&payload).checked()?;
    require(
        phase == 2
            && record.generation == generation
            && record.reservation == *reservation
            && serde_json::to_string(&record).checked()? == payload,
    )?;
    validate(reservation, &record.publication_completion)?;
    Ok(Some(record.publication_completion))
}

pub(super) fn recorded_reservation(
    db: &Connection,
    operation: &str,
) -> Result<AdmissionReservation> {
    let payload: String = db
        .query_row(
            "SELECT payload FROM inspection_reservations WHERE ordinal=1 AND phase=2
         AND operation=?1 AND length(CAST(payload AS BLOB))<=?2",
            params![operation, i64::try_from(MAX_RECORD_BYTES).checked()?],
            |row| row.get(0),
        )
        .checked()?;
    let value: CompletedRow<serde_json::Value> = serde_json::from_str(&payload).checked()?;
    Ok(value.reservation)
}
