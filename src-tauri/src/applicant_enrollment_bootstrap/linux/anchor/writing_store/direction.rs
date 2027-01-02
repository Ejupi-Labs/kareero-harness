//! The original applicant's single versioned general direction. A durable
//! intent and its conditional effect are distinct, independently checked rows.
use super::*;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

const MAX_WORDING_SCALARS: usize = 2000;
const MAX_ROW_BYTES: usize = 16 * 1024;
// Every operation contains at least its 16-byte identity in the bounded pair.
const MAX_ROWS: u64 = MAX_PAIR_BYTES / 16;
const OPERATION_DOMAIN: &[u8] = b"kareero-writing-operation-v1";
const INTENT_DOMAIN: &[u8] = b"kareero-writing-intent-v1";
const REVISION_DOMAIN: &[u8] = b"kareero-writing-revision-v1";
const GENESIS_DOMAIN: &[u8] = b"kareero-writing-genesis-v1";
const LEDGER_DOMAIN: &[u8] = b"kareero-writing-ledger-v1";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DirectionContent {
    pub(crate) wording: String,
    pub(crate) languages: Vec<String>,
}

impl DirectionContent {
    fn valid(&self) -> bool {
        !self.wording.trim().is_empty()
            && self.wording.chars().count() <= MAX_WORDING_SCALARS
            && !self
                .wording
                .chars()
                .any(|character| character.is_control() && character != '\n')
            && match self.languages.as_slice() {
                [language] => matches!(language.as_str(), "it" | "fr-CH"),
                [first, second] => first == "it" && second == "fr-CH",
                _ => false,
            }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum DirectionAction {
    Save(DirectionContent),
    Revise {
        direction: Uuid,
        content: DirectionContent,
    },
    Withdraw {
        direction: Uuid,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DirectionIntent {
    pub(crate) operation: Uuid,
    pub(crate) expected_base: u64,
    pub(crate) action: DirectionAction,
}

impl DirectionIntent {
    pub(super) fn valid(&self) -> bool {
        !self.operation.is_nil()
            && self.expected_base < i64::MAX as u64
            && match &self.action {
                DirectionAction::Save(content) => content.valid(),
                DirectionAction::Revise { direction, content } => {
                    !direction.is_nil() && content.valid()
                }
                DirectionAction::Withdraw { direction } => !direction.is_nil(),
            }
    }

    fn applies_to(&self, current: Option<&DirectionRevision>) -> bool {
        self.expected_base == current.map_or(0, |revision| revision.revision)
            && match (&self.action, current) {
                (DirectionAction::Save(_), None) => true,
                (DirectionAction::Save(_), Some(revision)) => {
                    revision.state == DirectionRevisionState::Withdrawn
                }
                (
                    DirectionAction::Revise { direction, .. }
                    | DirectionAction::Withdraw { direction },
                    Some(revision),
                ) => {
                    revision.state == DirectionRevisionState::Confirmed
                        && &revision.direction == direction
                }
                _ => false,
            }
    }

    pub(super) fn digest(&self, scope: &[u8; 32]) -> Result<[u8; 32], PrivateStoreUnavailable> {
        Ok(bound_digest(INTENT_DOMAIN, scope, &encode(self)?))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum DirectionRevisionState {
    Confirmed,
    Withdrawn,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum DirectionActor {
    Applicant,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DirectionRevision {
    pub(crate) direction: Uuid,
    pub(crate) revision: u64,
    pub(crate) predecessor: u64,
    pub(crate) operation: Uuid,
    pub(crate) state: DirectionRevisionState,
    pub(crate) content: Option<DirectionContent>,
    pub(crate) actor: DirectionActor,
    pub(crate) confirmed_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DirectionReceipt {
    pub(crate) intent: DirectionIntent,
    pub(crate) revision: DirectionRevision,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum WritingStoreState {
    Open,
    OperationUnconfirmed,
    Source(DirectionRevision),
    /// One entry for each asked revision, none where it is not recorded.
    Sources(Vec<Option<DirectionRevision>>),
    Settled {
        receipt: DirectionReceipt,
        current: DirectionRevision,
    },
    Pending {
        intent: DirectionIntent,
        current: Option<DirectionRevision>,
    },
    Conflict {
        intent: DirectionIntent,
        current: Option<DirectionRevision>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WritingStoreSnapshot {
    pub(crate) current: Option<DirectionRevision>,
    pub(crate) previous: Vec<DirectionRevision>,
    pub(crate) pending: Option<DirectionIntent>,
    pub(crate) recent_change: Option<DirectionIntent>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WritingStoreObservation {
    pub(crate) applicant_label: String,
    pub(crate) outcome: WritingStoreState,
    pub(crate) snapshot: WritingStoreSnapshot,
}

pub(super) enum Query {
    Open,
    #[cfg(test)]
    Check(Uuid),
    Source {
        direction: Uuid,
        revision: u64,
    },
    Replay(DirectionIntent),
    /// Several recorded revisions, each by direction and revision number.
    Sources(Vec<(Uuid, u64)>),
}

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum OperationOutcome {
    Pending,
    Settled(u64),
    Conflict(u64),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OperationRecord {
    intent: DirectionIntent,
    outcome: OperationOutcome,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RevisionRecord {
    source: DirectionRevision,
    previous_digest: [u8; 32],
    intent_digest: [u8; 32],
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>, PrivateStoreUnavailable> {
    let bytes = serde_json::to_vec(value).map_err(|_| PrivateStoreUnavailable)?;
    if bytes.is_empty() || bytes.len() > MAX_ROW_BYTES {
        return Err(PrivateStoreUnavailable);
    }
    Ok(bytes)
}

fn bound_digest(domain: &[u8], scope: &[u8; 32], bytes: &[u8]) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(domain);
    digest.update(scope);
    digest.update(bytes);
    digest.finalize().into()
}

fn decode<T: DeserializeOwned + Serialize>(
    domain: &[u8],
    scope: &[u8; 32],
    bytes: &[u8],
    expected: &[u8],
) -> Result<T, PrivateStoreUnavailable> {
    if bytes.is_empty()
        || bytes.len() > MAX_ROW_BYTES
        || expected != bound_digest(domain, scope, bytes).as_slice()
    {
        return Err(PrivateStoreUnavailable);
    }
    let value: T = serde_json::from_slice(bytes).map_err(|_| PrivateStoreUnavailable)?;
    if encode(&value)?.as_slice() != bytes {
        return Err(PrivateStoreUnavailable);
    }
    Ok(value)
}

pub(super) struct Ledger {
    operations: BTreeMap<Uuid, OperationRecord>,
    revisions: Vec<DirectionRevision>,
    head_digest: [u8; 32],
    // The head digest before the latest revision.
    previous_head_digest: [u8; 32],
}

/// How the ledger is put back to what it was before one recorded operation step.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum OperationStep {
    Reservation,
    Settlement,
}

impl Ledger {
    fn head(&self) -> Option<&DirectionRevision> {
        self.revisions.last()
    }

    fn revision(&self, revision: u64) -> Option<&DirectionRevision> {
        self.revisions
            .get(usize::try_from(revision.checked_sub(1)?).ok()?)
    }

    pub(super) fn fingerprint(
        &self,
        scope: &[u8; 32],
    ) -> Result<[u8; 32], PrivateStoreUnavailable> {
        ledger_digest(
            scope,
            self.revisions.len(),
            self.head_digest,
            &self.operations.iter().collect::<Vec<_>>(),
        )
    }

    /// The fingerprint this ledger had before the given step of one operation:
    /// without its reservation, or with it still pending and no successor.
    pub(super) fn fingerprint_before(
        &self,
        operation: Uuid,
        step: OperationStep,
        scope: &[u8; 32],
    ) -> Result<[u8; 32], PrivateStoreUnavailable> {
        let record = self
            .operations
            .get(&operation)
            .ok_or(PrivateStoreUnavailable)?;
        let mut revisions = self.revisions.len();
        let mut head_digest = self.head_digest;
        let pending = OperationRecord {
            intent: record.intent.clone(),
            outcome: OperationOutcome::Pending,
        };
        match (step, record.outcome) {
            (OperationStep::Reservation, OperationOutcome::Pending)
            | (OperationStep::Settlement, OperationOutcome::Conflict(_)) => {}
            (OperationStep::Settlement, OperationOutcome::Settled(revision))
                if revision == revisions as u64 =>
            {
                revisions -= 1;
                head_digest = self.previous_head_digest;
            }
            _ => return Err(PrivateStoreUnavailable),
        }
        let operations = self
            .operations
            .iter()
            .filter_map(|(id, record)| {
                if *id != operation {
                    Some((id, record))
                } else {
                    (step == OperationStep::Settlement).then_some((id, &pending))
                }
            })
            .collect::<Vec<_>>();
        ledger_digest(scope, revisions, head_digest, &operations)
    }

    pub(super) fn recorded_intent(&self, operation: Uuid) -> Option<&DirectionIntent> {
        self.operations.get(&operation).map(|record| &record.intent)
    }

    pub(super) fn operation_count(&self) -> usize {
        self.operations.len()
    }

    pub(super) fn operation_proof(
        &self,
        operation: Uuid,
        scope: &[u8; 32],
    ) -> Result<([u8; 32], OperationOutcome), PrivateStoreUnavailable> {
        let record = self
            .operations
            .get(&operation)
            .ok_or(PrivateStoreUnavailable)?;
        Ok((record.intent.digest(scope)?, record.outcome))
    }

    pub(super) fn snapshot(
        &self,
        pending: Option<Uuid>,
        recent: Option<Uuid>,
    ) -> Result<WritingStoreSnapshot, PrivateStoreUnavailable> {
        let intent = |operation| {
            self.operations
                .get(&operation)
                .map(|record| record.intent.clone())
                .ok_or(PrivateStoreUnavailable)
        };
        Ok(WritingStoreSnapshot {
            current: self.head().cloned(),
            previous: self.revisions.iter().rev().skip(1).cloned().collect(),
            pending: pending.map(intent).transpose()?,
            recent_change: recent.map(intent).transpose()?,
        })
    }

    pub(super) fn project(
        &self,
        query: &Query,
    ) -> Result<WritingStoreState, PrivateStoreUnavailable> {
        let current = self.head().cloned();
        let operation = match query {
            Query::Open => return Ok(WritingStoreState::Open),
            Query::Source {
                direction,
                revision,
            } => {
                return match self.revision(*revision) {
                    Some(source) if &source.direction == direction => {
                        Ok(WritingStoreState::Source(source.clone()))
                    }
                    _ => Err(PrivateStoreUnavailable),
                };
            }
            Query::Sources(wanted) => {
                let recorded = |(direction, revision): &(Uuid, u64)| {
                    self.revision(*revision)
                        .filter(|source| source.direction == *direction)
                        .cloned()
                };
                return Ok(WritingStoreState::Sources(
                    wanted.iter().map(recorded).collect(),
                ));
            }
            #[cfg(test)]
            Query::Check(operation) => self.operations.get(operation),
            Query::Replay(intent) => {
                let known = self.operations.get(&intent.operation);
                if known.is_some_and(|record| record.intent != *intent) {
                    return Err(PrivateStoreUnavailable);
                }
                known
            }
        };
        let Some(operation) = operation else {
            return Ok(WritingStoreState::OperationUnconfirmed);
        };
        let intent = operation.intent.clone();
        match operation.outcome {
            OperationOutcome::Pending => Ok(WritingStoreState::Pending { intent, current }),
            OperationOutcome::Conflict(_) => Ok(WritingStoreState::Conflict { intent, current }),
            OperationOutcome::Settled(revision) => Ok(WritingStoreState::Settled {
                receipt: DirectionReceipt {
                    intent,
                    revision: self
                        .revision(revision)
                        .ok_or(PrivateStoreUnavailable)?
                        .clone(),
                },
                current: current.ok_or(PrivateStoreUnavailable)?,
            }),
        }
    }
}

fn ledger_digest(
    scope: &[u8; 32],
    revisions: usize,
    head_digest: [u8; 32],
    operations: &[(&Uuid, &OperationRecord)],
) -> Result<[u8; 32], PrivateStoreUnavailable> {
    let mut hash = Sha256::new();
    hash.update(LEDGER_DOMAIN);
    hash.update(scope);
    hash.update((revisions as u64).to_be_bytes());
    hash.update(head_digest);
    hash.update((operations.len() as u64).to_be_bytes());
    for (operation, record) in operations {
        hash.update(operation.as_bytes());
        hash.update(bound_digest(OPERATION_DOMAIN, scope, &encode(*record)?));
    }
    Ok(hash.finalize().into())
}

pub(super) fn load(
    rows: &PreparedRows<'_>,
    scope: &[u8; 32],
    principal: u32,
    receipt: &EnrollmentReceipt,
) -> Result<Ledger, PrivateStoreUnavailable> {
    schema::require_store(rows, scope, principal, receipt)?;
    let (head, revision_count, operation_count): (i64, i64, i64) = rows.query_row(
        "SELECT (SELECT revision FROM writing_direction_head WHERE slot=1),
                (SELECT count(*) FROM writing_direction_revisions),
                (SELECT count(*) FROM writing_direction_operations)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    if head < 0
        || head != revision_count
        || revision_count > operation_count
        || operation_count > MAX_ROWS as i64
    {
        return Err(PrivateStoreUnavailable);
    }
    let mut operations = BTreeMap::new();
    let mut previous = Vec::new();
    for _ in 0..operation_count {
        let (key, bytes, digest): (Vec<u8>, Vec<u8>, Vec<u8>) = rows.query_row(
            "SELECT operation,record,digest FROM writing_direction_operations
             WHERE operation>?1 ORDER BY operation LIMIT 1",
            [previous.as_slice()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let record: OperationRecord = decode(OPERATION_DOMAIN, scope, &bytes, &digest)?;
        let operation = Uuid::from_slice(&key).map_err(|_| PrivateStoreUnavailable)?;
        if record.intent.operation != operation
            || !record.intent.valid()
            || operations.insert(operation, record).is_some()
        {
            return Err(PrivateStoreUnavailable);
        }
        previous = key;
    }
    let mut ledger = Ledger {
        operations,
        revisions: Vec::new(),
        head_digest: bound_digest(GENESIS_DOMAIN, scope, &[]),
        previous_head_digest: bound_digest(GENESIS_DOMAIN, scope, &[]),
    };
    let mut directions = BTreeSet::new();
    for revision in 1..=head {
        let (bytes, digest): (Vec<u8>, Vec<u8>) = rows.query_row(
            "SELECT record,digest FROM writing_direction_revisions WHERE revision=?1",
            [revision],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let revision = u64::try_from(revision).map_err(|_| PrivateStoreUnavailable)?;
        let record: RevisionRecord = decode(REVISION_DOMAIN, scope, &bytes, &digest)?;
        let source = &record.source;
        let operation = ledger
            .operations
            .get(&source.operation)
            .ok_or(PrivateStoreUnavailable)?;
        let intent = &operation.intent;
        if operation.outcome != OperationOutcome::Settled(revision)
            || record.previous_digest != ledger.head_digest
            || record.intent_digest != intent.digest(scope)?
            || source.revision != revision
            || source.predecessor != revision - 1
            || source.actor != DirectionActor::Applicant
            || source.confirmed_at <= 0
            || source.direction.is_nil()
            || !intent.applies_to(ledger.head())
        {
            return Err(PrivateStoreUnavailable);
        }
        let matches_action = match &intent.action {
            DirectionAction::Save(content) => {
                directions.insert(source.direction)
                    && source.state == DirectionRevisionState::Confirmed
                    && source.content.as_ref() == Some(content)
            }
            DirectionAction::Revise { direction, content } => {
                &source.direction == direction
                    && source.state == DirectionRevisionState::Confirmed
                    && source.content.as_ref() == Some(content)
            }
            DirectionAction::Withdraw { direction } => {
                &source.direction == direction
                    && source.state == DirectionRevisionState::Withdrawn
                    && source.content.is_none()
            }
        };
        if !matches_action {
            return Err(PrivateStoreUnavailable);
        }
        ledger.previous_head_digest = ledger.head_digest;
        ledger.head_digest = digest.try_into().map_err(|_| PrivateStoreUnavailable)?;
        ledger.revisions.push(record.source);
    }
    // Every settled operation must name its own unique successor. A conflict
    // is an exact decision against a positively readable, incompatible base.
    for record in ledger.operations.values() {
        match record.outcome {
            OperationOutcome::Pending => {}
            OperationOutcome::Settled(revision) => {
                if ledger
                    .revision(revision)
                    .is_none_or(|source| source.operation != record.intent.operation)
                {
                    return Err(PrivateStoreUnavailable);
                }
            }
            OperationOutcome::Conflict(observed) => {
                let current = if observed == 0 {
                    None
                } else {
                    Some(ledger.revision(observed).ok_or(PrivateStoreUnavailable)?)
                };
                if record.intent.applies_to(current) {
                    return Err(PrivateStoreUnavailable);
                }
            }
        }
    }
    Ok(ledger)
}

pub(super) fn reserve(
    rows: &PreparedRows<'_>,
    scope: &[u8; 32],
    principal: u32,
    receipt: &EnrollmentReceipt,
    intent: &DirectionIntent,
) -> Result<[u8; 32], PrivateStoreUnavailable> {
    let ledger = load(rows, scope, principal, receipt)?;
    if !intent.valid()
        || ledger.operations.contains_key(&intent.operation)
        || ledger
            .operations
            .values()
            .any(|record| record.outcome == OperationOutcome::Pending)
    {
        return Err(PrivateStoreUnavailable);
    }
    let bytes = encode(&OperationRecord {
        intent: intent.clone(),
        outcome: OperationOutcome::Pending,
    })?;
    let digest = bound_digest(OPERATION_DOMAIN, scope, &bytes);
    if rows.execute(
        "INSERT INTO writing_direction_operations VALUES (?1,?2,?3)",
        rusqlite::params![
            intent.operation.as_bytes().as_slice(),
            bytes,
            digest.as_slice()
        ],
    )? != 1
    {
        return Err(PrivateStoreUnavailable);
    }
    let checked = load(rows, scope, principal, receipt)?;
    if checked.project(&Query::Replay(intent.clone()))?
        != (WritingStoreState::Pending {
            intent: intent.clone(),
            current: ledger.head().cloned(),
        })
    {
        return Err(PrivateStoreUnavailable);
    }
    checked.fingerprint(scope)
}

pub(super) fn settle(
    rows: &PreparedRows<'_>,
    scope: &[u8; 32],
    principal: u32,
    receipt: &EnrollmentReceipt,
    intent: &DirectionIntent,
) -> Result<(WritingStoreState, [u8; 32]), PrivateStoreUnavailable> {
    let ledger = load(rows, scope, principal, receipt)?;
    let prior = ledger
        .operations
        .get(&intent.operation)
        .ok_or(PrivateStoreUnavailable)?;
    if prior.intent != *intent || prior.outcome != OperationOutcome::Pending {
        return Err(PrivateStoreUnavailable);
    }
    let outcome = if intent.applies_to(ledger.head()) {
        let (direction, state, content) = match &intent.action {
            DirectionAction::Save(content) => {
                let direction = Uuid::new_v4();
                if ledger
                    .revisions
                    .iter()
                    .any(|source| source.direction == direction)
                {
                    return Err(PrivateStoreUnavailable);
                }
                (
                    direction,
                    DirectionRevisionState::Confirmed,
                    Some(content.clone()),
                )
            }
            DirectionAction::Revise { direction, content } => (
                *direction,
                DirectionRevisionState::Confirmed,
                Some(content.clone()),
            ),
            DirectionAction::Withdraw { direction } => {
                (*direction, DirectionRevisionState::Withdrawn, None)
            }
        };
        let revision = intent.expected_base + 1;
        let source = DirectionRevision {
            direction,
            revision,
            predecessor: intent.expected_base,
            operation: intent.operation,
            state,
            content,
            actor: DirectionActor::Applicant,
            confirmed_at: time::OffsetDateTime::now_utc().unix_timestamp(),
        };
        if source.confirmed_at <= 0 {
            return Err(PrivateStoreUnavailable);
        }
        let record = RevisionRecord {
            source,
            previous_digest: ledger.head_digest,
            intent_digest: intent.digest(scope)?,
        };
        let bytes = encode(&record)?;
        let digest = bound_digest(REVISION_DOMAIN, scope, &bytes);
        let database_revision = i64::try_from(revision).map_err(|_| PrivateStoreUnavailable)?;
        let database_base =
            i64::try_from(intent.expected_base).map_err(|_| PrivateStoreUnavailable)?;
        if rows.execute(
            "INSERT INTO writing_direction_revisions VALUES (?1,?2,?3)",
            rusqlite::params![database_revision, bytes, digest.as_slice()],
        )? != 1
            || rows.execute(
                "UPDATE writing_direction_head SET revision=?2 WHERE slot=1 AND revision=?1",
                rusqlite::params![database_base, database_revision],
            )? != 1
        {
            return Err(PrivateStoreUnavailable);
        }
        OperationOutcome::Settled(revision)
    } else {
        OperationOutcome::Conflict(ledger.head().map_or(0, |revision| revision.revision))
    };
    let previous_bytes = encode(prior)?;
    let previous_digest = bound_digest(OPERATION_DOMAIN, scope, &previous_bytes);
    let bytes = encode(&OperationRecord {
        intent: intent.clone(),
        outcome,
    })?;
    let digest = bound_digest(OPERATION_DOMAIN, scope, &bytes);
    if rows.execute(
        "UPDATE writing_direction_operations SET record=?2,digest=?3
         WHERE operation=?1 AND record=?4 AND digest=?5",
        rusqlite::params![
            intent.operation.as_bytes().as_slice(),
            bytes,
            digest.as_slice(),
            previous_bytes,
            previous_digest.as_slice(),
        ],
    )? != 1
    {
        return Err(PrivateStoreUnavailable);
    }
    let checked = load(rows, scope, principal, receipt)?;
    Ok((
        checked.project(&Query::Replay(intent.clone()))?,
        checked.fingerprint(scope)?,
    ))
}
