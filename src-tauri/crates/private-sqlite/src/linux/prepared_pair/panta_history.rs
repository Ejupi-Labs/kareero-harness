//! The first provider charge and all later checks belong to the same pair.
//! A prepared file by itself never authorizes fresh accounting.
use super::*;
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

const DIRECTORY: &str = "swiss-listing-access";
const MAIN: &str = "request-budget-v3.sqlite3";
const APPLICATION: i64 = 0x4b504e54;
const UNAVAILABLE: PrivateStoreUnavailable = PrivateStoreUnavailable;

#[cfg(test)]
mod followup;
#[cfg(test)]
pub(crate) use followup::{
    PantaFollowupAttempt, PantaFollowupCharge, PantaLiveAttempt, PantaLiveSettlement,
    charge_panta_followup_fixture, settle_panta_live_fixture,
};

#[cfg(test)]
mod removal;
#[cfg(test)]
pub(crate) use removal::{
    PantaFollowupForget, PantaLateSettlement, PantaReviewedDisposition, PantaReviewedLink,
    forget_panta_followups_fixture, settle_removed_panta_followup_fixture,
};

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

const INDEXED_COLLECTIONS: &str = "CREATE TABLE retained_collections (
        collection TEXT PRIMARY KEY NOT NULL CHECK(length(collection)=36),
        goal TEXT NOT NULL CHECK(length(goal)=36),
        brief TEXT NOT NULL UNIQUE CHECK(length(brief)=36),
        provider TEXT NOT NULL CHECK(provider='Panta'),
        header BLOB NOT NULL CHECK(length(header) BETWEEN 1 AND 4096),
        created INTEGER NOT NULL CHECK(created>=0),
        removed INTEGER NOT NULL DEFAULT 0 CHECK(removed IN (0,1)),
        CHECK((removed=0 AND substr(header,1,1)<>X'00') OR
            (removed=1 AND length(header)=53 AND substr(header,1,5)=X'004b524601'
             AND substr(header,6,16)<>X'00000000000000000000000000000000'))
    ) STRICT";

const ACTIVE_INDEX_NAME: &str = "active_collections_by_goal";
const ACTIVE_INDEX: &str = "CREATE INDEX active_collections_by_goal ON retained_collections(goal,created,collection) WHERE removed=0";

// Qualification installs only this fixed schema delta. Production still
// accepts only version three and cannot bootstrap or open version four.
#[cfg(test)]
const FOLLOWUP_TABLES: &[(&str, &str, &str)] = &[
    (
        "retained_followups",
        "sqlite_autoindex_retained_followups_1",
        "CREATE TABLE retained_followups (
        consent TEXT PRIMARY KEY NOT NULL CHECK(length(consent)=36) REFERENCES collection_attempts(consent),
        predecessor TEXT NOT NULL CHECK(length(predecessor)=36) REFERENCES collection_attempts(consent),
        predecessor_digest BLOB NOT NULL CHECK(length(predecessor_digest)=32),
        page INTEGER NOT NULL CHECK(page IN (1,2)),
        requested_offset INTEGER NOT NULL CHECK((page=1 AND requested_offset=0)
            OR (page=2 AND requested_offset BETWEEN 1 AND 5000)),
        retry INTEGER NOT NULL CHECK(retry IN (0,1))
    ) STRICT",
    ),
    (
        "retained_followup_outcomes",
        "sqlite_autoindex_retained_followup_outcomes_1",
        "CREATE TABLE retained_followup_outcomes (
        consent TEXT PRIMARY KEY NOT NULL CHECK(length(consent)=36) REFERENCES retained_followups(consent),
        format INTEGER NOT NULL CHECK(format=2),
        observed INTEGER NOT NULL CHECK(observed>=0),
        outcome BLOB NOT NULL CHECK(length(outcome) BETWEEN 1 AND 65536),
        digest BLOB NOT NULL CHECK(length(digest)=32)
    ) STRICT",
    ),
];

#[derive(Clone, Copy, Eq, PartialEq)]
enum Layout {
    Prior,
    Indexed,
    #[cfg(test)]
    FollowupFixture,
}

