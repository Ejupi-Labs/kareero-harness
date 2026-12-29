use crate::{goal_store::GoalStore, goals::ErrorCode, vacancies::*, vacancy_store::VacancyStore};
use panta_source::{
    AccessError, AttemptKind, OperationKind, PageRead, PantaAccess, ProviderFailure, ReadData,
    ReadFailure, ReadOperation, ReadReceipt, RetryDelay, ReviewedBrief,
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};
use time::OffsetDateTime;
use uuid::Uuid;

const MAX_RECENT_READS: usize = 32;
// ECMAScript Date clips UTC millisecond values beyond this range.
const MAX_DISPLAY_DATE_MS: i64 = 8_640_000_000_000_000;
#[cfg(test)]
#[path = "vacancy_service_tests.rs"]
mod tests;
#[derive(Clone)]
struct Selection {
    goal: String,
    op: ReadOperation,
    attempt: AttemptKind,
    detail: Option<Lead>,
    first_page: bool,
}
struct Pending {
    id: Uuid,
    brief: Uuid,
    selection: Selection,
}
struct Recent {
    id: String,
    selection: Selection,
    page: Option<PageRead>,
    reply: ReadOutcome,
    when: OffsetDateTime,
    retry: Option<AttemptKind>,
}
#[derive(Default)]
struct Session {
    pending: Option<Pending>,
    recent: VecDeque<Recent>,
}
impl Session {
    fn recent(&self, goal: &str, id: &str) -> Result<&Recent, VacancyError> {
        self.recent
            .iter()
            .rev()
            .find(|r| r.id == id && r.selection.goal == goal)
            .ok_or(VacancyError::new("stale_read"))
    }
}
pub struct VacancyService {
    dir: PathBuf,
    access: Mutex<Option<Arc<PantaAccess>>>,
    session: Mutex<Session>,
}
fn lock<T>(value: &Mutex<T>) -> Result<MutexGuard<'_, T>, VacancyError> {
    value.lock().map_err(|_| VacancyError::store())
}
fn access_code(error: AccessError) -> &'static str {
    match error {
        AccessError::NoCurrentReview => "stale_review",
        AccessError::LocalStateUnavailable => "store_unavailable",
        AccessError::TransportInitializationFailed => "transport_unavailable",
        AccessError::ClockChanged => "clock_changed",
        AccessError::UnsettledAttempt => "unsettled_attempt",
        AccessError::WaitUntil(_) => "wait_until",
        AccessError::CollectionCapacity => "collection_capacity",
        AccessError::BriefBudgetExhausted => "budget_exhausted",
        AccessError::AlreadyAttempted => "already_attempted",
        AccessError::RetryNotEligible => "retry_not_eligible",
    }
}
/// A storage failure met before the source was asked to read.
fn before_sending(error: VacancyError) -> VacancyError {
    match error.code {
        "store_unavailable" => VacancyError::new("store_unavailable_not_sent"),
        _ => error,
    }
}
fn retry_at(delay: RetryDelay, when: OffsetDateTime) -> Option<i64> {
    let RetryDelay::Seconds(duration) = delay else {
        return Some(i64::MAX);
    };
    let start = i64::try_from(when.unix_timestamp_nanos() / 1_000_000).ok()?;
    Some(
        i64::try_from(duration)
            .ok()
            .and_then(|v| v.checked_mul(1000))
            .and_then(|v| start.checked_add(v))
            .unwrap_or(i64::MAX),
    )
}
fn failure_info(err: ReadFailure) -> (&'static str, Option<RetryDelay>) {
    use ProviderFailure as P;
    use ReadFailure as R;
    match err {
        R::Timeout => ("timeout", Some(RetryDelay::Seconds(10))),
        R::NetworkUnreachable => ("network_unreachable", Some(RetryDelay::Seconds(10))),
        R::TransportUnavailable => ("transport_unavailable", Some(RetryDelay::Seconds(10))),
        R::InvalidRequest => ("invalid_request", None),
        R::Source(P::InvalidBrief) => ("invalid_brief", None),
        R::Source(P::AccessRefused) => ("access_refused", None),
        R::Source(P::MissingDetail) => ("missing_detail", None),
        R::Source(P::RateLimited(delay)) => ("rate_limited", Some(delay)),
        R::Source(P::Unavailable(delay)) => ("provider_unavailable", Some(delay)),
        R::Source(P::UnsupportedEndpoint) => ("unsupported_endpoint", None),
        R::Source(P::UnexpectedHttpStatus(_)) => ("unexpected_http_status", None),
        R::Source(P::InvalidResponse) => ("invalid_response", None),
        R::Source(P::NoNextPage) => ("unavailable_selection", None),
    }
}
impl VacancyService {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            dir: path.as_ref().to_owned(),
            access: Mutex::new(None),
            session: Mutex::new(Session::default()),
        }
    }
    fn source(&self) -> Result<Arc<PantaAccess>, VacancyError> {
        let mut slot = lock(&self.access)?;
        if let Some(source) = &*slot {
            return Ok(Arc::clone(source));
        }
        let source = Arc::new(
            PantaAccess::for_review(&self.dir).map_err(|e| VacancyError::new(access_code(e)))?,
        );
        *slot = Some(Arc::clone(&source));
        Ok(source)
    }
    fn goal(&self, id: &str) -> Result<(), VacancyError> {
        GoalStore::new(&self.dir)
            .get_existing_goal(id)
            .map(|_| ())
            .map_err(|e| {
                VacancyError::new(match e.code {
                    ErrorCode::GoalNotFound => "goal_not_found",
                    ErrorCode::Validation => "validation",
                    _ => "store_unavailable",
                })
            })
    }
    fn store(&self) -> VacancyStore {
        VacancyStore::new(&self.dir)
    }
    pub fn prepare(&self, input: PrepareInput) -> Result<VacancyReview, VacancyError> {
        let is_retry = matches!(input, PrepareInput::Retry { .. });
        let goal = input.goal_id().to_owned();
        self.goal(&goal)?;
        let mut session = lock(&self.session)?;
        let (op, attempt, detail) = match input {
            PrepareInput::Search {
                terms,
                canton,
                location,
                internship_only,
                ..
            } => {
                let brief = ReviewedBrief::new(
                    &terms,
                    canton.as_deref(),
                    location.map(Into::into),
                    internship_only,
                )
                .map_err(|_| VacancyError::new("invalid_brief"))?;
                (ReadOperation::first(brief), AttemptKind::Initial, None)
            }
            PrepareInput::NextPage { from_read_id, .. } => {
                let r = session.recent(&goal, &from_read_id)?;
                let next = r
                    .page
                    .as_ref()
                    .and_then(PageRead::next)
                    .ok_or(VacancyError::new("unavailable_selection"))?;
                (next, AttemptKind::Initial, None)
            }
            PrepareInput::Detail {
                from_read_id,
                listing_id,
                ..
            } => {
                let r = session.recent(&goal, &from_read_id)?;
                let detail = r
                    .page
                    .as_ref()
                    .and_then(|page| page.detail(&listing_id))
                    .ok_or(VacancyError::new("unavailable_selection"))?;
                let prior = r
                    .reply
                    .leads
                    .iter()
                    .find(|l| l.listing_id == listing_id)
                    .cloned()
                    .ok_or(VacancyError::new("unavailable_selection"))?;
                (detail, AttemptKind::Initial, Some(prior))
            }
            PrepareInput::Retry { from_read_id, .. } => {
                let r = session.recent(&goal, &from_read_id)?;
                let kind = r.retry.ok_or(VacancyError::new("retry_not_eligible"))?;
                (r.selection.op.clone(), kind, r.selection.detail.clone())
            }
        };
        let review = self
            .source()?
            .review(&op, attempt)
            .map_err(|e| VacancyError::new(access_code(e)))?;
        let fields = if let Some(prior) = &detail {
            vec![ReviewField {
                name: "id".to_owned(),
                value: prior.listing_id.clone(),
            }]
        } else {
            review
                .url
                .query_pairs()
                .map(|(k, v)| ReviewField {
                    name: k.into_owned(),
                    value: v.into_owned(),
                })
                .collect()
        };
        session.pending = Some(Pending {
            id: review.consent_id,
            brief: review.brief_id,
            selection: Selection {
                goal: goal.clone(),
                op,
                attempt,
                detail,
                first_page: review.operation == OperationKind::Search,
            },
        });
        Ok(VacancyReview {
            goal_id: goal,
            review_id: review.consent_id.to_string(),
            provider: review.provider,
            operation: match review.operation {
                OperationKind::Search => "search",
                OperationKind::NextPage => "next_page",
                OperationKind::Detail => "detail",
            },
            retry: is_retry,
            fields,
        })
    }
    pub fn dismiss(&self, input: ReviewInput) -> Result<bool, VacancyError> {
        let mut session = lock(&self.session)?;
        let Some(pending) = session
            .pending
            .as_ref()
            .filter(|p| p.id.to_string() == input.review_id && p.selection.goal == input.goal_id)
        else {
            return Ok(false);
        };
        let dismissed = self
            .source()?
            .dismiss(pending.id)
            .map_err(|e| VacancyError::new(access_code(e)))?;
        session.pending = None;
        Ok(dismissed)
    }
    fn take(&self, input: &ReviewInput) -> Result<Pending, VacancyError> {
        let mut session = lock(&self.session)?;
        if !session.pending.as_ref().is_some_and(|p| {
            p.id.to_string() == input.review_id && p.selection.goal == input.goal_id
        }) {
            return Err(VacancyError::new("stale_review"));
        }
        session
            .pending
            .take()
            .ok_or(VacancyError::new("stale_review"))
    }
    pub async fn confirm(&self, input: ReviewInput) -> Result<ReadOutcome, VacancyError> {
        let pending = self.take(&input).map_err(before_sending)?;
        self.goal(&input.goal_id).map_err(before_sending)?;
        let source = self.source().map_err(before_sending)?;
        let result = source.confirm(pending.id).await;
        let unsent = source.refused_before_charge(pending.id);
        self.finish(pending, result, unsent)
    }
    #[cfg(test)]
    pub(crate) async fn confirm_fixture(
        &self,
        input: ReviewInput,
        status: u16,
        body: Vec<u8>,
    ) -> Result<ReadOutcome, VacancyError> {
        let pending = self.take(&input).map_err(before_sending)?;
        self.goal(&input.goal_id).map_err(before_sending)?;
        let source = self.source().map_err(before_sending)?;
        let result = source
            .confirm_fixture(pending.id, status, Some("application/json"), None, body)
            .await;
        let unsent = source.refused_before_charge(pending.id);
        self.finish(pending, result, unsent)
    }
    fn finish(
        &self,
        pending: Pending,
        result: Result<ReadReceipt, AccessError>,
        unsent: bool,
    ) -> Result<ReadOutcome, VacancyError> {
        let selection = pending.selection;
        let id = pending.id.to_string();
        let mut when = OffsetDateTime::now_utc();
        let mut reply = ReadOutcome::new(selection.goal.clone(), id.clone(), when)?;
        let mut retry = None;
        let mut page = None;
        match result {
            Err(e) => {
                let code = access_code(e);
                reply.error_code = Some(if unsent {
                    before_sending(VacancyError::new(code)).code
                } else {
                    code
                });
                if let AccessError::WaitUntil(t) = e
                    && t <= MAX_DISPLAY_DATE_MS
                {
                    reply.retry_after_ms = Some(t);
                    retry = Some(selection.attempt);
                }
            }
            Ok(receipt) => {
                if receipt.consent_id != pending.id || receipt.brief_id != pending.brief {
                    return Err(VacancyError::new("invalid_response"));
                }
                reply.provider_request_id = receipt.provider_request_id;
                reply.provider_diagnostic = receipt.error_diagnostic;
                match receipt.outcome {
                    Ok(ReadData::Page(p)) => {
                        let parsed = p.page();
                        when = parsed.received_at;
                        reply.received_at = stamp(when)?;
                        use panta_source::PageDisposition as D;
                        reply.status = match parsed.disposition() {
                            D::Matches => "matches",
                            D::Empty => "empty",
                            D::FilteredOut => "filtered_out",
                            D::Partial => "partial",
                        };
                        reply.has_more = parsed.has_more();
                        reply.can_read_next = p.next().is_some();
                        reply.leads = parsed.leads.iter().map(Lead::from).collect();
                        reply.unresolved_leads = parsed
                            .unresolved_leads
                            .iter()
                            .map(UnresolvedLead::from)
                            .collect();
                        reply.can_read_detail = !reply.leads.is_empty() && selection.first_page;
                        reply.loaded = Some(parsed.loaded);
                        reply.excluded = Some(parsed.excluded);
                        reply.duplicates = Some(parsed.duplicates);
                        reply.unresolved = Some(parsed.unresolved);
                        reply.snapshot_at = source_time(parsed.snapshot_at.as_deref());
                        reply.interpreted_terms = parsed.interpreted_terms.clone();
                        reply.query_changed = parsed.interpretation_changed();
                        page = Some(p);
                    }
                    Ok(ReadData::Detail(d)) => {
                        let prior = selection
                            .detail
                            .as_ref()
                            .ok_or(VacancyError::new("invalid_response"))?;
                        let lead = prior.with_detail(&d)?;
                        reply.local_update = Some(
                            match self.store().observe(&selection.goal, &lead, when, false) {
                                Ok(Some(_)) => "updated",
                                Ok(None) => "not_kept",
                                Err(_) => "unconfirmed",
                            },
                        );
                        reply.status = "detail";
                        reply.leads.push(lead);
                        reply.loaded = Some(1);
                    }
                    Err(e) => {
                        let (code, delay) = failure_info(e);
                        reply.error_code = Some(code);
                        if let Some(d) = delay {
                            reply.retry_after_ms =
                                retry_at(d, when).filter(|ms| *ms <= MAX_DISPLAY_DATE_MS);
                            if selection.attempt == AttemptKind::Initial
                                && reply.retry_after_ms.is_some()
                            {
                                retry = Some(AttemptKind::Retry);
                            }
                        }
                        if let Some(prior) = &selection.detail
                            && self
                                .store()
                                .unavailable(&selection.goal, &prior.listing_id, when, code)
                                .is_err()
                        {
                            reply.local_update = Some("unconfirmed");
                        }
                    }
                }
            }
        }
        reply.can_retry = retry.is_some();
        let mut session = lock(&self.session)?;
        if session.recent.len() == MAX_RECENT_READS {
            session.recent.pop_front();
        }
        session.recent.push_back(Recent {
            id,
            selection,
            page,
            reply: reply.clone(),
            when,
            retry,
        });
        Ok(reply)
    }
    pub fn keep(&self, input: KeepInput) -> Result<SavedVacancy, VacancyError> {
        self.goal(&input.goal_id)?;
        let (lead, when) = {
            let session = lock(&self.session)?;
            let r = session.recent(&input.goal_id, &input.read_id)?;
            let lead = r
                .reply
                .leads
                .iter()
                .find(|l| l.listing_id == input.listing_id)
                .ok_or(VacancyError::new("unavailable_selection"))?;
            (lead.clone(), r.when)
        };
        self.store()
            .observe(&input.goal_id, &lead, when, true)?
            .ok_or_else(VacancyError::store)
    }
    pub fn list(&self, input: ListInput) -> Result<VacancyList, VacancyError> {
        self.goal(&input.goal_id)?;
        Ok(VacancyList {
            vacancies: self.store().list(&input.goal_id)?,
        })
    }
    pub fn open_source_with(
        &self,
        input: OpenInput,
        open: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> Result<bool, VacancyError> {
        self.goal(&input.goal_id)?;
        let url = match input.observation {
            OpenObservation::Read {
                read_id,
                listing_id,
            } => {
                let session = lock(&self.session)?;
                let reply = &session.recent(&input.goal_id, &read_id)?.reply;
                reply
                    .leads
                    .iter()
                    .chain(reply.unresolved_leads.iter().map(|row| &row.lead))
                    .find(|l| l.listing_id == listing_id)
                    .and_then(|lead| lead.original_url(&input.source_key))
            }
            OpenObservation::Saved { vacancy_id } => self
                .store()
                .get(&input.goal_id, &vacancy_id)?
                .and_then(|saved| saved.lead.original_url(&input.source_key)),
            OpenObservation::Pending { pending_id } => {
                crate::pending_source_store::get(&self.dir, &input.goal_id, &pending_id)?
                    .and_then(|saved| saved.lead.original_url(&input.source_key))
            }
        }
        .ok_or(VacancyError::new("source_unavailable"))?;
        open(&url).map_err(|_| VacancyError::new("open_unavailable"))?;
        Ok(true)
    }
    pub fn get(&self, input: GetInput) -> Result<Option<SavedVacancy>, VacancyError> {
        self.goal(&input.goal_id)?;
        self.store().get(&input.goal_id, &input.vacancy_id)
    }
    pub fn keep_pending_source(
        &self,
        input: KeepPendingInput,
    ) -> Result<crate::pending_source_store::PendingSource, VacancyError> {
        self.goal(&input.goal_id)?;
        if let Some(saved) =
            crate::pending_source_store::outcome(crate::pending_source_store::operation(
                &self.dir,
                &input.goal_id,
                &input.read_id,
                &input.listing_id,
                &input.operation_id,
            )?)?
        {
            return Ok(saved);
        }
        let (lead, reasons, observed) = {
            let session = lock(&self.session)?;
            let recent = session.recent(&input.goal_id, &input.read_id)?;
            let row = recent
                .reply
                .unresolved_leads
                .iter()
                .find(|r| r.lead.listing_id == input.listing_id)
                .ok_or(VacancyError::new("unavailable_selection"))?;
            (
                row.lead.clone(),
                row.reasons.iter().map(|r| (*r).to_owned()).collect(),
                recent.reply.received_at.clone(),
            )
        };
        crate::pending_source_store::keep(
            &self.dir,
            &input.goal_id,
            &input.read_id,
            &input.operation_id,
            lead,
            reasons,
            observed,
        )
    }
    pub fn list_pending_sources(
        &self,
        input: ListInput,
    ) -> Result<Vec<crate::pending_source_store::PendingSource>, VacancyError> {
        self.goal(&input.goal_id)?;
        crate::pending_source_store::list(&self.dir, &input.goal_id)
    }
    pub fn remove_pending_source(&self, input: PendingSourceInput) -> Result<bool, VacancyError> {
        self.goal(&input.goal_id)?;
        crate::pending_source_store::remove(&self.dir, &input.goal_id, &input.pending_id)
    }
}
