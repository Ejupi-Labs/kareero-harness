//! Native-only company lookup, review and consent under the original saved goal.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::{
    anchor::{OriginalContinuity, with_original_company_writer},
    company_consent::{ConfirmedFollow, FollowInput, OwnerBinding, ReviewedObservation},
    company_lifecycle::ShelfAttestation,
    company_shelf::{PendingCompanyRead, PendingFollowCheck, PendingFollowRetry, follow},
};
use provider_connections::company_source::{self, CompanyObservation, ReadError};
use serde::Serialize;
use std::{
    future::{Future, poll_fn},
    path::Path,
    task::Poll,
    time::{Duration, Instant},
};

#[cfg(test)]
pub(super) mod tests;

#[cfg(test)]
thread_local! {
    /// Ends the review's five minutes after the claim and before the writer.
    static LAPSE_AFTER_CLAIM: Cell<bool> = const { Cell::new(false) };
}

const REVIEW_LIFETIME: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub(crate) struct CompanyVisit {
    state: VisitState,
    pub(super) records: super::company_records::CompanyRecords,
    pub(super) employer_decisions: super::employer_decisions::DecisionViews,
}

#[derive(Default)]
enum VisitState {
    #[default]
    Empty,
    LookingUp(ReviewTicket),
    Reviewed(Box<Review>),
    Submitted(Box<SubmissionRecord>),
}

#[derive(Clone, Copy)]
struct ReviewTicket {
    token: Uuid,
    expires: Instant,
}

impl ReviewTicket {
    fn accepts(self, token: Uuid, now: Instant) -> bool {
        self.token == token && now < self.expires
    }
}

struct Review {
    ticket: ReviewTicket,
    request: Uuid,
    owner: OwnerBinding,
    goal: Uuid,
    observation: ReviewedObservation,
    continuity: Continuity,
    physical: Continuity,
    attestation: ShelfAttestation,
}

struct ReviewedOwner {
    owner: OwnerBinding,
    goal: Uuid,
    continuity: Continuity,
    physical: Continuity,
    attestation: ShelfAttestation,
}

#[derive(Clone, Copy)]
struct FollowVisit<'a> {
    caller: &'a Caller,
    child: Uuid,
    token: Uuid,
}

struct FollowSubmission<'a> {
    reason: &'a str,
    retry: Option<Uuid>,
}

struct WriterClaim {
    attempt: Uuid,
    expected: Option<ShelfAttestation>,
    visited: Cell<bool>,
    refused_before_effect: Cell<bool>,
}

struct SubmissionRecord {
    token: Uuid,
    ticket: ReviewTicket,
    follow: Arc<ConfirmedFollow>,
    review_continuity: Continuity,
    reviewed_shelf: ShelfAttestation,
    attempt: Uuid,
    disposition: AttemptDisposition,
    check: Option<Uuid>,
    choice: Option<RetryChoice>,
    goal: Option<OriginalContinuity>,
    settled: Option<follow::FollowReceipt>,
}

