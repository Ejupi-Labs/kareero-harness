//! Version-two confirmation sequence, independent of the inspection-attempt ledger.
use super::{Checked, CustodyUnavailable, Result, v4, verify_version_schema};
use crate::saved_cv_inspection::{
    contract::{AdmissionLockWitness, sha256, valid_hash, valid_id},
    plain_content::DOCUMENT_LINE_LIMIT,
};
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub(super) const VERSION: i64 = 2;
const MAX_RECORDS: usize = 256;
const MAX_BYTES: usize = 4096;
const HEAD: &str = "CREATE TABLE inspection_passage_head(singleton INTEGER PRIMARY KEY CHECK(singleton=1),generation TEXT NOT NULL,confirmations INTEGER NOT NULL CHECK(confirmations BETWEEN 0 AND 256),last_digest TEXT) STRICT";
const RECORDS: &str = "CREATE TABLE inspection_passages(ordinal INTEGER PRIMARY KEY,operation TEXT NOT NULL UNIQUE,file_version TEXT NOT NULL,payload TEXT NOT NULL,digest TEXT NOT NULL) STRICT";
pub(super) const SCHEMA: [(&str, &str); 2] = [
    ("inspection_passage_head", HEAD),
    ("inspection_passages", RECORDS),
];

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PassageClaim {
    pub(crate) file_version_id: String,
    pub(crate) binding_digest: String,
    pub(crate) comparison_digest: String,
    pub(crate) owner_digest: String,
}

