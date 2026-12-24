//! Decision operations in the Linux owner's existing prepared SQLite pair.
use super::*;
use private_sqlite::PreparedRows;

#[cfg(feature = "protected-employer-discovery")]
mod application_policy;
mod review_coverage;
#[cfg(feature = "protected-employer-discovery")]
pub(crate) use application_policy::{
    ApplicationDecision, ApplicationStamp, ProposalEmployer, check_application, stamp_application,
};
pub(crate) use review_coverage::{ReviewCoverage, recheck_opening, review_coverage};

pub(crate) trait HeldAccount {
    /// Confirm the physical owner and live enrollment, selection, goal and entry
    /// held by the caller. The caller also grants the actual prepared pair to
    /// the SQLite service and retains those guards through result disclosure.
    /// These callbacks may not reacquire those guards or query either pager.
    fn current(&self) -> Option<Account>;

    /// Confirm the exact original bytes in the separate owner. A live review
    /// includes any required current employer proof, while a retained original
    /// can be checked after leaving the old review or losing its observed source.
    fn holds_intent(&self, intent: Intent, bytes: &[u8]) -> bool;
}

impl DecisionRows for PreparedRows<'_> {
    fn execute(&self, sql: &str, params: impl Params) -> rusqlite::Result<usize> {
        self.execute(sql, params)
    }

    fn query_row<T>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        self.query_row(sql, params, read)
    }

    fn read_events(&self, count: i64, custody: Custody, ledger: &mut Ledger) -> Result<()> {
        #[cfg(test)]
        super::prepared_tests::observe_ledger_load();
        let outside: bool = self.query_row(
            "SELECT EXISTS(SELECT 1 FROM main.employer_exclusion_events WHERE sequence < 1 OR sequence > ?1)",
            [count],
            |row| row.get(0),
        )?;
        if outside {
            return Err(Unavailable);
        }
        // Every expected primary key must exist exactly once. The bounded SQL
        // projection checks the receipt size before lending its text to Rust.
        let sql = "SELECT sequence,request,workspace,applicant,lineage,employer,origin_goal,scope_goal,action,target,outcome,decision,revision,fact_digest,receipt_digest,
            CASE WHEN length(CAST(record AS BLOB)) BETWEEN 1 AND 4096 THEN record END
            FROM main.employer_exclusion_events WHERE sequence=?1";
        for sequence in 1..=count {
            self.query_row(sql, [sequence], |row| {
                Ok((|| -> Result<()> {
                    let fact = ledger.read_fact(row, count, custody)?;
                    let receipt = row.get_ref(15)?.as_str().map_err(|_| Unavailable)?;
                    decode_record(receipt, &read_digest(row, 14)?, fact)?;
                    Ok(())
                })())
            })??;
        }
        Ok(())
    }
}

fn passive(rows: &PreparedRows<'_>) -> NativeResult<bool> {
    Ok(rows
        .query_row("PRAGMA main.query_only", [], |row| row.get(0))
        .map_err(Unavailable::from)?)
}

fn held_account(owner: &(impl HeldAccount + ?Sized)) -> NativeResult<Account> {
    let account = owner.current().ok_or(DecisionUnavailable)?;
    let custody = account.custody();
    if !custody.entry.valid() || !custody.lineage.valid() {
        return Err(DecisionUnavailable);
    }
    Ok(account)
}

pub(crate) fn revalidate(
    owner: &(impl HeldAccount + ?Sized),
    expected: Account,
    intent: Option<(Intent, &[u8])>,
) -> NativeResult<Account> {
    let current = held_account(owner)?;
    if current.custody().entry != expected.custody().entry
        || current.lineage != expected.lineage
        || (expected.availability == StoreAvailability::Established
            && current.availability != StoreAvailability::Established)
        || intent.is_some_and(|(intent, bytes)| !owner.holds_intent(intent, bytes))
    {
        return Err(DecisionUnavailable);
    }
    Ok(current)
}

