//! Native-only company lookup, review and consent under the original saved goal.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::{
    anchor::{OriginalContinuity, with_original_company_writer},
    company_consent::{ConfirmedFollow, FollowInput, OwnerBinding, ReviewedObservation},
    company_shelf::{PendingCompanyRead, PendingFollowCheck, follow},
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

const REVIEW_LIFETIME: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub(crate) struct CompanyVisit {
    state: VisitState,
    pub(super) records: super::company_records::CompanyRecords,
}

#[derive(Default)]
enum VisitState {
    #[default]
    Empty,
    LookingUp(ReviewTicket),
    Reviewed(Box<Review>),
    Submitted(SubmissionRecord),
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
}

struct SubmissionRecord {
    token: Uuid,
    follow: Arc<ConfirmedFollow>,
    goal: Option<OriginalContinuity>,
    settled: Option<follow::FollowReceipt>,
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
        self.publish_held(token, now, owner, goal, observation, None)
    }

    fn publish_held(
        &mut self,
        token: Uuid,
        now: Instant,
        owner: OwnerBinding,
        goal: Uuid,
        observation: ReviewedObservation,
        continuity: Continuity,
    ) -> Result<(), Unavailable> {
        let VisitState::LookingUp(ticket) = &self.state else {
            return Err(Unavailable);
        };
        if !ticket.accepts(token, now) || goal.is_nil() || !remained_current(&continuity) {
            return Err(Unavailable);
        }
        self.state = VisitState::Reviewed(Box::new(Review {
            ticket: *ticket,
            request: Uuid::new_v4(),
            owner,
            goal,
            observation,
            continuity,
        }));
        Ok(())
    }

    fn retire_review(&mut self, token: Uuid) -> Result<(), Unavailable> {
        let current = match &self.state {
            VisitState::LookingUp(ticket) => ticket.token,
            VisitState::Reviewed(review) => review.ticket.token,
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
                self.state = VisitState::Submitted(SubmissionRecord {
                    token,
                    follow: Arc::clone(&follow),
                    goal: None,
                    settled: None,
                });
                Ok(Submission::New(follow))
            }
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
                let value = visit(entry, root, owner, held_check, continuity)?;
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
        transport: impl Future<Output = Result<CompanyObservation, ReadError>>,
    ) -> Result<CompanyObservation, Unavailable> {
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
        value: CompanyObservation,
    ) -> Result<CompanyReviewPreview, Unavailable> {
        if pending.caller != *caller
            || pending.child != child
            || value.source_url != pending.url
            || !remained_current(&pending.continuity)
        {
            return Err(Unavailable);
        }
        let observation =
            ReviewedObservation::from_source(value.clone()).map_err(|_| Unavailable)?;
        let PendingLookup {
            token,
            goal,
            owner,
            continuity,
            shelf,
            ..
        } = pending;
        let (goal_title, released, final_continuity) = self.with_company_review_owner(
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
                    owner,
                    goal,
                    observation,
                    final_continuity,
                )?;
            Ok(CompanyReviewPreview {
                review: token,
                goal: goal_title,
                first_use,
                source: value.into(),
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
        let pending = tauri::async_runtime::spawn_blocking(move || {
            entries.begin_company_lookup_for(&worker_caller, child, issuer.as_ref(), url)
        })
        .await
        .map_err(|_| Unavailable)??;
        let token = pending.token;
        let value = self
            .observe_company_source(&pending, company_source::read(&pending.url))
            .await;
        let result = match value {
            Ok(value) => {
                let entries = Arc::clone(self);
                let worker_caller = caller.clone();
                let window = (*window).clone();
                tauri::async_runtime::spawn_blocking(move || {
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
                        value,
                    )
                })
                .await
                .map_err(|_| Unavailable)
                .and_then(|result| result)
            }
            Err(error) => Err(error),
        };
        if result.is_err() {
            let _ = self.retire_company_review(&caller, child, token);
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

    fn submit_company_follow_for(
        &self,
        config: &Path,
        caller: &Caller,
        child: Uuid,
        issuer: &dyn ApplicantAuthority,
        token: Uuid,
        reason: String,
    ) -> Result<follow::FollowReceipt, Unavailable> {
        // A replay of an already accepted original can only reach the read path,
        // even if the first writer returned before confirming the response.
        let prior = self.with_locked_entry(caller, child, |entry| {
            if !Self::is_direct_company_child(entry) || entry.applicant.is_none() {
                return Err(Unavailable);
            }
            let visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
            match &visit.state {
                VisitState::Submitted(_) => {
                    let follow = visit.submitted(token)?;
                    if follow.reason() != reason {
                        return Err(Unavailable);
                    }
                    Ok(Some(follow))
                }
                VisitState::Reviewed(review)
                    if review.ticket.accepts(token, Instant::now())
                        && remained_current(&review.continuity)
                        && !reason.trim().is_empty()
                        && reason.len() <= 4096
                        && !reason.contains('\0') =>
                {
                    Ok(None)
                }
                _ => Err(Unavailable),
            }
        })?;
        if prior.is_some() {
            return self.check_company_follow_for(caller, child, issuer, token);
        }

        let candidate = match self.commit_company_follow_for(config, caller, child, token, &reason)
        {
            Ok(candidate) => candidate,
            Err(error) => {
                // A failed storage operation never repeats. Rejoin only
                // the owner here so an observed owner loss retires this form.
                let _ = self.with_company_review_owner(
                    caller,
                    child,
                    issuer,
                    ApplicantPurpose::CompanyFollowCheck,
                    |_, _, _, _, _| Ok(()),
                );
                return Err(error);
            }
        };
        self.check_company_follow_for_expected(caller, child, issuer, token, candidate.as_ref())
    }

    fn commit_company_follow_for(
        &self,
        config: &Path,
        caller: &Caller,
        child: Uuid,
        token: Uuid,
        reason: &str,
    ) -> Result<Option<follow::FollowReceipt>, Unavailable> {
        with_original_company_writer(config, &caller.profile, |writer| {
            self.with_locked_entry(caller, child, |entry| {
                let selected = writer.selection();
                if !Self::is_direct_company_child(entry) || entry.applicant != Some(selected) {
                    return Err(Unavailable);
                }
                entry
                    .goal
                    .matches_profile(writer.original_profile().map_err(|_| Unavailable)?)?;
                let goal = entry.goal.id;
                let original = entry.goal.observe_continuity()?;
                entry.goal.read_with_held_witness(
                    || original.current(),
                    |read, check, held| {
                        if read != entry.opened {
                            return Err(Unavailable);
                        }
                        check()?;
                        let mut visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
                        let follow = match visit.consume(
                            token,
                            Instant::now(),
                            writer.owner(),
                            goal,
                            reason,
                        )? {
                            Submission::New(follow) => {
                                visit.remember_goal(token, original.clone())?;
                                follow
                            }
                            Submission::Existing(earlier) => {
                                // A competing confirmation can have consumed
                                // the ticket between the two acquisitions.
                                if earlier.goal() != goal
                                    || earlier.owner() != writer.owner()
                                    || earlier.reason() != reason
                                {
                                    return Err(Unavailable);
                                }
                                return Ok(None);
                            }
                        };
                        drop(visit);
                        let current = |owner: &ApplicantSelection, selected_goal| {
                            *owner == selected
                                && selected_goal == goal
                                && original.current()
                                && held().is_ok()
                        };
                        let receipt = writer
                            .write_company_follow(
                                &follow,
                                &current,
                                |rows, ready, first| follow::save(rows, ready, &follow, first),
                                |rows, ready, first| {
                                    if first {
                                        follow::confirm_first(rows, ready, &follow)
                                    } else {
                                        follow::confirm(rows, ready, &follow)
                                    }
                                },
                            )
                            .map_err(|_| Unavailable)?;
                        check()?;
                        Ok(Some(receipt))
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
    ) -> Result<follow::FollowReceipt, Unavailable> {
        let caller = Caller::from_window(window)?;
        let config = window.path().app_config_dir().map_err(|_| Unavailable)?;
        let issuer = self.company_follow_issuer(
            window,
            &caller,
            child,
            ApplicantPurpose::CompanyFollowCheck,
        )?;
        let receipt = self.submit_company_follow_for(
            &config,
            &caller,
            child,
            issuer.as_ref(),
            token,
            reason,
        )?;
        if Caller::from_window(window)? != caller {
            return Err(Unavailable);
        }
        Ok(receipt)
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
                let saved = entry
                    .company_visit
                    .lock()
                    .map_err(|_| Unavailable)?
                    .submitted(token)?;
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

    pub(crate) fn check_company_follow<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        child: Uuid,
        token: Uuid,
    ) -> Result<follow::FollowReceipt, Unavailable> {
        let caller = Caller::from_window(window)?;
        let issuer = self.company_follow_issuer(
            window,
            &caller,
            child,
            ApplicantPurpose::CompanyFollowCheck,
        )?;
        let receipt = self.check_company_follow_for(&caller, child, issuer.as_ref(), token)?;
        if Caller::from_window(window)? != caller {
            return Err(Unavailable);
        }
        Ok(receipt)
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