impl PassageClaim {
    pub(super) fn valid(&self) -> bool {
        valid_id(&self.file_version_id)
            && valid_hash(&self.binding_digest)
            && valid_hash(&self.comparison_digest)
            && valid_hash(&self.owner_digest)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PassagePositions {
    pub(crate) name: u8,
    pub(crate) contact: Vec<u8>,
    pub(crate) essential: Vec<u8>,
}

impl PassagePositions {
    pub(crate) fn valid(&self) -> bool {
        let eligible_number =
            |number: &u8| (1..=DOCUMENT_LINE_LIMIT).contains(&usize::from(*number));
        let ordered = |positions: &[u8]| {
            !positions.is_empty()
                && positions.iter().all(eligible_number)
                && positions.windows(2).all(|pair| pair[0] < pair[1])
        };
        eligible_number(&self.name) && ordered(&self.contact) && ordered(&self.essential)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PassageConfirmation {
    pub(crate) operation: Uuid,
    pub(crate) predecessor: Option<Uuid>,
    pub(crate) revision: u32,
    pub(crate) positions: PassagePositions,
    pub(crate) confirmed_at_ms: i64,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum PassageAppend {
    Confirmed(PassageConfirmation),
    Refused,
    Uncertain,
}

#[derive(Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StoredPassage {
    generation: Uuid,
    ordinal: usize,
    previous_digest: Option<String>,
    pub(super) lock: AdmissionLockWitness,
    pub(super) claim: PassageClaim,
    pub(super) confirmation: PassageConfirmation,
}

pub(super) fn initialize_head(db: &Connection, generation: Uuid) -> Result<()> {
    for (_, statement) in SCHEMA {
        db.execute(statement, []).checked()?;
    }
    db.execute(
        "INSERT INTO inspection_passage_head VALUES(1,?1,0,NULL)",
        [generation.to_string()],
    )
    .checked()?;
    Ok(())
}

pub(super) fn read_ledger(db: &Connection, generation: Uuid) -> Result<Vec<StoredPassage>> {
    verify_version_schema(db, VERSION)?;
    let (heads, ledger_generation, count, head): (i64, String, i64, Option<String>) = db.query_row(
        "SELECT (SELECT count(*) FROM inspection_passage_head),generation,confirmations,last_digest FROM inspection_passage_head WHERE singleton=1",
        [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    ).checked()?;
    let count = usize::try_from(count).checked()?;
    if heads != 1 || ledger_generation != generation.to_string() || count > MAX_RECORDS {
        return Err(CustodyUnavailable);
    }
    let mut statement = db.prepare(
        "SELECT ordinal,operation,file_version,CASE WHEN length(CAST(payload AS BLOB))<=4096 THEN payload END,digest FROM inspection_passages ORDER BY ordinal LIMIT 257",
    ).checked()?;
    let mut rows = statement.query([]).checked()?;
    let mut records: Vec<StoredPassage> = Vec::new();
    let mut latest = BTreeMap::<String, usize>::new();
    let mut previous = None;
    while let Some(row) = rows.next().checked()? {
        let (ordinal, operation, file, payload, digest): (i64, String, String, String, String) = (
            row.get(0).checked()?,
            row.get(1).checked()?,
            row.get(2).checked()?,
            row.get(3).checked()?,
            row.get(4).checked()?,
        );
        let ordinal = usize::try_from(ordinal).checked()?;
        let record: StoredPassage = serde_json::from_str(&payload).checked()?;
        let confirmation = &record.confirmation;
        let predecessor = latest.get(&file).map(|index| &records[*index]);
        if ordinal != records.len() + 1
            || ordinal > count
            || record.ordinal != ordinal
            || record.generation != generation
            || record.previous_digest != previous
            || !v4(record.lock.nonce)
            || records
                .first()
                .is_some_and(|first| first.lock != record.lock)
            || !record.claim.valid()
            || record.claim.file_version_id != file
            || !v4(confirmation.operation)
            || operation != confirmation.operation.to_string()
            || confirmation.confirmed_at_ms <= 0
            || !confirmation.positions.valid()
            || confirmation.predecessor != predecessor.map(|entry| entry.confirmation.operation)
            || confirmation.revision
                != predecessor.map_or(1, |entry| entry.confirmation.revision + 1)
            || predecessor.is_some_and(|entry| entry.claim != record.claim)
            || serde_json::to_string(&record).checked()? != payload
            || sha256(payload.as_bytes()) != digest
        {
            return Err(CustodyUnavailable);
        }
        latest.insert(file, records.len());
        records.push(record);
        previous = Some(digest);
    }
    if records.len() != count || head != previous {
        return Err(CustodyUnavailable);
    }
    Ok(records)
}

pub(super) fn exact_record<'a>(
    records: &'a [StoredPassage],
    claim: &PassageClaim,
    operation: Option<Uuid>,
) -> Result<Option<&'a PassageConfirmation>> {
    if !claim.valid() || operation.is_some_and(|id| !v4(id)) {
        return Err(CustodyUnavailable);
    }
    if records.iter().any(|entry| {
        entry.claim != *claim
            && (entry.claim.file_version_id == claim.file_version_id
                || operation == Some(entry.confirmation.operation))
    }) {
        return Err(CustodyUnavailable);
    }
    Ok(records
        .iter()
        .rev()
        .find(|entry| {
            entry.claim == *claim && operation.is_none_or(|id| id == entry.confirmation.operation)
        })
        .map(|entry| &entry.confirmation))
}

pub(super) fn append_record(
    tx: &Transaction<'_>,
    generation: Uuid,
    claim: &PassageClaim,
    (operation, predecessor, positions): (Uuid, Option<Uuid>, PassagePositions),
    lock: AdmissionLockWitness,
) -> Result<PassageConfirmation> {
    let existing = read_ledger(tx, generation)?;
    let latest = exact_record(&existing, claim, None)?;
    if existing.len() >= MAX_RECORDS
        || !v4(operation)
        || !v4(lock.nonce)
        || !positions.valid()
        || predecessor != latest.map(|value| value.operation)
        || existing.first().is_some_and(|row| row.lock != lock)
        || existing
            .iter()
            .any(|row| row.confirmation.operation == operation)
    {
        return Err(CustodyUnavailable);
    }
    let previous_digest: Option<String> = tx
        .query_row(
            "SELECT last_digest FROM inspection_passage_head WHERE singleton=1",
            [],
            |row| row.get(0),
        )
        .checked()?;
    let confirmation = PassageConfirmation {
        operation,
        predecessor,
        positions,
        revision: latest.map_or(1, |value| value.revision + 1),
        confirmed_at_ms: i64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .checked()?
                .as_millis(),
        )
        .checked()?,
    };
    let record = StoredPassage {
        generation,
        ordinal: existing.len() + 1,
        previous_digest: previous_digest.clone(),
        lock,
        claim: claim.clone(),
        confirmation,
    };
    let payload = serde_json::to_string(&record).checked()?;
    if payload.len() > MAX_BYTES {
        return Err(CustodyUnavailable);
    }
    let digest = sha256(payload.as_bytes());
    let ordinal = i64::try_from(record.ordinal).checked()?;
    tx.execute(
        "INSERT INTO inspection_passages VALUES(?1,?2,?3,?4,?5)",
        params![
            ordinal,
            operation.to_string(),
            claim.file_version_id,
            payload,
            digest
        ],
    )
    .checked()?;
    let changed = tx.execute(
        "UPDATE inspection_passage_head SET confirmations=?1,last_digest=?2 WHERE singleton=1 AND generation=?3 AND confirmations=?4 AND last_digest IS ?5",
        params![ordinal, digest, generation.to_string(), ordinal - 1, previous_digest],
    ).checked()?;
    if changed != 1 {
        return Err(CustodyUnavailable);
    }
    Ok(record.confirmation)
}
