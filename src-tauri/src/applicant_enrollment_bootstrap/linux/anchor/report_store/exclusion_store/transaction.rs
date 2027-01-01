//! Synchronous original account admission and passive release for employer decisions.
use super::{
    requests::{OriginalRequest, Recovery, validate_confirmation},
    *,
};
use crate::employer_exclusion::native_decisions::{
    Account, DecisionRow, FrozenRequest, Intent, Receipt, ShelfCursor, StoreAvailability,
    VerifiedEmployerEvidence,
    prepared::{self, HeldAccount, LedgerHead, PassiveLedger, RequestFacts},
};
use crate::saved_goal_entries::VisitParts;
use private_sqlite::{
    PreparedPairResult, PreparedRows, PrivateStoreUnavailable, read_prepared_pair,
};
use time::OffsetDateTime;

mod history_page;
mod submission;
pub(crate) use history_page::{HistoryPage, HistoryStamp, PagePart, ShelfPosition, read_page};
#[cfg(test)]
pub(super) use submission::{exercise_first_writer_with_rejected_review, with_writer_guard};

#[derive(Clone, Copy)]
pub(crate) struct Entry {
    pub goal: Uuid,
    pub entry: Uuid,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct EmployerLabel {
    pub company_name: String,
    pub domain: String,
}

impl From<&OriginalRequest> for EmployerLabel {
    fn from(original: &OriginalRequest) -> Self {
        Self {
            company_name: original.company_name.clone(),
            domain: original.domain.clone(),
        }
    }
}

pub(crate) struct DecisionWithEmployer {
    pub decision: DecisionRow,
    pub employer: EmployerLabel,
}

pub(crate) struct DecisionShelf {
    pub rows: Vec<DecisionWithEmployer>,
    pub next: Option<ShelfCursor>,
}

pub(crate) struct OriginalSummary {
    pub request: Vec<u8>,
    pub employer: EmployerLabel,
    pub facts: RequestFacts,
    pub pending: bool,
    pub rolled_back: bool,
}

pub(crate) struct OriginalPage {
    pub originals: Vec<OriginalSummary>,
    pub next: Option<usize>,
}

type ReviewCheck<'a> = &'a dyn Fn(&[u8]) -> bool;

#[derive(Clone, Copy)]
pub(crate) enum ReviewedAction<'a> {
    Exclusion(&'a prepared::ReviewCoverage),
    Reinstatement,
}

pub(crate) struct DeliberateDecision<'a> {
    pub policy: ReviewedAction<'a>,
    pub request: &'a FrozenRequest,
    pub employer: EmployerLabel,
    /// Compare the exact still-held Review. This callback grants no file
    /// custody and does not check the visit, which `live` proves separately.
    pub review: ReviewCheck<'a>,
    /// Bind Check to these exact bytes before any effect. The independent
    /// request file provides durability even if this caller loses its reply.
    pub retain: &'a dyn Fn(&[u8]) -> bool,
}

pub(crate) enum CheckOutcome {
    Recorded {
        receipt: Box<Receipt>,
        /// The employer label frozen by the opening that owns this decision.
        employer: EmployerLabel,
        /// The label frozen by the exact request being checked.
        request_employer: EmployerLabel,
    },
    NoEffect,
    Unconfirmed,
}

struct Authority<'a> {
    account: Account,
    custody: &'a Custody<'a>,
    requests: Option<&'a Requests<'a>>,
    review: Option<ReviewCheck<'a>>,
}

impl HeldAccount for Authority<'_> {
    fn current(&self) -> Option<Account> {
        (self.custody.current() && self.requests.is_none_or(Requests::current))
            .then_some(self.account)
    }

    fn holds_intent(&self, intent: Intent, bytes: &[u8]) -> bool {
        self.current().is_some()
            && match intent {
                Intent::LiveReview => self.review.is_some_and(|review| review(bytes)),
                Intent::RetainedOriginal => self.requests.is_some_and(|requests| {
                    requests
                        .find(self.account, bytes)
                        .is_ok_and(|found| found.is_some())
                }),
            }
            && self.current().is_some()
    }
}

fn account(
    owner: &HeldWritingOwner<'_>,
    custody: &Custody<'_>,
    entry: Entry,
    availability: StoreAvailability,
) -> Result<Account, Unconfirmed> {
    if entry.goal.is_nil() || entry.entry.is_nil() || !owner.current() || !custody.current() {
        return Err(Unconfirmed);
    }
    let identity = custody.identity();
    Ok(Account {
        applicant: owner.receipt.applicant_id,
        workspace: identity.workspace,
        lineage: identity.lineage,
        enrollment: owner.receipt.enrollment_generation,
        selection: owner.receipt.selection_generation,
        entry: entry.entry,
        goal: entry.goal,
        availability,
    })
}

