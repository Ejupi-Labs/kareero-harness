//! Assesses retained public evidence locally without creating a vacancy or dispatch authority.
#[cfg(any(test, target_os = "linux"))]
use super::super::public_opening_request::CompletenessConfirmation;
use super::super::public_opening_request::ReviewInput;
pub(super) use super::super::public_opening_request::{AssessInput, HistoryCursor};
#[cfg(test)]
use super::{assessment_observation, goal_error, positive_age};
use super::{proof_key, valid_key};
#[cfg(any(test, target_os = "linux"))]
use crate::vacancy_assessment::matching::{MatchingPlan, Mode, Rule, ValueKind};
#[cfg(test)]
use crate::{
    campaign::local_context,
    career_document_db::{check_binding, check_read_snapshot, open_initialized_read},
    goal_store::GoalStore,
    goals::Goal,
    profile_fact_store::ProfileFactStore,
    profile_facts::ProfileFact,
    store_file::StoreFile,
};
use crate::{
    campaign::{self, Error, Result, database_error, digest, stored, wire},
    store_file::Witness,
    vacancy_assessment::{
        matching::{self, Decision, LocalAssessmentBinding},
        official_observation::OfficialObservation,
    },
};
use rusqlite::{OptionalExtension, params};
#[cfg(test)]
use rusqlite::{Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::path::Path;
use uuid::Uuid;

#[cfg(target_os = "linux")]
#[path = "personal_opening_assessment.rs"]
pub(crate) mod personal;
#[cfg(target_os = "linux")]
#[path = "personal_profile_facts.rs"]
mod personal_facts;
#[cfg(target_os = "linux")]
#[path = "personal_decision_store.rs"]
mod personal_store;

const DECISION: &str = "public_opening_assessment";
#[cfg(test)]
const REVIEW: &str = "public_opening_assessment_review";
const MAX_CONFIRMATIONS: usize = 24;
const MAX_CONFIRMED_FACTS: usize = 32;
const MAX_RECEIPT_BYTES: i64 = 256 * 1024;

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Actor {
    Person,
}

// A durable assessment belongs to the actual applicant, not one temporary view.
#[derive(Clone, Copy, Serialize)]
#[serde(untagged)]
enum StableOwner {
    #[cfg(test)]
    Legacy(Actor),
    Enrolled {
        applicant: Uuid,
    },
}

#[derive(Clone, Copy, Serialize)]
#[serde(transparent)]
pub(crate) struct PersonAuthority(StableOwner);

impl PersonAuthority {
    #[cfg(target_os = "linux")]
    pub(super) fn from_entry(held: &crate::saved_goal_entries::HeldSavedGoal<'_>) -> Self {
        Self(StableOwner::Enrolled {
            applicant: held.applicant.applicant_id,
        })
    }

    fn workspace_digest(self, workspace: Witness) -> Result<String> {
        match self.0 {
            #[cfg(test)]
            StableOwner::Legacy(_) => digest(&(DECISION, workspace)),
            StableOwner::Enrolled { applicant } => digest(&(DECISION, workspace, applicant)),
        }
    }

    // The existing requests primary key is also the destination's ordered History.
    // The terminal operation UUID remains part of the stored immutable decision.
    fn history_scope(self, workspace: Witness, goal: Uuid) -> Result<String> {
        Ok(format!(
            "verified-opening/{}",
            digest(&(DECISION, self.workspace_digest(workspace)?, goal))?
        ))
    }

    fn key(self, workspace: Witness, goal: Uuid, operation: Uuid) -> Result<String> {
        #[cfg(test)]
        if matches!(self.0, StableOwner::Legacy(_)) {
            return Ok(operation.to_string());
        }
        Ok(format!(
            "{}:{operation}",
            self.history_scope(workspace, goal)?
        ))
    }

    #[cfg(test)]
    pub(super) fn for_applicant(applicant: Uuid) -> Self {
        Self(StableOwner::Enrolled { applicant })
    }

    #[cfg(test)]
    pub(crate) fn for_window(label: &str) -> Result<Self> {
        super::require_person_window(label)?;
        Ok(Self(StableOwner::Legacy(Actor::Person)))
    }
}

#[cfg(any(test, target_os = "linux"))]
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewReceipt {
    review: ReviewInput,
    review_digest: String,
    criteria: MatchingPlan,
    observation: OfficialObservation,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Assessment {
    kind: String,
    workspace_digest: String,
    goal_id: Uuid,
    actor: Actor,
    request: AssessInput,
    observation: OfficialObservation,
    assessment: Decision<LocalAssessmentBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    personal: Option<PersonalMaterial>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersonalMaterial {
    assessed_at: i64,
    facts: Vec<crate::profile_facts::ProfileFact>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Receipt {
    digest: String,
    decision: Assessment,
}

fn validate(goal: Uuid, input: &ReviewInput) -> Result<()> {
    campaign::ids(input.version, &[goal, input.operation_id, input.context_id])?;
    if input.context_revision < 1
        || !valid_key(&input.reference)
        || input.completeness.len() > MAX_CONFIRMATIONS
        || input.completeness.iter().any(|confirmation| {
            confirmation.criterion.is_empty()
                || confirmation.criterion.len() > 128
                || confirmation.selected_facts.len() > MAX_CONFIRMED_FACTS
        })
    {
        return Err(Error::InvalidRequest);
    }
    Ok(())
}

#[cfg(test)]
fn current_material(
    tx: &Transaction<'_>,
    workspace: Witness,
    goal: Uuid,
    input: &ReviewInput,
    at: i64,
) -> Result<(local_context::Context, OfficialObservation)> {
    let context =
        local_context::context(tx, input.context_id, goal)?.ok_or(Error::ReviewUnavailable)?;
    if context.revision != input.context_revision {
        return Err(Error::StaleRevision);
    }
    let source = assessment_observation(tx, workspace, &goal.to_string(), &input.reference, at)?;
    Ok((context, source))
}

#[cfg(any(test, target_os = "linux"))]
fn comparison_plan(plan: &MatchingPlan, completeness: &[CompletenessConfirmation]) -> MatchingPlan {
    let mut compared = plan.clone();
    compared.semantic = None;
    for criterion in &mut compared.criteria {
        let Rule::Employer {
            fact_exhaustive,
            values,
            ..
        } = &mut criterion.rule
        else {
            continue;
        };
        // A stored plan flag is not an applicant confirmation of a numeric shortfall.
        let mut confirmations = completeness
            .iter()
            .filter(|item| item.criterion == criterion.key);
        *fact_exhaustive = criterion.mode == Mode::Required
            && matches!(values, ValueKind::Number { .. })
            && !plan.selected_facts.is_empty()
            && confirmations
                .next()
                .is_some_and(|item| item.selected_facts == plan.selected_facts)
            && confirmations.next().is_none();
    }
    compared
}

#[cfg(test)]
fn with_selected_facts<T>(
    root: &Path,
    plan: &MatchingPlan,
    action: impl FnOnce(Vec<&ProfileFact>) -> Result<T>,
) -> Result<T> {
    if plan.selected_facts.is_empty() {
        return action(Vec::new());
    }
    ProfileFactStore::new(root).with_existing_facts(
        |facts| {
            let selected = plan
                .selected_facts
                .iter()
                .map(|reference| {
                    facts
                        .iter()
                        .find(|fact| fact.id == reference.id && fact.revision == reference.revision)
                        .ok_or(Error::StaleEvidence)
                })
                .collect::<Result<Vec<_>>>()?;
            action(selected)
        },
        |_| Error::StoreUnavailable,
    )
}

#[cfg(test)]
fn review_digest(
    workspace: Witness,
    actor: PersonAuthority,
    goal: &Goal,
    input: &ReviewInput,
    context: &local_context::Context,
    observation: &OfficialObservation,
    facts: &[&ProfileFact],
) -> Result<String> {
    proof_key(&(
        REVIEW,
        workspace,
        actor,
        goal,
        input,
        context,
        observation,
        facts,
    ))
}

#[cfg(test)]
fn absent(root: &Path) -> bool {
    ["", "-journal", "-wal", "-shm"].iter().all(|suffix| {
        root.join(format!("{}{}", campaign::FILE, suffix))
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    })
}

#[cfg(test)]
pub(crate) fn review(
    root: &Path,
    goal: Uuid,
    authority: PersonAuthority,
    input: ReviewInput,
    at: i64,
) -> Result<ReviewReceipt> {
    validate(goal, &input)?;
    let (mut db, file) =
        open_initialized_read(root, campaign::FILE).map_err(|_| Error::StoreUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    campaign::validate_campaign_store(&tx)?;
    let workspace = file.witness().map_err(|_| Error::StoreUnavailable)?;
    GoalStore::new(root).with_draft_goal(
        &goal.to_string(),
        |current_goal| {
            let (context, observation) = current_material(&tx, workspace, goal, &input, at)?;
            let digest = with_selected_facts(root, &context.matching, |facts| {
                check_read_snapshot(&file, root, campaign::FILE)
                    .map_err(|_| Error::StoreUnavailable)?;
                review_digest(
                    workspace,
                    authority,
                    &current_goal,
                    &input,
                    &context,
                    &observation,
                    &facts,
                )
            })?;
            let criteria = comparison_plan(&context.matching, &input.completeness);
            Ok(ReviewReceipt {
                review: input,
                review_digest: digest,
                criteria,
                observation,
            })
        },
        goal_error,
    )
}

fn request_digest(
    workspace: Witness,
    actor: PersonAuthority,
    goal: Uuid,
    input: &AssessInput,
) -> Result<String> {
    digest(&(DECISION, workspace, actor, goal, input))
}

pub(super) fn read_exact(
    tx: &rusqlite::Connection,
    workspace: Witness,
    actor: PersonAuthority,
    goal: Uuid,
    input: &AssessInput,
) -> Result<Option<Receipt>> {
    validate(goal, &input.review)?;
    if !valid_key(&input.review_digest) {
        return Err(Error::InvalidRequest);
    }
    let row: Option<(String, Option<String>)> = tx.query_row(
        "SELECT CASE WHEN octet_length(digest)=64 THEN digest END, CASE WHEN octet_length(receipt) BETWEEN 0 AND ?2 THEN receipt END
         FROM requests WHERE id=?1",
        params![actor.key(workspace, goal, input.review.operation_id)?, MAX_RECEIPT_BYTES],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional().map_err(database_error)?;
    let Some((hash, raw)) = row else {
        return Ok(None);
    };
    let raw = raw.ok_or(Error::StoreUnavailable)?;
    let workspace_digest = actor.workspace_digest(workspace)?;
    if hash != request_digest(workspace, actor, goal, input)? {
        // A valid different operation in this applicant's same goal can be reported
        // as a collision, without exposing a row from another scope.
        if stored::<Receipt>(&raw).is_ok_and(|receipt| {
            receipt.decision.kind == DECISION
                && receipt.decision.workspace_digest == workspace_digest
                && receipt.decision.goal_id == goal
                && receipt.decision.actor == Actor::Person
        }) {
            return Err(Error::RequestConflict);
        }
        return Ok(None);
    }
    let receipt: Receipt = stored(&raw)?;
    let decision = &receipt.decision;
    let binding = &decision.assessment.binding;
    if decision.kind != DECISION
        || decision.personal.is_some()
        || decision.workspace_digest != workspace_digest
        || decision.goal_id != goal
        || decision.actor != Actor::Person
        || wire(&decision.request)? != wire(input)?
        || digest(decision)? != receipt.digest
        || !decision.observation.validate()
        || decision.assessment.assessment_id != input.review.operation_id
        || binding.goal_id != goal
        || binding.operation_id != input.review.operation_id
        || binding.context_id != input.review.context_id
        || binding.context_revision != input.review.context_revision
        || binding.verification_id != decision.observation.verification_id
        || decision.assessment.observation.as_ref()
            != Some(&matching::ObservationVersion::from(&decision.observation))
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(Some(receipt))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HistoryPage {
    rows: Vec<HistoryRow>,
    next: Option<HistoryCursor>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryRow {
    goal_id: Uuid,
    title: String,
    posting: String,
    observed_at: i64,
    request: AssessInput,
    source: HistorySource,
}

#[derive(Serialize)]
struct HistorySource {
    title: String,
    #[serde(flatten)]
    citation: super::PublicCitation,
}

pub(super) fn history_page(
    original: Option<(&rusqlite::Connection, Witness)>,
    goal: Uuid,
    actor: PersonAuthority,
    current: super::PageOwner,
    cursor: Option<&HistoryCursor>,
) -> Result<HistoryPage> {
    let Some((db, workspace)) = original else {
        return if cursor.is_none() {
            Ok(HistoryPage {
                rows: vec![],
                next: None,
            })
        } else {
            Err(Error::ReviewUnavailable)
        };
    };
    let scope = actor.history_scope(workspace, goal)?;
    let seal = |after| proof_key(&("verified-opening-history", &scope, current, after));
    let lower = match cursor {
        Some(cursor) if valid_key(&cursor.seal) && cursor.seal == seal(cursor.after)? => {
            actor.key(workspace, goal, cursor.after)?
        }
        Some(_) => return Err(Error::ReviewUnavailable),
        None => format!("{scope}:"),
    };
    // Visit only this applicant and destination's own primary-key range. Keep payload decoding bounded.
    let key_bytes = scope
        .len()
        .checked_add(1 + uuid::fmt::Hyphenated::LENGTH)
        .and_then(|bytes| i64::try_from(bytes).ok())
        .ok_or(Error::StoreUnavailable)?;
    let mut statement = db
        .prepare(
            "SELECT CASE WHEN octet_length(id)=?3 THEN id END, octet_length(receipt) FROM requests
        WHERE id>?1 AND id<?2 ORDER BY id LIMIT 21",
        )
        .map_err(database_error)?;
    let keys = statement
        .query_map(params![lower, format!("{scope};"), key_bytes], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })
        .map_err(database_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(database_error)?;
    let mut rows = Vec::new();
    let mut next = None;
    for (index, (key, size)) in keys.iter().take(20).enumerate() {
        let operation = key
            .strip_prefix(&format!("{scope}:"))
            .and_then(|id| Uuid::parse_str(id).ok())
            .ok_or(Error::StoreUnavailable)?;
        if !(0..=MAX_RECEIPT_BYTES).contains(size) || actor.key(workspace, goal, operation)? != *key
        {
            return Err(Error::StoreUnavailable);
        }
        let raw: String = db
            .query_row("SELECT receipt FROM requests WHERE id=?1", [key], |r| {
                r.get(0)
            })
            .map_err(database_error)?;
        let stored_row: Receipt = stored(&raw)?;
        let request = &stored_row.decision.request;
        if request.review.operation_id != operation {
            return Err(Error::StoreUnavailable);
        }
        let original = read_exact(db, workspace, actor, goal, request)?
            .ok_or(Error::StoreUnavailable)?
            .decision;
        let source = original.observation;
        rows.push(HistoryRow {
            goal_id: goal,
            title: source.title.clone(),
            posting: source.identity.posting_id.clone(),
            observed_at: source.observed_at,
            request: original.request,
            source: HistorySource {
                title: source.title.clone(),
                citation: source.into(),
            },
        });
        if index == 19 && keys.len() > 20 {
            next = Some(HistoryCursor {
                after: operation,
                seal: seal(operation)?,
            });
        }
    }
    Ok(HistoryPage { rows, next })
}

#[cfg(test)]
pub(crate) fn check(
    root: &Path,
    goal: Uuid,
    authority: PersonAuthority,
    input: &AssessInput,
) -> Result<Option<Receipt>> {
    validate(goal, &input.review)?;
    if !valid_key(&input.review_digest) {
        return Err(Error::InvalidRequest);
    }
    let (mut db, file) = match open_initialized_read(root, campaign::FILE) {
        Ok(bound) => bound,
        Err(_) if absent(root) => {
            return GoalStore::new(root).with_draft_goal(
                &goal.to_string(),
                |_| Ok(None),
                goal_error,
            );
        }
        Err(_) => return Err(Error::StoreUnavailable),
    };
    let tx = db.transaction().map_err(database_error)?;
    campaign::validate_campaign_store(&tx)?;
    GoalStore::new(root).with_draft_goal(
        &goal.to_string(),
        |_| {
            let workspace = file.witness().map_err(|_| Error::StoreUnavailable)?;
            let receipt = read_exact(&tx, workspace, authority, goal, input)?;
            check_read_snapshot(&file, root, campaign::FILE)
                .map_err(|_| Error::StoreUnavailable)?;
            Ok(receipt)
        },
        goal_error,
    )
}

#[cfg(test)]
pub(crate) fn assess(
    root: &Path,
    goal: Uuid,
    authority: PersonAuthority,
    input: AssessInput,
    clock: impl Fn() -> i64,
) -> Result<Receipt> {
    assess_under_entry(root, goal, authority, input, clock, || Ok(()))
}

#[cfg(test)]
pub(crate) fn assess_under_entry(
    root: &Path,
    goal: Uuid,
    authority: PersonAuthority,
    input: AssessInput,
    clock: impl Fn() -> i64,
    check_entry: impl FnOnce() -> Result<()>,
) -> Result<Receipt> {
    assess_with_before_claim(root, goal, authority, input, clock, || {}, check_entry)
}

#[cfg(test)]
pub(super) fn assess_with_before_claim(
    root: &Path,
    goal: Uuid,
    authority: PersonAuthority,
    input: AssessInput,
    clock: impl Fn() -> i64,
    before_claim: impl FnOnce(),
    check_entry: impl FnOnce() -> Result<()>,
) -> Result<Receipt> {
    if let Some(receipt) = check(root, goal, authority, &input)? {
        return Ok(receipt);
    }
    before_claim();
    let file = StoreFile::bind(root, campaign::FILE, true).map_err(|_| Error::ReviewUnavailable)?;
    check_read_snapshot(&file, root, campaign::FILE).map_err(|_| Error::StoreUnavailable)?;
    let mut db = campaign::open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    campaign::validate_campaign_store(&tx)?;
    let workspace = file.witness().map_err(|_| Error::StoreUnavailable)?;
    GoalStore::new(root).with_draft_goal(
        &goal.to_string(),
        |current_goal| {
            if let Some(receipt) = read_exact(&tx, workspace, authority, goal, &input)? {
                check_binding(&file, root, campaign::FILE).map_err(|_| Error::StoreUnavailable)?;
                return Ok(receipt);
            }
            let (context, observation) =
                current_material(&tx, workspace, goal, &input.review, clock())?;
            with_selected_facts(root, &context.matching, |selected| {
                let at_review = review_digest(
                    workspace,
                    authority,
                    &current_goal,
                    &input.review,
                    &context,
                    &observation,
                    &selected,
                )?;
                if at_review != input.review_digest {
                    return Err(Error::StaleEvidence);
                }
                let id = input.review.operation_id;
                let evidence: Vec<_> = selected.into_iter().cloned().collect();
                let compared = comparison_plan(&context.matching, &input.review.completeness);
                let decision = matching::evaluate(
                    id,
                    LocalAssessmentBinding {
                        goal_id: goal,
                        context_id: context.context_id,
                        context_revision: context.revision,
                        operation_id: id,
                        verification_id: observation.verification_id,
                    },
                    &compared,
                    Some(&observation),
                    &evidence,
                    &[],
                )
                .map_err(|_| Error::ReviewUnavailable)?;
                let hash = request_digest(workspace, authority, goal, &input)?;
                let assessment = Assessment {
                    kind: DECISION.into(),
                    workspace_digest: authority.workspace_digest(workspace)?,
                    goal_id: goal,
                    actor: Actor::Person,
                    request: input,
                    observation,
                    assessment: decision,
                    personal: None,
                };
                let receipt = Receipt {
                    digest: digest(&assessment)?,
                    decision: assessment,
                };
                let raw = wire(&receipt)?;
                if i64::try_from(raw.len()).map_err(|_| Error::ReviewUnavailable)?
                    > MAX_RECEIPT_BYTES
                {
                    return Err(Error::ReviewUnavailable);
                }
                let added = tx
                    .execute(
                        "INSERT INTO requests VALUES(?1,?2,?3) ON CONFLICT(id) DO NOTHING",
                        params![authority.key(workspace, goal, id)?, hash, raw],
                    )
                    .map_err(database_error)?;
                if added != 1 {
                    return Err(Error::ReviewUnavailable);
                }
                check_binding(&file, root, campaign::FILE).map_err(|_| Error::StoreUnavailable)?;
                if !positive_age(clock(), receipt.decision.observation.observed_at) {
                    return Err(Error::StaleEvidence);
                }
                // The navigation owner holds the applicant and exact saved-goal entry through this commit.
                check_entry()?;
                tx.commit().map_err(|_| Error::WriteOutcomeUnknown)?;
                check_binding(&file, root, campaign::FILE)
                    .map_err(|_| Error::WriteOutcomeUnknown)?;
                Ok(receipt)
            })
        },
        goal_error,
    )
}
