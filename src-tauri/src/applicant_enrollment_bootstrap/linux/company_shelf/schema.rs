//! The exact supported schemas for both the exclusive first transaction
//! and subsequent verification. Opening an existing shelf never creates it.
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};

const FOLLOWED_COMPANY_STORE: &str = "CREATE TABLE followed_company_store (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    signature TEXT NOT NULL CHECK (signature = 'kareero-followed-companies'),
    version INTEGER NOT NULL CHECK (version = 1),
    scope BLOB NOT NULL CHECK (length(scope) = 32),
    applicant BLOB NOT NULL CHECK (length(applicant) = 16),
    enrollment BLOB NOT NULL CHECK (length(enrollment) = 16)
) STRICT";

const FOLLOWED_COMPANY_IDENTITIES: &str = "CREATE TABLE followed_company_identities (
    id BLOB PRIMARY KEY CHECK (length(id) = 16),
    name TEXT NOT NULL CHECK (length(CAST(name AS BLOB)) BETWEEN 1 AND 256),
    official_domain TEXT NOT NULL CHECK (length(CAST(official_domain AS BLOB)) BETWEEN 1 AND 253),
    qualifier TEXT CHECK (length(CAST(qualifier AS BLOB)) BETWEEN 1 AND 256),
    identity_proof TEXT NOT NULL CHECK (length(CAST(identity_proof AS BLOB)) BETWEEN 1 AND 8192)
) STRICT";

const FOLLOWED_COMPANY_FOLLOWS: &str = "CREATE TABLE followed_company_follows (
    id BLOB PRIMARY KEY CHECK (length(id) = 16),
    goal BLOB NOT NULL CHECK (length(goal) = 16),
    company BLOB NOT NULL CHECK (length(company) = 16),
    reason TEXT NOT NULL CHECK (length(CAST(reason AS BLOB)) BETWEEN 1 AND 4096),
    reviewed_observation BLOB NOT NULL CHECK (length(reviewed_observation) = 16),
    current_observation BLOB NOT NULL CHECK (length(current_observation) = 16),
    check_status TEXT NOT NULL CHECK (check_status IN ('confirmed', 'unchanged', 'changed', 'unavailable', 'wrong_publisher')),
    FOREIGN KEY (company) REFERENCES followed_company_identities (id),
    FOREIGN KEY (reviewed_observation, id, company) REFERENCES followed_company_observations (id, association, company) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (current_observation, id, company) REFERENCES followed_company_observations (id, association, company) DEFERRABLE INITIALLY DEFERRED,
    UNIQUE (goal, company),
    UNIQUE (id, company),
    UNIQUE (id, goal, company)
) STRICT";

const FOLLOWED_COMPANY_OBSERVATIONS: &str = "CREATE TABLE followed_company_observations (
    id BLOB PRIMARY KEY CHECK (length(id) = 16),
    association BLOB NOT NULL CHECK (length(association) = 16),
    company BLOB NOT NULL CHECK (length(company) = 16),
    source_url TEXT NOT NULL CHECK (length(CAST(source_url AS BLOB)) BETWEEN 1 AND 4096),
    final_url TEXT NOT NULL CHECK (length(CAST(final_url AS BLOB)) BETWEEN 1 AND 4096),
    publisher TEXT NOT NULL CHECK (length(CAST(publisher AS BLOB)) BETWEEN 1 AND 256),
    observed_at INTEGER NOT NULL CHECK (observed_at >= 0),
    publisher_date TEXT CHECK (length(CAST(publisher_date AS BLOB)) BETWEEN 1 AND 128),
    excerpt TEXT NOT NULL CHECK (length(CAST(excerpt AS BLOB)) BETWEEN 1 AND 16384),
    source_body_digest BLOB NOT NULL CHECK (length(source_body_digest) = 32),
    source_proof TEXT NOT NULL CHECK (length(CAST(source_proof AS BLOB)) BETWEEN 1 AND 8192),
    channel_destination TEXT CHECK (length(CAST(channel_destination AS BLOB)) BETWEEN 1 AND 4096),
    channel_scope TEXT CHECK (length(CAST(channel_scope AS BLOB)) BETWEEN 1 AND 1024),
    channel_instructions TEXT CHECK (length(CAST(channel_instructions AS BLOB)) BETWEEN 1 AND 16384),
    channel_excerpt TEXT CHECK (length(CAST(channel_excerpt AS BLOB)) BETWEEN 1 AND 16384),
    evidence_digest BLOB NOT NULL CHECK (length(evidence_digest) = 32),
    FOREIGN KEY (association, company) REFERENCES followed_company_follows (id, company) DEFERRABLE INITIALLY DEFERRED,
    UNIQUE (id, association, company),
    CHECK ((channel_destination IS NULL AND channel_scope IS NULL AND channel_instructions IS NULL AND channel_excerpt IS NULL)
        OR (channel_destination IS NOT NULL AND channel_scope IS NOT NULL AND channel_instructions IS NOT NULL AND channel_excerpt IS NOT NULL))
) STRICT";

