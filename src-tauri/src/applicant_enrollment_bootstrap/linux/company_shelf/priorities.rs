//! Comparison authority is borrowed from the current Direct company child.
//! Review and Check never provision a database or enter the writer.
use super::{
    ReadyShelf,
    check::PendingValue,
    follow::SourceEvidence,
    priority_log::{self, Head, History, Receipt, Record},
};
use crate::{
    company_priorities::{
        Assessment, Change, CompanyEvidence, Comparison, Date, Draft, Event, GoalHistory,
        HistoryEntry, OfficialView,
    },
    saved_goal_entries::{CompanyWritingRoot, Unavailable},
};
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use serde::Serialize;
use uuid::Uuid;

mod sources;

type Result<T> = std::result::Result<T, PrivateStoreUnavailable>;
fn ensure(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or(PrivateStoreUnavailable)
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct Basis {
    goal: Uuid,
    association: Uuid,
    head: Head,
    companies: Vec<CompanyEvidence>,
}

pub(crate) struct Request {
    original: Basis,
    event: Event,
    record: Record,
}

impl Request {
    pub(crate) fn id(&self) -> Uuid {
        self.event.request()
    }
    pub(crate) fn original(&self) -> &Basis {
        &self.original
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Review {
    request_id: Uuid,
    first_save: bool,
    assessment: Assessment,
    comparison: Vec<Comparison>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Current {
    assessment: Assessment,
    comparison: Vec<Comparison>,
    official: Option<OfficialView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pending_request_id: Option<Uuid>,
}

#[derive(Serialize)]
pub(crate) struct Page {
    entries: Vec<HistoryEntry>,
    after: Option<u32>,
}

#[derive(Eq, PartialEq)]
pub(crate) struct Snapshot {
    log: History,
    events: Vec<Event>,
    pub(crate) basis: Basis,
}

#[derive(Eq, PartialEq)]
pub(crate) enum Append {
    Saved,
    Stale,
}
#[derive(Eq, PartialEq)]
pub(crate) enum Check {
    Saved,
    Absent,
}

fn decode(item: &Record) -> Result<Event> {
    let event = Event::decode(&item.payload).map_err(|_| PrivateStoreUnavailable)?;
    ensure(event.goal() == item.goal && event.request() == item.request)?;
    Ok(event)
}

impl Snapshot {
    fn load(
        rows: &PreparedRows<'_>,
        ready: &ReadyShelf,
        goal: Uuid,
        expected: &SourceEvidence,
        known: Option<&Basis>,
    ) -> Result<Self> {
        let target = expected.saved().original_receipt().receipt();
        ensure(!goal.is_nil() && target.goal == goal)?;
        let log = History::read(rows)?;
        if let Some(prior) = known {
            ensure(
                prior.goal == goal
                    && prior.association == target.association
                    && log.includes(prior.head),
            )?;
        }
        let mut events = Vec::new();
        for record in &log.records {
            let event = decode(record)?;
            if record.goal == goal {
                events.push(event);
            }
        }
        let companies = sources::qualify(rows, ready, goal, expected, &events)?;
        let basis = Basis {
            goal,
            association: target.association,
            head: log.head,
            companies,
        };
        let snapshot = Self { log, events, basis };
        // Check the complete sequence before interpreting any absence.
        snapshot.model()?;
        Ok(snapshot)
    }

    pub(crate) fn read(
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        expected: &SourceEvidence,
        known: Option<&Basis>,
        current: &dyn Fn() -> std::result::Result<(), Unavailable>,
    ) -> std::result::Result<Self, Unavailable> {
        let project = |rows: &PreparedRows<'_>, ready: &ReadyShelf| {
            Self::load(rows, ready, goal, expected, known)
        };
        let pending = PendingValue::read(root, goal, current, project)?;
        let value = pending.release(root, goal, current, project)?.finish()?;
        current()?;
        Ok(value)
    }

    fn model(&self) -> Result<GoalHistory> {
        GoalHistory::replay(self.basis.goal, &self.events).map_err(|_| PrivateStoreUnavailable)
    }

    pub(crate) fn current(&self, now: i64, pending: Option<Uuid>) -> Result<Current> {
        let model = self.model()?;
        let source = self
            .basis
            .companies
            .iter()
            .find(|row| row.association == self.basis.association)
            .ok_or(PrivateStoreUnavailable)?;
        Ok(Current {
            assessment: model
                .assessment(self.basis.association, &self.basis.companies, now)
                .map_err(|_| PrivateStoreUnavailable)?,
            comparison: model
                .comparison(&self.basis.companies, now)
                .map_err(|_| PrivateStoreUnavailable)?,
            official: source
                .official
                .as_ref()
                .map(|value| value.project())
                .transpose()
                .map_err(|_| PrivateStoreUnavailable)?,
            pending_request_id: pending,
        })
    }

    pub(crate) fn history(&self, after: Option<u32>) -> Result<Page> {
        let (entries, after) = self
            .model()?
            .history(self.basis.association, after.unwrap_or_default())
            .map_err(|_| PrivateStoreUnavailable)?;
        Ok(Page { entries, after })
    }

    pub(crate) fn review(
        mut self,
        shown: &Basis,
        change: Change,
        at: i64,
    ) -> Result<(Request, Review)> {
        ensure(self.basis == *shown)?;
        let request_id = Uuid::new_v4();
        let draft = Draft {
            association: self.basis.association,
            request: request_id,
            at,
            today: Date::at(at).map_err(|_| PrivateStoreUnavailable)?,
            change,
            first_save: self.basis.head.first_save(),
        };
        let preview = self
            .model()?
            .preview(draft, &self.basis.companies)
            .map_err(|_| PrivateStoreUnavailable)?;
        let record = Record {
            request: request_id,
            goal: self.basis.goal,
            payload: serde_json::to_vec(&preview.event).map_err(|_| PrivateStoreUnavailable)?,
        };
        self.log.admits(&record)?;
        ensure(decode(&record)? == preview.event)?;
        let review = Review {
            request_id,
            first_save: preview.first_save,
            assessment: preview.assessment,
            comparison: preview.comparison,
        };
        Ok((
            Request {
                original: self.basis,
                event: preview.event,
                record,
            },
            review,
        ))
    }

    fn matches(&self, request: &Request) -> Result<bool> {
        if self.basis != request.original {
            return Ok(false);
        }
        let model = self.model()?;
        let event = &request.event;
        ensure(
            event.owner_association() == self.basis.association
                && event
                    .association()
                    .is_none_or(|id| id == self.basis.association)
                && event.goal() == self.basis.goal
                && event.at() >= 0
                && event.expected_heads() == model.heads(self.basis.association)
                && decode(&request.record)? == *event,
        )?;
        model
            .validate_review(event, &self.basis.companies)
            .map_err(|_| PrivateStoreUnavailable)?;
        Ok(true)
    }

    pub(crate) fn check(&self, request: &Request) -> Result<Check> {
        ensure(
            request.original.goal == self.basis.goal
                && request.original.association == self.basis.association
                && request.event.owner_association() == self.basis.association
                && decode(&request.record)? == request.event,
        )?;
        let model = self.model()?;
        match (
            self.log.check(request.original.head, &request.record)?,
            model.check(request.id()),
        ) {
            (Receipt::Saved, Some(found)) if found == &request.event => Ok(Check::Saved),
            (Receipt::Absent, None) => Ok(Check::Absent),
            _ => Err(PrivateStoreUnavailable),
        }
    }
}

fn reopened(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    expected: &SourceEvidence,
    request: &Request,
) -> Result<Snapshot> {
    Snapshot::load(
        rows,
        ready,
        request.original.goal,
        expected,
        Some(request.original()),
    )
}

pub(crate) fn can_commit(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    expected: &SourceEvidence,
    request: &Request,
) -> Result<bool> {
    reopened(rows, ready, expected, request)?.matches(request)
}

pub(crate) fn append(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    expected: &SourceEvidence,
    request: &Request,
) -> Result<Append> {
    if !can_commit(rows, ready, expected, request)? {
        return Ok(Append::Stale);
    }
    let written = priority_log::append(rows, request.original.head, &request.record)?;
    let saved = reopened(rows, ready, expected, request)?;
    ensure(written == saved.basis.head && saved.check(request)? == Check::Saved)?;
    Ok(Append::Saved)
}

pub(crate) fn check(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    expected: &SourceEvidence,
    request: &Request,
) -> Result<Check> {
    reopened(rows, ready, expected, request)?.check(request)
}
