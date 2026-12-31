//! Passive Campaign History for exactly one retained decision. This path
//! registers no child route and has no ordinary report or application grant.
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::{
        anchor::ReviewedPageReader, company_shelf::follow::read_retained_publisher,
    },
    campaign_document_packet::original_history::find_earlier_campaign_mail,
};
use selectors::ApplicationHistoryKey;
use std::cell::OnceCell;
use time::format_description::well_known::Rfc3339;

pub(super) fn read(
    selection: &dyn HeldApplicantSelection,
    original: &HeldSavedGoal<'_>,
    entry: store::Entry,
    views: &DecisionViews,
    key: ApplicationHistoryKey,
) -> Result<Value, Unavailable> {
    let mut reply = None;
    selection.with_employer_application_history(&mut |owner, company, _| {
        let live = VisitParts {
            full: || owner.current() && original.current(),
            between_routes: || owner.own_facts_current() && original.current_between_routes(),
        };
        if reply.is_some()
            || !live.current()
            || owner.receipt.applicant_id != original.applicant.applicant_id
            || owner.receipt.enrollment_generation != original.applicant.enrollment_generation
            || owner.receipt.selection_generation != original.applicant.selection_generation
        {
            return Err(Unavailable);
        }
        let session = Session {
            owner,
            entry,
            account: store::selected_account(owner, entry, &live).map_err(|_| Unavailable)?,
            goal: &original.goal.title,
            live: &live,
            state: views,
        };
        reply = Some(session.earlier_application(key, original, company)?);
        live.current().then_some(()).ok_or(Unavailable)
    })?;
    original.check_current()?;
    reply.ok_or(Unavailable)
}

impl Session<'_> {
    fn require_same_decision(
        &self,
        shown: &store::DecisionWithEmployer,
    ) -> Result<(), Unavailable> {
        let row = &shown.decision;
        let CheckOutcome::Recorded {
            receipt, employer, ..
        } = store::check(self.owner, self.entry, self.live, row.original_request())
            .map_err(|_| Unavailable)?
        else {
            return Err(Unavailable);
        };
        let current = &receipt.decision;
        if receipt.outcome != decisions::ReceiptOutcome::Excluded
            || receipt.committed_at != row.excluded_at
            || current.active != row.active
            || current.original_request() != row.original_request()
            || current.closure_request() != row.closure_request()
            || current.coverage != row.coverage
            || current.scope != row.scope
            || current.excluded_at != row.excluded_at
            || current.reinstated_at != row.reinstated_at
            || current.cue != row.cue
            || employer != shown.employer
        {
            return Err(Unavailable);
        }
        Ok(())
    }

    fn earlier_application(
        &self,
        key: ApplicationHistoryKey,
        original: &HeldSavedGoal<'_>,
        root: &CompanyWritingRoot<'_>,
    ) -> Result<Value, Unavailable> {
        let resolve = || {
            self.with_views(|views| views.earlier_application(self.account, key, Instant::now()))
        };
        let shown = resolve()?;
        let same_original =
            || resolve().is_ok_and(|found| Arc::ptr_eq(&shown, &found)) && root.check().is_ok();
        let visit = VisitParts {
            full: || self.live.current() && same_original(),
            between_routes: || self.live.current_between_routes() && same_original(),
        };
        let current = || visit.current().then_some(()).ok_or(Unavailable);
        current()?;
        self.require_same_decision(&shown)?;
        let row = &shown.decision;
        let (company, association, observation) =
            row.original_publisher(self.account).ok_or(Unavailable)?;
        let cutoff = OffsetDateTime::parse(&row.excluded_at, &Rfc3339).map_err(|_| Unavailable)?;
        let publisher = OnceCell::new();
        // Keep the original company files under observation, without nesting
        // a second database read inside the Follow transaction.
        let result = with_verified_employer(
            root,
            &visit,
            &ReviewedPageReader::new(self.owner, &visit),
            |rows, ready| {
                let found = read_retained_publisher(
                    rows,
                    ready,
                    self.entry.goal,
                    company,
                    association,
                    observation,
                )
                .map_err(|_| Unavailable)?;
                if found.goal != self.entry.goal
                    || found.company != company
                    || found.association != association
                    || found.observation != observation
                    || found.name != shown.employer.company_name
                    || found.cue != row.cue
                    || OffsetDateTime::from_unix_timestamp(found.observed_at)
                        .map_err(|_| Unavailable)?
                        != OffsetDateTime::parse(&row.observed_at, &Rfc3339)
                            .map_err(|_| Unavailable)?
                {
                    return Err(Unavailable);
                }
                publisher.set(found).map_err(|_| Unavailable)
            },
            |company_current| {
                let live = || {
                    current()?;
                    company_current.current().then_some(()).ok_or(Unavailable)
                };
                let employer = publisher.get().ok_or(Unavailable)?;
                let (page, board, title) = employer.opening().ok_or(Unavailable)?;
                let accepted = find_earlier_campaign_mail(
                    original,
                    self.entry.goal,
                    cutoff,
                    &live,
                    |posting, opening, check| {
                        check()?;
                        live()?;
                        if posting.binding.goal_id != self.entry.goal {
                            return Err(Unavailable);
                        }
                        let version = &posting.version;
                        if opening.company_url() != page && version.source_url != board {
                            return Ok(false);
                        }
                        if opening.company_url() != page
                            || version.source_url != board
                            || version.title != title
                            || version.organization.as_deref() != Some(employer.name.as_str())
                        {
                            return Err(Unavailable);
                        }
                        Ok(true)
                    },
                )?;
                live()?;
                if accepted.settled_at >= cutoff || accepted.title != title {
                    return Err(Unavailable);
                }
                let accepted_at = accepted
                    .settled_at
                    .to_offset(time::UtcOffset::UTC)
                    .format(&Rfc3339)
                    .map_err(|_| Unavailable)?;
                Ok(json!({
                    "status": "accepted",
                    "history": key,
                    "title": accepted.title,
                    "acceptedAt": accepted_at,
                }))
            },
        )?;
        self.require_same_decision(&shown)?;
        current()?;
        Ok(result)
    }
}
