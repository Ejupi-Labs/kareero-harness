//! Exact private experience schema and the original account's only current rows.
use super::*;
use private_sqlite::PreparedRows;
use rusqlite::{OptionalExtension, params};

const MAX_COMPANIES: u32 = 10_000;

const OWNER: &str = "CREATE TABLE private_experience_store (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    purpose TEXT NOT NULL CHECK (purpose = 'kareero-private-employer-experiences'),
    version INTEGER NOT NULL CHECK (version = 1),
    identity BLOB NOT NULL CHECK (length(identity) = 16),
    principal INTEGER NOT NULL CHECK (principal > 0),
    applicant BLOB NOT NULL CHECK (length(applicant) = 16),
    enrollment BLOB NOT NULL CHECK (length(enrollment) = 16)
) STRICT";

const CURRENT: &str = "CREATE TABLE private_experience_current (
    company BLOB PRIMARY KEY CHECK (length(company) = 16),
    revision BLOB NOT NULL CHECK (length(revision) = 16),
    note BLOB CHECK (length(note) BETWEEN 1 AND 4096)
) STRICT";

pub(super) fn initialize(
    rows: &PreparedRows<'_>,
    owner: &HeldWritingOwner<'_>,
    domain: Uuid,
) -> Result<(), PrivateStoreUnavailable> {
    let definitions: u32 =
        rows.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
    if definitions != 0 {
        return Err(PrivateStoreUnavailable);
    }
    rows.execute(OWNER, [])?;
    rows.execute(CURRENT, [])?;
    rows.execute(
        "INSERT INTO private_experience_store
         VALUES (1,'kareero-private-employer-experiences',1,?1,?2,?3,?4)",
        params![
            domain.as_bytes().as_slice(),
            owner.principal,
            owner.receipt.applicant_id.as_bytes().as_slice(),
            owner.receipt.enrollment_generation.as_bytes().as_slice(),
        ],
    )?;
    Ok(())
}

pub(super) fn require(
    rows: &PreparedRows<'_>,
    owner: &HeldWritingOwner<'_>,
    domain: Uuid,
) -> Result<(), PrivateStoreUnavailable> {
    let definitions: u32 =
        rows.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
    if definitions != 3 {
        return Err(PrivateStoreUnavailable);
    }
    for (name, statement) in [
        ("private_experience_store", OWNER),
        ("private_experience_current", CURRENT),
    ] {
        let actual: String = rows.query_row(
            "SELECT sql FROM sqlite_schema WHERE type='table' AND name=?1 AND tbl_name=?1",
            [name],
            |row| row.get(0),
        )?;
        if actual != statement {
            return Err(PrivateStoreUnavailable);
        }
    }
    let exact: bool = rows.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema
                         WHERE type='index' AND name='sqlite_autoindex_private_experience_current_1'
                           AND tbl_name='private_experience_current' AND sql IS NULL)
            AND (SELECT count(*) FROM private_experience_store) = 1
            AND EXISTS (SELECT 1 FROM private_experience_store
                         WHERE slot=1 AND purpose='kareero-private-employer-experiences'
                           AND version=1 AND identity=?1 AND principal=?2
                           AND applicant=?3 AND enrollment=?4)
            AND (SELECT count(*) FROM private_experience_current) <= ?5",
        params![
            domain.as_bytes().as_slice(),
            owner.principal,
            owner.receipt.applicant_id.as_bytes().as_slice(),
            owner.receipt.enrollment_generation.as_bytes().as_slice(),
            MAX_COMPANIES,
        ],
        |row| row.get(0),
    )?;
    exact.then_some(()).ok_or(PrivateStoreUnavailable)
}

pub(super) fn current(
    rows: &PreparedRows<'_>,
    company: Uuid,
) -> Result<Current, PrivateStoreUnavailable> {
    let record = rows
        .query_row(
            "SELECT revision,note FROM private_experience_current WHERE company=?1",
            [company.as_bytes().as_slice()],
            |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Option<Vec<u8>>>(1)?)),
        )
        .optional()?;
    let Some((revision, note)) = record else {
        return Ok(Current::ABSENT);
    };
    let revision = Uuid::from_slice(&revision).map_err(|_| PrivateStoreUnavailable)?;
    let text = note
        .map(String::from_utf8)
        .transpose()
        .map_err(|_| PrivateStoreUnavailable)?;
    if !valid_revision(revision) || text.as_deref().is_some_and(|text| !valid_text(text)) {
        return Err(PrivateStoreUnavailable);
    }
    Ok(Current {
        revision: Some(revision),
        text,
    })
}

pub(super) fn replace(
    rows: &PreparedRows<'_>,
    company: Uuid,
    change: &Change,
) -> Result<(), PrivateStoreUnavailable> {
    let written = if let Some(previous) = change.expected {
        rows.execute(
            "UPDATE private_experience_current SET revision=?2,note=?3
             WHERE company=?1 AND revision=?4",
            params![
                company.as_bytes().as_slice(),
                change.revision.as_bytes().as_slice(),
                change.text.as_deref().map(str::as_bytes),
                previous.as_bytes().as_slice(),
            ],
        )?
    } else {
        rows.execute(
            "INSERT INTO private_experience_current (company,revision,note)
             SELECT ?1,?2,?3 WHERE (SELECT count(*) FROM private_experience_current) < ?4",
            params![
                company.as_bytes().as_slice(),
                change.revision.as_bytes().as_slice(),
                change.text.as_deref().map(str::as_bytes),
                MAX_COMPANIES,
            ],
        )?
    };
    (written == 1).then_some(()).ok_or(PrivateStoreUnavailable)
}
