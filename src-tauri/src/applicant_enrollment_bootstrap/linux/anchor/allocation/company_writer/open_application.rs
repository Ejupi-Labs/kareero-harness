//! Only an existing company association can own an application draft.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::company_shelf::{
    follow::{VerifiedEmployerEvidence, read_verified_employer},
    open_application::{self as drafts, Append, Check, Request},
};

pub(crate) struct DraftWrite<'a> {
    pub(crate) root: &'a CompanyWritingRoot<'a>,
    pub(crate) expected: &'a SourceEvidence,
    pub(crate) employer: &'a VerifiedEmployerEvidence,
    pub(crate) request: &'a Request,
    pub(crate) saved_at: i64,
}

impl DraftWrite<'_> {
    fn verify(
        &self,
        rows: &PreparedRows<'_>,
        ready: &ReadyShelf,
    ) -> Result<(), PrivateStoreUnavailable> {
        let (source, employer) =
            read_verified_employer(rows, ready, self.employer.goal, self.expected.saved())?;
        if source != *self.expected
            || employer != *self.employer
            || source.current().channel.is_none()
        {
            return Err(PrivateStoreUnavailable);
        }
        Ok(())
    }

    /// The caller holds the saved-goal entry, exact document and the
    /// passive decision ledger. Their guard remains live across pager close.
    /// No registry change, directory provisioning or company creation here.
    pub(crate) fn append(
        self,
        owner: &HeldWritingOwner<'_>,
        held: &dyn VisitCheck,
        reviewed: &dyn VisitCheck,
    ) -> Result<Append, Unconfirmed> {
        let ShelfAttestation::Ready(ready) = &self.root.attestation else {
            return Err(Unconfirmed);
        };
        let goal = self.employer.goal;
        if !matches!(owner.access, WritingAccess::Write)
            || owner.original != self.root.original
            || owner.receipt.applicant_id != ready.applicant
            || owner.receipt.enrollment_generation != ready.enrollment
            || goal.is_nil()
            || !owner.current()
            || !self.root.review_continuity.current()
            || !held.current()
            || !reviewed.current()
        {
            return Err(Unconfirmed);
        }
        let company = || owner.discovery_current() && self.root.review_continuity.current();
        let visit = VisitParts {
            full: || company() && held.current(),
            between_routes: || company() && held.current_between_routes(),
        };
        let saved = self.expected.saved();
        let mut pair = CompanyWritePair::at(owner.directory, &self.root.location, ready, None)?;
        {
            let custody = ReviewedPageCustody::new(owner, &pair, &visit, reviewed);
            let head = read_prepared_pair(pair.prepared(false)?, &custody, |rows| {
                self.verify(rows, ready)?;
                drafts::head(rows, ready, goal, saved, self.expected)
            })
            .map_err(|_| Unconfirmed)?;
            if self.request.expected_head != head {
                return Ok(Append::Stale);
            }
        }
        if !visit.current() || !pair.current() || !reviewed.current() {
            return Err(Unconfirmed);
        }
        pair.open_write_journal()?;
        let custody = ReviewedPageCustody::new(owner, &pair, &visit, reviewed);
        let PreparedPairResult::CommittedCandidate(outcome) =
            write_prepared_pair(pair.prepared(true)?, &custody, |rows| {
                self.verify(rows, ready)?;
                drafts::append(
                    rows,
                    ready,
                    goal,
                    saved,
                    self.expected,
                    self.request,
                    self.saved_at,
                )
            })
        else {
            return Err(Unconfirmed);
        };
        if !visit.current() || !pair.current() {
            return Err(Unconfirmed);
        }
        let Append::Saved(committed) = &outcome else {
            return Ok(outcome);
        };
        if !custody.admitted.get() {
            return Err(Unconfirmed);
        }
        let receipt = read_prepared_pair(pair.prepared(false)?, &custody, |rows| {
            drafts::check(rows, ready, goal, saved, self.expected, self.request)
        })
        .map_err(|_| Unconfirmed)?;
        if !matches!(receipt, Check::Saved(ref original) if original == committed)
            || !visit.current()
            || !owner.current()
            || !pair.current()
        {
            return Err(Unconfirmed);
        }
        Ok(outcome)
    }
}
