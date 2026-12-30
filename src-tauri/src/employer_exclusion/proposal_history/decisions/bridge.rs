//! Borrow the native account's qualified handle. These types have no IPC or
//! filesystem entry, and possession of frozen bytes conveys no authority.
use super::*;
use std::cell::Cell;

const SHELF_PAGE: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StoreAvailability {
    Fresh,
    Established,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Account {
    pub applicant: Uuid,
    pub workspace: Uuid,
    pub lineage: Uuid,
    pub enrollment: Uuid,
    pub selection: Uuid,
    pub entry: Uuid,
    pub goal: Uuid,
    pub availability: StoreAvailability,
}

impl Account {
    fn custody(self) -> Custody {
        Custody {
            entry: LiveEntry {
                goal: OwnedGoal {
                    owner: Owner {
                        applicant: ApplicantId(self.applicant),
                        workspace: WorkspaceId(self.workspace),
                    },
                    goal: GoalId(self.goal),
                },
                enrollment: EnrollmentGeneration(self.enrollment),
                selection: SelectionGeneration(self.selection),
                entry: EntryGeneration(self.entry),
            },
            lineage: LineageId(self.lineage),
            availability: match self.availability {
                StoreAvailability::Fresh => Availability::Fresh,
                StoreAvailability::Established => Availability::Established,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Intent {
    LiveReview,
    RetainedOriginal,
}

pub(crate) trait HeldAccount {
    /// Check actual physical custody, recovery and live owner generations for
    /// this borrowed connection. Passive handles must be genuinely read-only.
    fn current(&self, connection: &Connection) -> Option<Account>;

    /// Compare the exact frozen intent bytes to separately retained native
    /// state for this connection. The two forms of authority are independent.
    fn holds_intent(&self, connection: &Connection, intent: Intent, bytes: &[u8]) -> bool;
}

pub(crate) struct VerifiedEmployerEvidence {
    pub account: Account,
    pub company: Uuid,
    pub association: Uuid,
    pub observation: Uuid,
    pub observed_at: OffsetDateTime,
    pub cue: String,
}

pub(crate) trait EmployerEvidence {
    /// Supply the selected original goal association and its verified company
    /// identity, bound to this live account and held separately from the ledger.
    fn verified(
        &self,
        connection: &Connection,
        account: &Account,
    ) -> Option<VerifiedEmployerEvidence>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DecisionUnavailable;
type NativeResult<T> = std::result::Result<T, DecisionUnavailable>;
impl From<Unavailable> for DecisionUnavailable {
    fn from(_: Unavailable) -> Self {
        Self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DecisionScopeChoice {
    ThisGoal,
    AllGoals,
}
impl DecisionScopeChoice {
    fn native(self, goal: GoalId) -> Scope {
        match self {
            Self::ThisGoal => Scope::Goal(goal),
            Self::AllGoals => Scope::ApplicantWide,
        }
    }
    fn from_scope(scope: Scope) -> Self {
        match scope {
            Scope::Goal(_) => Self::ThisGoal,
            Scope::ApplicantWide => Self::AllGoals,
        }
    }
}

struct OwnerAdapter<'a, T: ?Sized>(&'a T);
impl<T: HeldAccount + ?Sized> HeldOwner for OwnerAdapter<'_, T> {
    fn current(&self, connection: &Connection) -> Option<Custody> {
        self.0.current(connection).map(Account::custody)
    }
    fn holds_review(&self, connection: &Connection, request: &Request) -> bool {
        self.holds(connection, request, Intent::LiveReview)
    }
    fn holds_original(&self, connection: &Connection, request: &Request) -> bool {
        self.holds(connection, request, Intent::RetainedOriginal)
    }
}
impl<T: HeldAccount + ?Sized> OwnerAdapter<'_, T> {
    fn holds(&self, connection: &Connection, request: &Request, intent: Intent) -> bool {
        request_bytes(request).is_ok_and(|bytes| self.0.holds_intent(connection, intent, &bytes))
    }
}

fn request_bytes(request: &Request) -> Result<Vec<u8>> {
    if !request.valid() {
        return Err(Unavailable);
    }
    let bytes = serde_json::to_vec(request).map_err(|_| Unavailable)?;
    if bytes.len() > MAX_RECORD_BYTES {
        return Err(Unavailable);
    }
    Ok(bytes)
}

pub(crate) struct FrozenRequest {
    request: Request,
    bytes: Vec<u8>,
    attempted: Cell<bool>,
}
impl FrozenRequest {
    fn new(request: Request) -> NativeResult<Self> {
        let bytes = request_bytes(&request)?;
        Ok(Self {
            request,
            bytes,
            attempted: Cell::new(false),
        })
    }
    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

pub(crate) fn freeze_exclusion(
    connection: &Connection,
    owner: &(impl HeldAccount + ?Sized),
    supplier: &(impl EmployerEvidence + ?Sized),
    scope: DecisionScopeChoice,
) -> NativeResult<FrozenRequest> {
    let account = owner.current(connection).ok_or(DecisionUnavailable)?;
    let evidence = supplier
        .verified(connection, &account)
        .ok_or(DecisionUnavailable)?;
    if evidence.account != account || owner.current(connection) != Some(account) {
        return Err(DecisionUnavailable);
    }
    freeze_verified(account, evidence, scope)
}

fn freeze_verified(
    account: Account,
    evidence: VerifiedEmployerEvidence,
    scope: DecisionScopeChoice,
) -> NativeResult<FrozenRequest> {
    let custody = account.custody();
    let source = SourceId(evidence.association);
    let employer = EmployerResolution::Verified(VerifiedEmployer {
        employer: EmployerId(evidence.company),
        source,
        verification: VerificationId(evidence.observation),
        _observed_at: evidence.observed_at,
    });
    FrozenRequest::new(Request::review(
        RequestId(Uuid::new_v4()),
        custody,
        &employer,
        source,
        &evidence.cue,
        scope.native(custody.entry.goal.goal),
        Action::Open,
    )?)
}

pub(crate) fn freeze_reinstatement(
    connection: &Connection,
    owner: &(impl HeldAccount + ?Sized),
    row: &DecisionRow,
) -> NativeResult<FrozenRequest> {
    let custody = held(&OwnerAdapter(owner), connection)?;
    freeze_closure(custody, row)
}

fn freeze_closure(custody: Custody, row: &DecisionRow) -> NativeResult<FrozenRequest> {
    if custody != row.issued
        || row.closure_bytes.is_some()
        || !row.original.readable_by(custody.entry)
    {
        return Err(DecisionUnavailable);
    }
    FrozenRequest::new(Request {
        id: RequestId(Uuid::new_v4()),
        entry: custody.entry,
        lineage: custody.lineage,
        evidence: row.original.evidence.clone(),
        scope: row.original.scope,
        action: Action::Close(row.target),
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReceiptOutcome {
    Excluded,
    AlreadyExcluded,
    Reinstated,
    Superseded,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RemainingCoverage {
    pub all_goals: bool,
    pub this_goal: bool,
}

pub(crate) struct DecisionRow {
    issued: Custody,
    target: DecisionId,
    original: Request,
    original_bytes: Vec<u8>,
    closure_bytes: Option<Vec<u8>>,
    pub scope: DecisionScopeChoice,
    pub active: bool,
    pub cue: String,
    pub observed_at: String,
    pub excluded_at: String,
    pub reinstated_at: Option<String>,
    pub coverage: RemainingCoverage,
}
impl DecisionRow {
    /// Recover the publisher from the originally reviewed exclusion only.
    /// An applicant-wide decision from a different goal cannot lend its association.
    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    pub(crate) fn original_publisher(&self, account: Account) -> Option<(Uuid, Uuid, Uuid)> {
        let custody = account.custody();
        let original = &self.original;
        if self.issued != custody
            || !original.readable_by(custody.entry)
            || original.entry.goal != custody.entry.goal
            || original.lineage != custody.lineage
            || original.action != Action::Open
        {
            return None;
        }
        let evidence = &original.evidence;
        Some((
            evidence.employer.0,
            evidence.source.0,
            evidence.verification.0,
        ))
    }

    pub(crate) fn original_request(&self) -> &[u8] {
        &self.original_bytes
    }
    pub(crate) fn closure_request(&self) -> Option<&[u8]> {
        self.closure_bytes.as_deref()
    }
}

pub(crate) struct Receipt {
    pub outcome: ReceiptOutcome,
    pub committed_at: String,
    pub decision: DecisionRow,
}

fn row(
    original: Recorded,
    closure: Option<Recorded>,
    issued: Custody,
    coverage: RemainingCoverage,
) -> Result<DecisionRow> {
    let original_bytes = request_bytes(&original.request)?;
    let closure_bytes = closure
        .as_ref()
        .map(|record| request_bytes(&record.request))
        .transpose()?;
    Ok(DecisionRow {
        issued,
        target: original.outcome.decision(),
        scope: DecisionScopeChoice::from_scope(original.request.scope),
        active: closure.is_none(),
        cue: original.request.evidence.cue.clone(),
        observed_at: original.request.evidence.observed_at.clone(),
        excluded_at: original.committed_at,
        reinstated_at: closure.map(|record| record.committed_at),
        original: original.request,
        original_bytes,
        closure_bytes,
        coverage,
    })
}

fn project_receipt(check: Check, issued: Custody) -> NativeResult<Option<Receipt>> {
    let Check::Recorded(recovery) = check else {
        return Ok(None);
    };
    let outcome = match recovery.original.outcome {
        Outcome::Opened(_) => ReceiptOutcome::Excluded,
        Outcome::AlreadyExcluded(_) => ReceiptOutcome::AlreadyExcluded,
        Outcome::Reinstated(_) => ReceiptOutcome::Reinstated,
        Outcome::Superseded(_) => ReceiptOutcome::Superseded,
    };
    Ok(Some(Receipt {
        outcome,
        committed_at: recovery.original.committed_at,
        decision: row(
            recovery.decision.original,
            recovery.decision.closure,
            issued,
            RemainingCoverage {
                all_goals: recovery.applicant_excluded,
                this_goal: recovery.goal_excluded,
            },
        )?,
    }))
}

pub(crate) fn submit(
    connection: &mut Connection,
    owner: &(impl HeldAccount + ?Sized),
    request: &FrozenRequest,
    clock: impl FnOnce() -> OffsetDateTime,
) -> NativeResult<Option<Receipt>> {
    if request.attempted.replace(true) {
        return Err(DecisionUnavailable);
    }
    let adapter = OwnerAdapter(owner);
    let issued = held(&adapter, connection)?;
    let result = super::submit(connection, &adapter, &request.request, clock)?;
    let current = check(&adapter, connection, issued)?;
    if !adapter.holds_review(connection, &request.request) {
        return Err(DecisionUnavailable);
    }
    project_receipt(result, current)
}

pub(crate) fn check_original(
    connection: &mut Connection,
    owner: &(impl HeldAccount + ?Sized),
    bytes: &[u8],
) -> NativeResult<Option<Receipt>> {
    let request = canonical_request(bytes)?;
    let adapter = OwnerAdapter(owner);
    let issued = held(&adapter, connection)?;
    let result = super::check_original(connection, &adapter, &request)?;
    let current = check(&adapter, connection, issued)?;
    if !adapter.holds_original(connection, &request) {
        return Err(DecisionUnavailable);
    }
    project_receipt(result, current)
}

fn canonical_request(bytes: &[u8]) -> NativeResult<Request> {
    if bytes.is_empty() || bytes.len() > MAX_RECORD_BYTES {
        return Err(DecisionUnavailable);
    }
    let request: Request = serde_json::from_slice(bytes).map_err(|_| DecisionUnavailable)?;
    if request_bytes(&request)?.as_slice() != bytes {
        return Err(DecisionUnavailable);
    }
    Ok(request)
}

pub(crate) struct ShelfCursor {
    issued: Custody,
    revision: u64,
    snapshot: [u8; 32],
    before: Revision,
}
pub(crate) struct Shelf {
    pub rows: Vec<DecisionRow>,
    pub next: Option<ShelfCursor>,
}

pub(crate) fn shelf(
    connection: &mut Connection,
    owner: &(impl HeldAccount + ?Sized),
    cursor: Option<&ShelfCursor>,
) -> NativeResult<Shelf> {
    Ok(with_read(
        connection,
        &OwnerAdapter(owner),
        |_, _| Ok(()),
        |snapshot, issued, ledger| project_shelf(snapshot, issued, ledger.as_ref(), cursor),
    )?)
}

fn project_shelf(
    snapshot: &impl DecisionRows,
    issued: Custody,
    ledger: Option<&Ledger>,
    cursor: Option<&ShelfCursor>,
) -> Result<Shelf> {
    let Some(ledger) = ledger else {
        return if cursor.is_none() {
            Ok(Shelf {
                rows: Vec::new(),
                next: None,
            })
        } else {
            Err(Unavailable)
        };
    };
    let policy = serde_json::to_vec(&ledger.requests.values().collect::<Vec<_>>())
        .map_err(|_| Unavailable)?;
    let identity: [u8; 32] = Sha256::digest(policy).into();
    if cursor.is_some_and(|cursor| {
        cursor.issued != issued || cursor.revision != ledger.revision || cursor.snapshot != identity
    }) {
        return Err(Unavailable);
    }
    let goal = issued.entry.goal;
    let mut applicable: Vec<_> = ledger
        .decisions
        .values()
        .filter(|decision| {
            let scope = decision.original.scope;
            scope.owner == goal.owner
                && (scope.scope == Scope::ApplicantWide || scope.scope == Scope::Goal(goal.goal))
                && cursor.is_none_or(|cursor| decision.original.revision < cursor.before)
        })
        .collect();
    applicable.sort_unstable_by_key(|decision| std::cmp::Reverse(decision.original.revision));
    let rows = applicable
        .iter()
        .take(SHELF_PAGE)
        .map(|decision| {
            let original = read_record(snapshot, decision.original)?;
            let closure = decision
                .closure
                .map(|fact| read_record(snapshot, fact))
                .transpose()?;
            let (all_goals, this_goal) = ledger.active_scopes(decision.original.scope, goal.goal);
            row(
                original,
                closure,
                issued,
                RemainingCoverage {
                    all_goals,
                    this_goal,
                },
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let next = if applicable.len() > SHELF_PAGE {
        Some(ShelfCursor {
            issued,
            revision: ledger.revision,
            snapshot: identity,
            before: applicable[SHELF_PAGE - 1].original.revision,
        })
    } else {
        None
    };
    Ok(Shelf { rows, next })
}

#[cfg(target_os = "linux")]
pub(crate) mod prepared;

#[cfg(all(test, target_os = "linux"))]
mod prepared_tests;
