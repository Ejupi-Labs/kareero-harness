//! Exact company Follow effects in the transaction lent by the native owner.
use super::{
    super::{
        company_consent::{ConfirmedFollow, FollowInput, ReviewedObservation},
        company_lifecycle::ReadyShelf,
    },
    projection,
};
use crate::saved_goal_entries::CompanyLabel;
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use rusqlite::{OptionalExtension, Row, params};
use uuid::Uuid;

mod details;
#[cfg(feature = "protected-employer-discovery")]
pub(crate) use details::read_retained_publisher;
pub(crate) use details::{
    CompanyCheckStatus, CompanyDetail, CompanyObservation, SavedCompany, SourceCheckCut,
    SourceCheckResponse, SourceEvidence, VerifiedEmployerEvidence, apply_source_check,
    read_company, read_company_history, read_verified_employer, require_source_evidence,
    saved_companies,
};
#[cfg(feature = "protected-employer-discovery")]
pub(super) use details::{DiscoveryCompany, read_discovery_companies};
pub(super) use details::{current_row, read_observation, sources_for_review};

type Result<T> = std::result::Result<T, PrivateStoreUnavailable>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FollowOutcome {
    Saved,
    AlreadyFollowed,
}

impl FollowOutcome {
    fn from_record(value: &str) -> Result<Self> {
        match value {
            "saved" => Ok(Self::Saved),
            "already_followed" => Ok(Self::AlreadyFollowed),
            _ => Err(PrivateStoreUnavailable),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Saved => "saved",
            Self::AlreadyFollowed => "already_followed",
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct FollowReceipt {
    pub(crate) request: Uuid,
    pub(crate) goal: Uuid,
    pub(crate) company: Uuid,
    pub(crate) association: Uuid,
    pub(crate) observation: Uuid,
    pub(crate) outcome: FollowOutcome,
}

struct RecordedOutcome {
    receipt: FollowReceipt,
    intent: [u8; 32],
}

fn uuid(bytes: Vec<u8>) -> Result<Uuid> {
    Ok(Uuid::from_bytes(projection::id(bytes)?))
}

struct OutcomeColumns {
    request: Vec<u8>,
    goal: Vec<u8>,
    company: Vec<u8>,
    association: Vec<u8>,
    observation: Vec<u8>,
    intent: Vec<u8>,
    outcome: String,
}

impl RecordedOutcome {
    fn read(row: &Row<'_>) -> rusqlite::Result<OutcomeColumns> {
        Ok(OutcomeColumns {
            request: row.get(0)?,
            goal: row.get(1)?,
            company: row.get(2)?,
            association: row.get(3)?,
            observation: row.get(4)?,
            intent: row.get(5)?,
            outcome: row.get(6)?,
        })
    }

    fn from_columns(columns: OutcomeColumns) -> Result<Self> {
        Ok(Self {
            receipt: FollowReceipt {
                request: uuid(columns.request)?,
                goal: uuid(columns.goal)?,
                company: uuid(columns.company)?,
                association: uuid(columns.association)?,
                observation: uuid(columns.observation)?,
                outcome: FollowOutcome::from_record(&columns.outcome)?,
            },
            intent: projection::digest(columns.intent)?,
        })
    }

    fn by_request(
        rows: &PreparedRows<'_>,
        request: Uuid,
        goal: Option<Uuid>,
    ) -> Result<Option<Self>> {
        rows.query_row(
            "SELECT request,goal,company,association,original_observation,
                     CASE WHEN length(intent_digest)=32 THEN intent_digest ELSE X'' END,outcome
             FROM followed_company_follow_outcomes
             WHERE request=?1 AND (?2 IS NULL OR goal=?2)",
            params![
                request.as_bytes().as_slice(),
                goal.as_ref().map(|id| id.as_bytes().as_slice())
            ],
            Self::read,
        )
        .optional()?
        .map(Self::from_columns)
        .transpose()
    }

    fn original_for(rows: &PreparedRows<'_>, association: Uuid) -> Result<Self> {
        Self::from_columns(rows.query_row(
            "SELECT request,goal,company,association,original_observation,intent_digest,outcome
             FROM followed_company_follow_outcomes
             WHERE association=?1 AND outcome='saved' AND length(intent_digest)=32
               AND (SELECT count(*) FROM followed_company_follow_outcomes
                    WHERE association=?1 AND outcome='saved')=1",
            [association.as_bytes().as_slice()],
            Self::read,
        )?)
    }
}

fn require_owner(ready: &ReadyShelf, follow: &ConfirmedFollow) -> Result<()> {
    let original = ready.first_provisioning();
    if follow.owner() != &original.owner
        || original.owner.applicant != ready.applicant
        || original.owner.enrollment != ready.enrollment
        || original.namespace != ready.namespace
    {
        return Err(PrivateStoreUnavailable);
    }
    Ok(())
}

fn matches_first_binding(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    follow: &ConfirmedFollow,
) -> Result<bool> {
    require_owner(ready, follow)?;
    recorded_original(
        ready,
        follow.goal(),
        follow.request(),
        follow.intent_for_store(rows)?,
    )
}

fn recorded_original(
    ready: &ReadyShelf,
    goal: Uuid,
    request: Uuid,
    intent: [u8; 32],
) -> Result<bool> {
    let original = ready.first_provisioning();
    let digest = original
        .owner
        .provisioning_digest(
            original.namespace,
            original.migration_operation,
            original.migration_intent,
            original.provisioning_operation,
            (goal, request, intent),
        )
        .map_err(|_| PrivateStoreUnavailable)?;
    Ok(digest == original.provisioning_intent)
}

/// Confirm that the list holds exactly the one save for which its first
/// provisioning was reserved, without the request which the person reviewed.
pub(crate) fn confirm_recorded_first(rows: &PreparedRows<'_>, ready: &ReadyShelf) -> Result<()> {
    let (request, goal, intent): (Vec<u8>, Vec<u8>, Vec<u8>) = rows.query_row(
        "SELECT request,goal,intent_digest FROM followed_company_follow_outcomes
         WHERE outcome='saved' AND length(intent_digest)=32
           AND (SELECT count(*) FROM followed_company_follow_outcomes)=1
           AND (SELECT count(*) FROM followed_company_follows)=1
           AND (SELECT count(*) FROM followed_company_identities)=1
           AND (SELECT count(*) FROM followed_company_observations)=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let goal = uuid(goal)?;
    if !recorded_original(ready, goal, uuid(request)?, projection::digest(intent)?)?
        || saved_companies(rows, ready, goal)?.len() != 1
    {
        return Err(PrivateStoreUnavailable);
    }
    Ok(())
}

/// The independent first provisioning authorizes a save, never a duplicate.
/// Check once per scoped projection, including when a later request claims
/// the same original reason and observation. The verified store caps the
/// number of outcomes and the ordered keyset only moves forward.
pub(super) fn verify_duplicate_decisions(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
) -> Result<()> {
    let mut previous = Uuid::nil();
    loop {
        let next: Option<(Vec<u8>, Vec<u8>)> = rows
            .query_row(
                "SELECT request,intent_digest FROM followed_company_follow_outcomes
             WHERE goal=?1 AND outcome='already_followed' AND request>?2
             ORDER BY request LIMIT 1",
                params![goal.as_bytes().as_slice(), previous.as_bytes().as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((request, intent)) = next else {
            return Ok(());
        };
        let request = uuid(request)?;
        if request <= previous
            || recorded_original(ready, goal, request, projection::digest(intent)?)?
        {
            return Err(PrivateStoreUnavailable);
        }
        previous = request;
    }
}

fn require_first_binding(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    follow: &ConfirmedFollow,
) -> Result<()> {
    matches_first_binding(rows, ready, follow)?
        .then_some(())
        .ok_or(PrivateStoreUnavailable)
}

/// Confirm the particular first saved outcome against its independent
/// provisioning reservation as well as against the original stored material.
pub(crate) fn confirm_first(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    follow: &ConfirmedFollow,
) -> Result<FollowReceipt> {
    require_first_binding(rows, ready, follow)?;
    let receipt = confirm(rows, ready, follow)?;
    if receipt.outcome != FollowOutcome::Saved {
        return Err(PrivateStoreUnavailable);
    }
    Ok(receipt)
}

/// Check the exact native attempted request. Association names and later
/// observations cannot serve as a receipt. A duplicate also requires the
/// supplied frozen attempted input because its reason was never saved.
pub(crate) fn confirm(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    follow: &ConfirmedFollow,
) -> Result<FollowReceipt> {
    require_owner(ready, follow)?;
    projection::read(rows, ready, follow.goal())?;
    let recorded = RecordedOutcome::by_request(rows, follow.request(), Some(follow.goal()))?
        .ok_or(PrivateStoreUnavailable)?;
    check_attempt(rows, ready, follow, recorded)
}

fn check_attempt(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    follow: &ConfirmedFollow,
    recorded: RecordedOutcome,
) -> Result<FollowReceipt> {
    let receipt = recorded.receipt;
    if receipt.request != follow.request()
        || receipt.goal != follow.goal()
        || recorded.intent != follow.intent_for_store(rows)?
    {
        return Err(PrivateStoreUnavailable);
    }
    verify_recorded(rows, ready, &recorded)?;
    if identity_for_proof(
        rows,
        &follow.observation().source_proof,
        &projection::reviewed_company_label(follow.observation())?,
    )? != Some(receipt.company)
    {
        return Err(PrivateStoreUnavailable);
    }
    Ok(receipt)
}

/// The native witness for a persisted receipt on a previously verified
/// goal. A duplicate witnesses only its original recorded decision.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct ColdReceipt {
    receipt: FollowReceipt,
    intent: [u8; 32],
    first_save: bool,
}

impl ColdReceipt {
    pub(crate) fn receipt(&self) -> &FollowReceipt {
        &self.receipt
    }

    pub(crate) fn intent_digest(&self) -> [u8; 32] {
        self.intent
    }

    pub(crate) fn is_first_save(&self) -> bool {
        self.first_save
    }
}

pub(crate) fn cold(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    request: Uuid,
) -> Result<ColdReceipt> {
    if goal.is_nil() || request.is_nil() {
        return Err(PrivateStoreUnavailable);
    }
    projection::read(rows, ready, goal)?;
    cold_scoped(rows, ready, goal, request)
}

/// A stable bounded page over verified receipts for one already-held goal.
/// Request IDs order the page; the v1 outcome has no chronology field.
#[cfg(test)]
pub(crate) fn cold_current_goal(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    after: Option<&ColdReceipt>,
) -> Result<Vec<ColdReceipt>> {
    if goal.is_nil() {
        return Err(PrivateStoreUnavailable);
    }
    projection::read(rows, ready, goal)?;
    let mut previous = Uuid::nil();
    if let Some(after) = after {
        let request = after.receipt().request;
        if after.receipt().goal != goal || cold_scoped(rows, ready, goal, request)? != *after {
            return Err(PrivateStoreUnavailable);
        }
        previous = request;
    }
    let mut page = Vec::new();
    for _ in 0..projection::ACTIVE_GOAL_LIMIT {
        let next: Option<Vec<u8>> = rows.query_row(
            "SELECT outcome.request FROM followed_company_follow_outcomes outcome
             JOIN followed_company_follows f ON (f.id,f.goal,f.company)=(outcome.association,outcome.goal,outcome.company)
             WHERE f.goal=?1 AND outcome.request>?2 ORDER BY outcome.request LIMIT 1",
            params![goal.as_bytes().as_slice(), previous.as_bytes().as_slice()],
            |row| row.get(0),
        ).optional()?;
        let Some(next) = next else {
            break;
        };
        previous = uuid(next)?;
        page.push(cold_scoped(rows, ready, goal, previous)?);
    }
    Ok(page)
}

fn cold_scoped(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    request: Uuid,
) -> Result<ColdReceipt> {
    let recorded =
        RecordedOutcome::by_request(rows, request, Some(goal))?.ok_or(PrivateStoreUnavailable)?;
    if recorded.receipt.goal != goal || recorded.receipt.request != request {
        return Err(PrivateStoreUnavailable);
    }
    let first_save = verify_recorded(rows, ready, &recorded)?;
    Ok(ColdReceipt {
        receipt: recorded.receipt,
        intent: recorded.intent,
        first_save,
    })
}

fn verify_recorded(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    recorded: &RecordedOutcome,
) -> Result<bool> {
    let receipt = recorded.receipt;
    let (winner, first) = verify_winner(
        rows,
        ready,
        receipt.goal,
        receipt.company,
        receipt.association,
    )?;
    if receipt.observation != winner.receipt.observation {
        return Err(PrivateStoreUnavailable);
    }
    match receipt.outcome {
        FollowOutcome::Saved if receipt == winner.receipt && recorded.intent == winner.intent => {
            Ok(first)
        }
        FollowOutcome::AlreadyFollowed if receipt.request != winner.receipt.request => Ok(false),
        _ => Err(PrivateStoreUnavailable),
    }
}

// Authenticate the immutable reason and original observation of the unique
// original saved outcome, including when a duplicate is the requested result.
fn verify_winner(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
    company: Uuid,
    association: Uuid,
) -> Result<(RecordedOutcome, bool)> {
    let winner = RecordedOutcome::original_for(rows, association)?;
    let original = winner.receipt;
    if (original.goal, original.company, original.association) != (goal, company, association)
        || original.outcome != FollowOutcome::Saved
    {
        return Err(PrivateStoreUnavailable);
    }
    let (reason, identity): (String, String) = rows.query_row(
        "SELECT f.reason, i.identity_proof FROM followed_company_follows f
         JOIN followed_company_identities i ON i.id=f.company
         WHERE f.goal=?1 AND f.company=?2 AND f.id=?3 AND f.reviewed_observation=?4
           AND length(CAST(f.reason AS BLOB)) BETWEEN 1 AND 4096
           AND length(CAST(i.identity_proof AS BLOB)) BETWEEN 1 AND 8192",
        params![
            goal.as_bytes().as_slice(),
            company.as_bytes().as_slice(),
            association.as_bytes().as_slice(),
            original.observation.as_bytes().as_slice()
        ],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let observation =
        projection::read_reviewed_observation(rows, original.observation, association, company)?;
    if observation.source_proof != identity
        || identity_for_proof(
            rows,
            &identity,
            &projection::reviewed_company_label(&observation)?,
        )? != Some(company)
    {
        return Err(PrivateStoreUnavailable);
    }
    let stored = FollowInput {
        owner: ready.first_provisioning().owner.clone(),
        goal,
        request: original.request,
        reason,
        observation,
    }
    .freeze()
    .map_err(|_| PrivateStoreUnavailable)?;
    if stored.intent_digest() != winner.intent {
        return Err(PrivateStoreUnavailable);
    }
    let first = matches_first_binding(rows, ready, &stored)?;
    Ok((winner, first))
}

/// Establish equivalence only from identical complete canonical company proof.
/// Equal labels, an employer name, and a shared host do not merge identities.
fn identity_for_proof(
    rows: &PreparedRows<'_>,
    proof: &str,
    label: &CompanyLabel,
) -> Result<Option<Uuid>> {
    let count: u32 = rows.query_row(
        "SELECT count(*) FROM followed_company_identities WHERE identity_proof=?1",
        [proof],
        |row| row.get(0),
    )?;
    match count {
        0 => Ok(None),
        1 => {
            let id = rows.query_row(
                "SELECT id FROM followed_company_identities
                 WHERE identity_proof=?1 AND name=?2 AND official_domain=?3 AND qualifier IS ?4",
                params![proof, label.name, label.official_domain, label.qualifier],
                |row| row.get(0),
            )?;
            Ok(Some(uuid(id)?))
        }
        _ => Err(PrivateStoreUnavailable),
    }
}

type WinningAssociation = (Uuid, Uuid);

fn association_for(
    rows: &PreparedRows<'_>,
    follow: &ConfirmedFollow,
    label: &CompanyLabel,
) -> Result<(Option<Uuid>, Option<WinningAssociation>)> {
    let observation = follow.observation();
    let established = identity_for_proof(rows, &observation.source_proof, label)?;
    let winning_association = if let Some(company) = established {
        let existing: Option<Vec<u8>> = rows
            .query_row(
                "SELECT id FROM followed_company_follows WHERE goal=?1 AND company=?2",
                params![
                    follow.goal().as_bytes().as_slice(),
                    company.as_bytes().as_slice()
                ],
                |row| row.get(0),
            )
            .optional()?;
        existing
            .map(uuid)
            .transpose()?
            .map(|association| (company, association))
    } else {
        None
    };
    Ok((established, winning_association))
}

/// Qualify a negative decision independently of the ordinary duplicate path.
pub(in super::super) fn retry_available(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    follow: &ConfirmedFollow,
) -> Result<bool> {
    require_owner(ready, follow)?;
    let labels = projection::read(rows, ready, follow.goal())?;
    if RecordedOutcome::by_request(rows, follow.request(), None)?.is_some()
        || matches_first_binding(rows, ready, follow)?
    {
        return Err(PrivateStoreUnavailable);
    }
    let label = projection::reviewed_company_label(follow.observation())?;
    let (identity, association) = association_for(rows, follow, &label)?;
    if let Some((company, association)) = association {
        verify_winner(rows, ready, follow.goal(), company, association)?;
        return Ok(false);
    }
    if labels.contains(&label) {
        return Err(PrivateStoreUnavailable);
    }
    Ok(labels.len() < projection::ACTIVE_GOAL_LIMIT as usize
        && projection::has_follow_capacity(rows, identity.is_none())?)
}

pub(crate) fn save_retry(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    follow: &ConfirmedFollow,
    fresh: bool,
) -> Result<()> {
    if !fresh && !retry_available(rows, ready, follow)? {
        return Err(PrivateStoreUnavailable);
    }
    save(rows, ready, follow, fresh)
}

/// Persist the exact reviewed Follow or the distinct already-followed decision
/// under the original held transaction. An error rolls back all new rows.
pub(crate) fn save(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    follow: &ConfirmedFollow,
    fresh: bool,
) -> Result<()> {
    require_owner(ready, follow)?;
    if fresh {
        require_first_binding(rows, ready, follow)?;
    }
    let labels = projection::read(rows, ready, follow.goal())?;
    if let Some(recorded) = RecordedOutcome::by_request(rows, follow.request(), None)? {
        return check_attempt(rows, ready, follow, recorded).map(|_| ());
    }
    if !fresh && matches_first_binding(rows, ready, follow)? {
        // Never reconstruct a missing first outcome in a settled namespace.
        return Err(PrivateStoreUnavailable);
    }
    let observation = follow.observation().for_store(rows)?;
    let label = projection::reviewed_company_label(&observation)?;
    let (established, winning_association) = association_for(rows, follow, &label)?;
    let receipt = if let Some((company, association)) = winning_association {
        let (winner, _) = verify_winner(rows, ready, follow.goal(), company, association)?;
        FollowReceipt {
            request: follow.request(),
            outcome: FollowOutcome::AlreadyFollowed,
            ..winner.receipt
        }
    } else {
        if labels.len() >= projection::ACTIVE_GOAL_LIMIT as usize || labels.contains(&label) {
            return Err(PrivateStoreUnavailable);
        }
        let company = match established {
            Some(company) => company,
            None => insert_identity(rows, &label, &observation.source_proof)?,
        };
        let receipt = FollowReceipt {
            request: follow.request(),
            goal: follow.goal(),
            company,
            association: Uuid::new_v4(),
            observation: Uuid::new_v4(),
            outcome: FollowOutcome::Saved,
        };
        insert_association(rows, receipt, follow.reason(), &observation)?;
        receipt
    };
    if fresh && receipt.outcome != FollowOutcome::Saved {
        return Err(PrivateStoreUnavailable);
    }
    insert_outcome(rows, receipt, follow.intent_for_store(rows)?)?;
    // Requalify the complete authorized projection before committing. This
    // also enforces global scope limits after the candidate rows exist.
    projection::read(rows, ready, follow.goal())?;
    Ok(())
}

fn changed_once(changed: usize) -> Result<()> {
    (changed == 1).then_some(()).ok_or(PrivateStoreUnavailable)
}

fn insert_identity(rows: &PreparedRows<'_>, label: &CompanyLabel, proof: &str) -> Result<Uuid> {
    let company = Uuid::new_v4();
    changed_once(rows.execute(
        "INSERT INTO followed_company_identities(id,name,official_domain,qualifier,identity_proof)
         VALUES (?1,?2,?3,?4,?5)",
        params![
            company.as_bytes().as_slice(),
            label.name,
            label.official_domain,
            label.qualifier,
            proof
        ],
    )?)?;
    Ok(company)
}

fn insert_association(
    rows: &PreparedRows<'_>,
    receipt: FollowReceipt,
    reason: &str,
    observed: &ReviewedObservation,
) -> Result<()> {
    let ids = (
        receipt.association.as_bytes().as_slice(),
        receipt.company.as_bytes().as_slice(),
        receipt.observation.as_bytes().as_slice(),
    );
    changed_once(rows.execute(
        "INSERT INTO followed_company_follows(id,goal,company,reason,reviewed_observation,current_observation,check_status)
         VALUES (?1,?2,?3,?4,?5,?5,'confirmed')",
        params![ids.0, receipt.goal.as_bytes().as_slice(), ids.1, reason, ids.2],
    )?)?;
    insert_observation(
        rows,
        receipt.association,
        receipt.company,
        receipt.observation,
        observed,
    )
}

fn insert_observation(
    rows: &PreparedRows<'_>,
    association: Uuid,
    company: Uuid,
    observation: Uuid,
    observed: &ReviewedObservation,
) -> Result<()> {
    let channel = observed.channel.as_ref();
    let evidence = projection::evidence_digest(
        observed,
        *observation.as_bytes(),
        *association.as_bytes(),
        *company.as_bytes(),
    )?;
    changed_once(rows.execute(
        "INSERT INTO followed_company_observations(
          id,association,company,source_url,final_url,publisher,observed_at,publisher_date,excerpt,source_body_digest,
          source_proof,channel_destination,channel_scope,channel_instructions,channel_excerpt,evidence_digest)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
        params![
            observation.as_bytes().as_slice(), association.as_bytes().as_slice(), company.as_bytes().as_slice(),
            observed.source_url, observed.final_url, observed.publisher, observed.observed_at,
            observed.publisher_date, observed.excerpt, observed.source_body_digest.as_slice(), observed.source_proof,
            channel.map(|value| &value.destination), channel.map(|value| &value.scope),
            channel.map(|value| &value.instructions), channel.map(|value| &value.excerpt), evidence.as_slice(),
        ],
    )?)?;
    if let Some(opening) = observed.opening() {
        changed_once(rows.execute(
            "INSERT INTO followed_company_openings(observation,association,company,version,board_url,title)
             VALUES (?1,?2,?3,1,?4,?5)",
            params![
                observation.as_bytes().as_slice(),
                association.as_bytes().as_slice(),
                company.as_bytes().as_slice(),
                opening.board_url(),
                opening.title(),
            ],
        )?)?;
    }
    Ok(())
}

fn insert_outcome(rows: &PreparedRows<'_>, receipt: FollowReceipt, intent: [u8; 32]) -> Result<()> {
    changed_once(rows.execute(
        "INSERT INTO followed_company_follow_outcomes(request,goal,company,association,original_observation,intent_digest,outcome)
         VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![receipt.request.as_bytes().as_slice(), receipt.goal.as_bytes().as_slice(), receipt.company.as_bytes().as_slice(),
            receipt.association.as_bytes().as_slice(), receipt.observation.as_bytes().as_slice(), intent.as_slice(), receipt.outcome.name()],
    )?)
}
