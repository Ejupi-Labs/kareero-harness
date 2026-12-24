//! The fixed version-one direction ledger and its original applicant binding.
use super::*;

const STORE: &str = "CREATE TABLE writing_preference_store (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    signature TEXT NOT NULL CHECK (signature = 'kareero-writing-preferences'),
    version INTEGER NOT NULL CHECK (version = 1),
    scope BLOB NOT NULL CHECK (length(scope) = 32),
    principal INTEGER NOT NULL CHECK (principal > 0),
    operation BLOB NOT NULL CHECK (length(operation) = 16),
    applicant BLOB NOT NULL CHECK (length(applicant) = 16),
    enrollment BLOB NOT NULL CHECK (length(enrollment) = 16),
    selection BLOB NOT NULL CHECK (length(selection) = 16)
) STRICT";
const HEAD: &str = "CREATE TABLE writing_direction_head (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    revision INTEGER NOT NULL CHECK (revision >= 0)
) STRICT";
const REVISIONS: &str = "CREATE TABLE writing_direction_revisions (
    revision INTEGER PRIMARY KEY CHECK (revision > 0),
    record BLOB NOT NULL CHECK (length(record) BETWEEN 1 AND 16384),
    digest BLOB NOT NULL CHECK (length(digest) = 32)
) STRICT";
const OPERATIONS: &str = "CREATE TABLE writing_direction_operations (
    operation BLOB PRIMARY KEY CHECK (length(operation) = 16),
    record BLOB NOT NULL CHECK (length(record) BETWEEN 1 AND 16384),
    digest BLOB NOT NULL CHECK (length(digest) = 32)
) STRICT";

const TABLES: [(&str, &str); 4] = [
    ("writing_preference_store", STORE),
    ("writing_direction_head", HEAD),
    ("writing_direction_revisions", REVISIONS),
    ("writing_direction_operations", OPERATIONS),
];

pub(super) fn initialize(
    rows: &PreparedRows<'_>,
    scope: &[u8; 32],
    principal: u32,
    receipt: &EnrollmentReceipt,
) -> Result<(), PrivateStoreUnavailable> {
    let definitions: u32 =
        rows.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
    if definitions != 0 {
        return Err(PrivateStoreUnavailable);
    }
    for (_, statement) in TABLES {
        rows.execute(statement, [])?;
    }
    rows.execute(
        "INSERT INTO writing_preference_store
         VALUES (1,'kareero-writing-preferences',1,?1,?2,?3,?4,?5,?6)",
        rusqlite::params![
            scope.as_slice(),
            principal,
            receipt.operation_id.as_bytes().as_slice(),
            receipt.applicant_id.as_bytes().as_slice(),
            receipt.enrollment_generation.as_bytes().as_slice(),
            receipt.selection_generation.as_bytes().as_slice(),
        ],
    )?;
    rows.execute("INSERT INTO writing_direction_head VALUES (1,0)", [])?;
    require_genesis(rows, scope, principal, receipt)
}

pub(super) fn require_genesis(
    rows: &PreparedRows<'_>,
    scope: &[u8; 32],
    principal: u32,
    receipt: &EnrollmentReceipt,
) -> Result<(), PrivateStoreUnavailable> {
    require_store(rows, scope, principal, receipt)?;
    let empty: bool = rows.query_row(
        "SELECT EXISTS (SELECT 1 FROM writing_direction_head WHERE slot=1 AND revision=0)
             AND NOT EXISTS (SELECT 1 FROM writing_direction_revisions)
             AND NOT EXISTS (SELECT 1 FROM writing_direction_operations)",
        [],
        |row| row.get(0),
    )?;
    empty.then_some(()).ok_or(PrivateStoreUnavailable)
}

pub(super) fn require_store(
    rows: &PreparedRows<'_>,
    scope: &[u8; 32],
    principal: u32,
    receipt: &EnrollmentReceipt,
) -> Result<(), PrivateStoreUnavailable> {
    let definitions: u32 = rows.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL",
        [],
        |row| row.get(0),
    )?;
    if definitions as usize != TABLES.len() {
        return Err(PrivateStoreUnavailable);
    }
    for (name, statement) in TABLES {
        let actual: String = rows.query_row(
            "SELECT sql FROM sqlite_schema WHERE type='table' AND name=?1",
            [name],
            |row| row.get(0),
        )?;
        if actual != statement {
            return Err(PrivateStoreUnavailable);
        }
    }
    let automatic_index: bool = rows.query_row(
        "SELECT (SELECT count(*) FROM sqlite_schema WHERE sql IS NULL) = 1
            AND EXISTS (SELECT 1 FROM sqlite_schema WHERE sql IS NULL AND type='index'
                        AND name='sqlite_autoindex_writing_direction_operations_1'
                        AND tbl_name='writing_direction_operations')",
        [],
        |row| row.get(0),
    )?;
    let coherent: bool = rows.query_row(
        "SELECT (SELECT count(*) FROM writing_preference_store) = 1
             AND EXISTS (SELECT 1 FROM writing_preference_store WHERE slot=1
                         AND signature='kareero-writing-preferences' AND version=1
                         AND scope=?1 AND principal=?2 AND operation=?3 AND applicant=?4
                         AND enrollment=?5 AND selection=?6)
             AND (SELECT count(*) FROM writing_direction_head) = 1
             AND EXISTS (SELECT 1 FROM writing_direction_head WHERE slot=1 AND revision>=0)",
        rusqlite::params![
            scope.as_slice(),
            principal,
            receipt.operation_id.as_bytes().as_slice(),
            receipt.applicant_id.as_bytes().as_slice(),
            receipt.enrollment_generation.as_bytes().as_slice(),
            receipt.selection_generation.as_bytes().as_slice(),
        ],
        |row| row.get(0),
    )?;
    if automatic_index && coherent {
        Ok(())
    } else {
        Err(PrivateStoreUnavailable)
    }
}
