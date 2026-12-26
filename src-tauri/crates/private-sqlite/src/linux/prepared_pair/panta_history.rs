//! The first provider charge and all later checks belong to the same pair.
//! A prepared file by itself never authorizes fresh accounting.
use super::*;
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

const DIRECTORY: &str = "swiss-listing-access";
const MAIN: &str = "request-budget-v3.sqlite3";
const APPLICATION: i64 = 0x4b504e54;
const UNAVAILABLE: PrivateStoreUnavailable = PrivateStoreUnavailable;

// These are both the complete bootstrap script and the exact definitions
// accepted on reopen. SQLite records them without a trailing semicolon.
const TABLES: &[(&str, &str)] = &[
    (
        "provider",
        "CREATE TABLE provider (
        singleton INTEGER PRIMARY KEY CHECK(singleton=1),
        hold_until INTEGER NOT NULL CHECK(hold_until>=0),
        last_clock INTEGER NOT NULL CHECK(last_clock>=0)
    ) STRICT",
    ),
    (
        "attempts",
        "CREATE TABLE attempts (
        consent TEXT PRIMARY KEY NOT NULL CHECK(length(consent)=36),
        brief TEXT NOT NULL CHECK(length(brief)=36),
        operation BLOB NOT NULL CHECK(length(operation)=32),
        started INTEGER NOT NULL CHECK(started>=0),
        state TEXT NOT NULL CHECK(state IN ('in_flight','finished','retryable')),
        retry_at INTEGER NOT NULL CHECK(retry_at>=0 AND (state='retryable' OR retry_at=0)),
        admission_version INTEGER NOT NULL CHECK(admission_version=3)
    ) STRICT",
    ),
    (
        "retention_store",
        "CREATE TABLE retention_store (
        singleton INTEGER PRIMARY KEY CHECK(singleton=1),
        binding BLOB NOT NULL CHECK(length(binding)=32),
        first_consent TEXT NOT NULL REFERENCES attempts(consent) DEFERRABLE INITIALLY DEFERRED
    ) STRICT",
    ),
    (
        "retained_collections",
        "CREATE TABLE retained_collections (
        collection TEXT PRIMARY KEY NOT NULL CHECK(length(collection)=36),
        goal TEXT NOT NULL CHECK(length(goal)=36),
        brief TEXT NOT NULL UNIQUE CHECK(length(brief)=36),
        provider TEXT NOT NULL CHECK(provider='Panta'),
        header BLOB NOT NULL CHECK(length(header) BETWEEN 1 AND 4096),
        created INTEGER NOT NULL CHECK(created>=0)
    ) STRICT",
    ),
    (
        "collection_attempts",
        "CREATE TABLE collection_attempts (
        collection TEXT NOT NULL REFERENCES retained_collections(collection),
        consent TEXT PRIMARY KEY NOT NULL REFERENCES attempts(consent),
        ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 1 AND 4),
        origin BLOB NOT NULL CHECK(length(origin)=32),
        UNIQUE(collection,ordinal)
    ) STRICT",
    ),
    (
        "retained_outcomes",
        "CREATE TABLE retained_outcomes (
        consent TEXT PRIMARY KEY NOT NULL REFERENCES collection_attempts(consent),
        format INTEGER NOT NULL CHECK(format=1),
        observed INTEGER NOT NULL CHECK(observed>=0),
        outcome BLOB NOT NULL CHECK(length(outcome) BETWEEN 1 AND 65536),
        digest BLOB NOT NULL CHECK(length(digest)=32)
    ) STRICT",
    ),
];

const INDEXES: &[(&str, &str, Option<&str>)] = &[
    (
        "one_in_flight",
        "attempts",
        Some("CREATE UNIQUE INDEX one_in_flight ON attempts(state) WHERE state='in_flight'"),
    ),
    (
        "brief_operations",
        "attempts",
        Some("CREATE INDEX brief_operations ON attempts(brief,operation)"),
    ),
    (
        "recent_attempts",
        "attempts",
        Some("CREATE INDEX recent_attempts ON attempts(started)"),
    ),
    (
        "collections_by_goal",
        "retained_collections",
        Some("CREATE INDEX collections_by_goal ON retained_collections(goal,created,collection)"),
    ),
    ("sqlite_autoindex_attempts_1", "attempts", None),
    (
        "sqlite_autoindex_retained_collections_1",
        "retained_collections",
        None,
    ),
    (
        "sqlite_autoindex_retained_collections_2",
        "retained_collections",
        None,
    ),
    (
        "sqlite_autoindex_collection_attempts_1",
        "collection_attempts",
        None,
    ),
    (
        "sqlite_autoindex_collection_attempts_2",
        "collection_attempts",
        None,
    ),
    (
        "sqlite_autoindex_retained_outcomes_1",
        "retained_outcomes",
        None,
    ),
];

