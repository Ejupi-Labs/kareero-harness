//! Additive applicant-reported history, stored separately from applications and imported history.
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use rusqlite::params;
use uuid::Uuid;

const FORMAT: &str = "CREATE TABLE report_store (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    signature TEXT NOT NULL CHECK (signature = 'kareero-applicant-reported-history'),
    version INTEGER NOT NULL CHECK (version = 1),
    applicant BLOB NOT NULL CHECK (length(applicant) = 16),
    physical_scope BLOB NOT NULL CHECK (length(physical_scope) = 32)
) STRICT";

const REPORTS: &str = "CREATE TABLE applicant_reports (
    report BLOB NOT NULL PRIMARY KEY CHECK (length(report) = 16),
    original_request BLOB NOT NULL UNIQUE CHECK (length(original_request) = 16),
    first_revision INTEGER NOT NULL DEFAULT 1 CHECK (first_revision = 1),
    origin TEXT NOT NULL CHECK (origin = 'applicant_reported'),
    goal BLOB NOT NULL CHECK (length(goal) = 16),
    campaign BLOB NOT NULL CHECK (length(campaign) = 16),
    assessment BLOB NOT NULL CHECK (length(assessment) = 16),
    occurrence BLOB NOT NULL CHECK (length(occurrence) = 32),
    official_authority TEXT NOT NULL CHECK (length(official_authority) > 0),
    official_tenant TEXT NOT NULL CHECK (length(official_tenant) > 0),
    official_posting TEXT NOT NULL CHECK (length(official_posting) > 0),
    UNIQUE (goal, campaign, assessment, occurrence, report),
    FOREIGN KEY (report, first_revision, original_request)
        REFERENCES report_revisions (report, revision, request) DEFERRABLE INITIALLY DEFERRED
) STRICT";

const REVISIONS: &str = "CREATE TABLE report_revisions (
    report BLOB NOT NULL REFERENCES applicant_reports(report),
    revision INTEGER NOT NULL CHECK (revision > 0),
    previous_revision INTEGER,
    request BLOB NOT NULL UNIQUE CHECK (length(request) = 16),
    change TEXT NOT NULL CHECK (change IN ('recorded', 'corrected', 'withdrawn')),
    channel TEXT NOT NULL CHECK (channel IN ('employer_website', 'email', 'other', 'unknown')),
    application_date TEXT CHECK (application_date IS NULL OR length(application_date) = 10),
    recorded_at INTEGER NOT NULL CHECK (recorded_at >= 0),
    PRIMARY KEY (report, revision),
    UNIQUE (report, revision, request),
    CHECK ((change = 'recorded' AND revision = 1 AND previous_revision IS NULL)
        OR (change IN ('corrected', 'withdrawn') AND revision > 1
            AND previous_revision IS NOT NULL AND previous_revision = revision - 1)),
    FOREIGN KEY (report, previous_revision) REFERENCES report_revisions(report, revision),
    FOREIGN KEY (request, report, revision) REFERENCES report_operations(request, report, revision)
        DEFERRABLE INITIALLY DEFERRED
) STRICT";

