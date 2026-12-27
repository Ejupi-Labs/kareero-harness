//! Applicant-reported events on one exact historical company draft.
use super::{
    ReadyShelf,
    check::{PendingValue, ReleasedValue},
    follow::{SourceEvidence, require_source_evidence},
    open_application::{self, Draft},
};
use crate::saved_goal_entries::{CompanyWritingRoot, Unavailable};
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::{Uuid, Variant};

mod log;
pub(super) use log::qualify_extension;

type Result<T> = std::result::Result<T, PrivateStoreUnavailable>;
const MAX_EVENTS: u32 = 64;
const MAX_TIME: i64 = 253_402_300_799;

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EventKind {
    Applied,
    Interview,
    Offer,
    Withdrawn,
}

impl EventKind {
    fn number(self) -> u8 {
        match self {
            Self::Applied => 1,
            Self::Interview => 2,
            Self::Offer => 3,
            Self::Withdrawn => 4,
        }
    }

    fn from_number(value: u8) -> Result<Self> {
        match value {
            1 => Ok(Self::Applied),
            2 => Ok(Self::Interview),
            3 => Ok(Self::Offer),
            4 => Ok(Self::Withdrawn),
            _ => Err(PrivateStoreUnavailable),
        }
    }
}

#[derive(Clone, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Event {
    pub(crate) request: Uuid,
    pub(crate) position: u32,
    pub(crate) report: u32,
    pub(crate) kind: EventKind,
    pub(crate) date: Option<String>,
    pub(crate) recorded_at: i64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct Head {
    position: u32,
    digest: [u8; 32],
}

#[derive(Eq, PartialEq)]
pub(crate) struct History {
    pub(crate) draft: Box<Draft>,
    pub(crate) events: Vec<Event>,
    pub(crate) head: Head,
}

pub(crate) struct Request {
    pub(crate) request: Uuid,
    pub(crate) draft: Box<Draft>,
    pub(crate) expected_head: Head,
    pub(crate) report: Option<u32>,
    pub(crate) kind: EventKind,
    pub(crate) date: Option<String>,
}

#[derive(Eq, PartialEq)]
pub(crate) enum Check {
    Saved(Event),
    Absent,
}

pub(crate) enum Append {
    Saved(Event),
    Stale,
    Limit,
}

#[derive(Eq, PartialEq)]
pub(crate) enum Answer {
    History(History),
    Check(Check),
}

pub(crate) enum Read<'a> {
    History {
        expected: &'a SourceEvidence,
        revision: u32,
    },
    Check {
        expected: &'a SourceEvidence,
        request: &'a Request,
    },
}

pub(crate) struct PendingRead(PendingValue<Answer>);
pub(crate) struct ReleasedRead(ReleasedValue<Answer>);