// Authorizer actions alone do not distinguish INSERT from INSERT OR REPLACE.
// Only these parameterized statements may change application rows.
const CHANGES: &[&str] = &[
    "INSERT INTO attempts(consent,brief,operation,started,state,retry_at,admission_version)
        VALUES (?1,?2,?3,?4,'in_flight',0,3)",
    "INSERT INTO retained_collections(collection,goal,brief,provider,header,created) VALUES (?1,?2,?3,'Panta',?4,?5)",
    "INSERT INTO collection_attempts(collection,consent,ordinal,origin) VALUES (?1,?2,1,?3)",
    "INSERT INTO retained_outcomes(consent,format,observed,outcome,digest) SELECT ?1,1,?2,?3,?4 WHERE EXISTS(SELECT 1 FROM attempts a JOIN collection_attempts l ON a.consent=l.consent WHERE a.consent=?1 AND a.state='in_flight' AND a.started<=?2 AND l.ordinal=1)",
    "UPDATE provider SET last_clock=?1 WHERE singleton=1",
    "UPDATE attempts SET state=?1,retry_at=?2 WHERE consent=?3 AND state='in_flight'",
    "UPDATE provider SET last_clock=?1,hold_until=max(hold_until,?2) WHERE singleton=1",
];

#[derive(Clone, Debug)]
pub struct PantaFirstIdentity {
    pub goal: Uuid,
    pub collection: Uuid,
    pub brief: Uuid,
    pub consent: Uuid,
    pub started: i64,
    pub operation: [u8; 32],
    pub origin: [u8; 32],
}

#[derive(Clone, Copy, Debug)]
pub struct PantaOutcomeWitness {
    pub observed: i64,
    pub digest: [u8; 32],
}

#[derive(Clone, Debug)]
pub struct PantaForget {
    pub first: PantaFirstIdentity,
    pub header: Vec<u8>,
    pub outcome: Option<PantaOutcomeWitness>,
    pub marker: [u8; 53],
}

#[derive(Clone, Copy, Debug)]
pub enum PantaRemovedAccounting {
    Finished { hold_until: i64 },
    Retryable { retry_at: i64, hold_until: i64 },
}

#[derive(Clone, Debug)]
pub struct PantaRemovedSettlement {
    pub first: PantaFirstIdentity,
    pub marker: [u8; 53],
    pub observed: i64,
    pub accounting: PantaRemovedAccounting,
}