impl Layout {
    fn indexed(self) -> bool {
        self != Self::Prior
    }

    fn user_version(self) -> i64 {
        match self {
            Self::Prior | Self::Indexed => 3,
            #[cfg(test)]
            Self::FollowupFixture => 4,
        }
    }
}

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
    INSERT_OUTCOME,
    "UPDATE provider SET last_clock=?1 WHERE singleton=1",
    SETTLE_ATTEMPT,
    SETTLE_PROVIDER,
];

const INSERT_OUTCOME: &str = "INSERT INTO retained_outcomes(consent,format,observed,outcome,digest) SELECT ?1,1,?2,?3,?4 WHERE EXISTS(SELECT 1 FROM attempts a JOIN collection_attempts l ON a.consent=l.consent WHERE a.consent=?1 AND a.state='in_flight' AND a.started<=?2 AND l.ordinal=1)";
const SETTLE_ATTEMPT: &str =
    "UPDATE attempts SET state=?1,retry_at=?2 WHERE consent=?3 AND state='in_flight'";
const SETTLE_PROVIDER: &str =
    "UPDATE provider SET last_clock=?1,hold_until=max(hold_until,?2) WHERE singleton=1";
const INDEXED_INSERT_OUTCOME: &str =
    "INSERT INTO retained_outcomes(consent,format,observed,outcome,digest) SELECT ?1,1,?2,?3,?4
     WHERE EXISTS(SELECT 1 FROM attempts a JOIN collection_attempts l ON a.consent=l.consent
        JOIN retained_collections c ON c.collection=l.collection
        WHERE a.consent=?1 AND a.state='in_flight' AND a.started<=?2 AND l.ordinal=1 AND c.removed=0)";
const INDEXED_SETTLE_ATTEMPT: &str =
    "UPDATE attempts SET state=?1,retry_at=?2 WHERE consent=?3 AND state='in_flight'
     AND NOT EXISTS(SELECT 1 FROM collection_attempts l JOIN retained_collections c ON c.collection=l.collection
        WHERE l.consent=?3 AND c.removed=1)";

pub(super) fn indexed_accounting_statement(sql: &str) -> &str {
    if sql
        .split_ascii_whitespace()
        .eq(SETTLE_ATTEMPT.split_ascii_whitespace())
    {
        INDEXED_SETTLE_ATTEMPT
    } else if sql
        .split_ascii_whitespace()
        .eq(INSERT_OUTCOME.split_ascii_whitespace())
    {
        INDEXED_INSERT_OUTCOME
    } else {
        sql
    }
}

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

