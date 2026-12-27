//! Exact application history objects on the existing descriptor-bound, checked pair.
use super::{Event, EventKind, Head, MAX_EVENTS, Result, Stream, extend, require};
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use uuid::Uuid;

// The existing draft store has a maximum of 4,096 originals and revisions.
// Each can retain its full 64 events, subject to the existing pair byte limit.
const MAX_ROWS: u32 = 4096 * MAX_EVENTS;
const EVENTS: &str = "followed_company_application_events";
const HEAD: &str = "followed_company_application_head";
const FORMAT: &str = "followed_company_application_format";
const EVENTS_SQL: &str = "CREATE TABLE followed_company_application_events (
    ordinal INTEGER PRIMARY KEY CHECK (ordinal BETWEEN 1 AND 262144),
    request BLOB NOT NULL UNIQUE CHECK (length(request)=16),
    draft BLOB NOT NULL CHECK (length(draft)=16),
    binding BLOB NOT NULL CHECK (length(binding)=32),
    previous BLOB NOT NULL CHECK (length(previous)=32),
    position INTEGER NOT NULL CHECK (position BETWEEN 1 AND 64),
    report INTEGER NOT NULL CHECK (report BETWEEN 1 AND position),
    kind INTEGER NOT NULL CHECK (kind BETWEEN 1 AND 4),
    event_date TEXT CHECK (length(CAST(event_date AS BLOB))=10),
    recorded_at INTEGER NOT NULL CHECK (recorded_at BETWEEN 0 AND 253402300799),
    UNIQUE (draft,position),
    FOREIGN KEY (draft) REFERENCES followed_company_open_applications (request)
) STRICT";
const HEAD_SQL: &str = "CREATE TABLE followed_company_application_head (
    slot INTEGER PRIMARY KEY CHECK (slot=1),
    ordinal INTEGER NOT NULL CHECK (ordinal BETWEEN 1 AND 262144),
    digest BLOB NOT NULL CHECK (length(digest)=32)
) STRICT";

const FORMAT_SQL: &str = "CREATE TABLE followed_company_application_format (
    slot INTEGER PRIMARY KEY CHECK (slot=1),
    format INTEGER NOT NULL CHECK (format=1),
    first_ordinal INTEGER NOT NULL CHECK (first_ordinal=1),
    digest BLOB NOT NULL CHECK (length(digest)=32)
) STRICT";

pub(in super::super) fn qualify_extension(rows: &PreparedRows<'_>) -> Result<bool> {
    let count: u32 = rows.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE name IN (?1,?2,?3)",
        params![EVENTS, HEAD, FORMAT],
        |row| row.get(0),
    )?;
    // Complete replacement by a valid pre-feature database cannot be
    // inferred from a new entry. Established stream heads still refuse it.
    if count == 0 {
        return Ok(false);
    }
    require(count == 3)?;
    for (name, sql) in [(EVENTS, EVENTS_SQL), (HEAD, HEAD_SQL), (FORMAT, FORMAT_SQL)] {
        let exact: bool = rows.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1 AND tbl_name=?1 AND sql=?2)",
            params![name, sql], |row| row.get(0))?;
        require(exact)?;
    }
    for name in [
        "sqlite_autoindex_followed_company_application_events_1",
        "sqlite_autoindex_followed_company_application_events_2",
    ] {
        let exact: bool = rows.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name=?1 AND tbl_name=?2 AND sql IS NULL)",
            params![name, EVENTS], |row| row.get(0))?;
        require(exact)?;
    }
    let head = stored_head(rows)?;
    let (count, minimum, maximum): (u32, Option<u32>, Option<u32>) = rows.query_row(
        "SELECT count(*),min(ordinal),max(ordinal) FROM followed_company_application_events",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    require(count == head.position && minimum == Some(1) && maximum == Some(count))?;
    require_presence(rows)?;
    match rows.query_row(
        "PRAGMA foreign_key_check(followed_company_application_events)",
        [],
        |_| Ok(()),
    ) {
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(true),
        _ => Err(PrivateStoreUnavailable),
    }
}