pub fn forget_panta_first<T>(
    _pair: PreparedPair<'_>,
    _guard: &impl PreparedPairCustody,
    _binding: &[u8; 32],
    _before: impl FnOnce(&PreparedRows<'_>) -> Result<PantaForget, PrivateStoreUnavailable>,
    _after: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    PreparedPairResult::CheckOriginal
}

pub fn settle_removed_panta_first<T>(
    _pair: PreparedPair<'_>,
    _guard: &impl PreparedPairCustody,
    _binding: &[u8; 32],
    _before: impl FnOnce(&PreparedRows<'_>) -> Result<PantaRemovedSettlement, PrivateStoreUnavailable>,
    _after: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    PreparedPairResult::CheckOriginal
}

pub(super) fn reserved(store: &PrivateStore<'_>) -> bool {
    store.directory_name == DIRECTORY && store.leaf_name == MAIN
}

fn empty(fd: BorrowedFd<'_>) -> bool {
    fd.try_clone_to_owned()
        .map(std::fs::File::from)
        .and_then(|file| file.metadata())
        .is_ok_and(|info| info.is_file() && info.len() == 0)
}

fn require(condition: bool) -> Result<(), PrivateStoreUnavailable> {
    condition.then_some(()).ok_or(UNAVAILABLE)
}

// No caller-supplied SQL runs with this authorizer installed. Each schema
// event, including SQLite's implicit primary and unique indexes, is bounded
// to the same fixed set of main objects.
fn bootstrap(context: AuthContext<'_>) -> Authorization {
    use AuthAction::*;
    use Authorization::{Allow, Deny};
    if context.accessor.is_some() {
        return Deny;
    }
    if context.database_name == Some("main") {
        match context.action {
            CreateTable { table_name } if TABLES.iter().any(|(t, _)| *t == table_name) => {
                return Allow;
            }
            CreateIndex {
                index_name,
                table_name,
            } if INDEXES
                .iter()
                .any(|(i, t, _)| *i == index_name && *t == table_name) =>
            {
                return Allow;
            }
            Reindex { index_name } if INDEXES.iter().any(|(i, _, _)| *i == index_name) => {
                return Allow;
            }
            Insert {
                table_name: "sqlite_master" | "provider" | "retention_store",
            }
            | Update {
                table_name: "sqlite_master",
                column_name: "type" | "name" | "tbl_name" | "rootpage" | "sql",
            } => return Allow,
            Pragma {
                pragma_name: "application_id",
                pragma_value: Some("1263554132"),
            }
            | Pragma {
                pragma_name: "user_version",
                pragma_value: Some("3"),
            } => return Allow,
            _ => {}
        }
    }
    domain_read(context)
}

fn modify(context: AuthContext<'_>) -> Authorization {
    use AuthAction::*;
    if context.accessor.is_some() {
        return Authorization::Deny;
    }
    if context.database_name == Some("main")
        && matches!(
            context.action,
            Insert {
                table_name: "attempts"
                    | "retained_collections"
                    | "collection_attempts"
                    | "retained_outcomes"
            } | Update {
                table_name: "provider",
                column_name: "last_clock" | "hold_until"
            } | Update {
                table_name: "attempts",
                column_name: "state" | "retry_at"
            }
        )
    {
        return Authorization::Allow;
    }
    domain_read(context)
}

fn integer(db: &Connection, sql: &str) -> Result<i64, PrivateStoreUnavailable> {
    Ok(db.query_row(sql, [], |row| row.get(0))?)
}

fn create(
    db: &mut Connection,
    binding: &[u8; 32],
    first: &Uuid,
) -> Result<(), PrivateStoreUnavailable> {
    db.authorizer(Some(domain_read))?;
    require(
        !first.is_nil()
            && integer(db, "PRAGMA main.application_id")? == 0
            && integer(db, "PRAGMA main.user_version")? == 0
            && integer(db, "SELECT count(*) FROM main.sqlite_schema")? == 0,
    )?;
    db.authorizer(Some(bootstrap))?;
    for (_, sql) in TABLES {
        db.execute(sql, [])?;
    }
    for (_, _, sql) in INDEXES {
        if let Some(sql) = sql {
            db.execute(sql, [])?;
        }
    }
    db.execute_batch("PRAGMA main.application_id=1263554132; PRAGMA main.user_version=3")?;
    require(db.execute("INSERT INTO provider VALUES (1,0,0)", [])? == 1)?;
    require(
        db.execute(
            "INSERT INTO retention_store VALUES (1,?1,?2)",
            params![&binding[..], first.to_string()],
        )? == 1,
    )
}

fn definitions(db: &Connection) -> Result<(), PrivateStoreUnavailable> {
    require(
        integer(db, "PRAGMA main.application_id")? == APPLICATION
            && integer(db, "PRAGMA main.user_version")? == 3
            && integer(db, "SELECT count(*) FROM main.sqlite_schema")?
                == (TABLES.len() + INDEXES.len()) as i64,
    )?;
    let mut definition = db.prepare(
        "SELECT count(*) FROM main.sqlite_schema
         WHERE type=?1 AND name=?2 AND tbl_name=?3 AND sql IS ?4 AND rootpage>0",
    )?;
    for (name, sql) in TABLES {
        let n: i64 = definition.query_row(params!["table", name, name, sql], |row| row.get(0))?;
        require(n == 1)?;
    }
    for (name, table, sql) in INDEXES {
        let n: i64 = definition.query_row(params!["index", name, table, sql], |row| row.get(0))?;
        require(n == 1)?;
    }
    Ok(())
}

#[derive(Default)]
struct Clock {
    last: i64,
    hold: i64,
}

fn validate_identifiers(db: &Connection) -> Result<(), PrivateStoreUnavailable> {
    // All link keys are covered by these originals and the foreign key check.
    // Avoid allocating from a malformed text length, including an embedded NUL.
    let mut ids = db.prepare(
        "SELECT consent FROM attempts UNION ALL SELECT brief FROM attempts
         UNION ALL SELECT collection FROM retained_collections
         UNION ALL SELECT goal FROM retained_collections
         UNION ALL SELECT brief FROM retained_collections",
    )?;
    let mut rows = ids.query([])?;
    while let Some(row) = rows.next()? {
        let bytes = row.get_ref(0)?.as_bytes().map_err(|_| UNAVAILABLE)?;
        require(bytes.len() == 36)?;
        let text = std::str::from_utf8(bytes).map_err(|_| UNAVAILABLE)?;
        let id = Uuid::parse_str(text).map_err(|_| UNAVAILABLE)?;
        require(
            !id.is_nil() && id.as_hyphenated().encode_lower(&mut Uuid::encode_buffer()) == text,
        )?;
    }
    Ok(())
}

fn validated(db: &Connection, binding: &[u8; 32]) -> Result<Clock, PrivateStoreUnavailable> {
    definitions(db)?;
    let ok: String = db.query_row("PRAGMA main.integrity_check(1)", [], |r| r.get(0))?;
    require(
        ok == "ok"
            && db
                .query_row("PRAGMA main.foreign_key_check", [], |_| Ok(()))
                .optional()?
                .is_none(),
    )?;
    // Even after the user removes a collection, the original charge must
    // survive. The stored binding can never supply the caller's authority.
    let clock = db.query_row(
        "SELECT p.last_clock,p.hold_until FROM provider p, retention_store s
         JOIN attempts a ON a.consent=s.first_consent
         WHERE p.singleton=1 AND s.singleton=1 AND s.binding=?1 AND a.admission_version=3",
        [&binding[..]],
        |r| {
            Ok(Clock {
                last: r.get(0)?,
                hold: r.get(1)?,
            })
        },
    )?;
    require(clock.last >= 0 && clock.hold >= 0)?;
    validate_identifiers(db)?;
    let disputed:bool=db.query_row(
        "SELECT EXISTS(SELECT 1 FROM attempts WHERE started>?1 OR admission_version<>3
                       OR (state='retryable' AND retry_at<=started AND retry_at<9223372036854775807))
             OR EXISTS(SELECT 1 FROM attempts GROUP BY brief
                       HAVING count(*)>4 OR count(DISTINCT operation)>2)
             OR EXISTS(SELECT 1 FROM attempts GROUP BY brief,operation HAVING count(*)>2)
             OR EXISTS(SELECT 1 FROM retained_collections LIMIT 1 OFFSET 64)
             OR EXISTS(SELECT 1 FROM retained_collections GROUP BY goal HAVING count(*)>16)
             OR EXISTS(SELECT 1 FROM retained_collections c WHERE NOT EXISTS(
                 SELECT 1 FROM collection_attempts l WHERE l.collection=c.collection AND l.ordinal=1))
             OR EXISTS(SELECT 1 FROM collection_attempts l
                 JOIN retained_collections c ON c.collection=l.collection
                 JOIN attempts a ON a.consent=l.consent
                 WHERE a.brief<>c.brief OR (l.ordinal=1 AND a.started<>c.created))
             OR EXISTS(SELECT 1 FROM collection_attempts l JOIN attempts a ON a.consent=l.consent
                 LEFT JOIN retained_outcomes o ON o.consent=l.consent
                 WHERE (o.consent IS NULL AND a.state<>'in_flight')
                    OR (o.consent IS NOT NULL AND (l.ordinal<>1 OR a.state='in_flight'
                        OR o.observed<a.started OR o.observed>?1
                        OR (a.state='retryable' AND a.retry_at<=o.observed
                            AND a.retry_at<9223372036854775807))))",
        [clock.last],|row|row.get(0))?;
    require(!disputed)?;
    Ok(clock)
}

fn first_charge(db: &Connection, first: &Uuid) -> Result<(), PrivateStoreUnavailable> {
    let coherent: bool = db.query_row(
        "SELECT (SELECT count(*) FROM attempts)=1
            AND (SELECT count(*) FROM retained_collections)=1
            AND (SELECT count(*) FROM collection_attempts)=1
            AND NOT EXISTS(SELECT 1 FROM retained_outcomes)
            AND EXISTS(SELECT 1 FROM attempts a JOIN collection_attempts l ON a.consent=l.consent
                JOIN retention_store s ON s.first_consent=a.consent
                JOIN provider p ON p.last_clock=a.started
                WHERE a.consent=?1 AND l.ordinal=1 AND a.state='in_flight'
                  AND a.retry_at=0 AND p.hold_until=0)",
        [first.to_string()],
        |row| row.get(0),
    )?;
    require(coherent)
}

// BEGIN EXCLUSIVE can make the pager consume the original empty-file
// witness before it hands control to the schema writer. Keep that admission
// for this connection only. A second call must prove its own fresh pair.
struct InitialHistory<'a, G> {
    owner: &'a G,
    started: std::cell::Cell<bool>,
}

