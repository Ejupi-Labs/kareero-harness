use std::{
    future::Future,
    path::Path,
    sync::{Arc, Mutex},
};

use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use url::Url;
use uuid::Uuid;

#[cfg(any(target_os = "linux", windows))]
use crate::budget::PreviewBudget;
use crate::{
    JobDetail, JobLead, ProviderFailure, RetryDelay, ReviewedBrief, SearchPage,
    budget::{Budget, Settlement},
    transport::{self, Reply},
};
#[cfg(target_os = "linux")]
use crate::{
    budget::ProtectedBudget,
    budget_file::linux::{self, HistoryLayout, ReviewRoot},
};

#[cfg(test)]
#[path = "access_tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttemptKind {
    Initial,
    Retry,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessError {
    NoCurrentReview,
    LocalStateUnavailable,
    TransportInitializationFailed,
    ClockChanged,
    /// No new reads are possible until the prior attempt is known to have settled.
    UnsettledAttempt,
    /// Unix milliseconds. i64::MAX denotes a provider hold without a representable expiry.
    WaitUntil(i64),
    BriefBudgetExhausted,
    CollectionCapacity,
    AlreadyAttempted,
    RetryNotEligible,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadFailure {
    Source(ProviderFailure),
    Timeout,
    NetworkUnreachable,
    TransportUnavailable,
    InvalidRequest,
}

impl ReadFailure {
    fn settlement(self) -> Settlement {
        match self {
            Self::Source(
                ProviderFailure::RateLimited(delay) | ProviderFailure::Unavailable(delay),
            ) => Settlement::Retry {
                delay,
                provider_wide: true,
            },
            Self::Timeout | Self::NetworkUnreachable | Self::TransportUnavailable => {
                Settlement::Retry {
                    delay: RetryDelay::Seconds(10),
                    provider_wide: false,
                }
            }
            _ => Settlement::Finished,
        }
    }
}

#[derive(Clone, Debug)]
enum Query {
    First(ReviewedBrief),
    Next(Arc<SearchPage>),
    Detail(Box<JobLead>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperationKind {
    Search,
    NextPage,
    Detail,
}

/// A new search owns one brief budget. Hold this operation while editing or
/// declining its confirmation, and reuse it for an explicit retry of that read.
#[derive(Clone, Debug)]
pub struct ReadOperation {
    brief: Uuid,
    url: Url,
    query: Query,
}

impl ReadOperation {
    pub fn first(brief: ReviewedBrief) -> Self {
        Self {
            brief: Uuid::new_v4(),
            url: brief.first_page_url(),
            query: Query::First(brief),
        }
    }
    /// Reconstruct the exact operation of an independently verified saved
    /// search. A retry of the original request retains the original brief ID.
    #[cfg(test)]
    pub(crate) fn retained_page_operation(
        brief_id: Uuid,
        brief: &ReviewedBrief,
        original: Option<&SearchPage>,
    ) -> Option<Self> {
        if brief_id.is_nil() {
            return None;
        }
        match original {
            None => Some(Self {
                brief: brief_id,
                url: brief.first_page_url(),
                query: Query::First(brief.clone()),
            }),
            Some(page) if &page.brief == brief && page.offset == 0 => PageRead {
                brief: brief_id,
                page: Arc::new(page.clone()),
            }
            .next(),
            Some(_) => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn retained_page_context(&self) -> Option<(&ReviewedBrief, Option<&SearchPage>)> {
        match &self.query {
            Query::First(brief) => Some((brief, None)),
            Query::Next(page) => Some((&page.brief, Some(page))),
            Query::Detail(_) => None,
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn first_brief(&self) -> Option<&ReviewedBrief> {
        match &self.query {
            Query::First(brief) => Some(brief),
            _ => None,
        }
    }

    pub(crate) fn reviewed_identity(&self) -> (Uuid, &Url) {
        (self.brief, &self.url)
    }
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn fixture_first_page(&self, page: SearchPage) -> PageRead {
        assert_eq!(self.first_brief(), Some(&page.brief));
        assert_eq!(page.offset, 0);
        PageRead {
            brief: self.brief,
            page: Arc::new(page),
        }
    }

    fn kind(&self) -> OperationKind {
        match self.query {
            Query::First(_) => OperationKind::Search,
            Query::Next(_) => OperationKind::NextPage,
            Query::Detail(_) => OperationKind::Detail,
        }
    }
    pub(crate) fn decode(&self, reply: &Reply) -> Result<ReadData, ReadFailure> {
        let response = reply.response();
        let data = match &self.query {
            Query::First(brief) => brief.read_first_page(&response),
            Query::Next(page) => page.read_next_page(&response),
            Query::Detail(lead) => {
                return lead
                    .read_detail(&response)
                    .map(|d| ReadData::Detail(Box::new(d)))
                    .map_err(ReadFailure::Source);
            }
        }
        .map_err(ReadFailure::Source)?;
        Ok(ReadData::Page(PageRead {
            brief: self.brief,
            page: Arc::new(data),
        }))
    }
}

/// Follow-up operations can only use a continuation or a lead actually returned
/// for this brief. No renderer-provided URL or raw ID is passed to the HTTP client.
#[derive(Clone, Debug)]
pub struct PageRead {
    brief: Uuid,
    page: Arc<SearchPage>,
}
impl PageRead {
    pub fn page(&self) -> &SearchPage {
        &self.page
    }
    pub fn next(&self) -> Option<ReadOperation> {
        Some(ReadOperation {
            brief: self.brief,
            url: self.page.next_page_url()?,
            query: Query::Next(self.page.clone()),
        })
    }
    /// Rejoin the ordinary pagination logic with a page already verified by
    /// the original protected retained snapshot.
    #[cfg(target_os = "linux")]
    pub(crate) fn next_from_retained_first(brief: Uuid, page: SearchPage) -> Option<ReadOperation> {
        Self {
            brief,
            page: Arc::new(page),
        }
        .next()
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn into_original_first(
        self,
        operation: &ReadOperation,
    ) -> Result<SearchPage, AccessError> {
        if self.brief != operation.brief
            || operation.first_brief() != Some(&self.page.brief)
            || self.page.offset != 0
            || operation.url != self.page.brief.first_page_url()
        {
            return Err(AccessError::LocalStateUnavailable);
        }
        Ok(Arc::unwrap_or_clone(self.page))
    }

    pub fn detail(&self, id: &str) -> Option<ReadOperation> {
        let lead = self.page.leads.iter().find(|lead| lead.id() == id)?;
        Some(ReadOperation {
            brief: self.brief,
            url: lead.detail_url(),
            query: Query::Detail(Box::new(lead.clone())),
        })
    }
}

#[derive(Clone, Debug)]
pub enum ReadData {
    Page(PageRead),
    Detail(Box<JobDetail>),
}

/// The receipt belongs to the reviewed operation even if the user moved on.
#[derive(Clone, Debug)]
pub struct ReadReceipt {
    pub consent_id: Uuid,
    pub brief_id: Uuid,
    pub provider_request_id: Option<String>,
    pub error_diagnostic: Option<crate::ErrorDiagnostic>,
    pub outcome: Result<ReadData, ReadFailure>,
}

/// Display the provider, operation and the decoded fields in this exact URL.
/// The nonce and brief ID are app-local and never appear in the outbound request.
#[derive(Clone, Debug)]
pub struct ReadPreview {
    pub consent_id: Uuid,
    pub brief_id: Uuid,
    pub provider: &'static str,
    pub operation: OperationKind,
    pub attempt: AttemptKind,
    pub url: Url,
}

struct Pending {
    id: Uuid,
    operation: ReadOperation,
    attempt: AttemptKind,
}

/// The host owns one instance per application window/session. The budget and
/// provider hold are shared by all sessions using the same existing local profile.
pub struct PantaAccess {
    current: Mutex<Option<Pending>>,
    budget: Arc<Mutex<BudgetState>>,
    #[cfg(target_os = "linux")]
    protected_review: bool,
    #[cfg(target_os = "linux")]
    review_origin: Option<(
        Arc<crate::budget_file::linux::ReviewRoot>,
        std::path::PathBuf,
    )>,
    #[cfg(windows)]
    review_origin: Option<(
        Arc<crate::budget_file::WindowsReviewRoot>,
        std::path::PathBuf,
    )>,
    client: reqwest::Client,
}

enum BudgetState {
    #[cfg(any(target_os = "linux", windows))]
    Deferred {
        original: PreviewBudget,
        #[cfg(all(test, target_os = "linux"))]
        before_open: Option<Box<dyn FnOnce() + Send + Sync>>,
    },
    Ready(Budget),
    #[cfg(target_os = "linux")]
    Protected(ProtectedBudget),
    #[cfg(any(target_os = "linux", windows))]
    Unavailable,
}

impl BudgetState {
    fn prepare(&mut self) -> Result<(), AccessError> {
        #[cfg(any(target_os = "linux", windows))]
        if let Self::Deferred {
            original,
            #[cfg(all(test, target_os = "linux"))]
            before_open,
        } = self
        {
            #[cfg(all(test, target_os = "linux"))]
            let before_open = before_open.take();
            let opened = original.open(|| {
                #[cfg(all(test, target_os = "linux"))]
                if let Some(before_open) = before_open {
                    before_open();
                }
            });
            // An uncertain opening cannot give this connection another chance at first use.
            *self = Self::Unavailable;
            *self = Self::Ready(opened?);
        }
        Ok(())
    }

    fn reserve(
        &mut self,
        consent: Uuid,
        brief: Uuid,
        operation: &[u8; 32],
        kind: AttemptKind,
        now: i64,
    ) -> Result<(), AccessError> {
        self.prepare()?;
        match self {
            Self::Ready(budget) => budget.reserve(consent, brief, operation, kind, now),
            #[cfg(target_os = "linux")]
            Self::Protected(budget) => {
                budget.enable_writes()?;
                budget.reserve(consent, brief, operation, kind, now)
            }
            #[cfg(any(target_os = "linux", windows))]
            _ => Err(AccessError::LocalStateUnavailable),
        }
    }

    #[cfg(all(test, target_os = "linux"))]
    fn ready(&mut self) -> Result<&mut Budget, AccessError> {
        match self {
            Self::Ready(budget) => Ok(budget),
            _ => Err(AccessError::LocalStateUnavailable),
        }
    }

    fn verify_before_transport(
        &self,
        _consent: Uuid,
        _brief: Uuid,
        _operation: &[u8; 32],
    ) -> Result<(), AccessError> {
        match self {
            Self::Ready(budget) => budget.verify_before_transport(),
            #[cfg(target_os = "linux")]
            Self::Protected(budget) => budget.verify_before_transport(_consent, _brief, _operation),
            #[cfg(any(target_os = "linux", windows))]
            _ => Err(AccessError::LocalStateUnavailable),
        }
    }

    fn settle(
        &mut self,
        consent: Uuid,
        settlement: Settlement,
        now: i64,
    ) -> Result<(), AccessError> {
        match self {
            Self::Ready(budget) => budget.settle(consent, settlement, now),
            #[cfg(target_os = "linux")]
            Self::Protected(budget) => budget.settle(consent, settlement, now),
            #[cfg(any(target_os = "linux", windows))]
            _ => Err(AccessError::LocalStateUnavailable),
        }
    }
}

fn millis(time: OffsetDateTime) -> i64 {
    (time.unix_timestamp_nanos() / 1_000_000) as i64
}

impl PantaAccess {
    pub fn open(profile: &Path) -> Result<Self, AccessError> {
        #[cfg(target_os = "linux")]
        if linux::layout(profile)? == HistoryLayout::Protected {
            return Self::open_protected(profile, true);
        }
        Self::with_budget(|| Budget::open(profile).map(BudgetState::Ready))
    }

    #[cfg(target_os = "linux")]
    fn open_protected(profile: &Path, writable: bool) -> Result<Self, AccessError> {
        let (root, layout) = ReviewRoot::pin_protected_review(profile)?;
        if layout != HistoryLayout::Protected {
            return Err(AccessError::LocalStateUnavailable);
        }
        let root = Arc::new(root);
        let access = Self::with_budget(|| {
            ProtectedBudget::open(profile, Arc::clone(&root), writable).map(BudgetState::Protected)
        })?;
        Ok(Self {
            review_origin: Some((root, profile.to_owned())),
            ..access
        })
    }

    /// Open an ordinary review connection without initializing a missing provider ledger.
    #[cfg(any(target_os = "linux", windows))]
    pub fn for_review(profile: &Path) -> Result<Self, AccessError> {
        #[cfg(target_os = "linux")]
        if linux::layout(profile)? == HistoryLayout::Protected {
            return Self::open_protected(profile, false);
        }
        let original = PreviewBudget::pin(profile)?;
        let review_origin = Some(original.review_origin());
        let access = Self::with_budget(|| {
            if original.has_history() {
                Ok(BudgetState::Ready(original.open(|| ())?))
            } else {
                Ok(BudgetState::Deferred {
                    original,
                    #[cfg(all(test, target_os = "linux"))]
                    before_open: None,
                })
            }
        })?;
        Ok(Self {
            review_origin,
            ..access
        })
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    pub fn for_review(profile: &Path) -> Result<Self, AccessError> {
        Self::open(profile)
    }

    fn with_budget(
        budget: impl FnOnce() -> Result<BudgetState, AccessError>,
    ) -> Result<Self, AccessError> {
        let client = transport::client().map_err(|_| AccessError::TransportInitializationFailed)?;
        let budget = budget()?;
        #[cfg(target_os = "linux")]
        let protected_review = matches!(&budget, BudgetState::Protected(_));
        Ok(Self {
            current: Mutex::new(None),
            budget: Arc::new(Mutex::new(budget)),
            #[cfg(target_os = "linux")]
            protected_review,
            #[cfg(any(target_os = "linux", windows))]
            review_origin: None,
            client,
        })
    }

    #[cfg(all(test, target_os = "linux"))]
    fn before_first_budget_open(&mut self, hook: impl FnOnce() + Send + Sync + 'static) {
        let state = Arc::get_mut(&mut self.budget).unwrap().get_mut().unwrap();
        let BudgetState::Deferred { before_open, .. } = state else {
            panic!("expected a deferred ordinary review connection");
        };
        *before_open = Some(Box::new(hook));
    }
    /// Replacing the pending review automatically retires its previous consent.
    pub fn review(
        &self,
        operation: &ReadOperation,
        attempt: AttemptKind,
    ) -> Result<ReadPreview, AccessError> {
        #[cfg(target_os = "linux")]
        if let Some((root, profile)) = &self.review_origin {
            root.verify(profile)?;
        }
        #[cfg(target_os = "linux")]
        if self.protected_review {
            // Ordinary deferred opening runs under the budget lock. Its preview
            // only needs the original root check above. Protected access never
            // transitions to or from the ordinary budget states.
            let state = self
                .budget
                .lock()
                .map_err(|_| AccessError::LocalStateUnavailable)?;
            let BudgetState::Protected(budget) = &*state else {
                return Err(AccessError::LocalStateUnavailable);
            };
            budget.verify()?;
        }
        #[cfg(windows)]
        let _origin_guard = self
            .review_origin
            .as_ref()
            .map(|(root, profile)| root.guard(profile))
            .transpose()?;
        let mut current = self
            .current
            .lock()
            .map_err(|_| AccessError::LocalStateUnavailable)?;
        let id = Uuid::new_v4();
        *current = Some(Pending {
            id,
            operation: operation.clone(),
            attempt,
        });
        Ok(ReadPreview {
            consent_id: id,
            brief_id: operation.brief,
            provider: crate::INDEX_NAME,
            operation: operation.kind(),
            attempt,
            url: operation.url.clone(),
        })
    }
    /// A late dismissal cannot clear another currently displayed review.
    pub fn dismiss(&self, consent_id: Uuid) -> Result<bool, AccessError> {
        let mut current = self
            .current
            .lock()
            .map_err(|_| AccessError::LocalStateUnavailable)?;
        if current.as_ref().is_some_and(|p| p.id == consent_id) {
            *current = None;
            return Ok(true);
        }
        Ok(false)
    }

    /// Call only from the user's deliberate confirmation of the displayed preview.
    pub async fn confirm(&self, consent_id: Uuid) -> Result<ReadReceipt, AccessError> {
        let client = self.client.clone();
        self.confirm_with(
            consent_id,
            move |url| async move { transport::get(&client, url).await },
            OffsetDateTime::now_utc,
        )
        .await
    }

    /// Application integration tests provide response bytes while retaining the
    /// exact authorization, admission, decoder and settlement path. Enabling
    /// this feature adds no endpoint or network transport override.
    #[cfg(feature = "fixture-responses")]
    pub async fn confirm_fixture(
        &self,
        consent_id: Uuid,
        status: u16,
        content_type: Option<&str>,
        retry_after: Option<&str>,
        mut body: Vec<u8>,
    ) -> Result<ReadReceipt, AccessError> {
        let error_diagnostic = if status == 400 {
            let json = content_type
                .and_then(|v| v.split(';').next())
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
            let value = if !json {
                crate::ErrorDiagnostic::unavailable(crate::ErrorBodyState::NotJson)
            } else if body.len() > 4096 {
                crate::ErrorDiagnostic::unavailable(crate::ErrorBodyState::TooLarge)
            } else {
                crate::error_diagnostic::parse(&body)
            };
            body.fill(0);
            body.clear();
            Some(value)
        } else {
            None
        };
        let reply = Reply {
            status,
            content_type: content_type.map(str::to_owned),
            retry_after: retry_after.map(str::to_owned),
            request_id: None,
            received_at: OffsetDateTime::now_utc(),
            body,
            error_diagnostic,
        };
        self.confirm_with(
            consent_id,
            move |_| async move { Ok(reply) },
            OffsetDateTime::now_utc,
        )
        .await
    }

    async fn confirm_with<F, Fut, C>(
        &self,
        consent_id: Uuid,
        read: F,
        clock: C,
    ) -> Result<ReadReceipt, AccessError>
    where
        F: FnOnce(Url) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Reply, ReadFailure>> + Send,
        C: Fn() -> OffsetDateTime + Send + 'static,
    {
        let pending = {
            let mut current = self
                .current
                .lock()
                .map_err(|_| AccessError::LocalStateUnavailable)?;
            if current.as_ref().is_none_or(|p| p.id != consent_id) {
                return Err(AccessError::NoCurrentReview);
            }
            current.take().ok_or(AccessError::NoCurrentReview)?
        };
        let request = pending.operation;
        let key: [u8; 32] = Sha256::digest(request.url.as_str().as_bytes()).into();
        self.budget
            .lock()
            .map_err(|_| AccessError::LocalStateUnavailable)?
            .reserve(
                consent_id,
                request.brief,
                &key,
                pending.attempt,
                millis(clock()),
            )?;
        let budget = Arc::clone(&self.budget);
        // Once admitted, settlement is owned by this task even if the UI drops
        // its waiter. Across abrupt process exit the persisted in-flight row
        // prevents a duplicate request or bypass of an unobserved provider hold.
        tokio::spawn(async move {
            budget
                .lock()
                .map_err(|_| AccessError::LocalStateUnavailable)?
                .verify_before_transport(consent_id, request.brief, &key)?;
            let (request_id, error_diagnostic, outcome) = match read(request.url.clone()).await {
                Ok(reply) => (
                    reply.request_id.clone(),
                    reply.error_diagnostic,
                    request.decode(&reply),
                ),
                Err(failure) => (None, None, Err(failure)),
            };
            let settlement = match &outcome {
                Ok(_) => Settlement::Finished,
                Err(e) => e.settlement(),
            };
            budget
                .lock()
                .map_err(|_| AccessError::LocalStateUnavailable)?
                .settle(consent_id, settlement, millis(clock()))?;
            Ok(ReadReceipt {
                consent_id,
                brief_id: request.brief,
                provider_request_id: request_id,
                error_diagnostic,
                outcome,
            })
        })
        .await
        .map_err(|_| AccessError::UnsettledAttempt)?
    }
}

#[cfg(test)]
#[path = "collection_request_tests.rs"]
mod collection_request_tests;

#[cfg(all(test, target_os = "linux"))]
#[path = "first_use_tests.rs"]
mod first_use_tests;