fn presence(first: Head) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"kareero.company.application.presence.v1\0");
    hash.update(first.position.to_be_bytes());
    hash.update(first.digest);
    hash.finalize().into()
}

fn require_presence(rows: &PreparedRows<'_>) -> Result<()> {
    let size: u32 = rows.query_row(
        "SELECT count(*) FROM followed_company_application_format",
        [],
        |row| row.get(0),
    )?;
    require(size == 1)?;
    let observed: Vec<u8> = rows.query_row(
        "SELECT digest FROM followed_company_application_format
         WHERE slot=1 AND format=1 AND first_ordinal=1 AND length(digest)=32",
        [],
        |row| row.get(0),
    )?;
    let first = Row::read(rows, 1)?;
    let mut stream = Stream::new(first.tag);
    require(first.previous == stream.head.digest)?;
    stream.accept(&first.event)?;
    let initial = advance(global_origin(rows)?, first.draft, first.tag, stream.head);
    require(array::<32>(observed)? == presence(initial))
}

fn stored_head(rows: &PreparedRows<'_>) -> Result<Head> {
    let size: u32 = rows.query_row(
        "SELECT count(*) FROM followed_company_application_head",
        [],
        |row| row.get(0),
    )?;
    require(size == 1)?;
    let (position, digest): (u32, Vec<u8>) = rows.query_row(
        "SELECT ordinal,digest FROM followed_company_application_head WHERE slot=1 AND length(digest)=32",
        [], |row| Ok((row.get(0)?, row.get(1)?)))?;
    require((1..=MAX_ROWS).contains(&position))?;
    Ok(Head {
        position,
        digest: array(digest)?,
    })
}

fn array<const N: usize>(value: Vec<u8>) -> Result<[u8; N]> {
    value.try_into().map_err(|_| PrivateStoreUnavailable)
}