#[derive(Clone)]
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
fn bootstrap(context: AuthContext<'_>, layout: Layout) -> Authorization {
    use AuthAction::*;
    use Authorization::{Allow, Deny};
    if context.accessor.is_some() {
        return Deny;
    }
    if context.database_name == Some("main") {
        #[cfg(test)]
        if layout == Layout::FollowupFixture {
            match context.action {
                CreateTable { table_name }
                    if FOLLOWUP_TABLES
                        .iter()
                        .any(|(table, _, _)| *table == table_name) =>
                {
                    return Allow;
                }
                CreateIndex {
                    index_name,
                    table_name,
                } if FOLLOWUP_TABLES
                    .iter()
                    .any(|(table, index, _)| *table == table_name && *index == index_name) =>
                {
                    return Allow;
                }
                Reindex { index_name }
                    if FOLLOWUP_TABLES
                        .iter()
                        .any(|(_, index, _)| *index == index_name) =>
                {
                    return Allow;
                }
                _ => {}
            }
        }
        match context.action {
            CreateTable { table_name } if TABLES.iter().any(|(t, _)| *t == table_name) => {
                return Allow;
            }
            CreateIndex {
                index_name,
                table_name,
            } if (index_name == ACTIVE_INDEX_NAME && table_name == "retained_collections")
                || INDEXES
                    .iter()
                    .any(|(i, t, _)| *i == index_name && *t == table_name) =>
            {
                return Allow;
            }
            Reindex { index_name }
                if index_name == ACTIVE_INDEX_NAME
                    || INDEXES.iter().any(|(i, _, _)| *i == index_name) =>
            {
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
            } => return Allow,
            Pragma {
                pragma_name: "user_version",
                pragma_value: Some(value),
            } if value == if layout.user_version() == 3 { "3" } else { "4" } => {
                return Allow;
            }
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
    layout: Layout,
) -> Result<(), PrivateStoreUnavailable> {
    db.authorizer(Some(domain_read))?;
    require(
        !first.is_nil()
            && integer(db, "PRAGMA main.application_id")? == 0
            && integer(db, "PRAGMA main.user_version")? == 0
            && integer(db, "SELECT count(*) FROM main.sqlite_schema")? == 0,
    )?;
    db.authorizer(Some(move |context: AuthContext<'_>| {
        bootstrap(context, layout)
    }))?;
    for (name, sql) in TABLES {
        db.execute(table_definition(layout, name, sql), [])?;
    }
    for (_, _, sql) in INDEXES {
        if let Some(sql) = sql {
            db.execute(sql, [])?;
        }
    }
    if layout.indexed() {
        db.execute(ACTIVE_INDEX, [])?;
    }
    #[cfg(test)]
    if layout == Layout::FollowupFixture {
        for (_, _, sql) in FOLLOWUP_TABLES {
            db.execute(sql, [])?;
        }
    }
    db.execute_batch("PRAGMA main.application_id=1263554132")?;
    db.execute_batch(match layout {
        Layout::Prior | Layout::Indexed => "PRAGMA main.user_version=3",
        #[cfg(test)]
        Layout::FollowupFixture => "PRAGMA main.user_version=4",
    })?;
    require(db.execute("INSERT INTO provider VALUES (1,0,0)", [])? == 1)?;
    require(
        db.execute(
            "INSERT INTO retention_store VALUES (1,?1,?2)",
            params![&binding[..], first.to_string()],
        )? == 1,
    )
}

fn table_definition<'a>(layout: Layout, name: &str, prior: &'a str) -> &'a str {
    if layout.indexed() && name == "retained_collections" {
        INDEXED_COLLECTIONS
    } else {
        prior
    }
}

fn definitions(db: &Connection, user_version: i64) -> Result<Layout, PrivateStoreUnavailable> {
    require(
        integer(db, "PRAGMA main.application_id")? == APPLICATION
            && integer(db, "PRAGMA main.user_version")? == user_version,
    )?;
    let objects = integer(db, "SELECT count(*) FROM main.sqlite_schema")?;
    let prior = (TABLES.len() + INDEXES.len()) as i64;
    let layout = match (user_version, objects - prior) {
        (3, 0) => Layout::Prior,
        (3, 1) => Layout::Indexed,
        #[cfg(test)]
        (4, 5) => Layout::FollowupFixture,
        _ => return Err(UNAVAILABLE),
    };
    let mut definition = db.prepare(
        "SELECT count(*) FROM main.sqlite_schema
         WHERE type=?1 AND name=?2 AND tbl_name=?3 AND sql IS ?4 AND rootpage>0",
    )?;
    for (name, sql) in TABLES {
        let n: i64 = definition.query_row(
            params!["table", name, name, table_definition(layout, name, sql)],
            |row| row.get(0),
        )?;
        require(n == 1)?;
    }
    for (name, table, sql) in INDEXES {
        let n: i64 = definition.query_row(params!["index", name, table, sql], |row| row.get(0))?;
        require(n == 1)?;
    }
    if layout.indexed() {
        let n: i64 = definition.query_row(
            params![
                "index",
                ACTIVE_INDEX_NAME,
                "retained_collections",
                ACTIVE_INDEX
            ],
            |row| row.get(0),
        )?;
        require(n == 1)?;
    }
    #[cfg(test)]
    if layout == Layout::FollowupFixture {
        for (table, index, sql) in FOLLOWUP_TABLES {
            let count: i64 =
                definition.query_row(params!["table", table, table, sql], |row| row.get(0))?;
            require(count == 1)?;
            let count: i64 = definition.query_row(
                params!["index", index, table, Option::<&str>::None],
                |row| row.get(0),
            )?;
            require(count == 1)?;
        }
    }
    Ok(layout)
}