fn allows_retry_lifecycle(reviewed: &ShelfAttestation, current: &ShelfAttestation) -> bool {
    match (reviewed, current) {
        (ShelfAttestation::Unavailable, _) | (_, ShelfAttestation::Unavailable) => false,
        (ShelfAttestation::Unextended, _) => true,
        (
            ShelfAttestation::NeverUsed {
                namespace,
                migration_operation,
                migration_intent,
                ..
            },
            ShelfAttestation::Ready(ready),
        ) => {
            let first = ready.first_provisioning();
            (*namespace, *migration_operation, *migration_intent)
                == (
                    first.namespace,
                    first.migration_operation,
                    first.migration_intent,
                )
        }
        _ => reviewed == current,
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum AttemptDisposition {
    Running,
    Stopped,
    Uncertain,
}

struct RetryChoice {
    handle: Uuid,
    attestation: ShelfAttestation,
}

pub(super) enum FollowCheck {
    Receipt(follow::FollowReceipt),
    NotSaved(Option<Uuid>),
}

enum Submission {
    New(Arc<ConfirmedFollow>),
    Existing(Arc<ConfirmedFollow>),
}

impl CompanyVisit {
    pub(super) fn recognizes(&self, token: Uuid, receipt: follow::FollowReceipt) -> bool {
        matches!(&self.state,VisitState::Submitted(record) if record.token==token && record.settled==Some(receipt) && record.goal.as_ref().is_some_and(OriginalContinuity::current))
    }

    fn begin(&mut self, now: Instant) -> Result<Uuid, Unavailable> {
        if matches!(&self.state, VisitState::Submitted(record) if record.settled.is_none()) {
            return Err(Unavailable);
        }
        let token = Uuid::new_v4();
        self.state = VisitState::LookingUp(ReviewTicket {
            token,
            expires: now + REVIEW_LIFETIME,
        });
        Ok(token)
    }

    fn looking_up(&self, token: Uuid, now: Instant) -> bool {
        matches!(&self.state, VisitState::LookingUp(ticket) if ticket.accepts(token, now))
    }

    #[cfg(test)]
    fn publish(
        &mut self,
        token: Uuid,
        now: Instant,
        owner: OwnerBinding,
        goal: Uuid,
        observation: ReviewedObservation,
    ) -> Result<(), Unavailable> {
        self.publish_held(
            token,
            now,
            observation,
            ReviewedOwner {
                owner,
                goal,
                continuity: None,
                physical: None,
                attestation: ShelfAttestation::Unextended,
            },
        )
    }

    fn publish_held(
        &mut self,
        token: Uuid,
        now: Instant,
        observation: ReviewedObservation,
        reviewed: ReviewedOwner,
    ) -> Result<(), Unavailable> {
        let ReviewedOwner {
            owner,
            goal,
            continuity,
            physical,
            attestation,
        } = reviewed;
        let VisitState::LookingUp(ticket) = &self.state else {
            return Err(Unavailable);
        };
        if !ticket.accepts(token, now)
            || goal.is_nil()
            || !remained_current(&continuity)
            || !remained_current(&physical)
        {
            return Err(Unavailable);
        }
        self.state = VisitState::Reviewed(Box::new(Review {
            ticket: *ticket,
            request: Uuid::new_v4(),
            owner,
            goal,
            observation,
            continuity,
            physical,
            attestation,
        }));
        Ok(())
    }

    /// The review is past its deadline and no attempt for it can have
    /// written: it was never claimed, or every claim stopped before any effect.
    fn lapsed_without_writing(&self, token: Uuid, now: Instant) -> bool {
        let ticket = match &self.state {
            VisitState::Reviewed(review) => review.ticket,
            VisitState::Submitted(record) if record.disposition == AttemptDisposition::Stopped => {
                record.ticket
            }
            _ => return false,
        };
        ticket.token == token && now >= ticket.expires
    }

    fn retire_review(&mut self, token: Uuid) -> Result<(), Unavailable> {
        let current = match &self.state {
            VisitState::LookingUp(ticket) => ticket.token,
            VisitState::Reviewed(review) => review.ticket.token,
            VisitState::Submitted(record) if record.settled.is_none() => record.token,
            _ => return Err(Unavailable),
        };
        if current != token {
            return Err(Unavailable);
        }
        self.state = VisitState::Empty;
        Ok(())
    }

    fn consume(
        &mut self,
        token: Uuid,
        now: Instant,
        owner: &OwnerBinding,
        goal: Uuid,
        reason: &str,
    ) -> Result<Submission, Unavailable> {
        match &self.state {
            VisitState::Submitted(record) => {
                if record.token != token
                    || record.follow.owner() != owner
                    || record.follow.goal() != goal
                    || record.follow.reason() != reason
                {
                    return Err(Unavailable);
                }
                Ok(Submission::Existing(self.submitted(token)?))
            }
            VisitState::Reviewed(review) => {
                if !review.ticket.accepts(token, now)
                    || &review.owner != owner
                    || review.goal != goal
                    || !remained_current(&review.continuity)
                    || !remained_current(&review.physical)
                {
                    return Err(Unavailable);
                }
                let follow = Arc::new(
                    FollowInput {
                        owner: review.owner.clone(),
                        goal,
                        request: review.request,
                        reason: reason.into(),
                        observation: review.observation.clone(),
                    }
                    .freeze()
                    .map_err(|_| Unavailable)?,
                );
                self.state = VisitState::Submitted(Box::new(SubmissionRecord {
                    token,
                    ticket: review.ticket,
                    follow: Arc::clone(&follow),
                    review_continuity: review.physical.clone(),
                    reviewed_shelf: review.attestation.clone(),
                    attempt: Uuid::new_v4(),
                    disposition: AttemptDisposition::Running,
                    check: None,
                    choice: None,
                    goal: None,
                    settled: None,
                }));
                Ok(Submission::New(follow))
            }
            _ => Err(Unavailable),
        }
    }

    fn record(&self, token: Uuid) -> Result<&SubmissionRecord, Unavailable> {
        self.submitted(token)?;
        match &self.state {
            VisitState::Submitted(record) => Ok(record),
            _ => Err(Unavailable),
        }
    }

    fn record_mut(&mut self, token: Uuid) -> Result<&mut SubmissionRecord, Unavailable> {
        self.submitted(token)?;
        match &mut self.state {
            VisitState::Submitted(record) => Ok(record),
            _ => Err(Unavailable),
        }
    }

    fn submitted(&self, token: Uuid) -> Result<Arc<ConfirmedFollow>, Unavailable> {
        match &self.state {
            VisitState::Submitted(record)
                if record.token == token
                    && record.goal.as_ref().is_none_or(OriginalContinuity::current) =>
            {
                Ok(Arc::clone(&record.follow))
            }
            _ => Err(Unavailable),
        }
    }

    fn remember_goal(
        &mut self,
        token: Uuid,
        original: OriginalContinuity,
    ) -> Result<(), Unavailable> {
        let VisitState::Submitted(record) = &mut self.state else {
            return Err(Unavailable);
        };
        if record.token != token || record.goal.is_some() || !original.current() {
            return Err(Unavailable);
        }
        record.goal = Some(original);
        Ok(())
    }

    fn settle(
        &mut self,
        token: Uuid,
        follow: &Arc<ConfirmedFollow>,
        receipt: follow::FollowReceipt,
    ) -> Result<(), Unavailable> {
        if !Arc::ptr_eq(&self.submitted(token)?, follow) {
            return Err(Unavailable);
        }
        let VisitState::Submitted(record) = &mut self.state else {
            return Err(Unavailable);
        };
        if receipt.goal != follow.goal()
            || receipt.request != follow.request()
            || record.settled.is_some_and(|prior| prior != receipt)
        {
            return Err(Unavailable);
        }
        record.settled = Some(receipt);
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompanyReviewPreview {
    pub(crate) review: Uuid,
    pub(crate) goal: String,
    pub(crate) first_use: bool,
    pub(crate) source: CompanySourcePreview,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompanySourcePreview {
    pub(crate) name: String,
    pub(crate) official_domain: String,
    pub(crate) qualifier: Option<String>,
    pub(crate) publisher: String,
    pub(crate) source_url: String,
    pub(crate) final_url: String,
    pub(crate) observed_at: i64,
    pub(crate) publisher_date: Option<String>,
    pub(crate) excerpt: String,
    pub(crate) channel: Option<CompanyChannelPreview>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompanyChannelPreview {
    pub(crate) destination: String,
    pub(crate) scope: String,
    pub(crate) instructions: String,
    pub(crate) excerpt: String,
}

impl From<CompanyObservation> for CompanySourcePreview {
    fn from(value: CompanyObservation) -> Self {
        Self {
            name: value.source_proof.name,
            official_domain: value.source_proof.official_domain,
            qualifier: value.source_proof.qualifier,
            publisher: value.publisher,
            source_url: value.source_url,
            final_url: value.final_url,
            observed_at: value.observed_at,
            publisher_date: value.publisher_date,
            excerpt: value.excerpt,
            channel: value.channel.map(|channel| CompanyChannelPreview {
                destination: channel.destination,
                scope: channel.scope,
                instructions: channel.instructions,
                excerpt: channel.excerpt,
            }),
        }
    }
}

pub(super) type OfficialSourceRead = (CompanyObservation, Option<company_source::CompanyJob>);

/// The selected URL is read once, inside the existing cancellable authority check.
pub(super) async fn read_selected_page(url: &str) -> Result<OfficialSourceRead, ReadError> {
    if cfg!(feature = "verified-employer-openings") {
        company_source::read_with_opening(url).await
    } else {
        company_source::read(url).await.map(|page| (page, None))
    }
}

fn review_selected_page(
    (page, job): OfficialSourceRead,
) -> Result<(ReviewedObservation, CompanySourcePreview), Unavailable> {
    let reviewed = match job {
        None => ReviewedObservation::from_source(page.clone()),
        Some(job) => ReviewedObservation::from_source_with_opening(page.clone(), Some(job)),
    }
    .map_err(|_| Unavailable)?;
    Ok((reviewed, page.into()))
}

struct PendingLookup {
    caller: Caller,
    child: Uuid,
    goal: Uuid,
    token: Uuid,
    url: String,
    owner: OwnerBinding,
    continuity: Continuity,
    shelf: PendingCompanyRead,
}

impl Entries {
    fn company_follow_issuer<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        caller: &Caller,
        child: Uuid,
        purpose: ApplicantPurpose,
    ) -> Result<Arc<dyn ApplicantAuthority>, Unavailable> {
        if let Some(issuer) = applicant_issuer(window, purpose) {
            return Ok(issuer);
        }
        self.retire_company_child(caller, child)?;
        Err(Unavailable)
    }

    fn with_company_review_owner<T>(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        purpose: ApplicantPurpose,
        visit: impl FnOnce(
            &Entry,
            &CompanyWritingRoot<'_>,
            &OwnerBinding,
            &dyn Fn() -> Result<(), Unavailable>,
            Continuity,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        if !matches!(
            purpose,
            ApplicantPurpose::CompanyReview | ApplicantPurpose::CompanyFollowCheck
        ) || !Self::is_direct_company_child(&self.get(caller, child)?)
        {
            return Err(Unavailable);
        }
        self.with_applicant_route_checks(
            caller,
            child,
            issuer,
            purpose,
            |entry, applicant, _, held, check, held_check, continuity| {
                if !Self::is_direct_company_child(entry) || continuity.is_none() {
                    return Err(Unavailable);
                }
                check()?;
                let root = held.company_writing_root().ok_or(Unavailable)?;
                let owner = held.company_review_owner().ok_or(Unavailable)?;
                if owner.applicant != applicant.applicant_id
                    || owner.enrollment != applicant.enrollment_generation
                    || owner.selection != applicant.selection_generation
                {
                    return Err(Unavailable);
                }
                root.check()?;
                let value = visit(entry, root, owner, held_check.full, continuity)?;
                root.check()?;
                check()?;
                Ok((value, None))
            },
        )
    }

    fn begin_company_lookup_for(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        url: String,
    ) -> Result<PendingLookup, Unavailable> {
        if url.is_empty() || url.len() > 2048 {
            return Err(Unavailable);
        }
        self.with_company_review_owner(
            caller,
            child,
            issuer,
            ApplicantPurpose::CompanyReview,
            |entry, root, owner, held, continuity| {
                let shelf = PendingCompanyRead::read(root, entry.goal.id, held);
                if !shelf.review_eligible() {
                    return Err(Unavailable);
                }
                let token = entry
                    .company_visit
                    .lock()
                    .map_err(|_| Unavailable)?
                    .begin(Instant::now())?;
                Ok(PendingLookup {
                    caller: caller.clone(),
                    child,
                    goal: entry.goal.id,
                    token,
                    url,
                    owner: owner.clone(),
                    continuity,
                    shelf,
                })
            },
        )
    }

    async fn observe_company_source(
        &self,
        pending: &PendingLookup,
        transport: impl Future<Output = Result<OfficialSourceRead, ReadError>>,
    ) -> Result<OfficialSourceRead, Unavailable> {
        let mut transport = std::pin::pin!(transport);
        poll_fn(|context| {
            let result = self.with_locked_entry(&pending.caller, pending.child, |entry| {
                if !Self::is_direct_company_child(entry)
                    || entry.applicant.is_none()
                    || entry.goal.id != pending.goal
                    || !remained_current(&pending.continuity)
                    || !entry
                        .company_visit
                        .lock()
                        .map_err(|_| Unavailable)?
                        .looking_up(pending.token, Instant::now())
                {
                    return Err(Unavailable);
                }
                // Retain navigation only for this poll. Neither a native
                // account fence nor navigation survives a transport wait.
                Ok(transport.as_mut().poll(context))
            });
            match result {
                Ok(Poll::Pending) => Poll::Pending,
                Ok(Poll::Ready(result)) => Poll::Ready(result.map_err(|_| Unavailable)),
                Err(error) => Poll::Ready(Err(error)),
            }
        })
        .await
    }

    fn finish_company_lookup_for(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        pending: PendingLookup,
        page: OfficialSourceRead,
    ) -> Result<CompanyReviewPreview, Unavailable> {
        if pending.caller != *caller
            || pending.child != child
            || page.0.source_url != pending.url
            || !remained_current(&pending.continuity)
        {
            return Err(Unavailable);
        }
        let (observation, source) = review_selected_page(page)?;
        let PendingLookup {
            token,
            goal,
            owner,
            continuity,
            shelf,
            ..
        } = pending;
        let (goal_title, released, final_continuity, physical, attestation) = self
            .with_company_review_owner(
                caller,
                child,
                issuer,
                ApplicantPurpose::CompanyReview,
                |entry, root, actual, held, current| {
                    if entry.goal.id != goal
                        || actual != &owner
                        || !remained_current(&continuity)
                        || !entry
                            .company_visit
                            .lock()
                            .map_err(|_| Unavailable)?
                            .looking_up(token, Instant::now())
                    {
                        return Err(Unavailable);
                    }
                    Ok((
                        entry.opened.title.clone(),
                        shelf.release(root, goal, held),
                        current,
                        Some(Arc::clone(&root.review_continuity)),
                        root.attestation.clone(),
                    ))
                },
            )?;
        let first_use = released.finish_review()?;
        self.with_locked_entry(caller, child, |entry| {
            if !Self::is_direct_company_child(entry)
                || entry.applicant.is_none()
                || entry.goal.id != goal
                || !remained_current(&continuity)
                || !remained_current(&final_continuity)
            {
                return Err(Unavailable);
            }
            entry
                .company_visit
                .lock()
                .map_err(|_| Unavailable)?
                .publish_held(
                    token,
                    Instant::now(),
                    observation,
                    ReviewedOwner {
                        owner,
                        goal,
                        continuity: final_continuity,
                        physical,
                        attestation,
                    },
                )?;
            Ok(CompanyReviewPreview {
                review: token,
                goal: goal_title,
                first_use,
                source,
            })
        })
    }

    pub(crate) async fn review_company_source<R: tauri::Runtime>(
        self: &Arc<Self>,
        window: &WebviewWindow<R>,
        child: Uuid,
        url: String,
    ) -> Result<CompanyReviewPreview, Unavailable> {
        let caller = Caller::from_window(window)?;
        let issuer =
            self.company_follow_issuer(window, &caller, child, ApplicantPurpose::CompanyReview)?;
        let entries = Arc::clone(self);
        let worker_caller = caller.clone();
        let turn = self.company_turn().await?;
        let pending = tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            entries.begin_company_lookup_for(&worker_caller, child, issuer.as_ref(), url)
        })
        .await
        .map_err(|_| Unavailable)??;
        let token = pending.token;
        let value = self
            .observe_company_source(&pending, read_selected_page(&pending.url))
            .await;
        let publish = {
            let entries = Arc::clone(self);
            let window = (*window).clone();
            let worker_caller = caller.clone();
            move |page| {
                if Caller::from_window(&window)? != worker_caller {
                    return Err(Unavailable);
                }
                let issuer = entries.company_follow_issuer(
                    &window,
                    &worker_caller,
                    child,
                    ApplicantPurpose::CompanyReview,
                )?;
                entries.finish_company_lookup_for(
                    &worker_caller,
                    child,
                    issuer.as_ref(),
                    pending,
                    page,
                )
            }
        };
        self.end_company_lookup(&caller, child, token, value, publish)
            .await
    }

    /// End a lookup after the website answered. The request held no turn, so
    /// the review is published only under a new one. A lookup which ends
    /// without a review is withdrawn.
    async fn end_company_lookup(
        &self,
        caller: &Caller,
        child: Uuid,
        token: Uuid,
        value: Result<OfficialSourceRead, Unavailable>,
        publish: impl FnOnce(OfficialSourceRead) -> Result<CompanyReviewPreview, Unavailable>
        + Send
        + 'static,
    ) -> Result<CompanyReviewPreview, Unavailable> {
        let result = match value {
            Ok(page) => match self.company_turn().await {
                Ok(turn) => tauri::async_runtime::spawn_blocking(move || {
                    let _turn = turn;
                    publish(page)
                })
                .await
                .map_err(|_| Unavailable)
                .and_then(|result| result),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        };
        if result.is_err() {
            let _ = self.retire_company_review(caller, child, token);
        }
        result
    }

    pub(crate) fn retire_company_review(
        &self,
        caller: &Caller,
        child: Uuid,
        token: Uuid,
    ) -> Result<(), Unavailable> {
        self.with_locked_entry(caller, child, |entry| {
            if !Self::is_direct_company_child(entry) {
                return Err(Unavailable);
            }
            entry
                .company_visit
                .lock()
                .map_err(|_| Unavailable)?
                .retire_review(token)
        })
    }

    #[cfg(test)]
    fn submit_company_follow_for(
        &self,
        config: &Path,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        token: Uuid,
        reason: String,
    ) -> Result<follow::FollowReceipt, Unavailable> {
        self.submit_company_follow_attempt(
            config,
            FollowVisit {
                caller,
                child,
                token,
            },
            issuer,
            FollowSubmission {
                reason: &reason,
                retry: None,
            },
        )
    }

    fn submit_company_follow_attempt(
        &self,
        config: &Path,
        visit: FollowVisit<'_>,
        issuer: &dyn ApplicantAuthority,
        input: FollowSubmission<'_>,
    ) -> Result<follow::FollowReceipt, Unavailable> {
        let candidate = self.execute_company_follow_attempt(config, visit, issuer, input)?;
        self.check_company_follow_for_expected(
            visit.caller,
            visit.child,
            issuer,
            visit.token,
            candidate.as_ref(),
        )
    }

    fn execute_company_follow_attempt(
        &self,
        config: &Path,
        visit: FollowVisit<'_>,
        issuer: &dyn ApplicantAuthority,
        input: FollowSubmission<'_>,
    ) -> Result<Option<follow::FollowReceipt>, Unavailable> {
        let FollowVisit {
            caller,
            child,
            token,
        } = visit;
        let FollowSubmission { reason, retry } = input;
        let claim = self.with_locked_entry(caller, child, |entry| {
            let selected = entry.applicant.ok_or(Unavailable)?;
            if !Self::is_direct_company_child(entry) {
                return Err(Unavailable);
            }
            let mut visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
            let now = Instant::now();
            let expected = if let Some(retry) = retry {
                let record = visit.record_mut(token)?;
                if record.disposition != AttemptDisposition::Stopped
                    || !record.ticket.accepts(token, now)
                    || !remained_current(&record.review_continuity)
                    || record.follow.reason() != reason
                    || record
                        .choice
                        .as_ref()
                        .is_none_or(|choice| choice.handle != retry)
                {
                    return Err(Unavailable);
                }
                let choice = record.choice.take().ok_or(Unavailable)?;
                record.check = None;
                record.attempt = Uuid::new_v4();
                record.disposition = AttemptDisposition::Running;
                Some(choice.attestation)
            } else {
                let owner = match &visit.state {
                    VisitState::Reviewed(review) => review.owner.clone(),
                    VisitState::Submitted(record) => record.follow.owner().clone(),
                    _ => return Err(Unavailable),
                };
                if owner.applicant != selected.applicant_id
                    || owner.enrollment != selected.enrollment_generation
                    || owner.selection != selected.selection_generation
                {
                    return Err(Unavailable);
                }
                let original = match &visit.state {
                    VisitState::Reviewed(_) => Some(entry.goal.observe_continuity()?),
                    _ => None,
                };
                match visit.consume(token, now, &owner, entry.goal.id, reason)? {
                    Submission::New(follow) => {
                        debug_assert_eq!(follow.reason(), reason);
                        visit.remember_goal(token, original.ok_or(Unavailable)?)?;
                    }
                    Submission::Existing(earlier) => {
                        debug_assert_eq!(earlier.reason(), reason);
                        return Ok(None);
                    }
                }
                None
            };
            let record = visit.record(token)?;
            Ok(Some((record.attempt, expected)))
        })?;
        let Some((attempt, expected)) = claim else {
            return Ok(None);
        };
        #[cfg(test)]
        if LAPSE_AFTER_CLAIM.take() {
            self.with_locked_entry(caller, child, |entry| {
                let mut visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
                visit.record_mut(token)?.ticket.expires = Instant::now();
                Ok(())
            })?;
        }
        let claim = WriterClaim {
            attempt,
            expected,
            visited: Cell::new(false),
            refused_before_effect: Cell::new(false),
        };
        let candidate = self.commit_company_follow_for(config, visit, &claim);
        self.with_locked_entry(caller, child, |entry| {
            let mut visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
            let record = visit.record_mut(token)?;
            if record.attempt != attempt || record.disposition != AttemptDisposition::Running {
                return Err(Unavailable);
            }
            record.disposition = if candidate.is_err()
                && (!claim.visited.get() || claim.refused_before_effect.get())
            {
                AttemptDisposition::Stopped
            } else {
                AttemptDisposition::Uncertain
            };
            Ok(())
        })?;
        if candidate.is_err() {
            let _ = self.with_company_review_owner(
                caller,
                child,
                issuer,
                ApplicantPurpose::CompanyFollowCheck,
                |_, _, _, _, _| Ok(()),
            );
        }
        candidate.map(Some)
    }

    fn commit_company_follow_for(
        &self,
        config: &Path,
        visit: FollowVisit<'_>,
        claim: &WriterClaim,
    ) -> Result<follow::FollowReceipt, Unavailable> {
        let FollowVisit {
            caller,
            child,
            token,
        } = visit;
        with_original_company_writer(config, &caller.profile, |writer| {
            claim.visited.set(true);
            self.with_locked_entry(caller, child, |entry| {
                let selected = writer.selection();
                if !Self::is_direct_company_child(entry) || entry.applicant != Some(selected) {
                    return Err(Unavailable);
                }
                entry
                    .goal
                    .matches_profile(writer.original_profile().map_err(|_| Unavailable)?)?;
                let goal = entry.goal.id;
                let (follow, original) = {
                    let visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
                    let record = visit.record(token)?;
                    if record.attempt != claim.attempt
                        || record.disposition != AttemptDisposition::Running
                    {
                        return Err(Unavailable);
                    }
                    // The five minutes can end between the claim and here. The
                    // company store has not been called for this attempt.
                    if !record.ticket.accepts(token, Instant::now()) {
                        claim.refused_before_effect.set(true);
                        return Err(Unavailable);
                    }
                    if !remained_current(&record.review_continuity)
                        || record.follow.owner() != writer.owner()
                        || record.follow.goal() != goal
                    {
                        return Err(Unavailable);
                    }
                    (
                        Arc::clone(&record.follow),
                        record.goal.clone().ok_or(Unavailable)?,
                    )
                };
                entry.goal.read_with_held_witness(
                    || original.current(),
                    |read, check, held| {
                        if read != entry.opened {
                            return Err(Unavailable);
                        }
                        check()?;
                        let current = |owner: &ApplicantSelection, selected_goal| {
                            *owner == selected
                                && selected_goal == goal
                                && original.current()
                                && held().is_ok()
                        };
                        let confirm = |rows: &private_sqlite::PreparedRows<'_>,
                                       ready: &crate::applicant_enrollment_bootstrap::linux::company_lifecycle::ReadyShelf,
                                       first| {
                            if first {
                                follow::confirm_first(rows, ready, &follow)
                            } else {
                                follow::confirm(rows, ready, &follow)
                            }
                        };
                        let receipt = match claim.expected.as_ref() {
                            Some(expected) => writer.retry_company_follow(
                                &follow, expected, &claim.refused_before_effect, &current,
                                |rows, ready, first| follow::save_retry(rows, ready, &follow, first),
                                confirm,
                            ),
                            None => writer.write_company_follow(
                                &follow, &current,
                                |rows, ready, first| follow::save(rows, ready, &follow, first),
                                confirm,
                            ),
                        }.map_err(|_| Unavailable)?;
                        check()?;
                        Ok(receipt)
                    },
                )
            })
            .map_err(|_| crate::applicant_enrollment_bootstrap::linux::Unconfirmed)
        })
        .map_err(|_| Unavailable)
    }

    pub(crate) fn submit_company_follow<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        child: Uuid,
        token: Uuid,
        reason: String,
        retry: Option<Uuid>,
    ) -> Result<follow::FollowReceipt, Unavailable> {
        let caller = Caller::from_window(window)?;
        let config = window.path().app_config_dir().map_err(|_| Unavailable)?;
        let issuer = self.company_follow_issuer(
            window,
            &caller,
            child,
            ApplicantPurpose::CompanyFollowCheck,
        )?;
        let receipt = self.submit_company_follow_attempt(
            &config,
            FollowVisit {
                caller: &caller,
                child,
                token,
            },
            issuer.as_ref(),
            FollowSubmission {
                reason: &reason,
                retry,
            },
        )?;
        if Caller::from_window(window)? != caller {
            return Err(Unavailable);
        }
        Ok(receipt)
    }

    /// Answer a submission. A refusal is "not saved" only when that is
    /// certain, and otherwise stays an error which the caller cannot settle.
    pub(super) fn company_follow_submission(
        &self,
        caller: &Caller,
        child: Uuid,
        token: Uuid,
        submitted: Result<follow::FollowReceipt, Unavailable>,
    ) -> Result<FollowCheck, Unavailable> {
        submitted.map(FollowCheck::Receipt).or_else(|error| {
            self.with_locked_entry(caller, child, |entry| {
                let visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
                visit
                    .lapsed_without_writing(token, Instant::now())
                    .then_some(FollowCheck::NotSaved(None))
                    .ok_or(error)
            })
        })
    }

    fn check_company_follow_for(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        token: Uuid,
    ) -> Result<follow::FollowReceipt, Unavailable> {
        self.check_company_follow_for_expected(caller, child, issuer, token, None)
    }

    fn check_company_follow_for_expected(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        token: Uuid,
        expected: Option<&follow::FollowReceipt>,
    ) -> Result<follow::FollowReceipt, Unavailable> {
        let purpose = ApplicantPurpose::CompanyFollowCheck;
        let (pending, original, continuity) = self.with_company_review_owner(
            caller,
            child,
            issuer,
            purpose,
            |entry, root, owner, held, continuity| {
                let visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
                let record = visit.record(token)?;
                if record.disposition != AttemptDisposition::Uncertain {
                    return Err(Unavailable);
                }
                let saved = Arc::clone(&record.follow);
                drop(visit);
                if saved.owner() != owner || saved.goal() != entry.goal.id {
                    return Err(Unavailable);
                }
                let pending = PendingFollowCheck::read(root, entry.goal.id, held, &saved)?;
                Ok((pending, saved, continuity))
            },
        )?;
        let (released, current) = self.with_company_review_owner(
            caller,
            child,
            issuer,
            purpose,
            |entry, root, owner, held, current| {
                let saved = entry
                    .company_visit
                    .lock()
                    .map_err(|_| Unavailable)?
                    .submitted(token)?;
                if !Arc::ptr_eq(&saved, &original)
                    || saved.owner() != owner
                    || saved.goal() != entry.goal.id
                    || !remained_current(&continuity)
                {
                    return Err(Unavailable);
                }
                Ok((pending.release(root, entry.goal.id, held, &saved)?, current))
            },
        )?;
        let receipt = released.finish()?;
        if expected.is_some_and(|prior| prior != &receipt) {
            return Err(Unavailable);
        }
        self.with_locked_entry(caller, child, |entry| {
            if !Self::is_direct_company_child(entry)
                || entry.applicant.is_none()
                || !remained_current(&continuity)
                || !remained_current(&current)
                || receipt.request != original.request()
                || receipt.goal != original.goal()
            {
                return Err(Unavailable);
            }
            entry
                .company_visit
                .lock()
                .map_err(|_| Unavailable)?
                .settle(token, &original, receipt)?;
            Ok(receipt)
        })
    }

    fn deliberate_company_follow_check(
        &self,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        token: Uuid,
    ) -> Result<FollowCheck, Unavailable> {
        let check = Uuid::new_v4();
        let (attempt, disposition) = self.with_locked_entry(caller, child, |entry| {
            if !Self::is_direct_company_child(entry) || entry.applicant.is_none() {
                return Err(Unavailable);
            }
            let mut visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
            let record = visit.record_mut(token)?;
            record.choice = None;
            record.check = Some(check);
            Ok((record.attempt, record.disposition))
        })?;
        let current_check = |record: &SubmissionRecord| {
            record.attempt == attempt
                && record.check == Some(check)
                && record.disposition == disposition
        };
        match disposition {
            AttemptDisposition::Running => return Err(Unavailable),
            AttemptDisposition::Uncertain => {
                let receipt = self.check_company_follow_for(caller, child, issuer, token)?;
                return self.with_locked_entry(caller, child, |entry| {
                    let visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
                    current_check(visit.record(token)?)
                        .then_some(FollowCheck::Receipt(receipt))
                        .ok_or(Unavailable)
                });
            }
            AttemptDisposition::Stopped => {}
        }

        let purpose = ApplicantPurpose::CompanyFollowCheck;
        let (pending, original, continuity) = self.with_company_review_owner(
            caller,
            child,
            issuer,
            purpose,
            |entry, root, owner, held, continuity| {
                let visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
                let record = visit.record(token)?;
                if !current_check(record)
                    || !remained_current(&record.review_continuity)
                    || !allows_retry_lifecycle(&record.reviewed_shelf, &root.attestation)
                    || record.follow.owner() != owner
                    || record.follow.goal() != entry.goal.id
                {
                    return Err(Unavailable);
                }
                let follow = Arc::clone(&record.follow);
                drop(visit);
                let pending = PendingFollowRetry::read(root, entry.goal.id, held, &follow)?;
                Ok((pending, follow, continuity))
            },
        )?;
        let (released, current, attestation) = self.with_company_review_owner(
            caller,
            child,
            issuer,
            purpose,
            |entry, root, owner, held, current| {
                let visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
                let record = visit.record(token)?;
                if !current_check(record)
                    || !Arc::ptr_eq(&record.follow, &original)
                    || !remained_current(&record.review_continuity)
                    || !remained_current(&continuity)
                    || record.follow.owner() != owner
                    || record.follow.goal() != entry.goal.id
                {
                    return Err(Unavailable);
                }
                drop(visit);
                let released = pending.release(root, entry.goal.id, held, &original)?;
                Ok((released, current, root.attestation.clone()))
            },
        )?;
        self.with_locked_entry(caller, child, |entry| {
            if !Self::is_direct_company_child(entry)
                || entry.applicant.is_none()
                || !remained_current(&continuity)
                || !remained_current(&current)
            {
                return Err(Unavailable);
            }
            let mut visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
            let record = visit.record_mut(token)?;
            if !current_check(record) || !remained_current(&record.review_continuity) {
                return Err(Unavailable);
            }
            let available = released.finish()?;
            record.reviewed_shelf = attestation.clone();
            if !available || !record.ticket.accepts(token, Instant::now()) {
                return Ok(FollowCheck::NotSaved(None));
            }
            let handle = Uuid::new_v4();
            record.choice = Some(RetryChoice {
                handle,
                attestation,
            });
            Ok(FollowCheck::NotSaved(Some(handle)))
        })
    }

    pub(super) fn check_company_follow<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        child: Uuid,
        token: Uuid,
    ) -> Result<FollowCheck, Unavailable> {
        let caller = Caller::from_window(window)?;
        let issuer = self.company_follow_issuer(
            window,
            &caller,
            child,
            ApplicantPurpose::CompanyFollowCheck,
        )?;
        let result =
            self.deliberate_company_follow_check(&caller, child, issuer.as_ref(), token)?;
        if Caller::from_window(window)? != caller {
            return Err(Unavailable);
        }
        Ok(result)
    }
}

#[cfg(test)]
fn same_receipt(a: &follow::FollowReceipt, b: &follow::FollowReceipt) -> bool {
    a.request == b.request
        && a.goal == b.goal
        && a.company == b.company
        && a.association == b.association
        && a.observation == b.observation
        && a.outcome == b.outcome
}
