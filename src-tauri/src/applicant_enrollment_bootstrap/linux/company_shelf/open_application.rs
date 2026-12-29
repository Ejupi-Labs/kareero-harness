//! Immutable private drafts on the exact original followed association.
use super::{
    ReadyShelf,
    check::{PendingValue, ReleasedValue},
    follow::{self, SavedCompany, SourceEvidence},
    projection::ScopedAssociation,
};
use crate::{
    applicant_enrollment_bootstrap::linux::company_consent::ReviewedObservation,
    saved_goal_entries::{CompanyWritingRoot, Unavailable},
};
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use uuid::{Uuid, Variant};

type Result<T> = std::result::Result<T, PrivateStoreUnavailable>;
const TABLE: &str = "followed_company_open_applications";
const PAGE_SIZE: u32 = 5;
const MAX_REVISIONS: u32 = 512;
const MAX_DRAFTS: u32 = 4096;
const LATEST_SAVE_TIME: i64 = 253_402_300_799;
pub(super) const DEFINITION: &str = "CREATE TABLE followed_company_open_applications (
    request BLOB PRIMARY KEY CHECK (length(request)=16),
    goal BLOB NOT NULL CHECK (length(goal)=16),
    company BLOB NOT NULL CHECK (length(company)=16),
    association BLOB NOT NULL CHECK (length(association)=16),
    observation BLOB NOT NULL CHECK (length(observation)=16),
    observation_digest BLOB NOT NULL CHECK (length(observation_digest)=32),
    revision INTEGER NOT NULL CHECK (revision BETWEEN 1 AND 512),
    saved_at INTEGER NOT NULL CHECK (saved_at BETWEEN 0 AND 253402300799),
    file_version BLOB NOT NULL CHECK (length(file_version)=16),
    filename TEXT NOT NULL CHECK (length(CAST(filename AS BLOB)) BETWEEN 1 AND 255),
    format TEXT NOT NULL CHECK (format IN ('pdf','docx')),
    content_digest TEXT NOT NULL CHECK (length(CAST(content_digest AS BLOB))=64),
    introduction TEXT NOT NULL CHECK (length(CAST(introduction AS BLOB)) BETWEEN 1 AND 4096),
    UNIQUE (association,revision),
    FOREIGN KEY (association,goal,company) REFERENCES followed_company_follows(id,goal,company),
    FOREIGN KEY (observation,association,company) REFERENCES followed_company_observations(id,association,company)
) STRICT";

#[derive(Clone, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Document {
    pub(crate) file_version_id: Uuid,
    pub(crate) filename: String,
    pub(crate) format: String,
    pub(crate) content_digest: String,
}

impl Document {
    pub(crate) fn valid(&self) -> bool {
        v4(self.file_version_id)
            && (1..=255).contains(&self.filename.len())
            && !matches!(self.filename.as_str(), "." | "..")
            && !self
                .filename
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':') || directional(c))
            && matches!(self.format.as_str(), "pdf" | "docx")
            && self.content_digest.len() == 64
            && self
                .content_digest
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    }
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct Request {
    pub(crate) request: Uuid,
    pub(crate) expected_head: u32,
    pub(crate) document: Document,
    pub(crate) introduction: String,
}

impl Request {
    fn require(&self) -> Result<()> {
        require(
            v4(self.request)
                && self.expected_head <= MAX_REVISIONS
                && self.document.valid()
                && valid_introduction(&self.introduction),
        )
    }
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct Draft {
    pub(crate) request: Uuid,
    pub(crate) revision: u32,
    pub(crate) saved_at: i64,
    pub(crate) document: Document,
    pub(crate) introduction: String,
    pub(crate) observation: ReviewedObservation,
}

pub(crate) enum Append {
    Saved(Box<Draft>),
    Stale,
    Limit,
}

#[derive(Eq, PartialEq)]
pub(crate) enum Check {
    Saved(Box<Draft>),
    Absent,
}

#[derive(Eq, PartialEq)]
pub(crate) struct Page {
    pub(crate) drafts: Vec<Draft>,
    pub(crate) before: Option<u32>,
}

#[derive(Eq, PartialEq)]
pub(crate) enum Answer {
    Head(u32),
    Check(Check),
    History(Page),
}

pub(crate) enum Read<'a> {
    Head {
        saved: &'a SavedCompany,
        expected: &'a SourceEvidence,
    },
    Check {
        saved: &'a SavedCompany,
        expected: &'a SourceEvidence,
        request: &'a Request,
    },
    History {
        saved: &'a SavedCompany,
        before: Option<u32>,
    },
}

