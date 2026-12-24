use super::*;
use private_sqlite::{write_first_employer_pair, write_prepared_pair};

fn check_review(
    rows: Option<&PreparedRows<'_>>,
    held: &Authority<'_>,
    decision: &DeliberateDecision<'_>,
) -> Result<(), Unconfirmed> {
    let facts = prepared::inspect_original(decision.request.as_bytes(), held.account)
        .map_err(|_| Unconfirmed)?;
    match decision.policy {
        ReviewedAction::Exclusion(review) if !facts.closing => {
            prepared::recheck_opening(rows, held, review, decision.request).map_err(|_| Unconfirmed)
        }
        ReviewedAction::Reinstatement if facts.closing && rows.is_some() => Ok(()),
        _ => Err(Unconfirmed),
    }
}

pub(super) fn run(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn Fn() -> bool,
    decision: DeliberateDecision<'_>,
    clock: impl FnOnce() -> OffsetDateTime,
) -> Result<CheckOutcome, Unconfirmed> {
    let bytes = decision.request.as_bytes();
    if !matches!(owner.access, WritingAccess::Write) || !live() || !(decision.review)(bytes) {
        return Err(Unconfirmed);
    }
    let mut clock = Some(clock);
    let existing = with_existing(owner, live, |pair, custody| {
        let Some(pair) = pair else {
            let account = account(owner, custody, entry, StoreAvailability::Fresh)?;
            let held = Authority {
                account,
                custody,
                requests: None,
                review: None,
            };
            check_review(None, &held, &decision)?;
            validate_confirmation(
                account,
                decision.request,
                &decision.employer.company_name,
                &decision.employer.domain,
            )?;
            return Ok(None);
        };
        let account = account(owner, custody, entry, StoreAvailability::Established)?;
        let mut requests = custody.open_requests()?;
        let (admitted, settlement) = match untouched_first(&pair, custody, &requests)? {
            Some(original) if !original.rolled_back() => return Err(Unconfirmed),
            Some(original) => {
                let account = Account {
                    availability: StoreAvailability::Fresh,
                    ..account
                };
                let held = Authority {
                    account,
                    custody,
                    requests: Some(&requests),
                    review: None,
                };
                check_review(None, &held, &decision)?;
                if untouched_first(&pair, custody, &requests)? != Some(original) {
                    return Err(Unconfirmed);
                }
                (account, None)
            }
            None => read_verified(
                &pair,
                custody,
                &requests,
                account,
                |rows, held, ledger, recovery| {
                    if recovery == Recovery::Pending {
                        return Err(Unconfirmed);
                    }
                    check_review(Some(rows), held, &decision)?;
                    let settlement =
                        (recovery == Recovery::CommittedPending).then(|| ledger.into_history());
                    Ok((held.account, settlement))
                },
            )?,
        };
        if requests.find(admitted, bytes)?.is_some() {
            return Err(Unconfirmed);
        }
        validate_confirmation(
            admitted,
            decision.request,
            &decision.employer.company_name,
            &decision.employer.domain,
        )?;
        if !(decision.review)(bytes) || !live() {
            return Err(Unconfirmed);
        }
        if let Some(history) = settlement {
            requests.settle(&history)?;
        }
        let clock = clock.take().ok_or(Unconfirmed)?;
        perform(&pair, custody, &mut requests, admitted, &decision, clock).map(Some)
    })?;
    if let Some(result) = existing {
        return Ok(result);
    }

    // Only the positively unused owner takes this path. The earlier exact
    // opening proof and current review are checked again across provisioning.
    let still_reviewing = || live() && (decision.review)(bytes);
    prepare_first_then(owner, &still_reviewing, |pair, custody| {
        let account = account(owner, custody, entry, StoreAvailability::Fresh)?;
        let mut requests = custody.open_requests()?;
        let clock = clock.take().ok_or(Unconfirmed)?;
        perform(&pair, custody, &mut requests, account, &decision, clock)
    })
}

struct WriterGuard<'a> {
    authority: Authority<'a>,
    bytes: &'a [u8],
}

impl WriterGuard<'_> {
    fn current(&self) -> bool {
        self.authority.current().is_some()
            && self.authority.holds_intent(Intent::LiveReview, self.bytes)
            && self
                .authority
                .holds_intent(Intent::RetainedOriginal, self.bytes)
    }
}

impl PreparedPairCustody for WriterGuard<'_> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        self.current() && self.authority.custody.originals_current(at) && self.current()
    }

    fn admit_content_writes(&self) -> bool {
        self.current() && self.authority.custody.admit_content_writes() && self.current()
    }
}