pub(crate) fn freeze_exclusion(
    owner: &(impl HeldAccount + ?Sized),
    verify: impl FnOnce(&Account) -> Option<VerifiedEmployerEvidence>,
    scope: DecisionScopeChoice,
) -> NativeResult<FrozenRequest> {
    let account = held_account(owner)?;
    let evidence = verify(&account).ok_or(DecisionUnavailable)?;
    if evidence.account != account || revalidate(owner, account, None)? != account {
        return Err(DecisionUnavailable);
    }
    freeze_verified(account, evidence, scope)
}

pub(crate) fn freeze_reinstatement(
    owner: &(impl HeldAccount + ?Sized),
    row: &DecisionRow,
) -> NativeResult<FrozenRequest> {
    freeze_closure(held_account(owner)?.custody(), row)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct LedgerHead {
    pub operations: usize,
    pub digest: [u8; 32],
}

impl LedgerHead {
    pub(crate) const fn empty() -> Self {
        Self {
            operations: 0,
            digest: [0; 32],
        }
    }

    fn of(ledger: Option<&Ledger>) -> Self {
        ledger.map_or_else(Self::empty, |ledger| Self {
            operations: ledger.requests.len(),
            digest: ledger.head,
        })
    }
}

/// Settlement evidence from the exact operation chain. A predecessor qualifies
/// a pending operation only when the latest receipt matches its retained bytes.
pub(crate) struct LedgerHistory {
    pub head: LedgerHead,
    pub previous: Option<LedgerHead>,
    latest_request: Option<Vec<u8>>,
}

impl LedgerHistory {
    pub(crate) fn is_successor_of(&self, previous: LedgerHead, bytes: &[u8]) -> bool {
        self.previous == Some(previous) && self.latest_request.as_deref() == Some(bytes)
    }
}

/// The complete policy can only be borrowed while the checked read still holds it.
#[cfg(feature = "protected-employer-discovery")]
#[derive(Clone, Copy)]
pub(crate) struct PolicyLedger<'a> {
    account: Account,
    ledger: &'a Ledger,
}

#[cfg(feature = "protected-employer-discovery")]
impl<'a> PolicyLedger<'a> {
    fn for_account(self, account: Account) -> NativeResult<&'a Ledger> {
        (self.account == account
            && account.availability == StoreAvailability::Established
            && !self.ledger.requests.is_empty())
        .then_some(self.ledger)
        .ok_or(DecisionUnavailable)
    }

    pub(crate) fn excludes(self, account: Account, company: Uuid) -> NativeResult<bool> {
        if company.is_nil() {
            return Err(DecisionUnavailable);
        }
        let ledger = self.for_account(account)?;
        let destination = account.custody().entry.goal;
        let (all_goals, this_goal) = ledger.active_scopes(
            DecisionScope {
                owner: destination.owner,
                employer: EmployerId(company),
                scope: Scope::ApplicantWide,
            },
            destination.goal,
        );
        Ok(all_goals || this_goal)
    }

    pub(crate) fn revision(self) -> NativeResult<u64> {
        Ok(self.for_account(self.account)?.revision)
    }
}

/// One validated ledger and its original read transaction, scoped to the exact
/// account. Only the settlement evidence can leave the read.
pub(crate) struct PassiveLedger<'read, 'db> {
    rows: &'read PreparedRows<'db>,
    account: Account,
    history: LedgerHistory,
    ledger: Option<Ledger>,
}

impl PassiveLedger<'_, '_> {
    pub(crate) fn history(&self) -> &LedgerHistory {
        &self.history
    }

    pub(crate) fn into_history(self) -> LedgerHistory {
        self.history
    }