pub(crate) struct PendingRead(PendingValue<Answer>);
pub(crate) struct ReleasedRead(ReleasedValue<Answer>);

impl Read<'_> {
    fn project(&self, rows: &PreparedRows<'_>, ready: &ReadyShelf, goal: Uuid) -> Result<Answer> {
        match self {
            Self::Head { saved, expected } => {
                head(rows, ready, goal, saved, expected).map(Answer::Head)
            }
            Self::Check {
                saved,
                expected,
                request,
            } => check(rows, ready, goal, saved, expected, request).map(Answer::Check),
            Self::History { saved, before } => {
                history(rows, ready, goal, saved, *before).map(Answer::History)
            }
        }
    }

    pub(crate) fn read(
        &self,
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        live: &dyn Fn() -> std::result::Result<(), Unavailable>,
    ) -> std::result::Result<PendingRead, Unavailable> {
        PendingValue::read(root, goal, live, |rows, ready| {
            self.project(rows, ready, goal)
        })
        .map(PendingRead)
    }

    pub(crate) fn release(
        &self,
        prior: PendingRead,
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        live: &dyn Fn() -> std::result::Result<(), Unavailable>,
    ) -> std::result::Result<ReleasedRead, Unavailable> {
        prior
            .0
            .release(root, goal, live, |rows, ready| {
                self.project(rows, ready, goal)
            })
            .map(ReleasedRead)
    }
}

impl ReleasedRead {
    pub(crate) fn finish(self) -> std::result::Result<Answer, Unavailable> {
        self.0.finish()
    }
}

fn require(valid: bool) -> Result<()> {
    valid.then_some(()).ok_or(PrivateStoreUnavailable)
}

fn v4(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == Variant::RFC4122
}

fn directional(ch: char) -> bool {
    matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

pub(crate) fn valid_introduction(value: &str) -> bool {
    value.len() <= 4096
        && value.chars().any(|c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '\u{00ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}'
                )
        })
        && !value.chars().any(|c| {
            (c.is_control() && c != '\n') || matches!(c, '\u{2028}' | '\u{2029}') || directional(c)
        })
}

fn has_table(rows: &PreparedRows<'_>) -> Result<bool> {
    Ok(rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name=?1)",
        [TABLE],
        |row| row.get(0),
    )?)
}

fn table_definition(rows: &PreparedRows<'_>) -> Result<String> {
    Ok(rows.query_row(
        "SELECT sql FROM sqlite_schema WHERE type='table' AND name=?1 AND tbl_name=?1",
        [TABLE],
        |row| row.get(0),
    )?)
}

fn generated_indexes(rows: &PreparedRows<'_>) -> Result<u32> {
    Ok(rows.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type='index' AND sql IS NULL AND tbl_name=?1",
        [TABLE],
        |row| row.get(0),
    )?)
}

fn population(rows: &PreparedRows<'_>) -> Result<u32> {
    Ok(rows.query_row(
        "SELECT count(*) FROM followed_company_open_applications",
        [],
        |row| row.get(0),
    )?)
}

pub(super) fn qualify_extension(rows: &PreparedRows<'_>) -> Result<bool> {
    if !has_table(rows)? {
        return Ok(false);
    }
    require(table_definition(rows)? == DEFINITION && generated_indexes(rows)? == 2)?;
    for name in [
        "sqlite_autoindex_followed_company_open_applications_1",
        "sqlite_autoindex_followed_company_open_applications_2",
    ] {
        let exact: bool = rows.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND sql IS NULL AND tbl_name=?1 AND name=?2)",
            params![TABLE, name], |row| row.get(0),
        )?;
        require(exact)?;
    }
    // Schema and the first row commit together. An installed but empty table
    // cannot be mistaken for an original that has never saved a draft.
    require((1..=MAX_DRAFTS).contains(&population(rows)?))?;
    match rows.query_row(
        "PRAGMA foreign_key_check(followed_company_open_applications)",
        [],
        |_| Ok(()),
    ) {
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(true),
        _ => Err(PrivateStoreUnavailable),
    }
}

fn confirmed_evidence(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
    expected: &SourceEvidence,
) -> Result<bool> {
    let (observed, _) = follow::read_verified_employer(rows, ready, goal, saved)?;
    Ok(&observed == expected && observed.current().channel.is_some())
}

