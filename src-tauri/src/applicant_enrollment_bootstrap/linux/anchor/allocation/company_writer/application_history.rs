//! Append only under the original existing OpenApplication writing owner.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::company_shelf::application_history::{
    self, Append, Check, Request, Write,
};

pub(crate) struct ApplicationHistoryWrite<'a> {
    pub(crate) root: &'a CompanyWritingRoot<'a>,
    pub(crate) expected: &'a SourceEvidence,
    pub(crate) goal: Uuid,
    pub(crate) request: &'a Request,
    pub(crate) recorded_at: i64,
    pub(crate) latest_date: &'a str,
}

impl ApplicationHistoryWrite<'_> {
    pub(crate) fn append(
        self,
        owner: &HeldWritingOwner<'_>,
        held: &dyn VisitCheck,
    ) -> Result<Append, Unconfirmed> {
        let ShelfAttestation::Ready(ready) = &self.root.attestation else {
            return Err(Unconfirmed);
        };
        if !matches!(owner.access, WritingAccess::Write)
            || owner.original != self.root.original
            || owner.receipt.applicant_id != ready.applicant
            || owner.receipt.enrollment_generation != ready.enrollment
            || self.goal.is_nil()
            || !owner.current()
            || !self.root.review_continuity.current()
            || !held.current()
        {
            return Err(Unconfirmed);
        }

        let company = || owner.discovery_current() && self.root.review_continuity.current();
        let visit = VisitParts {
            full: || company() && held.current(),
            between_routes: || company() && held.current_between_routes(),
        };
        let mut pair = CompanyWritePair::at(owner.directory, &self.root.location, ready, None)?;
        let write = Write {
            goal: self.goal,
            expected: self.expected,
            request: self.request,
            recorded_at: self.recorded_at,
            latest_date: self.latest_date,
        };
        {
            let custody = ReviewedPageCustody::new(owner, &pair, &visit, &visit);
            let result = read_prepared_pair(pair.prepared(false)?, &custody, |rows| {
                write.preflight(rows, ready)
            })
            .map_err(|_| Unconfirmed)?;
            if !visit.current() || !owner.current() || !pair.current() {
                return Err(Unconfirmed);
            }
            if let Some(result) = result {
                return Ok(result);
            }
        }

        pair.open_write_journal()?;
        let custody = ReviewedPageCustody::new(owner, &pair, &visit, &visit);
        let mut refusal = None;
        let result = write_prepared_pair(pair.prepared(true)?, &custody, |rows| {
            match write.append(rows, ready)? {
                Append::Saved(event) => Ok(event),
                other => {
                    refusal = Some(other);
                    Err(PrivateStoreUnavailable)
                }
            }
        });
        if !visit.current() || !owner.current() || !pair.current() {
            return Err(Unconfirmed);
        }
        let event = match result {
            PreparedPairResult::CommittedCandidate(event) if custody.admitted.get() => event,
            PreparedPairResult::RolledBack if !custody.admitted.get() => {
                return refusal.ok_or(Unconfirmed);
            }
            _ => return Err(Unconfirmed),
        };
        let observed = read_prepared_pair(pair.prepared(false)?, &custody, |rows| {
            application_history::check(rows, ready, self.goal, self.expected, self.request)
        })
        .map_err(|_| Unconfirmed)?;
        if observed != Check::Saved(event.clone())
            || !visit.current()
            || !owner.current()
            || !pair.current()
        {
            return Err(Unconfirmed);
        }
        Ok(Append::Saved(event))
    }
}