    #[cfg(feature = "protected-employer-discovery")]
    pub(crate) fn policy(&self) -> Option<PolicyLedger<'_>> {
        self.ledger.as_ref().map(|ledger| PolicyLedger {
            account: self.account,
            ledger,
        })
    }

    fn require_account(&self, owner: &(impl HeldAccount + ?Sized)) -> NativeResult<()> {
        (held_account(owner)? == self.account)
            .then_some(())
            .ok_or(DecisionUnavailable)
    }

    fn authorize(
        &self,
        owner: &(impl HeldAccount + ?Sized),
        intent: Option<(Intent, &[u8])>,
    ) -> NativeResult<Custody> {
        let current = revalidate(owner, self.account, intent)?;
        (current == self.account)
            .then(|| current.custody())
            .ok_or(DecisionUnavailable)
    }

    pub(crate) fn check_original(
        &self,
        owner: &(impl HeldAccount + ?Sized),
        bytes: &[u8],
    ) -> NativeResult<Option<Receipt>> {
        self.require_account(owner)?;
        let request = readable_request(bytes, self.account)?;
        let authorize = || self.authorize(owner, Some((Intent::RetainedOriginal, bytes)));
        let custody = authorize()?;
        let result = match &self.ledger {
            Some(ledger) => ledger.recovery(self.rows, &request, custody.entry)?,
            None => Check::Unconfirmed,
        };
        project_receipt(result, authorize()?)
    }

    pub(crate) fn shelf(
        &self,
        owner: &(impl HeldAccount + ?Sized),
        cursor: Option<&ShelfCursor>,
    ) -> NativeResult<Shelf> {
        self.require_account(owner)?;
        let shelf = project_shelf(
            self.rows,
            self.account.custody(),
            self.ledger.as_ref(),
            cursor,
        )?;
        self.authorize(owner, None)?;
        Ok(shelf)
    }
}

pub(crate) fn passive_ledger<'read, 'db>(
    rows: &'read PreparedRows<'db>,
    owner: &(impl HeldAccount + ?Sized),
) -> NativeResult<PassiveLedger<'read, 'db>> {
    if !passive(rows)? {
        return Err(DecisionUnavailable);
    }
    let account = held_account(owner)?;
    let ledger = load(rows, account.custody())?;
    let head = LedgerHead::of(ledger.as_ref());
    let latest = ledger.as_ref().and_then(|ledger| ledger.latest);
    let previous = ledger.as_ref().zip(latest).map(|(ledger, _)| LedgerHead {
        operations: head.operations - 1,
        digest: ledger.previous_head,
    });
    let latest_request = latest
        .map(|fact| request_bytes(&read_record(rows, fact)?.request))
        .transpose()?;
    if revalidate(owner, account, None)? != account {
        return Err(DecisionUnavailable);
    }
    Ok(PassiveLedger {
        rows,
        account,
        history: LedgerHistory {
            head,
            previous,
            latest_request,
        },
        ledger,
    })
}

#[cfg(test)]
pub(crate) fn history(
    rows: &PreparedRows<'_>,
    owner: &(impl HeldAccount + ?Sized),
) -> NativeResult<LedgerHistory> {
    Ok(passive_ledger(rows, owner)?.into_history())
}

pub(crate) struct SubmittedDecision {
    pub before: LedgerHead,
    pub head: LedgerHead,
    pub receipt: Receipt,
}

