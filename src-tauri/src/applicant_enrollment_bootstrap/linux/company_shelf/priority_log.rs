//! Append-only goal events and their independent, shelf-bound head.
//! The caller owns the prepared pair and its single write transaction.
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

type Result<T> = std::result::Result<T, PrivateStoreUnavailable>;
const MAX_RECORD_BYTES: usize = 64 * 1024;
const MAX_RECORDS: u32 = 4096;
const EVENTS: &str = "followed_company_priority_events";
const HEAD: &str = "followed_company_priority_head";
const EVENTS_SQL: &str = "CREATE TABLE followed_company_priority_events (
    position INTEGER PRIMARY KEY CHECK (position BETWEEN 1 AND 4096),
    request BLOB NOT NULL UNIQUE CHECK (length(request)=16),
    goal BLOB NOT NULL CHECK (length(goal)=16),
    payload BLOB NOT NULL CHECK (length(payload) BETWEEN 1 AND 65536)
) STRICT";
const HEAD_SQL: &str = "CREATE TABLE followed_company_priority_head (
    slot INTEGER PRIMARY KEY CHECK (slot=1),
    position INTEGER NOT NULL CHECK (position BETWEEN 1 AND 4096),
    digest BLOB NOT NULL CHECK (length(digest)=32)
) STRICT";

fn require(valid: bool) -> Result<()> {
    valid.then_some(()).ok_or(PrivateStoreUnavailable)
}

fn installed(rows: &PreparedRows<'_>) -> Result<bool> {
    let objects: u32 = rows.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE name IN (?1,?2)",
        params![EVENTS, HEAD],
        |r| r.get(0),
    )?;
    if objects == 0 {
        return Ok(false);
    }
    require(objects == 2)?;
    for (name, definition) in [(EVENTS, EVENTS_SQL), (HEAD, HEAD_SQL)] {
        let exact: bool = rows.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema
            WHERE type='table' AND name=?1 AND tbl_name=?1 AND sql=?2)",
            params![name, definition],
            |r| r.get(0),
        )?;
        require(exact)?;
    }
    let index: bool = rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND sql IS NULL
        AND tbl_name=?1 AND name='sqlite_autoindex_followed_company_priority_events_1')",
        [EVENTS],
        |r| r.get(0),
    )?;
    require(index)?;
    Ok(true)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Head {
    position: u32,
    digest: [u8; 32],
}

impl Head {
    fn original(rows: &PreparedRows<'_>) -> Result<Self> {
        // The independently verified scope already includes the original
        // directory, database, journal, namespace and enrollment witnesses.
        let (scope, applicant, enrollment): (Vec<u8>, Vec<u8>, Vec<u8>) = rows.query_row(
            "SELECT scope, applicant, enrollment FROM followed_company_store
             WHERE slot=1 AND length(scope)=32 AND length(applicant)=16 AND length(enrollment)=16",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let mut hash = Sha256::new();
        hash.update(b"kareero.company.priorities.original.v1\0");
        hash.update(scope);
        hash.update(applicant);
        hash.update(enrollment);
        Ok(Self {
            position: 0,
            digest: hash.finalize().into(),
        })
    }

    pub(super) fn first_save(self) -> bool {
        self.position == 0
    }

    fn extend(self, record: &Record) -> Self {
        let position = self.position + 1;
        let mut hash = Sha256::new();
        hash.update(b"kareero.company.priorities.review.v1\0");
        hash.update(self.digest);
        hash.update(position.to_be_bytes());
        hash.update(record.request.as_bytes());
        hash.update(record.goal.as_bytes());
        hash.update((record.payload.len() as u64).to_be_bytes());
        hash.update(&record.payload);
        Self {
            position,
            digest: hash.finalize().into(),
        }
    }

    fn stored(rows: &PreparedRows<'_>) -> Result<Self> {
        let size: u32 = rows.query_row(
            "SELECT count(*) FROM followed_company_priority_head",
            [],
            |r| r.get(0),
        )?;
        require(size == 1)?;
        let (position,value):(u32,Vec<u8>)=rows.query_row(
            "SELECT position,digest FROM followed_company_priority_head WHERE slot=1 AND length(digest)=32",
            [],|r|Ok((r.get(0)?,r.get(1)?)))?;
        require((1..=MAX_RECORDS).contains(&position))?;
        let digest = value.try_into().map_err(|_| PrivateStoreUnavailable)?;
        Ok(Self { position, digest })
    }
}

#[derive(Default, Eq, PartialEq)]
struct Budget {
    records: u32,
    bytes: usize,
    goals: HashMap<Uuid, (u32, usize)>,
}

impl Budget {
    fn include(&mut self, goal: Uuid, len: usize) -> Result<()> {
        require(!goal.is_nil() && (1..=MAX_RECORD_BYTES).contains(&len))?;
        require(self.records < MAX_RECORDS && self.bytes + len <= 16 * 1024 * 1024)?;
        let (count, bytes) = self.goals.entry(goal).or_default();
        require(*count < 512 && *bytes + len <= 2 * 1024 * 1024)?;
        *count += 1;
        *bytes += len;
        self.records += 1;
        self.bytes += len;
        Ok(())
    }
}

#[derive(Clone, Eq, PartialEq)]
pub(super) struct Record {
    pub(super) request: Uuid,
    pub(super) goal: Uuid,
    pub(super) payload: Vec<u8>,
}

impl Record {
    fn read(rows: &PreparedRows<'_>, position: u32) -> Result<Self> {
        let (request,goal,payload):(Vec<u8>,Vec<u8>,Vec<u8>)=rows.query_row(
            "SELECT request,goal,payload FROM followed_company_priority_events
             WHERE position=?1 AND length(request)=16 AND length(goal)=16 AND length(payload) BETWEEN 1 AND 65536",
             [position],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        Ok(Self {
            request: Uuid::from_slice(&request).map_err(|_| PrivateStoreUnavailable)?,
            goal: Uuid::from_slice(&goal).map_err(|_| PrivateStoreUnavailable)?,
            payload,
        })
    }
}

#[derive(Eq, PartialEq)]
pub(super) struct History {
    pub(super) records: Vec<Record>,
    pub(super) head: Head,
    original: Head,
    budget: Budget,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Receipt {
    Saved,
    Absent,
}

impl History {
    pub(super) fn read(rows: &PreparedRows<'_>) -> Result<Self> {
        let original = Head::original(rows)?;
        let mut history = Self {
            original,
            head: original,
            budget: Budget::default(),
            records: Vec::new(),
        };
        if !installed(rows)? {
            return Ok(history);
        }
        let expected = Head::stored(rows)?;
        let count: u32 = rows.query_row(
            "SELECT count(*) FROM followed_company_priority_events",
            [],
            |r| r.get(0),
        )?;
        require(count == expected.position)?;
        let mut used = HashSet::new();
        for position in 1..=count {
            let item = Record::read(rows, position)?;
            require(!item.request.is_nil() && used.insert(item.request))?;
            history.budget.include(item.goal, item.payload.len())?;
            history.head = history.head.extend(&item);
            history.records.push(item);
        }
        require(history.head == expected)?;
        Ok(history)
    }

