//! The first committed applicant registry has its own signature and version.
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};

const IDENTITY: &str = "CREATE TABLE applicant_registry (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    signature TEXT NOT NULL CHECK (signature = 'kareero-applicant-registry'),
    version INTEGER NOT NULL CHECK (version = 1),
    original_scope BLOB NOT NULL CHECK (length(original_scope) = 32)
) STRICT";

const NAMESPACE_INTENTS: &str = "CREATE TABLE applicant_namespace_intents (
    operation BLOB PRIMARY KEY CHECK (length(operation) = 16),
    applicant BLOB NOT NULL UNIQUE CHECK (length(applicant) = 16),
    owner BLOB NOT NULL CHECK (length(owner) = 16),
    intent BLOB NOT NULL CHECK (length(intent) = 32),
    expected_applicant BLOB,
    expected_enrollment BLOB,
    expected_selection BLOB,
    new_scope BLOB,
    child_name BLOB NOT NULL UNIQUE CHECK (length(child_name) = 16),
    child_identity BLOB UNIQUE,
    CHECK (
        (expected_applicant IS NULL AND expected_enrollment IS NULL AND expected_selection IS NULL
            AND new_scope IS NOT NULL AND length(new_scope) = 16)
        OR (expected_applicant IS NOT NULL AND length(expected_applicant) = 16
            AND expected_enrollment IS NOT NULL AND length(expected_enrollment) = 16
            AND expected_selection IS NOT NULL AND length(expected_selection) = 16
            AND new_scope IS NULL)
    ),
    UNIQUE (operation, applicant, child_identity)
) STRICT";

const BINDINGS: &str = "CREATE TABLE applicant_bindings (
    applicant BLOB PRIMARY KEY CHECK (length(applicant) = 16),
    enrollment BLOB NOT NULL UNIQUE CHECK (length(enrollment) = 16),
    namespace_operation BLOB NOT NULL UNIQUE,
    writing_root BLOB NOT NULL UNIQUE,
    display_name TEXT NOT NULL CHECK (length(display_name) > 0),
    local_cue TEXT NOT NULL CHECK (length(local_cue) > 0),
    FOREIGN KEY (namespace_operation, applicant, writing_root)
        REFERENCES applicant_namespace_intents (operation, applicant, child_identity),
    UNIQUE (applicant, enrollment)
) STRICT";

const SELECTION: &str = "CREATE TABLE applicant_selection (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    applicant BLOB NOT NULL,
    enrollment BLOB NOT NULL,
    generation BLOB NOT NULL CHECK (length(generation) = 16),
    FOREIGN KEY (applicant, enrollment) REFERENCES applicant_bindings (applicant, enrollment)
) STRICT";

const RECEIPTS: &str = "CREATE TABLE applicant_receipts (
    operation BLOB PRIMARY KEY CHECK (length(operation) = 16),
    version INTEGER NOT NULL CHECK (version = 1),
    kind TEXT NOT NULL CHECK (kind IN ('enrollment', 'selection')),
    outcome TEXT NOT NULL CHECK (outcome IN ('selected', 'already_current')),
    owner BLOB NOT NULL CHECK (length(owner) = 16),
    intent BLOB NOT NULL CHECK (length(intent) = 32),
    applicant BLOB NOT NULL,
    enrollment BLOB NOT NULL,
    selection BLOB NOT NULL CHECK (length(selection) = 16),
    CHECK (kind <> 'enrollment' OR outcome = 'selected'),
    FOREIGN KEY (applicant, enrollment) REFERENCES applicant_bindings (applicant, enrollment)
) STRICT";

const TABLES: [(&str, &str); 5] = [
    ("applicant_registry", IDENTITY),
    ("applicant_namespace_intents", NAMESPACE_INTENTS),
    ("applicant_bindings", BINDINGS),
    ("applicant_selection", SELECTION),
    ("applicant_receipts", RECEIPTS),
];

pub(super) fn initialize(
    rows: &PreparedRows<'_>,
    original_scope: &[u8; 32],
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
        "INSERT INTO applicant_registry VALUES (1, 'kareero-applicant-registry', 1, ?1)",
        [original_scope.as_slice()],
    )?;
    Ok(())
}

pub(super) fn require_original_schema(
    rows: &PreparedRows<'_>,
    original_scope: &[u8; 32],
) -> Result<(), PrivateStoreUnavailable> {
    let definitions: u32 = rows.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL",
        [],
        |row| row.get(0),
    )?;
    if definitions as usize != TABLES.len() {
        return Err(PrivateStoreUnavailable);
    }
    for (name, expected) in TABLES {
        let actual: String = rows.query_row(
            "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?1",
            [name],
            |row| row.get(0),
        )?;
        if actual != expected {
            return Err(PrivateStoreUnavailable);
        }
    }
    let scope_matches: bool = rows.query_row(
        "SELECT original_scope = ?1 FROM applicant_registry
            WHERE slot = 1 AND signature = 'kareero-applicant-registry' AND version = 1",
        [original_scope.as_slice()],
        |row| row.get(0),
    )?;
    if !scope_matches {
        return Err(PrivateStoreUnavailable);
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn has_no_enrollment_records(
    rows: &PreparedRows<'_>,
) -> Result<bool, PrivateStoreUnavailable> {
    Ok(rows.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM applicant_namespace_intents)
            AND NOT EXISTS (SELECT 1 FROM applicant_bindings)
            AND NOT EXISTS (SELECT 1 FROM applicant_selection)
            AND NOT EXISTS (SELECT 1 FROM applicant_receipts)",
        [],
        |row| row.get(0),
    )?)
}

#[cfg(test)]
mod tests;