/// The verified result is a candidate until the pair service commits and
/// closes. The caller must establish the original outcome and current owner
/// again after service return, before acknowledging or disclosing the result.
pub(crate) fn submit(
    rows: &PreparedRows<'_>,
    owner: &(impl HeldAccount + ?Sized),
    expected: LedgerHead,
    frozen: &FrozenRequest,
    clock: impl FnOnce() -> OffsetDateTime,
) -> NativeResult<SubmittedDecision> {
    if passive(rows)? || frozen.attempted.replace(true) {
        return Err(DecisionUnavailable);
    }
    let account = held_account(owner)?;
    let custody = account.custody();
    let request = &frozen.request;
    let authorize = || -> NativeResult<Account> {
        revalidate(
            owner,
            account,
            Some((Intent::LiveReview, frozen.as_bytes())),
        )?;
        revalidate(
            owner,
            account,
            Some((Intent::RetainedOriginal, frozen.as_bytes())),
        )
    };
    if !request.valid() || request.entry != custody.entry || request.lineage != custody.lineage {
        return Err(DecisionUnavailable);
    }
    authorize()?;
    let ledger = load(rows, custody)?;
    let before = LedgerHead::of(ledger.as_ref());
    if before != expected {
        return Err(DecisionUnavailable);
    }
    authorize()?;
    let (result, updated) = admit_loaded(rows, custody, request, ledger, clock)?;
    let receipt = project_receipt(result, authorize()?.custody())?.ok_or(DecisionUnavailable)?;
    Ok(SubmittedDecision {
        before,
        head: LedgerHead::of(Some(&updated)),
        receipt,
    })
}

pub(crate) struct RequestFacts {
    pub scope: DecisionScopeChoice,
    pub closing: bool,
    pub company: Uuid,
    pub cue: String,
}

fn readable_request(bytes: &[u8], account: Account) -> NativeResult<Request> {
    let request = canonical_request(bytes)?;
    let custody = account.custody();
    if !custody.entry.valid()
        || request.lineage != custody.lineage
        || !request.readable_by(custody.entry)
    {
        return Err(DecisionUnavailable);
    }
    Ok(request)
}

/// Decode a candidate on the applicable retained list. The data returned
/// here has no write, capture, or original-receipt authority.
pub(crate) fn inspect_original(bytes: &[u8], account: Account) -> NativeResult<RequestFacts> {
    let request = readable_request(bytes, account)?;
    Ok(RequestFacts {
        scope: DecisionScopeChoice::from_scope(request.scope),
        closing: matches!(request.action, Action::Close(_)),
        company: request.evidence.employer.0,
        cue: request.evidence.cue,
    })
}

#[cfg(test)]
pub(crate) fn check_original(
    rows: &PreparedRows<'_>,
    owner: &(impl HeldAccount + ?Sized),
    bytes: &[u8],
) -> NativeResult<Option<Receipt>> {
    passive_ledger(rows, owner)?.check_original(owner, bytes)
}

#[cfg(test)]
pub(crate) fn shelf(
    rows: &PreparedRows<'_>,
    owner: &(impl HeldAccount + ?Sized),
    cursor: Option<&ShelfCursor>,
) -> NativeResult<Shelf> {
    passive_ledger(rows, owner)?.shelf(owner, cursor)
}

/// Internal comparison for an independently verified employer in one passive
/// snapshot. Its result has no delivery authority.
pub(super) fn with_history<T>(
    rows: &PreparedRows<'_>,
    owner: &(impl HeldAccount + ?Sized),
    source: SourceId,
    employer: &EmployerResolution,
    project: impl FnOnce(&CurrentEvidence<'_>) -> T,
) -> NativeResult<T> {
    if !passive(rows)? {
        return Err(DecisionUnavailable);
    }
    let account = held_account(owner)?;
    let result = project_prepared_history(Some(rows), account, source, employer, false, project)?;
    revalidate(owner, account, None)?;
    Ok(result)
}

fn project_prepared_history<T>(
    rows: Option<&PreparedRows<'_>>,
    account: Account,
    source: SourceId,
    employer: &EmployerResolution,
    allow_fresh: bool,
    project: impl FnOnce(&CurrentEvidence<'_>) -> T,
) -> NativeResult<T> {
    let verified = verified_for(source, employer)?;
    let custody = account.custody();
    let ledger = rows.map(|rows| load(rows, custody)).transpose()?.flatten();
    let ledger = match ledger {
        Some(ledger) => ledger,
        None if allow_fresh && account.availability == StoreAvailability::Fresh => {
            Ledger::default()
        }
        None => return Err(DecisionUnavailable),
    };
    Ok(project_history(
        custody, &ledger, source, employer, verified, project,
    )?)
}