const FOLLOWED_COMPANY_FOLLOW_OUTCOMES: &str = "CREATE TABLE followed_company_follow_outcomes (
    request BLOB PRIMARY KEY CHECK (length(request) = 16),
    goal BLOB NOT NULL CHECK (length(goal) = 16),
    company BLOB NOT NULL CHECK (length(company) = 16),
    association BLOB NOT NULL CHECK (length(association) = 16),
    original_observation BLOB NOT NULL CHECK (length(original_observation) = 16),
    intent_digest BLOB NOT NULL CHECK (length(intent_digest) = 32),
    outcome TEXT NOT NULL CHECK (outcome IN ('saved', 'already_followed')),
    FOREIGN KEY (association, goal, company) REFERENCES followed_company_follows (id, goal, company),
    FOREIGN KEY (original_observation, association, company) REFERENCES followed_company_observations (id, association, company)
) STRICT";

const OPENING_TABLE: &str = "followed_company_openings";
const FOLLOWED_COMPANY_OPENINGS: &str = "CREATE TABLE followed_company_openings (
    observation BLOB PRIMARY KEY CHECK (length(observation) = 16),
    association BLOB NOT NULL CHECK (length(association) = 16),
    company BLOB NOT NULL CHECK (length(company) = 16),
    version INTEGER NOT NULL CHECK (version = 1),
    board_url TEXT NOT NULL CHECK (length(CAST(board_url AS BLOB)) BETWEEN 1 AND 2048),
    title TEXT NOT NULL CHECK (length(CAST(title AS BLOB)) BETWEEN 1 AND 256),
    FOREIGN KEY (observation, association, company) REFERENCES followed_company_observations (id, association, company)
) STRICT";

const TABLES: [(&str, &str); 4] = [
    ("followed_company_identities", FOLLOWED_COMPANY_IDENTITIES),
    ("followed_company_follows", FOLLOWED_COMPANY_FOLLOWS),
    (
        "followed_company_observations",
        FOLLOWED_COMPANY_OBSERVATIONS,
    ),
    (
        "followed_company_follow_outcomes",
        FOLLOWED_COMPANY_FOLLOW_OUTCOMES,
    ),
];

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum StoreVersion {
    Original = 1,
    Openings = 2,
}

impl StoreVersion {
    fn marker_definition(self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Original => FOLLOWED_COMPANY_STORE.into(),
            Self::Openings => FOLLOWED_COMPANY_STORE
                .replace("version = 1", "version = 2")
                .into(),
        }
    }

    pub(super) fn read(rows: &PreparedRows<'_>) -> Result<Self, PrivateStoreUnavailable> {
        match rows.query_row(
            "SELECT version FROM followed_company_store WHERE slot=1",
            [],
            |row| row.get::<_, i64>(0),
        )? {
            1 => Ok(Self::Original),
            // A build without opening reads cannot distinguish a withdrawal
            // from structured evidence that it did not inspect.
            2 if cfg!(feature = "verified-employer-openings") => Ok(Self::Openings),
            _ => Err(PrivateStoreUnavailable),
        }
    }
}

/// The exclusive owner calls this inside its first prepared transaction only.
/// Any prior object is a refusal, including an independently valid empty shelf.
pub(super) fn initialize(
    rows: &PreparedRows<'_>,
    ready: &super::ReadyShelf,
) -> Result<(), PrivateStoreUnavailable> {
    let count: u32 = rows.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
    if count != 0
        || ready.namespace.is_nil()
        || ready.applicant.is_nil()
        || ready.enrollment.is_nil()
    {
        return Err(PrivateStoreUnavailable);
    }
    let version = if cfg!(feature = "verified-employer-openings") {
        StoreVersion::Openings
    } else {
        StoreVersion::Original
    };
    create_tables(rows, version)?;
    let inserted = rows.execute(
        "INSERT INTO followed_company_store (slot,signature,version,scope,applicant,enrollment)
         VALUES (1,'kareero-followed-companies',?1,?2,?3,?4)",
        rusqlite::params![
            version as i64,
            ready.scope.as_slice(),
            ready.applicant.as_bytes().as_slice(),
            ready.enrollment.as_bytes().as_slice()
        ],
    )?;
    if inserted != 1 {
        return Err(PrivateStoreUnavailable);
    }
    Ok(())
}