#[derive(Default, Eq, PartialEq)]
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

fn validated(
    db: &Connection,
    binding: &[u8; 32],
) -> Result<(Clock, Layout), PrivateStoreUnavailable> {
    validated_layout(db, binding, 3)
}

fn validated_layout(
    db: &Connection,
    binding: &[u8; 32],
    user_version: i64,
) -> Result<(Clock, Layout), PrivateStoreUnavailable> {
    let layout = definitions(db, user_version)?;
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
         JOIN collection_attempts f ON f.consent=a.consent AND f.ordinal=1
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
             OR EXISTS(SELECT 1 FROM retained_collections c WHERE NOT EXISTS(
                 SELECT 1 FROM collection_attempts l WHERE l.collection=c.collection AND l.ordinal=1))
             OR EXISTS(SELECT 1 FROM collection_attempts l
                 JOIN retained_collections c ON c.collection=l.collection
                 JOIN attempts a ON a.consent=l.consent
                 WHERE a.brief<>c.brief OR (l.ordinal=1 AND a.started<>c.created))
             ",
        [clock.last], |row| row.get(0),
    )?;
    require(!disputed)?;
    #[cfg(test)]
    if layout == Layout::FollowupFixture {
        followup::validate(db, clock.last)?;
        return Ok((clock, layout));
    }
    validate_retained_members(db, clock.last, layout)?;
    Ok((clock, layout))
}

fn validate_retained_members(
    db: &Connection,
    last: i64,
    layout: Layout,
) -> Result<(), PrivateStoreUnavailable> {
    let invalid: bool = if layout.indexed() {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM retained_collections INDEXED BY active_collections_by_goal
                           WHERE removed=0 LIMIT 1 OFFSET 64)
              OR EXISTS(SELECT 1 FROM retained_collections INDEXED BY active_collections_by_goal
                        WHERE removed=0 GROUP BY goal HAVING count(*)>16)
              OR EXISTS(SELECT 1 FROM collection_attempts l JOIN retained_collections c ON c.collection=l.collection
                  JOIN attempts a ON a.consent=l.consent LEFT JOIN retained_outcomes o ON o.consent=l.consent
                  WHERE (c.removed=1 AND (l.ordinal<>1 OR o.consent IS NOT NULL))
                    OR (c.removed=0 AND o.consent IS NULL AND a.state<>'in_flight')
                    OR (o.consent IS NOT NULL AND (l.ordinal<>1 OR a.state='in_flight'
                        OR o.observed<a.started OR o.observed>?1
                        OR (a.state='retryable' AND a.retry_at<=o.observed AND a.retry_at<9223372036854775807))))",
            [last], |row| row.get(0),
        )?
    } else {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM retained_collections LIMIT 1 OFFSET 64)
              OR EXISTS(SELECT 1 FROM retained_collections GROUP BY goal HAVING count(*)>16)
              OR EXISTS(SELECT 1 FROM collection_attempts l JOIN attempts a ON a.consent=l.consent
                  LEFT JOIN retained_outcomes o ON o.consent=l.consent
                  WHERE (o.consent IS NULL AND a.state<>'in_flight')
                    OR (o.consent IS NOT NULL AND (l.ordinal<>1 OR a.state='in_flight'
                        OR o.observed<a.started OR o.observed>?1
                        OR (a.state='retryable' AND a.retry_at<=o.observed AND a.retry_at<9223372036854775807))))",
            [last], |row| row.get(0),
        )?
    };
    require(!invalid)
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
    first: Option<(&Uuid, Layout)>,
    journal_ready: impl FnOnce() -> bool,
    change: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    if !reserved(&pair.main) {
        return PreparedPairResult::CheckOriginal;
    }
    change_pair(pair, guard, |db| {
        let (previous, layout) = if let Some((consent, layout)) = first {
            require(guard.owns_empty_panta_history())?;
            create(db, binding, consent, layout)?;
            (Clock::default(), layout)
        } else {
            require(journal_ready())?;
            db.authorizer(Some(domain_read))?;
            validated(db, binding)?
        };
        db.authorizer(Some(modify))?;
        let value = change(&PreparedRows {
            db,
            permitted_changes: Some(CHANGES),
            panta_removal_index: layout.indexed(),
        })?;
        db.authorizer(Some(domain_read))?;
        let (current, resulting_layout) = validated_layout(db, binding, layout.user_version())?;
        require(
            resulting_layout == layout
                && current.last >= previous.last
                && current.hold >= previous.hold,
        )?;
        if let Some((consent, _)) = first {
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
    initialize(pair, guard, binding, first, Layout::Indexed, change)
}

#[cfg(test)]
pub(crate) fn initialize_prior_panta_history_fixture<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    first: &Uuid,
    change: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    initialize(pair, guard, binding, first, Layout::Prior, change)
}

#[cfg(test)]
pub(crate) fn initialize_followup_panta_history_fixture<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    first: &Uuid,
    change: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    initialize(pair, guard, binding, first, Layout::FollowupFixture, change)
}