impl<G: PreparedPairCustody> PreparedPairCustody for InitialHistory<'_, G> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        self.owner.originals_current(at)
    }

    fn owns_empty_panta_history(&self) -> bool {
        self.started.get() || self.owner.owns_empty_panta_history()
    }

    fn admit_content_writes(&self) -> bool {
        if self.started.get()
            || !self.owner.owns_empty_panta_history()
            || !self.owner.admit_content_writes()
        {
            return false;
        }
        self.started.set(true);
        true
    }
}

// The prepared-pair VFS accepts a zero-length journal only so a newly
// created store can start its first transaction. A funded provider needs
// affirmative evidence of a complete inactive header on every writable open.
struct ExistingHistory<'a, G> {
    owner: &'a G,
    journal: std::fs::File,
}

impl<G> ExistingHistory<'_, G> {
    fn inactive(&self) -> bool {
        use std::os::unix::fs::FileExt;
        let mut header = [0; 28];
        self.journal.read_exact_at(&mut header, 0).is_ok() && header == [0; 28]
    }
}

impl<G: PreparedPairCustody> PreparedPairCustody for ExistingHistory<'_, G> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        self.owner.originals_current(at)
    }

    fn admit_content_writes(&self) -> bool {
        // This is the final instant before the existing pager may write. The
        // live journal is expected to change from this point until close.
        self.inactive() && self.owner.admit_content_writes() && self.inactive()
    }
}

