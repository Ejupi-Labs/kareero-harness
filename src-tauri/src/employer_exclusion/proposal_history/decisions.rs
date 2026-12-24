//! The native owner lends an already qualified connection and live authority.
//! This component neither opens a profile nor establishes physical custody.
use super::*;
use rusqlite::{Connection, MAIN_DB, OptionalExtension, Params, Row, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, time::Duration};
use time::{UtcOffset, format_description::well_known::Rfc3339};

const VERSION: i64 = 1;
// Above the ordinary allowance, each new operation must close an active
// decision. At most one such decision can have been opened per ordinary operation.
const ORDINARY_OPERATION_LIMIT: usize = 8192;
const MAX_OPERATIONS: usize = 2 * ORDINARY_OPERATION_LIMIT;
const MAX_RECORD_BYTES: usize = 4096;
const MAX_CUE_BYTES: usize = 256;
const META: &str = "CREATE TABLE employer_exclusion_meta (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), version INTEGER NOT NULL,
    workspace TEXT NOT NULL, applicant TEXT NOT NULL, lineage TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK(revision>=0), operations INTEGER NOT NULL CHECK(operations>=0)
) STRICT";
const EVENTS: &str = "CREATE TABLE employer_exclusion_events (
    sequence INTEGER PRIMARY KEY CHECK(sequence>0), request TEXT NOT NULL UNIQUE,
    workspace TEXT NOT NULL, applicant TEXT NOT NULL, lineage TEXT NOT NULL,
    employer TEXT NOT NULL, origin_goal TEXT NOT NULL, scope_goal TEXT,
    action TEXT NOT NULL, target TEXT, outcome TEXT NOT NULL, decision TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK(revision>0),
    fact_digest BLOB NOT NULL CHECK(length(fact_digest)=32),
    receipt_digest BLOB NOT NULL CHECK(length(receipt_digest)=32),
    record TEXT NOT NULL CHECK(length(CAST(record AS BLOB)) BETWEEN 1 AND 4096)
) STRICT";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Availability {
    Fresh,
    Established,
}

/// Supplied evidence from the owner, not inferred from SQLite or an ID.
/// The borrowing guard holds enrollment, selection, entry and original file
/// custody independently, including recovery and exclusion of replacement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Custody {
    entry: LiveEntry,
    lineage: LineageId,
    availability: Availability,
}

trait HeldOwner {
    /// A check over this actual connection. The owner must refuse when physical
    /// custody, transaction recovery, or any of the live generations is uncertain.
    /// Before lending either handle the owner establishes a dedicated, recovered
    /// DELETE-journal original with no possible sidecar creation or recovery on
    /// passive open. These facts cannot be established by a SQLite query here.
    fn current(&self, connection: &Connection) -> Option<Custody>;
    /// Confirm the exact original native review is still the frozen intent for
    /// this request, including an intent which has no durable outcome yet.
    fn holds_review(&self, connection: &Connection, request: &Request) -> bool;
    /// The current owner has retained the exact original native intent, even
    /// when its outcome is missing. This is separate from an obsolete review
    /// and never gives authority to submit it again.
    fn holds_original(&self, connection: &Connection, request: &Request) -> bool;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Unavailable;
type Result<T> = std::result::Result<T, Unavailable>;
impl From<rusqlite::Error> for Unavailable {
    fn from(_: rusqlite::Error) -> Self {
        Self
    }
}

trait DecisionRows {
    fn execute(&self, sql: &str, params: impl Params) -> rusqlite::Result<usize>;

    fn query_row<T>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T>;

    fn read_events(&self, count: i64, custody: Custody, ledger: &mut Ledger) -> Result<()>;
}

impl DecisionRows for Connection {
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
        let sql = format!("{EVENT_FACTS} ORDER BY sequence LIMIT ?1");
        let mut statement = self.prepare(&sql)?;
        let mut rows =
            statement.query([i64::try_from(MAX_OPERATIONS + 1).map_err(|_| Unavailable)?])?;
        while let Some(row) = rows.next()? {
            ledger.read_fact(row, count, custody)?;
        }
        Ok(())
    }
}

impl DecisionRows for rusqlite::Transaction<'_> {
    fn execute(&self, sql: &str, params: impl Params) -> rusqlite::Result<usize> {
        Connection::execute(self, sql, params)
    }

    fn query_row<T>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        Connection::query_row(self, sql, params, read)
    }

    fn read_events(&self, count: i64, custody: Custody, ledger: &mut Ledger) -> Result<()> {
        Connection::read_events(self, count, custody, ledger)
    }
}

fn held(owner: &impl HeldOwner, connection: &Connection) -> Result<Custody> {
    let evidence = owner.current(connection).ok_or(Unavailable)?;
    if !evidence.entry.valid() || !evidence.lineage.valid() {
        return Err(Unavailable);
    }
    Ok(evidence)
}