/// Read the independent first-request disposition without opening SQLite.
/// The two held originals must still be empty and the settled head must be empty.
fn untouched_first<'a>(
    pair: &Pair<'_>,
    custody: &Custody<'_>,
    requests: &'a Requests<'_>,
) -> Result<Option<&'a OriginalRequest>, Unconfirmed> {
    if !custody.current() || !requests.current() {
        return Err(Unconfirmed);
    }
    let empty_main = pair.0.main.metadata().map_err(|_| Unconfirmed)?.len() == 0;
    let empty_journal = pair.0.journal.metadata().map_err(|_| Unconfirmed)?.len() == 0;
    if empty_main != empty_journal || !custody.current() || !requests.current() {
        return Err(Unconfirmed);
    }
    if !empty_main {
        return Ok(None);
    }
    requests.first_original().map(Some)
}

fn read_verified<T>(
    pair: &Pair<'_>,
    custody: &Custody<'_>,
    requests: &Requests<'_>,
    account: Account,
    project: impl FnOnce(
        &PreparedRows<'_>,
        &Authority<'_>,
        PassiveLedger<'_, '_>,
        Recovery,
    ) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    let result = read_prepared_pair(pair.read(), custody, |rows| {
        let mut held = Authority {
            account,
            custody,
            requests: Some(requests),
            review: None,
        };
        let ledger = match prepared::passive_ledger(rows, &held) {
            Ok(ledger) => ledger,
            Err(_) if requests.settled_head() == LedgerHead::empty() => {
                // A first provision can close or lose its first operation.
                // Qualify either exact state under the very same passive snapshot.
                held.account.availability = StoreAvailability::Fresh;
                prepared::passive_ledger(rows, &held).map_err(|_| PrivateStoreUnavailable)?
            }
            Err(_) => return Err(PrivateStoreUnavailable),
        };
        let recovery = requests
            .qualify(ledger.history())
            .map_err(|_| PrivateStoreUnavailable)?;
        let projection =
            project(rows, &held, ledger, recovery).map_err(|_| PrivateStoreUnavailable)?;
        held.current()
            .map(|_| projection)
            .ok_or(PrivateStoreUnavailable)
    })
    .map_err(|_| Unconfirmed)?;
    (requests.current() && custody.current())
        .then_some(result)
        .ok_or(Unconfirmed)
}

fn passive<T>(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn VisitCheck,
    visit: impl FnOnce(
        Option<(&Pair<'_>, &Requests<'_>)>,
        &Custody<'_>,
        Account,
    ) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    with_existing(owner, live, |pair, custody| {
        if let Some(pair) = pair {
            let account = account(owner, custody, entry, StoreAvailability::Established)?;
            let requests = custody.open_requests()?;
            visit(Some((&pair, &requests)), custody, account)
        } else {
            let account = account(owner, custody, entry, StoreAvailability::Fresh)?;
            visit(None, custody, account)
        }
    })
}

/// Bind in-memory selectors to the current account, including when a passive
/// Check is the only permitted operation. This supplies no decision or grant.
pub(crate) fn selected_account(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn VisitCheck,
) -> Result<Account, Unconfirmed> {
    passive(owner, entry, live, |_, _, account| Ok(account))
}

/// The callback may freeze an exact reviewed action while the current account
/// is held. It must use evidence already held by the caller and must not reopen
/// a pager or reacquire the account. A frozen request carries no live Review.
pub(crate) fn with_account<T>(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn VisitCheck,
    visit: impl FnOnce(&dyn HeldAccount) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    with_policy(owner, entry, live, |_, held| visit(held))
}

/// An existing pair needs a verified snapshot or a proved first rollback
/// before a new review can open.
pub(crate) fn opening_coverage(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn VisitCheck,
    resolve: impl FnOnce(&Account) -> Option<VerifiedEmployerEvidence>,
) -> Result<prepared::ReviewCoverage, Unconfirmed> {
    with_policy(owner, entry, live, |rows, held| {
        let facts = resolve(&held.account).ok_or(Unconfirmed)?;
        prepared::review_coverage(rows, held, &facts).map_err(|_| Unconfirmed)
    })
}