fn association_head(
    rows: &PreparedRows<'_>,
    goal: Uuid,
    linked: &ScopedAssociation,
) -> Result<u32> {
    if !has_table(rows)? {
        return Ok(0);
    }
    let (total, first, last): (u32, Option<u32>, Option<u32>) = rows.query_row(
        "SELECT count(*),min(revision),max(revision) FROM followed_company_open_applications
         WHERE (goal,association,company)=(?1,?2,?3)",
        params![
            goal.as_bytes(),
            linked.id.as_bytes(),
            linked.company.as_bytes()
        ],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    require(
        (total == 0 && first.is_none() && last.is_none())
            || ((1..=MAX_REVISIONS).contains(&total) && first == Some(1) && last == Some(total)),
    )?;
    Ok(total)
}

pub(crate) fn head(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
    expected: &SourceEvidence,
) -> Result<u32> {
    require(confirmed_evidence(rows, ready, goal, saved, expected)?)?;
    let linked = follow::current_row(rows, ready, goal, saved)?;
    association_head(rows, goal, &linked)
}

struct Stored {
    request: Uuid,
    goal: Uuid,
    company: Uuid,
    association: Uuid,
    observation: Uuid,
    evidence: [u8; 32],
    revision: u32,
    saved_at: i64,
    document: Document,
    introduction: String,
}

const COLUMNS: &str = "request,goal,company,association,observation,observation_digest,revision,saved_at,file_version,
    CASE WHEN length(CAST(filename AS BLOB)) BETWEEN 1 AND 255 THEN filename END,
    CASE WHEN format IN ('pdf','docx') THEN format END,
    CASE WHEN length(CAST(content_digest AS BLOB))=64 THEN content_digest END,
    CASE WHEN length(CAST(introduction AS BLOB)) BETWEEN 1 AND 4096 THEN introduction END";

fn blob<const N: usize>(row: &Row<'_>, column: usize) -> rusqlite::Result<[u8; N]> {
    let bytes = row.get_ref(column)?.as_blob().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Blob,
            Box::new(error),
        )
    })?;
    bytes.try_into().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Blob,
            Box::new(error),
        )
    })
}

impl Stored {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            request: Uuid::from_bytes(blob(row, 0)?),
            goal: Uuid::from_bytes(blob(row, 1)?),
            company: Uuid::from_bytes(blob(row, 2)?),
            association: Uuid::from_bytes(blob(row, 3)?),
            observation: Uuid::from_bytes(blob(row, 4)?),
            evidence: blob(row, 5)?,
            revision: row.get(6)?,
            saved_at: row.get(7)?,
            document: Document {
                file_version_id: Uuid::from_bytes(blob(row, 8)?),
                filename: row.get(9)?,
                format: row.get(10)?,
                content_digest: row.get(11)?,
            },
            introduction: row.get(12)?,
        })
    }

    fn matches_request(&self, request: &Request, observation: Uuid, evidence: [u8; 32]) -> bool {
        self.request == request.request
            && self.observation == observation
            && self.evidence == evidence
            && self.revision == request.expected_head + 1
            && self.document == request.document
            && self.introduction == request.introduction
    }

    fn project(
        self,
        rows: &PreparedRows<'_>,
        ready: &ReadyShelf,
        goal: Uuid,
        linked: &ScopedAssociation,
    ) -> Result<Draft> {
        require(
            self.goal == goal
                && self.company == linked.company
                && self.association == linked.id
                && v4(self.request)
                && (1..=MAX_REVISIONS).contains(&self.revision)
                && (0..=LATEST_SAVE_TIME).contains(&self.saved_at)
                && self.document.valid()
                && valid_introduction(&self.introduction),
        )?;
        let source = follow::read_observation(rows, ready, goal, linked, self.observation)?;
        require(
            source.evidence_digest() == self.evidence && source.observation().channel.is_some(),
        )?;
        Ok(Draft {
            request: self.request,
            revision: self.revision,
            saved_at: self.saved_at,
            document: self.document,
            introduction: self.introduction,
            observation: source.observation().clone(),
        })
    }
}

fn by_request(rows: &PreparedRows<'_>, request: Uuid) -> Result<Option<Stored>> {
    if !has_table(rows)? {
        return Ok(None);
    }
    Ok(rows
        .query_row(
            &format!("SELECT {COLUMNS} FROM followed_company_open_applications WHERE request=?1"),
            [request.as_bytes()],
            Stored::read,
        )
        .optional()?)
}

pub(crate) fn check(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
    expected: &SourceEvidence,
    request: &Request,
) -> Result<Check> {
    request.require()?;
    require(expected.saved() == saved)?;
    let linked = follow::current_row(rows, ready, goal, saved)?;
    // A missing request is inconclusive if earlier revisions have vanished.
    require(association_head(rows, goal, &linked)? >= request.expected_head)?;
    let historical =
        follow::read_observation(rows, ready, goal, &linked, expected.observation_id())?;
    require(
        historical.evidence_digest() == expected.evidence_digest()
            && historical.observation().channel.is_some(),
    )?;
    let Some(stored) = by_request(rows, request.request)? else {
        return Ok(Check::Absent);
    };
    require(stored.matches_request(
        request,
        expected.observation_id(),
        expected.evidence_digest(),
    ))?;
    Ok(Check::Saved(Box::new(
        stored.project(rows, ready, goal, &linked)?,
    )))
}