// The two supported operation layouts differ only in the index used to prove
// a posting's complete original population on newly initialized stores.
macro_rules! report_operations {
    ($scope_index:literal) => { concat!("CREATE TABLE report_operations (
    request BLOB NOT NULL PRIMARY KEY CHECK (length(request) = 16),
    invocation BLOB NOT NULL CHECK (length(invocation) = 16),
    action TEXT NOT NULL CHECK (action IN ('recorded', 'corrected', 'withdrawn')),
    goal BLOB NOT NULL CHECK (length(goal) = 16),
    occurrence BLOB NOT NULL CHECK (length(occurrence) = 32),
    frozen_intent BLOB NOT NULL CHECK (length(frozen_intent) BETWEEN 1 AND 131072),
    outcome TEXT NOT NULL CHECK (outcome IN ('unconfirmed', 'committed_original', 'fenced_absent')),
    report BLOB, revision INTEGER, fence BLOB,
    UNIQUE (request, report, revision),
    CHECK ((outcome = 'committed_original' AND report IS NOT NULL AND length(report) = 16
            AND revision IS NOT NULL AND revision > 0 AND fence IS NULL)
        OR (outcome = 'unconfirmed' AND report IS NULL AND revision IS NULL AND fence IS NULL)
        OR (outcome = 'fenced_absent' AND report IS NULL AND revision IS NULL
            AND fence IS NOT NULL AND length(fence) = 16)),
    FOREIGN KEY (report, revision, request) REFERENCES report_revisions(report, revision, request)
        DEFERRABLE INITIALLY DEFERRED", $scope_index, "
) STRICT") };
}
const OPERATIONS: &str = report_operations!("");
const SCOPED_OPERATIONS: &str = report_operations!(
    ",
    UNIQUE (goal, occurrence, action, request)"
);

// A deliberate Save upgrades a recognized four-table store with this additive
// admission record. Existing-only reads never install the extension.
const ADMISSIONS: &str = "CREATE TABLE report_admissions (
    save_number INTEGER PRIMARY KEY CHECK (save_number BETWEEN 1 AND 9007199254740991),
    request BLOB NOT NULL UNIQUE REFERENCES report_operations(request),
    goal BLOB NOT NULL CHECK (length(goal) = 16),
    occurrence BLOB NOT NULL CHECK (length(occurrence) = 32),
    enrollment BLOB, selection BLOB, window BLOB, parent BLOB, child BLOB,
    channel TEXT, application_date TEXT CHECK (application_date IS NULL OR length(application_date) = 10),
    UNIQUE (goal, occurrence, request),
    CHECK ((enrollment IS NULL AND selection IS NULL AND window IS NULL AND parent IS NULL
            AND child IS NULL AND channel IS NULL AND application_date IS NULL)
        OR (enrollment IS NOT NULL AND length(enrollment)=16 AND selection IS NOT NULL AND length(selection)=16
            AND window IS NOT NULL AND length(window)=16 AND parent IS NOT NULL AND length(parent)=16
            AND child IS NOT NULL AND length(child)=16 AND channel IS NOT NULL
            AND channel IN ('employer_website','email','other','unknown')))
) STRICT";

const INVOCATION_FENCES: &str = "CREATE TABLE report_invocation_fences (
    request BLOB PRIMARY KEY NOT NULL REFERENCES report_admissions(request),
    original_invocation BLOB NOT NULL CHECK (length(original_invocation)=16),
    fence BLOB NOT NULL UNIQUE CHECK (length(fence)=16),
    retry_invocation BLOB UNIQUE, enrollment BLOB, selection BLOB, window BLOB, parent BLOB, child BLOB,
    CHECK ((retry_invocation IS NULL AND enrollment IS NULL AND selection IS NULL AND window IS NULL
            AND parent IS NULL AND child IS NULL)
        OR (retry_invocation IS NOT NULL AND length(retry_invocation)=16 AND retry_invocation<>original_invocation
            AND enrollment IS NOT NULL AND length(enrollment)=16 AND selection IS NOT NULL AND length(selection)=16
            AND window IS NOT NULL AND length(window)=16 AND parent IS NOT NULL AND length(parent)=16
            AND child IS NOT NULL AND length(child)=16))
) STRICT";

// The first deliberate append installs this table in that same transaction.
// An existing report may have admissions and invocation fences, or neither.
// Never infer another extension from the number of tables alone.
const RESPONSES: &str = "CREATE TABLE report_responses (
    report BLOB NOT NULL CHECK (length(report)=16),
    sequence INTEGER NOT NULL CHECK (sequence BETWEEN 1 AND 512),
    request BLOB NOT NULL UNIQUE CHECK (length(request)=16),
    first_revision INTEGER NOT NULL DEFAULT 1 CHECK (first_revision=1),
    original_request BLOB NOT NULL CHECK (length(original_request)=16),
    revision INTEGER NOT NULL CHECK (revision BETWEEN 1 AND 256),
    response TEXT NOT NULL CHECK (response IN ('reply','interview','offer','rejection')),
    received_on TEXT CHECK (received_on IS NULL OR length(received_on)=10),
    note TEXT NOT NULL CHECK (length(CAST(note AS BLOB))<=8000),
    recorded_at INTEGER NOT NULL CHECK (recorded_at>=0),
    intent_digest BLOB NOT NULL CHECK (length(intent_digest)=32),
    PRIMARY KEY (report,sequence),
    FOREIGN KEY (report,first_revision,original_request)
        REFERENCES report_revisions(report,revision,request),
    FOREIGN KEY (report,revision) REFERENCES report_revisions(report,revision)
) STRICT";