/// Keep the current decision snapshot and its physical witnesses through
/// one local draft visit. A writer's exclusive directory lock is retained,
/// while its view of the decision files is explicitly read-only.
pub(crate) fn with_draft_coverage<T>(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn VisitCheck,
    company: &crate::applicant_enrollment_bootstrap::linux::company_shelf::follow::VerifiedEmployerEvidence,
    visit: impl FnOnce(prepared::ReviewCoverage, &dyn VisitCheck) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    if company.goal != entry.goal || !live.current() {
        return Err(Unconfirmed);
    }
    let reader = owner.discovery_reader();
    with_policy(&reader, entry, live, |rows, held| {
        let account = held.current().ok_or(Unconfirmed)?;
        let facts = VerifiedEmployerEvidence {
            account,
            company: company.company,
            association: company.association,
            observation: company.observation,
            observed_at: OffsetDateTime::from_unix_timestamp(company.observed_at)
                .map_err(|_| Unconfirmed)?,
            cue: company.cue.clone(),
        };
        let coverage = prepared::review_coverage(rows, held, &facts).map_err(|_| Unconfirmed)?;
        let requests_current = || {
            held.requests
                .is_none_or(|requests| requests.discovery_current())
        };
        let current = VisitParts {
            full: || held.custody.inner.discovery_current() && requests_current(),
            between_routes: || {
                held.custody.inner.discovery_current_between_routes() && requests_current()
            },
        };
        if !current.current() {
            return Err(Unconfirmed);
        }
        let result = visit(coverage, &current)?;
        if !current.current() || held.current() != Some(account) {
            return Err(Unconfirmed);
        }
        Ok(result)
    })
}

fn with_policy<T>(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn VisitCheck,
    visit: impl FnOnce(Option<&PreparedRows<'_>>, &Authority<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    with_policy_history(owner, entry, live, |snapshot, held| {
        visit(snapshot.map(|(rows, _, _)| rows), held)
    })
}

fn with_policy_history<T>(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn VisitCheck,
    visit: impl FnOnce(
        Option<(&PreparedRows<'_>, PassiveLedger<'_, '_>, Recovery)>,
        &Authority<'_>,
    ) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    passive(owner, entry, live, |source, custody, account| {
        let Some((pair, requests)) = source else {
            return visit(
                None,
                &Authority {
                    account,
                    custody,
                    requests: None,
                    review: None,
                },
            );
        };
        let Some(original) = untouched_first(pair, custody, requests)? else {
            return read_verified(
                pair,
                custody,
                requests,
                account,
                |rows, held, ledger, recovery| {
                    if recovery == Recovery::Pending {
                        return Err(Unconfirmed);
                    }
                    visit(Some((rows, ledger, recovery)), held)
                },
            );
        };
        if !original.rolled_back() {
            return Err(Unconfirmed);
        }
        let held = Authority {
            account: Account {
                availability: StoreAvailability::Fresh,
                ..account
            },
            custody,
            requests: Some(requests),
            review: None,
        };
        let result = visit(None, &held)?;
        (untouched_first(pair, custody, requests)? == Some(original))
            .then_some(result)
            .ok_or(Unconfirmed)
    })
}

#[cfg(feature = "protected-employer-discovery")]
pub(crate) mod discovery;

/// Check discloses only this exact, applicable retained original. It uses no
/// live-review proof and never changes the independent witness or SQLite pair.
pub(crate) fn check(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn VisitCheck,
    bytes: &[u8],
) -> Result<CheckOutcome, Unconfirmed> {
    passive(owner, entry, live, |source, custody, account| {
        let Some((pair, requests)) = source else {
            return Ok(CheckOutcome::Unconfirmed);
        };
        if let Some(original) = untouched_first(pair, custody, requests)? {
            if requests.find(account, bytes)? != Some(original)
                || untouched_first(pair, custody, requests)? != Some(original)
            {
                return Err(Unconfirmed);
            }
            return Ok(if original.rolled_back() {
                CheckOutcome::NoEffect
            } else {
                CheckOutcome::Unconfirmed
            });
        }
        read_verified(pair, custody, requests, account, |_, held, ledger, _| {
            project_check(&ledger, held, requests, bytes)
        })
    })
}

fn project_check(
    ledger: &PassiveLedger<'_, '_>,
    held: &Authority<'_>,
    requests: &Requests<'_>,
    bytes: &[u8],
) -> Result<CheckOutcome, Unconfirmed> {
    let Some(original) = requests.find(held.account, bytes)? else {
        return Ok(CheckOutcome::Unconfirmed);
    };
    let receipt = ledger
        .check_original(held, original.bytes())
        .map_err(|_| Unconfirmed)?;
    match receipt {
        Some(receipt) if !original.rolled_back() => {
            let opening = requests
                .find(held.account, receipt.decision.original_request())?
                .filter(|opening| !opening.rolled_back())
                .ok_or(Unconfirmed)?;
            Ok(CheckOutcome::Recorded {
                receipt: Box::new(receipt),
                employer: opening.into(),
                request_employer: original.into(),
            })
        }
        None if original.rolled_back() => Ok(CheckOutcome::NoEffect),
        None => Ok(CheckOutcome::Unconfirmed),
        Some(_) => Err(Unconfirmed),
    }
}

/// Carry one deliberate confirmation through the original account's only
/// prepared writer. Both supplied callbacks run synchronously under that owner.
pub(crate) fn submit(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn VisitCheck,
    decision: DeliberateDecision<'_>,
    clock: impl FnOnce() -> OffsetDateTime,
) -> Result<CheckOutcome, Unconfirmed> {
    submission::run(owner, entry, live, decision, clock)
}