fn create_tables(
    rows: &PreparedRows<'_>,
    version: StoreVersion,
) -> Result<(), PrivateStoreUnavailable> {
    rows.execute(&version.marker_definition(), [])?;
    for (_, definition) in TABLES {
        rows.execute(definition, [])?;
    }
    if version == StoreVersion::Openings {
        rows.execute(FOLLOWED_COMPANY_OPENINGS, [])?;
    }
    rows.create_original_follow_index()
}

#[cfg(test)]
pub(super) fn test_layout(
    rows: &PreparedRows<'_>,
    version: StoreVersion,
) -> Result<(), PrivateStoreUnavailable> {
    create_tables(rows, version)?;
    rows.execute(
        "INSERT INTO followed_company_store VALUES(1,'kareero-followed-companies',?1,?2,?3,?4)",
        rusqlite::params![
            version as i64,
            &[1u8; 32],
            uuid::Uuid::new_v4().as_bytes(),
            uuid::Uuid::new_v4().as_bytes()
        ],
    )?;
    Ok(())
}

pub(super) fn require(rows: &PreparedRows<'_>) -> Result<StoreVersion, PrivateStoreUnavailable> {
    let version = StoreVersion::read(rows)?;
    let openings = version == StoreVersion::Openings;
    let drafts = super::open_application::qualify_extension(rows)?;
    let priorities = super::priority_log::qualify_extension(rows)?;
    let applications = super::application_history::qualify_extension(rows)?;
    if applications && !drafts {
        return Err(PrivateStoreUnavailable);
    }
    let count: u32 = rows.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL",
        [],
        |row| row.get(0),
    )?;
    if count
        != 6 + u32::from(openings)
            + u32::from(drafts)
            + 2 * u32::from(priorities)
            + 3 * u32::from(applications)
    {
        return Err(PrivateStoreUnavailable);
    }
    let marker = version.marker_definition();
    let extra_table = openings.then_some((OPENING_TABLE, FOLLOWED_COMPANY_OPENINGS));
    for (name, expected) in TABLES
        .into_iter()
        .chain([("followed_company_store", marker.as_ref())])
        .chain(extra_table)
    {
        let actual: String = rows.query_row(
            "SELECT sql FROM sqlite_schema WHERE type='table' AND name=?1 AND tbl_name=?1",
            [name],
            |row| row.get(0),
        )?;
        if actual != expected {
            return Err(PrivateStoreUnavailable);
        }
    }
    let index: String = rows.query_row(
        "SELECT sql FROM sqlite_schema WHERE type='index' AND name='followed_company_one_original_save' AND tbl_name='followed_company_follow_outcomes'",
        [],
        |row| row.get(0),
    )?;
    if index != PreparedRows::ORIGINAL_FOLLOW_INDEX {
        return Err(PrivateStoreUnavailable);
    }
    let generated = [
        ("followed_company_identities", 1u32),
        ("followed_company_follows", 4),
        ("followed_company_observations", 2),
        ("followed_company_follow_outcomes", 1),
    ];
    let count: u32 = rows.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE sql IS NULL AND type='index'",
        [],
        |row| row.get(0),
    )?;
    let unknown: u32 = rows.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE sql IS NULL AND type!='index'",
        [],
        |row| row.get(0),
    )?;
    if unknown != 0
        || count
            != generated.iter().map(|(_, count)| *count).sum::<u32>()
                + u32::from(openings)
                + 2 * u32::from(drafts)
                + u32::from(priorities)
                + 2 * u32::from(applications)
    {
        return Err(PrivateStoreUnavailable);
    }
    for (table, count) in generated
        .into_iter()
        .chain(openings.then_some((OPENING_TABLE, 1)))
    {
        for ordinal in 1..=count {
            let name = format!("sqlite_autoindex_{table}_{ordinal}");
            let exists: bool = rows.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND sql IS NULL AND name=?1 AND tbl_name=?2)",
                rusqlite::params![name, table],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(PrivateStoreUnavailable);
            }
        }
    }
    Ok(version)
}