pub(super) fn has_responses(rows: &PreparedRows<'_>) -> Result<bool, PrivateStoreUnavailable> {
    Ok(rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='report_responses' AND type='table')",
        [],
        |row| row.get(0),
    )?)
}

pub(super) fn enable_responses(rows: &PreparedRows<'_>) -> Result<(), PrivateStoreUnavailable> {
    if !has_responses(rows)? {
        rows.execute(RESPONSES, [])?;
    }
    Ok(())
}

const TABLES: [(&str, &str); 4] = [
    ("report_store", FORMAT),
    ("applicant_reports", REPORTS),
    ("report_revisions", REVISIONS),
    ("report_operations", OPERATIONS),
];

pub(super) fn initialize(
    rows: &PreparedRows<'_>,
    applicant: Uuid,
    scope: &[u8; 32],
) -> Result<(), PrivateStoreUnavailable> {
    let count: i64 = rows.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
    if count != 0 {
        return Err(PrivateStoreUnavailable);
    }
    for (name, sql) in TABLES {
        let definition = if name == "report_operations" {
            SCOPED_OPERATIONS
        } else {
            sql
        };
        rows.execute(definition, [])?;
    }
    rows.execute(
        "INSERT INTO report_store VALUES(1, 'kareero-applicant-reported-history', 1, ?1, ?2)",
        params![applicant.as_bytes(), scope],
    )?;
    validate(rows, applicant, scope)
}

pub(super) fn validate_layout(
    rows: &PreparedRows<'_>,
    applicant: Uuid,
    scope: &[u8; 32],
) -> Result<(), PrivateStoreUnavailable> {
    let actual: i64 = rows.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL",
        [],
        |r| r.get(0),
    )?;
    let admissions = has_admissions(rows)?;
    let fences = has_invocation_fences(rows)?;
    let responses = has_responses(rows)?;
    let optional = [
        ("report_admissions", ADMISSIONS, admissions),
        ("report_invocation_fences", INVOCATION_FENCES, fences),
        ("report_responses", RESPONSES, responses),
    ];
    let mut expected = TABLES.len() as i64;
    for (name, definition, present) in optional {
        if present {
            let exact = rows.query_row(
                "SELECT sql=?2 FROM sqlite_schema WHERE name=?1 AND type='table'",
                params![name, definition],
                |r| r.get::<_, bool>(0),
            )?;
            if !exact {
                return Err(PrivateStoreUnavailable);
            }
            expected += 1;
        }
    }
    if actual != expected || (fences && !admissions) {
        return Err(PrivateStoreUnavailable);
    }
    for (name, definition) in TABLES {
        let alternative = if name == "report_operations" {
            SCOPED_OPERATIONS
        } else {
            definition
        };
        let exact: bool = rows.query_row(
            "SELECT sql IN (?2,?3) FROM sqlite_schema WHERE type='table' AND name=?1",
            params![name, definition, alternative],
            |r| r.get(0),
        )?;
        if !exact {
            return Err(PrivateStoreUnavailable);
        }
    }
    let valid: bool = rows.query_row(
        "SELECT signature='kareero-applicant-reported-history' AND version=1 AND applicant=?1
         AND physical_scope=?2 FROM report_store WHERE singleton=1",
        params![applicant.as_bytes(), scope],
        |r| r.get(0),
    )?;
    if !valid {
        return Err(PrivateStoreUnavailable);
    }
    Ok(())
}

pub(super) fn validate(
    rows: &PreparedRows<'_>,
    applicant: Uuid,
    scope: &[u8; 32],
) -> Result<(), PrivateStoreUnavailable> {
    validate_layout(rows, applicant, scope)?;
    match rows.query_row("PRAGMA foreign_key_check", [], |_| Ok(())) {
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(()),
        _ => Err(PrivateStoreUnavailable),
    }
}

pub(super) fn has_admissions(rows: &PreparedRows<'_>) -> Result<bool, PrivateStoreUnavailable> {
    Ok(rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='report_admissions')",
        [],
        |row| row.get(0),
    )?)
}