fn check(owner: &impl HeldOwner, connection: &Connection, original: Custody) -> Result<Custody> {
    let current = held(owner, connection)?;
    if current.entry != original.entry || current.lineage != original.lineage {
        return Err(Unavailable);
    }
    // Fresh can become established after the first write. It must never revert.
    if original.availability == Availability::Established
        && current.availability != Availability::Established
    {
        return Err(Unavailable);
    }
    Ok(current)
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct RequestId(Uuid);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct IdentityEvidence {
    employer: EmployerId,
    source: SourceId,
    verification: VerificationId,
    observed_at: String,
    cue: String,
}

fn date(value: OffsetDateTime) -> Result<String> {
    value
        .checked_to_offset(UtcOffset::UTC)
        .ok_or(Unavailable)?
        .format(&Rfc3339)
        .map_err(|_| Unavailable)
}

fn valid_date(text: &str) -> bool {
    OffsetDateTime::parse(text, &Rfc3339)
        .ok()
        .and_then(|value| date(value).ok())
        .as_deref()
        == Some(text)
}

impl IdentityEvidence {
    fn valid(&self) -> bool {
        self.employer.valid()
            && self.source.valid()
            && self.verification.valid()
            && valid_date(&self.observed_at)
            && !self.cue.trim().is_empty()
            && self.cue.len() <= MAX_CUE_BYTES
            && !self.cue.chars().any(char::is_control)
    }

    fn freeze(resolution: &EmployerResolution, source: SourceId, cue: &str) -> Result<Self> {
        let EmployerResolution::Verified(employer) = resolution else {
            return Err(Unavailable);
        };
        if !employer.valid_for(source) || cue.len() > MAX_CUE_BYTES {
            return Err(Unavailable);
        }
        let evidence = Self {
            employer: employer.employer,
            source,
            verification: employer.verification,
            observed_at: date(employer._observed_at)?,
            cue: cue.to_owned(),
        };
        if !evidence.valid() {
            return Err(Unavailable);
        }
        Ok(evidence)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
enum Action {
    Open,
    Close(DecisionId),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: RequestId,
    entry: LiveEntry,
    lineage: LineageId,
    evidence: IdentityEvidence,
    scope: Scope,
    action: Action,
}

impl Request {
    fn review(
        id: RequestId,
        custody: Custody,
        resolution: &EmployerResolution,
        source: SourceId,
        cue: &str,
        scope: Scope,
        action: Action,
    ) -> Result<Self> {
        let request = Self {
            id,
            entry: custody.entry,
            lineage: custody.lineage,
            evidence: IdentityEvidence::freeze(resolution, source, cue)?,
            scope,
            action,
        };
        if !request.valid() {
            return Err(Unavailable);
        }
        Ok(request)
    }

    fn valid(&self) -> bool {
        !self.id.0.is_nil()
            && self.entry.valid()
            && self.lineage.valid()
            && self.evidence.valid()
            && match self.scope {
                Scope::ApplicantWide => true,
                Scope::Goal(goal) => goal == self.entry.goal.goal,
            }
            && match self.action {
                Action::Open => true,
                Action::Close(decision) => decision.valid(),
            }
    }

    fn decision_scope(&self) -> DecisionScope {
        DecisionScope {
            owner: self.entry.goal.owner,
            employer: self.evidence.employer,
            scope: self.scope,
        }
    }

    fn readable_by(&self, entry: LiveEntry) -> bool {
        self.valid()
            && self.entry.goal.owner == entry.goal.owner
            && match self.scope {
                Scope::ApplicantWide => true,
                Scope::Goal(goal) => goal == entry.goal.goal,
            }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
enum Outcome {
    Opened(DecisionId),
    AlreadyExcluded(DecisionId),
    Reinstated(DecisionId),
    Superseded(DecisionId),
}

impl Outcome {
    fn decision(self) -> DecisionId {
        match self {
            Self::Opened(id)
            | Self::AlreadyExcluded(id)
            | Self::Reinstated(id)
            | Self::Superseded(id) => id,
        }
    }

    fn changes_policy(self) -> bool {
        matches!(self, Self::Opened(_) | Self::Reinstated(_))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Recorded {
    request: Request,
    outcome: Outcome,
    revision: Revision,
    committed_at: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DecisionRecord {
    original: Recorded,
    closure: Option<Recorded>,
}

impl DecisionRecord {
    fn interval(&self) -> Interval {
        PolicyDecision {
            original: Fact::from_record(&self.original),
            closure: self.closure.as_ref().map(Fact::from_record),
        }
        .interval()
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Recovery {
    original: Recorded,
    decision: DecisionRecord,
    currently_excluded: bool,
    applicant_excluded: bool,
    goal_excluded: bool,
}

#[derive(Debug, Eq, PartialEq)]
enum Check {
    // No original committed outcome was proved. A writer may still settle.
    Unconfirmed,
    Recorded(Box<Recovery>),
}

/// The compact journal is sufficient to verify policy ordering without
/// selecting any receipt text or original identity cue.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
struct Fact {
    request: RequestId,
    lineage: LineageId,
    scope: DecisionScope,
    origin_goal: GoalId,
    action: Action,
    outcome: Outcome,
    revision: Revision,
}

impl Fact {
    fn from_record(record: &Recorded) -> Self {
        let request = &record.request;
        Self {
            request: request.id,
            lineage: request.lineage,
            scope: request.decision_scope(),
            origin_goal: request.entry.goal.goal,
            action: request.action,
            outcome: record.outcome,
            revision: record.revision,
        }
    }

    fn valid(self, custody: Custody) -> bool {
        !self.request.0.is_nil()
            && self.lineage == custody.lineage
            && self.scope.owner == custody.entry.goal.owner
            && self.scope.employer.valid()
            && self.origin_goal.valid()
            && self.outcome.decision().valid()
            && match self.scope.scope {
                Scope::ApplicantWide => true,
                Scope::Goal(goal) => goal == self.origin_goal,
            }
            && match self.action {
                Action::Open => true,
                Action::Close(id) => id.valid(),
            }
    }
}

#[derive(Clone, Copy)]
struct PolicyDecision {
    original: Fact,
    closure: Option<Fact>,
}

impl PolicyDecision {
    fn interval(self) -> Interval {
        let decision = self.original.outcome.decision();
        let scope = self.original.scope;
        Interval {
            decision,
            scope,
            opened: self.original.revision,
            closure: self.closure.map(|fact| Closure {
                decision,
                scope,
                revision: fact.revision,
            }),
        }
    }
}

#[derive(Default)]
struct Ledger {
    revision: u64,
    requests: BTreeMap<RequestId, Fact>,
    decisions: BTreeMap<DecisionId, PolicyDecision>,
    active: BTreeMap<DecisionScope, DecisionId>,
    #[cfg(target_os = "linux")]
    head: [u8; 32],
    #[cfg(target_os = "linux")]
    previous_head: [u8; 32],
    #[cfg(target_os = "linux")]
    latest: Option<Fact>,
}

impl Ledger {
    fn apply_event(&mut self, fact: Fact, _event_digest: [u8; 32], custody: Custody) -> Result<()> {
        self.apply(fact, custody)?;
        #[cfg(target_os = "linux")]
        {
            self.previous_head = self.head;
            self.head = Sha256::new()
                .chain_update(b"employer exclusion history v1\0")
                .chain_update(self.head)
                .chain_update(_event_digest)
                .finalize()
                .into();
            self.latest = Some(fact);
        }
        Ok(())
    }

    fn read_fact(&mut self, row: &Row<'_>, count: i64, custody: Custody) -> Result<Fact> {
        let sequence: i64 = row.get(0)?;
        if sequence != i64::try_from(self.requests.len() + 1).map_err(|_| Unavailable)?
            || sequence > count
        {
            return Err(Unavailable);
        }
        let fact = fact_from_row(row)?;
        let digest = read_digest(row, 13)?;
        if fact_digest(sequence, fact, &read_digest(row, 14)?)? != digest {
            return Err(Unavailable);
        }
        self.apply_event(fact, digest, custody)?;
        Ok(fact)
    }

    fn outcome(
        &self,
        scope: DecisionScope,
        action: Action,
        new_decision: DecisionId,
    ) -> Result<Outcome> {
        let count = self.requests.len();
        if count >= MAX_OPERATIONS {
            return Err(Unavailable);
        }
        let outcome = match action {
            Action::Open => match self.active.get(&scope) {
                Some(id) => Ok(Outcome::AlreadyExcluded(*id)),
                None if new_decision.valid() && !self.decisions.contains_key(&new_decision) => {
                    Ok(Outcome::Opened(new_decision))
                }
                None => Err(Unavailable),
            },
            Action::Close(id) => {
                let decision = self.decisions.get(&id).ok_or(Unavailable)?;
                if decision.original.scope != scope {
                    return Err(Unavailable);
                }
                if self.active.get(&scope) == Some(&id) {
                    Ok(Outcome::Reinstated(id))
                } else if decision.closure.is_some() {
                    Ok(Outcome::Superseded(id))
                } else {
                    Err(Unavailable)
                }
            }
        }?;
        if count >= ORDINARY_OPERATION_LIMIT && !matches!(outcome, Outcome::Reinstated(_)) {
            return Err(Unavailable);
        }
        Ok(outcome)
    }

    fn next_revision(&self, outcome: Outcome) -> Result<Revision> {
        let next = self
            .revision
            .checked_add(u64::from(outcome.changes_policy()))
            .ok_or(Unavailable)?;
        i64::try_from(next).map_err(|_| Unavailable)?;
        Ok(Revision(next))
    }

    fn apply(&mut self, fact: Fact, custody: Custody) -> Result<()> {
        if !fact.valid(custody)
            || self.requests.contains_key(&fact.request)
            || self.outcome(fact.scope, fact.action, fact.outcome.decision())? != fact.outcome
            || self.next_revision(fact.outcome)? != fact.revision
        {
            return Err(Unavailable);
        }
        match fact.outcome {
            Outcome::Opened(id) => {
                self.decisions.insert(
                    id,
                    PolicyDecision {
                        original: fact,
                        closure: None,
                    },
                );
                self.active.insert(fact.scope, id);
            }
            Outcome::Reinstated(id) => {
                self.decisions.get_mut(&id).ok_or(Unavailable)?.closure = Some(fact);
                self.active.remove(&fact.scope);
            }
            Outcome::AlreadyExcluded(_) | Outcome::Superseded(_) => {}
        }
        self.revision = fact.revision.0;
        self.requests.insert(fact.request, fact);
        Ok(())
    }

    fn recovery(
        &self,
        connection: &impl DecisionRows,
        request: &Request,
        entry: LiveEntry,
    ) -> Result<Check> {
        if !request.readable_by(entry) {
            return Err(Unavailable);
        }
        let Some(fact) = self.requests.get(&request.id) else {
            return Ok(Check::Unconfirmed);
        };
        if fact.scope != request.decision_scope()
            || fact.lineage != request.lineage
            || fact.origin_goal != request.entry.goal.goal
            || fact.action != request.action
        {
            return Err(Unavailable);
        }
        let record = read_record(connection, *fact)?;
        if record.request != *request {
            return Err(Unavailable);
        }
        let decision = self
            .decisions
            .get(&fact.outcome.decision())
            .ok_or(Unavailable)?;
        let original = if decision.original.request == fact.request {
            record.clone()
        } else {
            read_record(connection, decision.original)?
        };
        let closure = match decision.closure {
            Some(closure) if closure.request == fact.request => Some(record.clone()),
            Some(closure) => Some(read_record(connection, closure)?),
            None => None,
        };
        let (applicant_excluded, goal_excluded) =
            self.active_scopes(request.decision_scope(), entry.goal.goal);
        Ok(Check::Recorded(Box::new(Recovery {
            original: record,
            decision: DecisionRecord { original, closure },
            currently_excluded: applicant_excluded || goal_excluded,
            applicant_excluded,
            goal_excluded,
        })))
    }

    fn active_scopes(&self, scope: DecisionScope, goal: GoalId) -> (bool, bool) {
        (
            self.active.contains_key(&DecisionScope {
                scope: Scope::ApplicantWide,
                ..scope
            }),
            self.active.contains_key(&DecisionScope {
                scope: Scope::Goal(goal),
                ..scope
            }),
        )
    }
}

fn parse_uuid(text: &str) -> Result<Uuid> {
    let id = Uuid::parse_str(text).map_err(|_| Unavailable)?;
    if id.is_nil() || id.to_string() != text {
        return Err(Unavailable);
    }
    Ok(id)
}

fn fixed_text<'row>(row: &'row rusqlite::Row<'_>, column: usize) -> Result<&'row str> {
    let text = row.get_ref(column)?.as_str().map_err(|_| Unavailable)?;
    if text.len() != 36 {
        return Err(Unavailable);
    }
    Ok(text)
}

fn fact_from_row(row: &rusqlite::Row<'_>) -> Result<Fact> {
    let required = |column| parse_uuid(fixed_text(row, column)?);
    let optional = |column| -> Result<Option<Uuid>> {
        if matches!(row.get_ref(column)?, rusqlite::types::ValueRef::Null) {
            Ok(None)
        } else {
            required(column).map(Some)
        }
    };
    let request = RequestId(required(1)?);
    let owner = Owner {
        workspace: WorkspaceId(required(2)?),
        applicant: ApplicantId(required(3)?),
    };
    let lineage = LineageId(required(4)?);
    let employer = EmployerId(required(5)?);
    let origin_goal = GoalId(required(6)?);
    let scope = optional(7)?.map_or(Scope::ApplicantWide, |id| Scope::Goal(GoalId(id)));
    let action_text = row.get_ref(8)?.as_str().map_err(|_| Unavailable)?;
    let action = match (action_text, optional(9)?) {
        ("open", None) => Action::Open,
        ("close", Some(id)) => Action::Close(DecisionId(id)),
        _ => return Err(Unavailable),
    };
    let decision = DecisionId(required(11)?);
    let outcome = match row.get_ref(10)?.as_str().map_err(|_| Unavailable)? {
        "opened" => Outcome::Opened(decision),
        "already" => Outcome::AlreadyExcluded(decision),
        "reinstated" => Outcome::Reinstated(decision),
        "superseded" => Outcome::Superseded(decision),
        _ => return Err(Unavailable),
    };
    Ok(Fact {
        request,
        lineage,
        scope: DecisionScope {
            owner,
            employer,
            scope,
        },
        origin_goal,
        action,
        outcome,
        revision: Revision(u64::try_from(row.get::<_, i64>(12)?).map_err(|_| Unavailable)?),
    })
}

// These independent checks detect accidental changes to the committed compact
// facts and exact receipt, even when the changed values still parse. They do
// not establish protection against replacement, rollback or rewriting both a
// value and its digest; those remain the owner’s custody responsibilities.
fn receipt_digest(encoded: &str) -> [u8; 32] {
    Sha256::new()
        .chain_update(b"employer exclusion receipt v1\0")
        .chain_update(encoded.as_bytes())
        .finalize()
        .into()
}

fn fact_digest(sequence: i64, fact: Fact, receipt: &[u8; 32]) -> Result<[u8; 32]> {
    let encoded = serde_json::to_vec(&fact).map_err(|_| Unavailable)?;
    Ok(Sha256::new()
        .chain_update(b"employer exclusion compact fact v1\0")
        .chain_update(sequence.to_be_bytes())
        .chain_update(receipt)
        .chain_update(encoded)
        .finalize()
        .into())
}

fn read_digest(row: &rusqlite::Row<'_>, column: usize) -> Result<[u8; 32]> {
    row.get_ref(column)?
        .as_blob()
        .map_err(|_| Unavailable)?
        .try_into()
        .map_err(|_| Unavailable)
}

fn decode_record(encoded: &str, expected: &[u8; 32], fact: Fact) -> Result<Recorded> {
    if receipt_digest(encoded) != *expected {
        return Err(Unavailable);
    }
    let record: Recorded = serde_json::from_str(encoded).map_err(|_| Unavailable)?;
    if !record.request.valid()
        || !valid_date(&record.committed_at)
        || Fact::from_record(&record) != fact
        || encode(&record)? != encoded
    {
        return Err(Unavailable);
    }
    Ok(record)
}

fn read_record(connection: &impl DecisionRows, fact: Fact) -> Result<Recorded> {
    connection.query_row(
        "SELECT sequence,fact_digest,receipt_digest,CASE WHEN length(CAST(record AS BLOB)) BETWEEN 1 AND 4096 THEN record END FROM main.employer_exclusion_events WHERE request=?1",
        [fact.request.0.to_string()],
        |row| {
            Ok((|| {
                let sequence: i64 = row.get(0)?;
                let expected = read_digest(row, 2)?;
                if fact_digest(sequence, fact, &expected)? != read_digest(row, 1)? {
                    return Err(Unavailable);
                }
                let encoded = row.get_ref(3)?.as_str().map_err(|_| Unavailable)?;
                decode_record(encoded, &expected, fact)
            })())
        },
    )?
}

fn schema(connection: &impl DecisionRows) -> Result<bool> {
    let sql = "SELECT type,CASE WHEN length(CAST(name AS BLOB))<=128 THEN name END,CASE WHEN length(CAST(sql AS BLOB))<=4096 THEN sql END
        FROM main.sqlite_schema WHERE substr(name, 1, length('employer_exclusion_')) = 'employer_exclusion_'
        OR tbl_name IN ('employer_exclusion_meta','employer_exclusion_events') ORDER BY name LIMIT 1 OFFSET ?1";
    let definitions = (0_i64..4)
        .map(|offset| {
            connection
                .query_row(sql, [offset], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                })
                .optional()
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut definitions = definitions.iter().flatten().peekable();
    if definitions.peek().is_none() {
        return Ok(false);
    }
    let expected = [
        ("table", "employer_exclusion_events", Some(EVENTS)),
        ("table", "employer_exclusion_meta", Some(META)),
        (
            "index",
            "sqlite_autoindex_employer_exclusion_events_1",
            None,
        ),
    ];
    if !definitions
        .map(|(kind, name, sql)| (kind.as_str(), name.as_str(), sql.as_deref()))
        .eq(expected)
    {
        return Err(Unavailable);
    }
    Ok(true)
}

fn initialize(connection: &impl DecisionRows, custody: Custody) -> Result<()> {
    connection.execute(META, [])?;
    connection.execute(EVENTS, [])?;
    let owner = custody.entry.goal.owner;
    connection.execute(
        "INSERT INTO main.employer_exclusion_meta VALUES (1,?1,?2,?3,?4,0,0)",
        params![
            VERSION,
            owner.workspace.0.to_string(),
            owner.applicant.0.to_string(),
            custody.lineage.0.to_string()
        ],
    )?;
    Ok(())
}

const EVENT_FACTS: &str = "SELECT sequence,request,workspace,applicant,lineage,employer,origin_goal,scope_goal,action,target,outcome,decision,revision,fact_digest,receipt_digest
        FROM main.employer_exclusion_events";

fn load(connection: &impl DecisionRows, custody: Custody) -> Result<Option<Ledger>> {
    if !schema(connection)? {
        return if custody.availability == Availability::Fresh {
            Ok(None)
        } else {
            Err(Unavailable)
        };
    }
    if custody.availability != Availability::Established {
        return Err(Unavailable);
    }
    let duplicate: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM main.employer_exclusion_meta LIMIT 1 OFFSET 1)",
        [],
        |row| row.get(0),
    )?;
    if duplicate {
        return Err(Unavailable);
    }
    let (version, workspace, applicant, lineage, revision, count): (
        i64,
        String,
        String,
        String,
        i64,
        i64,
    ) = connection.query_row(
        "SELECT version,CASE WHEN length(CAST(workspace AS BLOB))=36 THEN workspace END,
        CASE WHEN length(CAST(applicant AS BLOB))=36 THEN applicant END,
        CASE WHEN length(CAST(lineage AS BLOB))=36 THEN lineage END,revision,operations
        FROM main.employer_exclusion_meta WHERE singleton=1",
        [],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        },
    )?;
    let owner = custody.entry.goal.owner;
    if version != VERSION
        || workspace != owner.workspace.0.to_string()
        || applicant != owner.applicant.0.to_string()
        || lineage != custody.lineage.0.to_string()
        || revision <= 0
        || count <= 0
        || revision > count
        || usize::try_from(count).map_err(|_| Unavailable)? > MAX_OPERATIONS
    {
        return Err(Unavailable);
    }
    // The complete bounded original sequence is necessary to distinguish an
    // empty history from missing intervals, including non-revision outcomes.
    // The extra row is an overflow sentinel, rejected before decoding its fact.
    let mut ledger = Ledger::default();
    connection.read_events(count, custody, &mut ledger)?;
    if i64::try_from(ledger.requests.len()).map_err(|_| Unavailable)? != count
        || ledger.revision != u64::try_from(revision).map_err(|_| Unavailable)?
    {
        return Err(Unavailable);
    }
    Ok(Some(ledger))
}

fn encode(record: &Recorded) -> Result<String> {
    let encoded = serde_json::to_string(record).map_err(|_| Unavailable)?;
    if encoded.len() > MAX_RECORD_BYTES {
        return Err(Unavailable);
    }
    Ok(encoded)
}

fn append(
    connection: &impl DecisionRows,
    ledger: &mut Ledger,
    custody: Custody,
    request: &Request,
    clock: impl FnOnce() -> OffsetDateTime,
) -> Result<()> {
    let outcome = ledger.outcome(
        request.decision_scope(),
        request.action,
        DecisionId(Uuid::new_v4()),
    )?;
    let record = Recorded {
        request: request.clone(),
        outcome,
        revision: ledger.next_revision(outcome)?,
        committed_at: date(clock())?,
    };
    let previous_revision = i64::try_from(ledger.revision).map_err(|_| Unavailable)?;
    let previous_count = i64::try_from(ledger.requests.len()).map_err(|_| Unavailable)?;
    let encoded = encode(&record)?;
    let fact = Fact::from_record(&record);
    let receipt_hash = receipt_digest(&encoded);
    let fact_hash = fact_digest(previous_count + 1, fact, &receipt_hash)?;
    ledger.apply_event(fact, fact_hash, custody)?;
    let scope_goal = match fact.scope.scope {
        Scope::ApplicantWide => None,
        Scope::Goal(goal) => Some(goal.0.to_string()),
    };
    let (action, target) = match fact.action {
        Action::Open => ("open", None),
        Action::Close(id) => ("close", Some(id.0.to_string())),
    };
    let outcome = match fact.outcome {
        Outcome::Opened(_) => "opened",
        Outcome::AlreadyExcluded(_) => "already",
        Outcome::Reinstated(_) => "reinstated",
        Outcome::Superseded(_) => "superseded",
    };
    connection.execute("INSERT INTO main.employer_exclusion_events VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
        params![previous_count + 1, fact.request.0.to_string(), fact.scope.owner.workspace.0.to_string(), fact.scope.owner.applicant.0.to_string(), fact.lineage.0.to_string(), fact.scope.employer.0.to_string(), fact.origin_goal.0.to_string(), scope_goal, action, target, outcome, fact.outcome.decision().0.to_string(), i64::try_from(fact.revision.0).map_err(|_| Unavailable)?, &fact_hash[..], &receipt_hash[..], encoded])?;
    if connection.execute("UPDATE main.employer_exclusion_meta SET revision=?1,operations=?2 WHERE singleton=1 AND revision=?3 AND operations=?4",
        params![i64::try_from(ledger.revision).map_err(|_| Unavailable)?, previous_count + 1, previous_revision, previous_count])? != 1 {
        return Err(Unavailable);
    }
    Ok(())
}

/// The supplied clock is consulted only for a new committed outcome. The
/// original review remains usable as a passive reference after a lost reply.
fn admit(
    connection: &Connection,
    custody: Custody,
    request: &Request,
    clock: impl FnOnce() -> OffsetDateTime,
) -> Result<Check> {
    if !request.valid() || request.entry != custody.entry || request.lineage != custody.lineage {
        return Err(Unavailable);
    }
    let ledger = load(connection, custody)?;
    Ok(admit_loaded(connection, custody, request, ledger, clock)?.0)
}

fn admit_loaded(
    connection: &impl DecisionRows,
    custody: Custody,
    request: &Request,
    ledger: Option<Ledger>,
    clock: impl FnOnce() -> OffsetDateTime,
) -> Result<(Check, Ledger)> {
    let mut ledger = match ledger {
        Some(ledger) => ledger,
        None if request.action == Action::Open => {
            initialize(connection, custody)?;
            Ledger::default()
        }
        None => return Err(Unavailable),
    };
    if !ledger.requests.contains_key(&request.id) {
        append(connection, &mut ledger, custody, request, clock)?;
    }
    Ok((ledger.recovery(connection, request, custody.entry)?, ledger))
}

fn qualify_connection(connection: &Connection, writable: bool) -> Result<()> {
    // An attached store or TEMP objects, including TEMP triggers on main, could
    // affect the transaction. Only the dedicated main database is qualified.
    let mut statement = connection.prepare("PRAGMA database_list")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        if row.get::<_, String>(1)? != "main" {
            return Err(Unavailable);
        }
    }
    let encoding: String = connection.query_row("PRAGMA main.encoding", [], |row| row.get(0))?;
    if encoding != "UTF-8" {
        return Err(Unavailable);
    }
    let journal: String = connection.query_row("PRAGMA main.journal_mode", [], |row| row.get(0))?;
    if journal != "delete" {
        return Err(Unavailable);
    }
    if writable {
        let sync: i64 = connection.query_row("PRAGMA main.synchronous", [], |row| row.get(0))?;
        if !matches!(sync, 2 | 3) {
            return Err(Unavailable);
        }
    }
    Ok(())
}

fn submit(
    connection: &mut Connection,
    owner: &impl HeldOwner,
    request: &Request,
    clock: impl FnOnce() -> OffsetDateTime,
) -> Result<Check> {
    let custody = held(owner, connection)?;
    if !request.valid()
        || request.entry != custody.entry
        || request.lineage != custody.lineage
        || connection.is_readonly(MAIN_DB)?
        || !owner.holds_review(connection, request)
    {
        return Err(Unavailable);
    }
    // The owner lends a dedicated handle; this replaces its previous busy handler.
    connection.busy_timeout(Duration::from_millis(100))?;
    qualify_connection(connection, true)?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let admission = check(owner, &transaction, custody)?;
    qualify_connection(&transaction, true)?;
    if !owner.holds_review(&transaction, request) {
        return Err(Unavailable);
    }
    let recovery = admit(&transaction, admission, request, clock)?;
    let precommit = check(owner, &transaction, admission)?;
    if !owner.holds_review(&transaction, request) {
        return Err(Unavailable);
    }
    transaction.commit()?;
    check(owner, connection, precommit)?;
    if !owner.holds_review(connection, request) {
        return Err(Unavailable);
    }
    Ok(recovery)
}

/// Reads require a genuinely read-only SQLite handle. A missing original is
/// uncertainty, even when some other request has since won the exact scope.
fn check_original(
    connection: &mut Connection,
    owner: &impl HeldOwner,
    request: &Request,
) -> Result<Check> {
    with_read(
        connection,
        owner,
        |connection, custody| {
            if !request.readable_by(custody.entry)
                || request.lineage != custody.lineage
                || !owner.holds_original(connection, request)
            {
                return Err(Unavailable);
            }
            Ok(())
        },
        |snapshot, custody, ledger| match ledger {
            Some(ledger) => ledger.recovery(snapshot, request, custody.entry),
            None => Ok(Check::Unconfirmed),
        },
    )
}

fn with_read<T>(
    connection: &mut Connection,
    owner: &impl HeldOwner,
    authorize: impl Fn(&Connection, Custody) -> Result<()>,
    project: impl FnOnce(&Connection, Custody, Option<Ledger>) -> Result<T>,
) -> Result<T> {
    let custody = held(owner, connection)?;
    if !connection.is_readonly(MAIN_DB)? {
        return Err(Unavailable);
    }
    authorize(connection, custody)?;
    // The owner lends a dedicated handle; this replaces its previous busy handler.
    connection.busy_timeout(Duration::from_millis(100))?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
    let admission = check(owner, &transaction, custody)?;
    authorize(&transaction, admission)?;
    qualify_connection(&transaction, false)?;
    let ledger = load(&transaction, admission)?;
    let result = project(&transaction, admission, ledger)?;
    let precommit = check(owner, &transaction, admission)?;
    authorize(&transaction, precommit)?;
    transaction.commit()?;
    let disclosure = check(owner, connection, precommit)?;
    authorize(connection, disclosure)?;
    Ok(result)
}

/// Consume the complete pair of applicable histories under one read snapshot
/// and the same owner guard. The policy comparison grants no delivery authority.
fn with_history<T>(
    connection: &mut Connection,
    owner: &impl HeldOwner,
    source: SourceId,
    employer: &EmployerResolution,
    project: impl FnOnce(&CurrentEvidence<'_>) -> T,
) -> Result<T> {
    let verified = verified_for(source, employer)?;
    with_read(
        connection,
        owner,
        |_, _| Ok(()),
        |_, custody, ledger| {
            let ledger = ledger.as_ref().ok_or(Unavailable)?;
            project_history(custody, ledger, source, employer, verified, project)
        },
    )
}

fn verified_for(source: SourceId, employer: &EmployerResolution) -> Result<&VerifiedEmployer> {
    let EmployerResolution::Verified(verified) = employer else {
        return Err(Unavailable);
    };
    if !verified.valid_for(source) {
        return Err(Unavailable);
    }
    Ok(verified)
}

fn project_history<T>(
    custody: Custody,
    ledger: &Ledger,
    source: SourceId,
    employer: &EmployerResolution,
    verified: &VerifiedEmployer,
    project: impl FnOnce(&CurrentEvidence<'_>) -> T,
) -> Result<T> {
    let applicant_scope = DecisionScope {
        owner: custody.entry.goal.owner,
        employer: verified.employer,
        scope: Scope::ApplicantWide,
    };
    let goal_scope = DecisionScope {
        scope: Scope::Goal(custody.entry.goal.goal),
        ..applicant_scope
    };
    let (mut applicant, mut goal) = (Vec::new(), Vec::new());
    for decision in ledger.decisions.values() {
        let interval = decision.interval();
        if interval.scope == applicant_scope {
            applicant.push(interval);
        } else if interval.scope == goal_scope {
            goal.push(interval);
        }
    }
    let interval_count = applicant.len() + goal.len();
    let excess = interval_count.saturating_sub(MAX_INTERVALS);
    let floor = if excess == 0 {
        Revision(0)
    } else {
        // Both scopes share one revision order. Only closures can remove
        // intervals without losing coverage at the resulting floor.
        let mut closures: Vec<_> = applicant
            .iter()
            .chain(&goal)
            .filter_map(|interval| interval.closed())
            .collect();
        closures.sort_unstable();
        *closures.get(excess - 1).ok_or(Unavailable)?
    };
    for intervals in [&mut applicant, &mut goal] {
        intervals.retain(|interval| interval.closed().is_none_or(|closed| closed > floor));
        intervals.sort_unstable_by_key(|interval| interval.opened);
    }
    if applicant.len() + goal.len() != interval_count.min(MAX_INTERVALS) {
        return Err(Unavailable);
    }
    let policy = PolicyRead {
        entry: custody.entry,
        lineage: custody.lineage,
        floor,
        current: Revision(ledger.revision),
    };
    let history = ApplicableHistory {
        applicant: Coverage::Complete {
            read: &policy,
            scope: applicant_scope,
            intervals: &applicant,
        },
        goal: Coverage::Complete {
            read: &policy,
            scope: goal_scope,
            intervals: &goal,
        },
    };
    let evidence = CurrentEvidence {
        requested: &custody.entry,
        held: Some(&custody.entry),
        source,
        employer,
        policy: Some(&policy),
        history: Some(&history),
    };
    Ok(project(&evidence))
}

pub(crate) mod bridge;

#[cfg(test)]
mod tests;
