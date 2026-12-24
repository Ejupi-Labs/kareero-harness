//! Shelf, passive recovery and exact reinstatement never need a current company page.
use super::*;
use selectors::{DecisionRowKey, OriginalKey, PagePart, ReinstatementReviewKey, ShelfPageKey};

impl Session<'_> {
    pub(super) fn shelf(&self, after: Option<ShelfPageKey>) -> Result<Value, Unavailable> {
        let owner = self.labels()?;
        self.with_views(|views| {
            let position = views.shelf_position(self.account, after, Instant::now())?;
            let decisions = match position.decisions {
                PagePart::End => store::DecisionShelf {
                    rows: vec![],
                    next: None,
                },
                part => {
                    let before = if let PagePart::Continue(cursor) = part {
                        Some(cursor)
                    } else {
                        None
                    };
                    store::shelf(self.owner, self.entry, self.live, before)
                        .map_err(|_| Unavailable)?
                }
            };
            let originals = match position.originals {
                PagePart::End => store::OriginalPage {
                    originals: vec![],
                    next: None,
                },
                part => {
                    let before = if let PagePart::Continue(index) = part {
                        Some(index)
                    } else {
                        None
                    };
                    store::originals(self.owner, self.entry, self.live, before)
                        .map_err(|_| Unavailable)?
                }
            };
            display(views.publish_shelf(
                self.account,
                owner,
                decisions,
                originals,
                Instant::now(),
            )?)
        })
    }

    pub(super) fn check(&self, key: OriginalKey) -> Result<Value, Unavailable> {
        self.with_views(|views| {
            let bytes = views.original(self.account, key, Instant::now())?;
            let result = store::check(self.owner, self.entry, self.live, bytes)
                .unwrap_or(CheckOutcome::Unconfirmed);
            if views.original(self.account, key, Instant::now())? != bytes {
                return Err(Unavailable);
            }
            display(selectors::project_outcome(result))
        })
    }

    /// Check the exact opening and its remaining coverage again. A new
    /// overlapping scope between review and confirmation changes the choice.
    fn require_open(&self, row: &store::DecisionWithEmployer) -> Result<(), Unavailable> {
        let shown = &row.decision;
        let CheckOutcome::Recorded {
            receipt, employer, ..
        } = store::check(self.owner, self.entry, self.live, shown.original_request())
            .map_err(|_| Unavailable)?
        else {
            return Err(Unavailable);
        };
        let current = &receipt.decision;
        if receipt.outcome != decisions::ReceiptOutcome::Excluded
            || !current.active
            || !shown.active
            || current.original_request() != shown.original_request()
            || current.coverage != shown.coverage
            || current.scope != shown.scope
            || current.excluded_at != shown.excluded_at
            || current.cue != shown.cue
            || employer != row.employer
        {
            return Err(Unavailable);
        }
        Ok(())
    }

    pub(super) fn reinstate(&self, key: DecisionRowKey) -> Result<Value, Unavailable> {
        let owner = self.labels()?;
        self.with_views(|views| {
            self.require_open(views.decision(self.account, key, Instant::now())?)?;
            display(views.issue_reinstatement(self.account, owner, key, Instant::now())?)
        })
    }

    pub(super) fn close(&self, key: ReinstatementReviewKey) -> Result<Value, Unavailable> {
        let (request, claim) = self.with_views(|views| {
            let row = views.reinstatement(self.account, key, Instant::now())?;
            self.require_open(row)?;
            let request = store::with_account(self.owner, self.entry, self.live, |held| {
                prepared::freeze_reinstatement(held, &row.decision).map_err(|_| Unconfirmed)
            })
            .map_err(|_| Unavailable)?;
            let claim = views.claim_reinstatement(self.account, key, &request, Instant::now())?;
            Ok((request, claim))
        })?;
        if claim.row.employer != claim.confirmation.employer {
            return Err(Unavailable);
        }
        self.require_open(&claim.row)?;
        self.submit(&request, &claim.confirmation, self.live)
    }
}