/// Called only in the first durable admission transaction after recognizing the original format.
pub(super) fn enable_admissions(rows: &PreparedRows<'_>) -> Result<(), PrivateStoreUnavailable> {
    if !has_admissions(rows)? {
        rows.execute(ADMISSIONS, [])?;
        // Preserve the addresses of earlier recorded operations without inventing
        // their admission generations. A matching historical address holds a list
        // for its posting. Unrelated new postings remain independently readable.
        rows.execute(
            "INSERT INTO report_admissions(request,goal,occurrence)
             SELECT request,goal,occurrence FROM report_operations WHERE action='recorded'",
            [],
        )?;
    }
    Ok(())
}

pub(super) fn has_invocation_fences(
    rows: &PreparedRows<'_>,
) -> Result<bool, PrivateStoreUnavailable> {
    Ok(rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='report_invocation_fences')",
        [], |row| row.get(0),
    )?)
}

pub(super) fn enable_invocation_fences(
    rows: &PreparedRows<'_>,
) -> Result<(), PrivateStoreUnavailable> {
    if !has_invocation_fences(rows)? {
        rows.execute(INVOCATION_FENCES, [])?;
    }
    Ok(())
}

/// Keep the entire recognized unindexed operation ledger readable. A full
/// ledger is still valid, but no transaction may append a further operation.
pub(super) fn operation_append_available(
    rows: &PreparedRows<'_>,
) -> Result<bool, PrivateStoreUnavailable> {
    let indexed: bool = rows.query_row(
        "SELECT sql=?1 FROM sqlite_schema WHERE type='table' AND name='report_operations'",
        [SCOPED_OPERATIONS],
        |row| row.get(0),
    )?;
    if indexed {
        return Ok(true);
    }
    const LEGACY_OPERATION_LIMIT: i64 = 256;
    let inspected: i64 = rows.query_row(
        "SELECT count(*) FROM (SELECT request FROM report_operations LIMIT ?1)",
        [LEGACY_OPERATION_LIMIT + 1],
        |row| row.get(0),
    )?;
    if inspected > LEGACY_OPERATION_LIMIT {
        return Err(PrivateStoreUnavailable);
    }
    Ok(inspected < LEGACY_OPERATION_LIMIT)
}

/// Older exact layouts predate the posting index. Limit the whole operation
/// table inspected on those stores before applying the posting filter.
pub(super) fn bounded_recorded_population(
    rows: &PreparedRows<'_>,
    goal: Uuid,
    occurrence: &[u8; 32],
    maximum: usize,
) -> Result<usize, PrivateStoreUnavailable> {
    operation_append_available(rows)?;
    let limit = i64::try_from(maximum + 1).map_err(|_| PrivateStoreUnavailable)?;
    let count: i64 = rows.query_row(
        "SELECT count(*) FROM (SELECT request FROM report_operations
         WHERE goal=?1 AND occurrence=?2 AND action='recorded' LIMIT ?3)",
        params![goal.as_bytes(), occurrence, limit],
        |row| row.get(0),
    )?;
    if count >= limit {
        return Err(PrivateStoreUnavailable);
    }
    usize::try_from(count).map_err(|_| PrivateStoreUnavailable)
}

/// This check runs under the same exclusive transaction as admission. Keep
/// earlier unresolved requests reachable and reserve no more than the maximum.
pub(super) fn new_recording_available(
    rows: &PreparedRows<'_>,
    goal: Uuid,
    occurrence: &[u8; 32],
    maximum: usize,
) -> Result<bool, PrivateStoreUnavailable> {
    let count = bounded_recorded_population(rows, goal, occurrence, maximum)?;
    if count == maximum || !operation_append_available(rows)? {
        return Ok(false);
    }
    let outstanding: bool = rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM report_operations
         WHERE goal=?1 AND occurrence=?2 AND action='recorded' AND outcome<>'committed_original')",
        params![goal.as_bytes(), occurrence],
        |row| row.get(0),
    )?;
    Ok(!outstanding)
}

#[cfg(test)]
pub(super) fn initialize_unindexed_fixture(
    rows: &PreparedRows<'_>,
    applicant: Uuid,
    scope: &[u8; 32],
) -> Result<(), PrivateStoreUnavailable> {
    for (_, definition) in TABLES {
        rows.execute(definition, [])?;
    }
    rows.execute(
        "INSERT INTO report_store VALUES(1, 'kareero-applicant-reported-history', 1, ?1, ?2)",
        params![applicant.as_bytes(), scope],
    )?;
    validate(rows, applicant, scope)
}