#[cfg(test)]
pub(crate) fn read_followup_panta_history_fixture<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    read: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> Result<T, PrivateStoreUnavailable> {
    require(reserved(&pair.main))?;
    read_prepared_pair(pair, guard, |rows| {
        let (_, layout) =
            validated_layout(rows.db, binding, Layout::FollowupFixture.user_version())?;
        require(layout == Layout::FollowupFixture)?;
        read(&indexed_rows(rows.db))
    })
}

fn initialize<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    first: &Uuid,
    layout: Layout,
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
    apply(
        pair,
        &initial,
        binding,
        Some((first, layout)),
        || true,
        change,
    )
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

const REMOVE_OUTCOME: &str =
    "DELETE FROM retained_outcomes WHERE consent=?1 AND format=1 AND observed=?2 AND digest=?3";
const REPLACE_HEADER: &str = "UPDATE retained_collections SET header=?1,removed=1 WHERE collection=?2 AND removed=0 AND header=?3";

fn forget_changes(context: AuthContext<'_>) -> Authorization {
    use AuthAction::*;
    if context.accessor.is_none()
        && context.database_name == Some("main")
        && matches!(
            context.action,
            Delete {
                table_name: "retained_outcomes"
            } | Update {
                table_name: "retained_collections",
                column_name: "header" | "removed"
            }
        )
    {
        Authorization::Allow
    } else {
        domain_read(context)
    }
}

fn indexed_rows(db: &Connection) -> PreparedRows<'_> {
    PreparedRows {
        db,
        permitted_changes: None,
        panta_removal_index: true,
    }
}

// This only checks the closed envelope's shape. The domain validates its
// bound digest and the reviewed authority before producing the typed input.
fn valid_marker(marker: &[u8; 53]) -> bool {
    marker.starts_with(b"\0KRF\x01") && marker[5..21] != [0; 16]
}

fn exact_first(
    db: &Connection,
    first: &PantaFirstIdentity,
    removed: bool,
) -> Result<bool, PrivateStoreUnavailable> {
    Ok(db.query_row(
        "SELECT a.state='in_flight' FROM retained_collections c
         JOIN collection_attempts l ON l.collection=c.collection AND l.ordinal=1
         JOIN attempts a ON a.consent=l.consent
         WHERE c.collection=?1 AND c.goal=?2 AND c.brief=?3 AND c.provider='Panta'
           AND c.created=?4 AND c.removed=?5 AND a.consent=?6 AND a.brief=c.brief
           AND a.started=c.created AND a.admission_version=3 AND a.operation=?7 AND l.origin=?8
           AND NOT EXISTS(SELECT 1 FROM collection_attempts extra WHERE extra.collection=c.collection AND extra.ordinal<>1)",
        params![first.collection.to_string(), first.goal.to_string(), first.brief.to_string(),
                first.started, removed, first.consent.to_string(), &first.operation[..], &first.origin[..]],
        |row| row.get(0),
    )?)
}