impl Read<'_> {
    fn project(&self, rows: &PreparedRows<'_>, ready: &ReadyShelf, goal: Uuid) -> Result<Answer> {
        match self {
            Self::History { expected, revision } => {
                let (draft, tag) = original(rows, ready, goal, expected, *revision)?;
                let ledger = log::Ledger::read(rows, draft.request, tag, None)?;
                let head = ledger.head();
                Ok(Answer::History(History {
                    draft: Box::new(draft),
                    events: ledger.events,
                    head,
                }))
            }
            Self::Check { expected, request } => {
                check(rows, ready, goal, expected, request).map(Answer::Check)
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

fn require(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or(PrivateStoreUnavailable)
}

fn v4(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == Variant::RFC4122
}

pub(crate) fn valid_history_date(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b[..4]
            .iter()
            .chain(&b[5..7])
            .chain(&b[8..])
            .all(u8::is_ascii_digit)
    {
        return false;
    }
    let part = |bytes: &[u8]| {
        bytes
            .iter()
            .fold(0u32, |n, digit| n * 10 + u32::from(digit - b'0'))
    };
    let (year, month, day) = (part(&b[..4]), part(&b[5..7]), part(&b[8..]));
    let days = match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    year >= 1900 && (1..=days).contains(&day)
}

fn extend(previous: Head, event: &Event) -> Head {
    let mut hash = Sha256::new();
    hash.update(b"kareero.company.application.stream.event.v1\0");
    hash.update(previous.digest);
    hash.update(event.request.as_bytes());
    hash.update(event.position.to_be_bytes());
    hash.update(event.report.to_be_bytes());
    hash.update([event.kind.number()]);
    hash.update(event.recorded_at.to_be_bytes());
    if let Some(date) = &event.date {
        hash.update(date.as_bytes());
    }
    Head {
        position: event.position,
        digest: hash.finalize().into(),
    }
}

struct ActiveReport {
    number: u32,
    applied_on: Option<String>,
    interview: bool,
    offer: bool,
}

struct Stream {
    head: Head,
    active: Option<ActiveReport>,
}

impl Stream {
    fn new(tag: [u8; 32]) -> Self {
        Self {
            head: Head {
                position: 0,
                digest: tag,
            },
            active: None,
        }
    }

    fn has_room(&self, kind: EventKind) -> bool {
        self.head.position
            < if kind == EventKind::Withdrawn {
                MAX_EVENTS
            } else {
                MAX_EVENTS - 1
            }
    }

    fn accept(&mut self, event: &Event) -> Result<()> {
        require(
            self.has_room(event.kind)
                && event.position == self.head.position + 1
                && v4(event.request)
                && (0..=MAX_TIME).contains(&event.recorded_at)
                && event.date.as_deref().is_none_or(valid_history_date),
        )?;
        match event.kind {
            EventKind::Applied => {
                require(self.active.is_none() && event.report == event.position)?;
                self.active = Some(ActiveReport {
                    number: event.report,
                    applied_on: event.date.clone(),
                    interview: false,
                    offer: false,
                });
            }
            other => {
                let report = self.active.as_mut().ok_or(PrivateStoreUnavailable)?;
                require(event.report == report.number)?;
                match other {
                    EventKind::Interview | EventKind::Offer => {
                        require(
                            report
                                .applied_on
                                .as_ref()
                                .zip(event.date.as_ref())
                                .is_none_or(|(applied, heard)| applied <= heard),
                        )?;
                        let taken = if other == EventKind::Interview {
                            &mut report.interview
                        } else {
                            &mut report.offer
                        };
                        require(!*taken)?;
                        *taken = true;
                    }
                    EventKind::Withdrawn => self.active = None,
                    EventKind::Applied => return Err(PrivateStoreUnavailable),
                }
            }
        }
        self.head = extend(self.head, event);
        Ok(())
    }
}

fn original(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    expected: &SourceEvidence,
    revision: u32,
) -> Result<(Draft, [u8; 32])> {
    let saved = expected.saved();
    // Current detail still proves custody. The archived draft supplies the
    // earlier channel, evidence and file identity independently of eligibility.
    require_source_evidence(rows, ready, goal, saved, expected)?;
    let open_application::HistoricalDraft {
        draft,
        observation,
        evidence,
        association,
        company,
    } = open_application::exact_history_draft(rows, ready, goal, saved, revision)?;
    let mut hash = Sha256::new();
    hash.update(b"kareero.company.application.stream.original.v1\0");
    hash.update(ready.scope);
    for id in [
        ready.applicant,
        ready.enrollment,
        goal,
        company,
        association,
        draft.request,
        observation,
        draft.document.file_version_id,
    ] {
        hash.update(id.as_bytes());
    }
    hash.update(evidence);
    hash.update(draft.revision.to_be_bytes());
    hash.update(draft.saved_at.to_be_bytes());
    for bytes in [
        &draft.document.filename,
        &draft.document.format,
        &draft.document.content_digest,
        &draft.introduction,
    ] {
        hash.update((bytes.len() as u32).to_be_bytes());
        hash.update(bytes.as_bytes());
    }
    Ok((draft, hash.finalize().into()))
}

fn prior(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    expected: &SourceEvidence,
    request: &Request,
) -> Result<log::Ledger> {
    require(
        v4(request.request)
            && request.expected_head.position <= MAX_EVENTS
            && request.date.as_deref().is_none_or(valid_history_date)
            && match request.kind {
                EventKind::Applied => request.report.is_none(),
                _ => request
                    .report
                    .is_some_and(|report| (1..=request.expected_head.position).contains(&report)),
            },
    )?;
    let (draft, tag) = original(rows, ready, goal, expected, request.draft.revision)?;
    require(draft == *request.draft)?;
    let ledger = log::Ledger::read(rows, draft.request, tag, Some(request.request))?;
    require(ledger.includes(request.expected_head))?;
    Ok(ledger)
}

fn exact_check(ledger: &log::Ledger, request: &Request) -> Result<Check> {
    let Some(event) = ledger
        .events
        .iter()
        .find(|event| event.request == request.request)
    else {
        return Ok(Check::Absent);
    };
    require(
        event.position == request.expected_head.position + 1
            && event.report == request.report.unwrap_or(event.position)
            && event.kind == request.kind
            && event.date == request.date,
    )?;
    Ok(Check::Saved(event.clone()))
}

pub(crate) fn check(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    expected: &SourceEvidence,
    request: &Request,
) -> Result<Check> {
    exact_check(&prior(rows, ready, goal, expected, request)?, request)
}

pub(crate) struct Write<'a> {
    pub(crate) goal: Uuid,
    pub(crate) expected: &'a SourceEvidence,
    pub(crate) request: &'a Request,
    pub(crate) recorded_at: i64,
    pub(crate) latest_date: &'a str,
}

impl Write<'_> {
    fn candidate(
        &self,
        rows: &PreparedRows<'_>,
        ready: &ReadyShelf,
    ) -> Result<(log::Ledger, Append)> {
        let request = self.request;
        let ledger = prior(rows, ready, self.goal, self.expected, request)?;
        let result = if let Check::Saved(event) = exact_check(&ledger, request)? {
            Append::Saved(event)
        } else if ledger.head() != request.expected_head {
            Append::Stale
        } else {
            require(
                valid_history_date(self.latest_date)
                    && request
                        .date
                        .as_deref()
                        .is_none_or(|date| date <= self.latest_date),
            )?;
            let position = ledger.head().position + 1;
            let event = Event {
                request: request.request,
                position,
                report: request.report.unwrap_or(position),
                kind: request.kind,
                date: request.date.clone(),
                recorded_at: self.recorded_at,
            };
            let mut stream = ledger.replay()?;
            if !stream.has_room(request.kind) {
                Append::Limit
            } else {
                stream.accept(&event)?;
                Append::Saved(event)
            }
        };
        Ok((ledger, result))
    }

    /// Passive preflight decides original replays, stale heads and limits
    /// before requesting a journal or opening a writable pager.
    pub(crate) fn preflight(
        &self,
        rows: &PreparedRows<'_>,
        ready: &ReadyShelf,
    ) -> Result<Option<Append>> {
        let (ledger, result) = self.candidate(rows, ready)?;
        match result {
            Append::Saved(event)
                if !ledger.events.iter().any(|old| old.request == event.request) =>
            {
                Ok(None)
            }
            other => Ok(Some(other)),
        }
    }

    pub(crate) fn append(&self, rows: &PreparedRows<'_>, ready: &ReadyShelf) -> Result<Append> {
        let (ledger, result) = self.candidate(rows, ready)?;
        if let Append::Saved(event) = &result {
            if !ledger.events.iter().any(|old| old.request == event.request) {
                log::append(rows, &ledger, event)?;
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