fn global_origin(rows: &PreparedRows<'_>) -> Result<Head> {
    let (scope, applicant, enrollment): (Vec<u8>, Vec<u8>, Vec<u8>) = rows.query_row(
        "SELECT scope,applicant,enrollment FROM followed_company_store
         WHERE slot=1 AND length(scope)=32 AND length(applicant)=16 AND length(enrollment)=16",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let mut hash = Sha256::new();
    hash.update(b"kareero.company.application.original.v1\0");
    hash.update(scope);
    hash.update(applicant);
    hash.update(enrollment);
    Ok(Head {
        position: 0,
        digest: hash.finalize().into(),
    })
}

fn advance(global: Head, draft: Uuid, tag: [u8; 32], event_head: Head) -> Head {
    let position = global.position + 1;
    let mut hash = Sha256::new();
    hash.update(b"kareero.company.application.ledger.event.v1\0");
    hash.update(global.digest);
    hash.update(position.to_be_bytes());
    hash.update(draft.as_bytes());
    hash.update(tag);
    hash.update(event_head.digest);
    Head {
        position,
        digest: hash.finalize().into(),
    }
}

struct Row {
    draft: Uuid,
    tag: [u8; 32],
    previous: [u8; 32],
    event: Event,
}

impl Row {
    fn read(rows: &PreparedRows<'_>, ordinal: u32) -> Result<Self> {
        let (request, draft, tag, previous, position, report, code, date, recorded_at) = rows.query_row(
            "SELECT request,draft,binding,previous,position,report,kind,event_date,recorded_at
             FROM followed_company_application_events WHERE ordinal=?1
             AND length(request)=16 AND length(draft)=16 AND length(binding)=32 AND length(previous)=32
             AND (event_date IS NULL OR length(CAST(event_date AS BLOB))=10)",
            [ordinal], |r| Ok((
                r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?,
            )))?;
        let draft = Uuid::from_bytes(array(draft)?);
        require(super::v4(draft))?;
        Ok(Self {
            draft,
            tag: array(tag)?,
            previous: array(previous)?,
            event: Event {
                request: Uuid::from_bytes(array(request)?),
                position,
                report,
                kind: EventKind::from_number(code)?,
                date,
                recorded_at,
            },
        })
    }
}

/// Entire ledger chain is verified. Only the requested draft's bounded
/// events are retained for projection and for comparison with its old head.
pub(super) struct Ledger {
    draft: Uuid,
    tag: [u8; 32],
    global: Head,
    stream: Head,
    pub(super) events: Vec<Event>,
}

impl Ledger {
    pub(super) fn read(
        rows: &PreparedRows<'_>,
        draft: Uuid,
        tag: [u8; 32],
        wanted: Option<Uuid>,
    ) -> Result<Self> {
        let mut result = Self {
            draft,
            tag,
            global: global_origin(rows)?,
            stream: Stream::new(tag).head,
            events: Vec::new(),
        };
        if !qualify_extension(rows)? {
            return Ok(result);
        }
        let expected = stored_head(rows)?;
        let mut streams = HashMap::new();
        for ordinal in 1..=expected.position {
            let item = Row::read(rows, ordinal)?;
            let (origin, stream) = streams
                .entry(item.draft)
                .or_insert_with(|| (item.tag, Stream::new(item.tag)));
            require(*origin == item.tag && stream.head.digest == item.previous)?;
            stream.accept(&item.event)?;
            result.global = advance(result.global, item.draft, item.tag, stream.head);
            if item.draft == draft {
                require(item.tag == tag)?;
                result.stream = stream.head;
                result.events.push(item.event);
            } else {
                require(wanted != Some(item.event.request))?;
            }
        }
        require(result.global == expected)?;
        Ok(result)
    }

    pub(super) fn head(&self) -> Head {
        self.stream
    }

    pub(super) fn includes(&self, prior: Head) -> bool {
        prior.position <= self.stream.position
            && self
                .events
                .iter()
                .take(prior.position as usize)
                .fold(Stream::new(self.tag).head, extend)
                == prior
    }

    pub(super) fn replay(&self) -> Result<Stream> {
        let mut stream = Stream::new(self.tag);
        for event in &self.events {
            stream.accept(event)?;
        }
        Ok(stream)
    }
}

pub(super) fn append(rows: &PreparedRows<'_>, prior: &Ledger, event: &Event) -> Result<()> {
    require(prior.global.position < MAX_ROWS)?;
    let mut stream = prior.replay()?;
    stream.accept(event)?;
    let next = advance(prior.global, prior.draft, prior.tag, stream.head);
    if prior.global.position == 0 {
        rows.execute(EVENTS_SQL, [])?;
        rows.execute(HEAD_SQL, [])?;
        rows.execute(FORMAT_SQL, [])?;
    }
    let inserted = rows.execute(
        "INSERT INTO followed_company_application_events VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![
            next.position,
            event.request.as_bytes(),
            prior.draft.as_bytes(),
            prior.tag.as_slice(),
            prior.stream.digest.as_slice(),
            event.position,
            event.report,
            event.kind.number(),
            event.date,
            event.recorded_at
        ],
    )?;
    require(inserted == 1)?;
    let changed = if prior.global.position == 0 {
        rows.execute(
            "INSERT INTO followed_company_application_head VALUES(1,?1,?2)",
            params![next.position, next.digest.as_slice()],
        )?
    } else {
        rows.execute("UPDATE followed_company_application_head SET ordinal=?1,digest=?2 WHERE slot=1 AND ordinal=?3 AND digest=?4",
                    params![next.position, next.digest.as_slice(), prior.global.position, prior.global.digest.as_slice()])?
    };
    require(changed == 1)?;
    if prior.global.position == 0 {
        // This witness describes occurrence one, independent of the moving
        // head. No subsequent authorized path updates or removes it.
        require(
            rows.execute(
                "INSERT INTO followed_company_application_format VALUES(1,1,1,?1)",
                [presence(next).as_slice()],
            )? == 1,
        )?;
    }
    let confirmed = Ledger::read(rows, prior.draft, prior.tag, Some(event.request))?;
    require(
        confirmed.global == next
            && confirmed.includes(prior.stream)
            && confirmed.events.last() == Some(event),
    )
}