fn indexed_change<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    change: impl FnOnce(&mut Connection, Clock) -> Result<Clock, PrivateStoreUnavailable>,
    after: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    if !reserved(&pair.main) {
        return PreparedPairResult::CheckOriginal;
    }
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
    change_pair(pair, &held, |db| {
        require(held.inactive())?;
        db.authorizer(Some(domain_read))?;
        let (previous, layout) = validated(db, binding)?;
        require(layout.indexed())?;
        let expected = change(db, previous)?;
        db.authorizer(Some(domain_read))?;
        let (actual, layout) = validated(db, binding)?;
        require(layout.indexed() && actual == expected)?;
        after(&indexed_rows(db))
    })
}

/// Remove only the reviewed first page and header in the original exclusive transaction.
/// Both domain callbacks may read the held pair. Neither receives a writable row interface.
pub fn forget_panta_first<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    before: impl FnOnce(&PreparedRows<'_>) -> Result<PantaForget, PrivateStoreUnavailable>,
    after: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    indexed_change(
        pair,
        guard,
        binding,
        |db, previous| {
            let request = before(&indexed_rows(db))?;
            require(valid_marker(&request.marker) && (1..=4096).contains(&request.header.len()))?;
            let pending = exact_first(db, &request.first, false)?;
            require(pending == request.outcome.is_none())?;
            db.authorizer(Some(forget_changes))?;
            if let Some(outcome) = request.outcome {
                require(
                    db.execute(
                        REMOVE_OUTCOME,
                        params![
                            request.first.consent.to_string(),
                            outcome.observed,
                            &outcome.digest[..]
                        ],
                    )? == 1,
                )?;
            }
            require(
                db.execute(
                    REPLACE_HEADER,
                    params![
                        &request.marker[..],
                        request.first.collection.to_string(),
                        &request.header[..]
                    ],
                )? == 1,
            )?;
            Ok(previous)
        },
        after,
    )
}

/// Settle only accounting on the exact removed in-flight first charge.
pub fn settle_removed_panta_first<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    before: impl FnOnce(&PreparedRows<'_>) -> Result<PantaRemovedSettlement, PrivateStoreUnavailable>,
    after: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    indexed_change(
        pair,
        guard,
        binding,
        |db, previous| {
            let settlement = before(&indexed_rows(db))?;
            require(
                valid_marker(&settlement.marker)
                    && settlement.observed >= previous.last
                    && settlement.observed >= settlement.first.started,
            )?;
            require(exact_first(db, &settlement.first, true)?)?;
            let marker_matches: bool = db.query_row(
                "SELECT header=?1 FROM retained_collections WHERE collection=?2 AND removed=1",
                params![
                    &settlement.marker[..],
                    settlement.first.collection.to_string()
                ],
                |row| row.get(0),
            )?;
            require(marker_matches)?;
            let (state, retry_at, hold_until) = match settlement.accounting {
                PantaRemovedAccounting::Finished { hold_until: 0 } => ("finished", 0, 0),
                PantaRemovedAccounting::Retryable {
                    retry_at,
                    hold_until,
                } if (retry_at > settlement.observed || retry_at == i64::MAX)
                    && (hold_until == 0 || hold_until == retry_at) =>
                {
                    ("retryable", retry_at, hold_until)
                }
                _ => return Err(UNAVAILABLE),
            };
            db.authorizer(Some(modify))?;
            require(
                db.execute(
                    SETTLE_ATTEMPT,
                    params![state, retry_at, settlement.first.consent.to_string()],
                )? == 1,
            )?;
            require(db.execute(SETTLE_PROVIDER, params![settlement.observed, hold_until])? == 1)?;
            Ok(Clock {
                last: settlement.observed,
                hold: previous.hold.max(hold_until),
            })
        },
        after,
    )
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
        let (_, layout) = validated(rows.db, binding)?;
        read(&PreparedRows {
            db: rows.db,
            permitted_changes: None,
            panta_removal_index: layout.indexed(),
        })
    })
}