fn perform(
    pair: &Pair<'_>,
    custody: &Custody<'_>,
    requests: &mut Requests<'_>,
    account: Account,
    decision: &DeliberateDecision<'_>,
    clock: impl FnOnce() -> OffsetDateTime,
) -> Result<CheckOutcome, Unconfirmed> {
    let bytes = decision.request.as_bytes();
    // Require the writer descriptor before staging. A route refusal at this
    // point leaves the independent slot available for the next confirmation.
    let writer = pair.write()?;
    if !custody.current() || !requests.current() || !(decision.review)(bytes) {
        return Err(Unconfirmed);
    }
    if !(decision.retain)(bytes) || !custody.current() || !(decision.review)(bytes) {
        return Err(Unconfirmed);
    }
    requests.stage(
        account,
        decision.request,
        &decision.employer.company_name,
        &decision.employer.domain,
    )?;
    let expected = requests.settled_head();
    let result = {
        let guard = WriterGuard {
            authority: Authority {
                account,
                custody,
                requests: Some(requests),
                review: Some(decision.review),
            },
            bytes,
        };
        let change = |rows: &PreparedRows<'_>| {
            check_review(Some(rows), &guard.authority, decision)
                .map_err(|_| PrivateStoreUnavailable)?;
            prepared::submit(rows, &guard.authority, expected, decision.request, clock)
                .map_err(|_| PrivateStoreUnavailable)
        };
        if account.availability == StoreAvailability::Fresh {
            write_first_employer_pair(writer, &guard, change)
        } else {
            write_prepared_pair(writer, &guard, change)
        }
    };

    // The first writer can genuinely roll back before changing either file.
    // The passive pager cannot read that pair, so prove its exact predecessor
    // and live staged request from the held originals after the writer closes.
    if account.availability == StoreAvailability::Fresh
        && let Some(original) = untouched_first(pair, custody, requests)?
    {
        if original.rolled_back()
            || requests.find(account, bytes)? != Some(original)
            || !(decision.review)(bytes)
        {
            return Err(Unconfirmed);
        }
        requests.discard_rolled_back(expected, &result)?;
        let disposed = untouched_first(pair, custody, requests)?.ok_or(Unconfirmed)?;
        if !disposed.rolled_back()
            || requests.find(account, bytes)? != Some(disposed)
            || !(decision.review)(bytes)
        {
            return Err(Unconfirmed);
        }
        return Ok(CheckOutcome::NoEffect);
    }

    // For a materialized pair, read the held originals after SQLite closes.
    // The historical proof uses the retained intent independently of Review.
    let observed = Account {
        availability: StoreAvailability::Established,
        ..account
    };
    let (history, recovery, receipt) = read_verified(
        pair,
        custody,
        requests,
        observed,
        |_, held, ledger, recovery| {
            let receipt = project_check(&ledger, held, requests, bytes)?;
            Ok((ledger.into_history(), recovery, receipt))
        },
    )?;
    match (&result, recovery, receipt) {
        (
            PreparedPairResult::CommittedCandidate(candidate),
            Recovery::CommittedPending,
            receipt @ CheckOutcome::Recorded { .. },
        ) if candidate.before == expected && candidate.head == history.head => {
            requests.settle(&history)?;
            Ok(receipt)
        }
        (
            PreparedPairResult::CheckOriginal,
            Recovery::CommittedPending,
            receipt @ CheckOutcome::Recorded { .. },
        ) => {
            requests.settle(&history)?;
            Ok(receipt)
        }
        (PreparedPairResult::RolledBack, Recovery::Pending, CheckOutcome::Unconfirmed) => {
            requests.discard_rolled_back(history.head, &result)?;
            Ok(CheckOutcome::NoEffect)
        }
        (PreparedPairResult::CheckOriginal, Recovery::Pending, CheckOutcome::Unconfirmed) => {
            Ok(CheckOutcome::Unconfirmed)
        }
        _ => Err(Unconfirmed),
    }
}

#[cfg(test)]
pub(in super::super) fn exercise_first_writer_with_rejected_review(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    pair: &Pair<'_>,
    custody: &Custody<'_>,
    decision: &DeliberateDecision<'_>,
) -> Result<CheckOutcome, Unconfirmed> {
    let account = account(owner, custody, entry, StoreAvailability::Fresh)?;
    let mut requests = custody.open_requests()?;
    perform(pair, custody, &mut requests, account, decision, || {
        panic!("a mismatched review reached the decision clock")
    })
}
