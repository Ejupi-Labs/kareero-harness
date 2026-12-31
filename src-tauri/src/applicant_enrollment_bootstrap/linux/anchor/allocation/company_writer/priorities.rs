//! Write one reviewed comparison on the original existing company pair.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::company_shelf::priorities::{
    self, Append, Check, Request,
};

pub(crate) struct PriorityWrite<'a> {
    pub(crate) root: &'a CompanyWritingRoot<'a>,
    pub(crate) expected: &'a SourceEvidence,
    pub(crate) request: &'a Request,
}

impl PriorityWrite<'_> {
    /// Hold the original company, applicant, entry and review witness from
    /// passive qualification through the write pager's close and cold readback.
    /// The caller's predicate must not enter another pager.
    pub(crate) fn append(
        self,
        owner: &HeldCompanyPrioritiesOwner<'_>,
        held: &dyn VisitCheck,
    ) -> Result<Append, Unconfirmed> {
        let ShelfAttestation::Ready(ready) = &self.root.attestation else {
            return Err(Unconfirmed);
        };
        let original = owner.0;
        if !matches!(original.access, WritingAccess::Write)
            || original.receipt.applicant_id != ready.applicant
            || original.receipt.enrollment_generation != ready.enrollment
            || !owner.current()
            || !owner.same_root(self.root)
            || !held.current()
        {
            return Err(Unconfirmed);
        }

        let company = || owner.discovery_current() && owner.same_root(self.root);
        let visit = VisitParts {
            full: || company() && held.current(),
            between_routes: || company() && held.current_between_routes(),
        };
        let mut pair = CompanyWritePair::at(original.directory, &self.root.location, ready, None)?;
        {
            let custody = ReviewedPageCustody::new(original, &pair, &visit, &visit);
            let accepted = read_prepared_pair(pair.prepared(false)?, &custody, |rows| {
                priorities::can_commit(rows, ready, self.expected, self.request)
            })
            .map_err(|_| Unconfirmed)?;
            if !owner.current() || !visit.current() || !pair.current() {
                return Err(Unconfirmed);
            }
            if !accepted {
                return Ok(Append::Stale);
            }
        }

        pair.open_write_journal()?;
        let custody = ReviewedPageCustody::new(original, &pair, &visit, &visit);
        let mut stale = false;
        let result = write_prepared_pair(pair.prepared(true)?, &custody, |rows| {
            match priorities::append(rows, ready, self.expected, self.request)? {
                Append::Saved => Ok(Append::Saved),
                Append::Stale => {
                    stale = true;
                    // Never commit a rejected precondition. Treat any
                    // uncertain pager result as an unresolved save.
                    Err(PrivateStoreUnavailable)
                }
            }
        });
        if !visit.current() || !owner.current() || !pair.current() {
            return Err(Unconfirmed);
        }
        match result {
            PreparedPairResult::RolledBack if stale && !custody.admitted.get() => {
                return Ok(Append::Stale);
            }
            PreparedPairResult::CommittedCandidate(Append::Saved) if custody.admitted.get() => {}
            _ => return Err(Unconfirmed),
        }

        let receipt = read_prepared_pair(pair.prepared(false)?, &custody, |rows| {
            priorities::check(rows, ready, self.expected, self.request)
        })
        .map_err(|_| Unconfirmed)?;
        if !matches!(receipt, Check::Saved)
            || !visit.current()
            || !owner.current()
            || !pair.current()
        {
            return Err(Unconfirmed);
        }
        Ok(Append::Saved)
    }
}