fn apply<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    first: Option<&Uuid>,
    journal_ready: impl FnOnce() -> bool,
    change: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    if !reserved(&pair.main) {
        return PreparedPairResult::CheckOriginal;
    }
    change_pair(pair, guard, |db| {
        let previous = if let Some(consent) = first {
            require(guard.owns_empty_panta_history())?;
            create(db, binding, consent)?;
            Clock::default()
        } else {
            require(journal_ready())?;
            db.authorizer(Some(domain_read))?;
            validated(db, binding)?
        };
        db.authorizer(Some(modify))?;
        let value = change(&PreparedRows {
            db,
            permitted_changes: Some(CHANGES),
        })?;
        db.authorizer(Some(domain_read))?;
        let current = validated(db, binding)?;
        require(current.last >= previous.last && current.hold >= previous.hold)?;
        if let Some(consent) = first {
            first_charge(db, consent)?;
        }
        Ok(value)
    })
}

/// Initialize a pair held continuously from exclusive first-use creation.
/// The caller supplies the first reviewed consent, header and debit. Nothing
/// is committed until all three are linked and the original binding is checked.
pub fn initialize_panta_history<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    first: &Uuid,
    change: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    if !reserved(&pair.main)
        || first.is_nil()
        || !guard.owns_empty_panta_history()
        || !empty(pair.main.leaf)
        || !empty(pair.journal)
    {
        return PreparedPairResult::CheckOriginal;
    }
    let initial = InitialHistory {
        owner: guard,
        started: std::cell::Cell::new(false),
    };
    apply(pair, &initial, binding, Some(first), || true, change)
}

/// Reserve or settle against a recognized original. No fallback or migration.
pub fn write_panta_history<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    change: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    let Ok(handle) = pair.journal.try_clone_to_owned() else {
        return PreparedPairResult::CheckOriginal;
    };
    let held = ExistingHistory {
        owner: guard,
        journal: handle.into(),
    };
    if !held.inactive() {
        return PreparedPairResult::CheckOriginal;
    }
    apply(pair, &held, binding, None, || held.inactive(), change)
}

/// Read one validated snapshot under its independent physical owner.
pub fn read_panta_history<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    read: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> Result<T, PrivateStoreUnavailable> {
    require(reserved(&pair.main))?;
    read_prepared_pair(pair, guard, |rows| {
        validated(rows.db, binding)?;
        read(rows)
    })
}