    /// Check the exact reviewed prefix before looking for the request.
    /// A known extension cannot disappear or be replaced with a fresh one.
    pub(super) fn includes(&self, prior: Head) -> bool {
        if prior == self.head {
            return true;
        }
        if prior.position >= self.head.position {
            return false;
        }
        self.records
            .iter()
            .take(prior.position as usize)
            .fold(self.original, Head::extend)
            == prior
    }

    pub(super) fn check(&self, prior: Head, record: &Record) -> Result<Receipt> {
        require(self.includes(prior))?;
        match self
            .records
            .iter()
            .position(|v| v.request == record.request)
        {
            None => Ok(Receipt::Absent),
            Some(i) if i == prior.position as usize && self.records[i] == *record => {
                Ok(Receipt::Saved)
            }
            _ => Err(PrivateStoreUnavailable),
        }
    }

    pub(super) fn admits(&mut self, record: &Record) -> Result<()> {
        require(!record.request.is_nil() && self.check(self.head, record)? == Receipt::Absent)?;
        self.budget.include(record.goal, record.payload.len())
    }
}

pub(super) fn qualify_extension(rows: &PreparedRows<'_>) -> Result<bool> {
    if !installed(rows)? {
        return Ok(false);
    }
    History::read(rows).map(|_| true)
}

pub(super) fn append(rows: &PreparedRows<'_>, expected: Head, item: &Record) -> Result<Head> {
    let mut current = History::read(rows)?;
    require(current.head == expected)?;
    current.admits(item)?;
    let next = expected.extend(item);
    if expected.first_save() {
        rows.execute(EVENTS_SQL, [])?;
        rows.execute(HEAD_SQL, [])?;
    }
    let inserted=rows.execute("INSERT INTO followed_company_priority_events (position,request,goal,payload) VALUES (?1,?2,?3,?4)",
        params![next.position,item.request.as_bytes(),item.goal.as_bytes(),&item.payload])?;
    require(inserted == 1)?;
    let changed = if expected.first_save() {
        rows.execute(
            "INSERT INTO followed_company_priority_head VALUES(1,?1,?2)",
            params![next.position, next.digest.as_slice()],
        )?
    } else {
        rows.execute("UPDATE followed_company_priority_head SET position=?1,digest=?2 WHERE slot=1 AND position=?3 AND digest=?4",
            params![next.position,next.digest.as_slice(),expected.position,expected.digest.as_slice()])?
    };
    require(changed == 1)?;
    let confirmed = History::read(rows)?;
    require(confirmed.head == next && confirmed.check(expected, item)? == Receipt::Saved)?;
    Ok(next)
}

#[cfg(test)]
mod tests;