pub(crate) fn append(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
    expected: &SourceEvidence,
    request: &Request,
    saved_at: i64,
) -> Result<Append> {
    request.require()?;
    require(expected.saved() == saved && (0..=LATEST_SAVE_TIME).contains(&saved_at))?;
    if !confirmed_evidence(rows, ready, goal, saved, expected)? {
        return Ok(Append::Stale);
    }
    let linked = follow::current_row(rows, ready, goal, saved)?;
    let current = association_head(rows, goal, &linked)?;
    require(by_request(rows, request.request)?.is_none())?;
    if current != request.expected_head {
        return Ok(Append::Stale);
    }
    let installed = has_table(rows)?;
    if current == MAX_REVISIONS || (installed && population(rows)? >= MAX_DRAFTS) {
        return Ok(Append::Limit);
    }
    if !installed {
        rows.execute(DEFINITION, [])?;
    }
    let cv = &request.document;
    let inserted = rows.execute(
        "INSERT INTO followed_company_open_applications
         (request,goal,company,association,observation,observation_digest,revision,saved_at,file_version,filename,format,content_digest,introduction)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
        params![request.request.as_bytes(), goal.as_bytes(), linked.company.as_bytes(), linked.id.as_bytes(),
            expected.observation_id().as_bytes(), expected.evidence_digest().as_slice(), current + 1, saved_at,
            cv.file_version_id.as_bytes(), cv.filename, cv.format, cv.content_digest, request.introduction],
    )?;
    require(inserted == 1)?;
    let stored = by_request(rows, request.request)?.ok_or(PrivateStoreUnavailable)?;
    require(stored.matches_request(
        request,
        expected.observation_id(),
        expected.evidence_digest(),
    ))?;
    let draft = stored.project(rows, ready, goal, &linked)?;
    require(draft.saved_at == saved_at)?;
    Ok(Append::Saved(Box::new(draft)))
}

pub(super) struct HistoricalDraft {
    pub(super) draft: Draft,
    pub(super) observation: Uuid,
    pub(super) evidence: [u8; 32],
    pub(super) association: Uuid,
    pub(super) company: Uuid,
}

pub(super) fn exact_history_draft(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
    revision: u32,
) -> Result<HistoricalDraft> {
    let linked = follow::current_row(rows, ready, goal, saved)?;
    require((1..=association_head(rows, goal, &linked)?).contains(&revision))?;
    let stored = revision_row(rows, goal, &linked, revision)?;
    let (observation, evidence) = (stored.observation, stored.evidence);
    Ok(HistoricalDraft {
        draft: stored.project(rows, ready, goal, &linked)?,
        observation,
        evidence,
        association: linked.id,
        company: linked.company,
    })
}

fn revision_row(
    rows: &PreparedRows<'_>,
    goal: Uuid,
    linked: &ScopedAssociation,
    revision: u32,
) -> Result<Stored> {
    Ok(rows.query_row(
        &format!(
            "SELECT {COLUMNS} FROM followed_company_open_applications
            WHERE (goal,association,company,revision)=(?1,?2,?3,?4)"
        ),
        params![
            goal.as_bytes(),
            linked.id.as_bytes(),
            linked.company.as_bytes(),
            revision
        ],
        Stored::read,
    )?)
}

pub(crate) fn history(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    saved: &SavedCompany,
    before: Option<u32>,
) -> Result<Page> {
    let linked = follow::current_row(rows, ready, goal, saved)?;
    let head = association_head(rows, goal, &linked)?;
    let mut drafts = Vec::new();
    for revision in page_revisions(head, before)? {
        let stored = revision_row(rows, goal, &linked, revision)?;
        drafts.push(stored.project(rows, ready, goal, &linked)?);
    }
    let before = drafts
        .last()
        .filter(|draft| draft.revision > 1)
        .map(|draft| draft.revision);
    Ok(Page { drafts, before })
}

fn page_revisions(head: u32, before: Option<u32>) -> Result<impl Iterator<Item = u32>> {
    let start = match before {
        Some(before) if (1..=head).contains(&before) => before - 1,
        Some(_) => return Err(PrivateStoreUnavailable),
        None => head,
    };
    Ok((1..=start).rev().take(PAGE_SIZE as usize))
}

#[cfg(test)]
mod tests;
