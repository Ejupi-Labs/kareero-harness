//! Combine the decision and original-request streams in one verified read.
use super::*;

pub(crate) enum PagePart<T> {
    Start,
    Continue(T),
    End,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct HistoryStamp {
    ledger: LedgerHead,
    requests: Option<requests::Position>,
    unresolved: bool,
}

pub(crate) struct ShelfPosition<'a> {
    pub decisions: PagePart<&'a ShelfCursor>,
    pub originals: PagePart<usize>,
    pub previous: Option<HistoryStamp>,
}

impl ShelfPosition<'_> {
    pub(crate) fn first() -> Self {
        Self {
            decisions: PagePart::Start,
            originals: PagePart::Start,
            previous: None,
        }
    }
}

pub(crate) struct HistoryPage {
    pub decisions: Option<DecisionShelf>,
    pub originals: OriginalPage,
    pub stamp: HistoryStamp,
}

impl HistoryPage {
    #[cfg(test)]
    pub(crate) fn fixture(decisions: Option<DecisionShelf>, originals: OriginalPage) -> Self {
        Self {
            stamp: HistoryStamp {
                ledger: LedgerHead::empty(),
                requests: None,
                unresolved: decisions.is_none(),
            },
            decisions,
            originals,
        }
    }
}

fn empty_decisions() -> DecisionShelf {
    DecisionShelf {
        rows: vec![],
        next: None,
    }
}
fn empty_originals() -> OriginalPage {
    OriginalPage {
        originals: vec![],
        next: None,
    }
}

fn decision_rows(
    ledger: &PassiveLedger<'_, '_>,
    held: &Authority<'_>,
    requests: &Requests<'_>,
    position: PagePart<&ShelfCursor>,
) -> Result<DecisionShelf, Unconfirmed> {
    let cursor = match position {
        PagePart::Start => None,
        PagePart::Continue(cursor) => Some(cursor),
        PagePart::End => return Ok(empty_decisions()),
    };
    let page = ledger.shelf(held, cursor).map_err(|_| Unconfirmed)?;
    let qualified = page
        .rows
        .into_iter()
        .map(|decision| {
            let original = requests
                .find(held.account, decision.original_request())?
                .ok_or(Unconfirmed)?;
            Ok(DecisionWithEmployer {
                decision,
                employer: original.into(),
            })
        })
        .collect::<Result<Vec<_>, Unconfirmed>>()?;
    Ok(DecisionShelf {
        rows: qualified,
        next: page.next,
    })
}

fn original_rows(
    held: &Authority<'_>,
    requests: &Requests<'_>,
    recovery: Recovery,
    position: PagePart<usize>,
) -> Result<OriginalPage, Unconfirmed> {
    let before = match position {
        PagePart::Start => None,
        PagePart::Continue(index) => Some(index),
        PagePart::End => return Ok(empty_originals()),
    };
    let page = requests.applicable(held.account, before)?;
    let pending = if recovery == Recovery::Pending {
        requests.pending()
    } else {
        None
    };
    let originals = page
        .originals
        .into_iter()
        .map(|original| {
            Ok(OriginalSummary {
                request: original.bytes().to_vec(),
                employer: original.into(),
                facts: original.facts(held.account)?,
                pending: pending == Some(original),
                rolled_back: original.rolled_back(),
            })
        })
        .collect::<Result<Vec<_>, Unconfirmed>>()?;
    Ok(OriginalPage {
        originals,
        next: page.next,
    })
}

/// A retained but unsettled request is positive evidence for Check only.
/// Never present it as an empty policy. Do not mix page generations. A
/// transition into uncertainty restarts the independent original list.
pub(crate) fn read_page(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn Fn() -> bool,
    position: ShelfPosition<'_>,
) -> Result<HistoryPage, Unconfirmed> {
    passive(owner, entry, live, |source, custody, account| {
        let Some((pair, requests)) = source else {
            if position.previous.is_some()
                || !matches!(position.decisions, PagePart::Start)
                || !matches!(position.originals, PagePart::Start)
            {
                return Err(Unconfirmed);
            }
            return Ok(HistoryPage {
                stamp: HistoryStamp {
                    ledger: LedgerHead::empty(),
                    requests: None,
                    unresolved: false,
                },
                decisions: Some(empty_decisions()),
                originals: empty_originals(),
            });
        };
        if let Some(original) = untouched_first(pair, custody, requests)? {
            if position.previous.is_some()
                || !matches!(position.decisions, PagePart::Start)
                || !matches!(position.originals, PagePart::Start)
            {
                return Err(Unconfirmed);
            }
            let held = Authority {
                account,
                custody,
                requests: Some(requests),
                review: None,
            };
            let recovery = if original.rolled_back() {
                Recovery::Settled
            } else {
                Recovery::Pending
            };
            let originals = original_rows(&held, requests, recovery, PagePart::Start)?;
            if untouched_first(pair, custody, requests)? != Some(original) {
                return Err(Unconfirmed);
            }
            let unresolved = recovery == Recovery::Pending;
            return Ok(HistoryPage {
                stamp: HistoryStamp {
                    ledger: LedgerHead::empty(),
                    requests: Some(requests.position()),
                    unresolved,
                },
                decisions: (!unresolved).then(empty_decisions),
                originals,
            });
        }
        read_verified(
            pair,
            custody,
            requests,
            account,
            |_, held, ledger, recovery| {
                let stamp = HistoryStamp {
                    ledger: ledger.history().head,
                    requests: Some(requests.position()),
                    unresolved: recovery == Recovery::Pending,
                };
                let changed = position.previous.is_some_and(|earlier| earlier != stamp);
                if changed
                    && (!stamp.unresolved
                        || position.previous.is_some_and(|earlier| earlier.unresolved))
                {
                    return Err(Unconfirmed);
                }
                let decisions = if stamp.unresolved {
                    None
                } else {
                    Some(decision_rows(&ledger, held, requests, position.decisions)?)
                };
                let originals = original_rows(
                    held,
                    requests,
                    recovery,
                    if changed {
                        PagePart::Start
                    } else {
                        position.originals
                    },
                )?;
                Ok(HistoryPage {
                    decisions,
                    originals,
                    stamp,
                })
            },
        )
    })
}
