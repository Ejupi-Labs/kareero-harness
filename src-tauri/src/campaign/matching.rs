use super::*;
use crate::{
    assessment_store,
    profile_fact_store::ProfileFactStore,
    profile_facts::ProfileFact,
    vacancies::GetInput,
    vacancy_assessment::{
        Selection,
        matching::{
            AssessmentBinding, Decision, Eligibility, EvaluationError, ProposedQuote, evaluate,
            retained_quote_candidate,
            semantic::{self, Policy, ReviewInput},
        },
        official_observation::OfficialObservation,
    },
    vacancy_store::VacancyStore,
};
use provider_connections::{
    Failure,
    config::{ProviderConnection, ProviderRoute},
    generation::{self, ModelTurn},
};

pub(crate) mod historical_file;
pub(crate) mod retained;
pub(crate) mod shortlist;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Assess {
    version: u8,
    pub(super) request_id: Uuid,
    campaign_id: Uuid,
    expected_revision: i64,
    operation_id: Uuid,
    verification_id: Uuid,
    #[serde(default)]
    proposed_quotes: Vec<ProposedQuote>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Get {
    version: u8,
    campaign_id: Uuid,
    assessment_id: Uuid,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ReceiptKind {
    VacancyAssessment,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AdoptedVacancy {
    pub vacancy_id: String,
    pub selection: Selection,
    pub eligibility: Eligibility,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Receipt {
    version: u8,
    kind: ReceiptKind,
    pub(super) assessment: Decision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    semantic_state: Option<SemanticState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assessment_only_review_id: Option<Uuid>,
}

#[cfg(target_os = "linux")]
impl Receipt {
    pub(super) fn is_direct(&self) -> bool {
        self.assessment_only_review_id.is_none()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SemanticState {
    Uncertain,
    Completed,
    Unavailable,
    Refused,
    Stale,
}

struct Work {
    receipt: Receipt,
    source: Option<OfficialObservation>,
    facts: Vec<ProfileFact>,
}

/// The current plan while it still permits new work under this revision.
pub(super) fn active_plan(
    tx: &Transaction<'_>,
    campaign_id: Uuid,
    revision: i64,
    at: i64,
) -> Result<Plan> {
    let (active_revision, plan) = current_plan(tx, campaign_id)?;
    if active_revision != revision {
        return Err(Error::StaleRevision);
    }
    if plan.expires_at <= at || plan.matching.is_none() {
        return Err(Error::ReviewUnavailable);
    }
    Ok(plan)
}

pub(super) fn current_plan(tx: &Transaction<'_>, campaign_id: Uuid) -> Result<(i64, Plan)> {
    let active: Option<(i64, String)> = tx
        .query_row(
            "SELECT revision,plan FROM campaigns WHERE id=?1",
            [campaign_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    let (revision, json) = active.ok_or(Error::ReviewUnavailable)?;
    Ok((revision, stored(&json)?))
}

/// Using what was found needs no permission to search, so the plan may have
/// expired. A renewed plan keeps the result while its criteria are the same.
fn plan_for_use(tx: &Transaction<'_>, saved: &Decision) -> Result<Plan> {
    let (revision, plan) = current_plan(tx, saved.binding.campaign_id)?;
    if revision != saved.binding.revision && plan.matching.as_ref() != Some(&saved.plan) {
        return Err(Error::StaleRevision);
    }
    if plan.goal_id != saved.binding.goal_id || plan.matching.is_none() {
        return Err(Error::ReviewUnavailable);
    }
    Ok(plan)
}

/// A saved campaign result itself does not expire. The send, a new search and
/// every automatic action keep their own limits.
const NO_EXPIRY: i64 = i64::MAX;

pub(super) fn selected_snapshot(root: &Path) -> Result<Vec<ProfileFact>> {
    ProfileFactStore::new(root)
        .list()
        .map_err(|_| Error::StoreUnavailable)
}

pub(super) fn shortlist_receipt(id: &str, wire: &str, goal: Uuid) -> Result<Receipt> {
    let receipt: Receipt = stored(wire)?;
    if receipt.version != 1
        || receipt.assessment.binding.goal_id != goal
        || receipt.assessment.assessment_id.to_string() != id
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(receipt)
}

pub(super) fn read_receipt(
    tx: &Connection,
    campaign_id: Uuid,
    assessment_id: Uuid,
) -> Result<Receipt> {
    // A value which is not text is a record which cannot be read, not a failed store.
    let json: Option<Option<String>> = tx
        .query_row(
            "SELECT receipt FROM requests WHERE id=?1",
            [assessment_id.to_string()],
            |row| Ok(row.get_ref(0)?.as_str().ok().map(str::to_owned)),
        )
        .optional()
        .map_err(database_error)?;
    let receipt: Receipt = serde_json::from_str(&json.flatten().ok_or(Error::ReviewUnavailable)?)
        .map_err(|_| Error::ReviewUnavailable)?;
    if receipt.version != 1
        || receipt.assessment.binding.campaign_id != campaign_id
        || receipt.assessment.assessment_id != assessment_id
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(receipt)
}

pub(super) fn verify_historical_assessment(
    tx: &Transaction<'_>,
    id: Uuid,
    hash: &str,
    kind: &str,
    raw: &str,
) -> Result<bool> {
    if kind != "vacancy_assessment" {
        return Ok(false);
    }
    let saved: Receipt = stored(raw)?;
    let assessment = &saved.assessment;
    if saved.version != 1 || assessment.assessment_id != id {
        return Err(Error::StoreUnavailable);
    }
    if let Some(review_id) = saved.assessment_only_review_id {
        return retained::verify_historical_assessment(tx, hash, assessment, review_id);
    }
    let binding = &assessment.binding;
    let mut input = Assess {
        version: 1,
        request_id: id,
        campaign_id: binding.campaign_id,
        expected_revision: binding.revision,
        operation_id: binding.operation_id,
        verification_id: binding.verification_id,
        proposed_quotes: Vec::new(),
    };
    let operation = if saved.semantic_state.is_some() {
        "semantic_vacancy_assessment"
    } else {
        "assess_vacancy"
    };
    if hash == digest(&(operation, &input))? {
        return Ok(true);
    }
    if saved.semantic_state.is_some() || assessment.unresolved_citations.is_empty() {
        return Ok(false);
    }
    let Some(source) = verify::historical_greenhouse_observation(tx, binding)? else {
        return Ok(false);
    };
    let Some(quotes) = retained_quote_candidate(assessment, &source) else {
        return Ok(false);
    };
    input.proposed_quotes = quotes;
    Ok(hash == digest(&(operation, &input))?)
}

pub(super) fn decision_for(
    tx: &Transaction<'_>,
    binding: &AssessmentBinding,
) -> Result<Option<Decision>> {
    let id:Option<String>=tx.query_row(
        "SELECT id FROM (SELECT rowid AS position,id,
             CASE WHEN json_valid(receipt) THEN receipt END AS receipt FROM requests)
         WHERE json_extract(receipt,'$.kind')='vacancy_assessment'
         AND json_extract(receipt,'$.assessment.binding.campaignId')=?1
         AND json_extract(receipt,'$.assessment.binding.goalId')=?2
         AND json_extract(receipt,'$.assessment.binding.revision')=?3
         AND json_extract(receipt,'$.assessment.binding.operationId')=?4
         AND json_extract(receipt,'$.assessment.binding.verificationId')=?5 ORDER BY position DESC LIMIT 1",
        params![binding.campaign_id.to_string(),binding.goal_id.to_string(),binding.revision,binding.operation_id.to_string(),binding.verification_id.to_string()],
        |r|r.get(0)).optional().map_err(database_error)?;
    id.map(|id| {
        let id = Uuid::parse_str(&id).map_err(|_| Error::StoreUnavailable)?;
        let saved = read_receipt(tx, binding.campaign_id, id)?;
        if saved.assessment.binding != *binding {
            return Err(Error::StoreUnavailable);
        }
        Ok(saved.assessment)
    })
    .transpose()
}

fn validate(input: &Assess) -> Result<()> {
    ids(
        input.version,
        &[
            input.request_id,
            input.campaign_id,
            input.operation_id,
            input.verification_id,
        ],
    )
}

fn prepare(root: &Path, tx: &Transaction<'_>, input: &Assess, at: i64) -> Result<Work> {
    let active = active_plan(tx, input.campaign_id, input.expected_revision, at)?;
    GoalStore::new(root)
        .get_existing_goal(&active.goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let plan = active.matching.as_ref().ok_or(Error::ReviewUnavailable)?;
    let binding = AssessmentBinding {
        campaign_id: input.campaign_id,
        revision: input.expected_revision,
        goal_id: active.goal_id,
        operation_id: input.operation_id,
        verification_id: input.verification_id,
    };
    let source = verify::load_for_matching(tx, &binding)?;
    let facts = selected_snapshot(root)?;
    let assessment = evaluate(
        input.request_id,
        binding,
        plan,
        source.as_ref(),
        &facts,
        &input.proposed_quotes,
    )
    .map_err(|error| match error {
        EvaluationError::RejectedProposal => Error::InvalidRequest,
        EvaluationError::InvalidPlan | EvaluationError::InvalidObservation => {
            Error::StoreUnavailable
        }
    })?;
    let receipt = Receipt {
        version: 1,
        kind: ReceiptKind::VacancyAssessment,
        assessment,
        semantic_state: None,
        assessment_only_review_id: None,
    };
    Ok(Work {
        receipt,
        source,
        facts,
    })
}

fn view(receipt: &Receipt) -> Result<Value> {
    serde_json::to_value(receipt).map_err(|_| Error::StoreUnavailable)
}

pub(crate) fn assess(root: &Path, input: Assess, at: i64) -> Result<Value> {
    assess_guarded(root, input, at, None)
}

pub(super) fn assess_guarded(
    root: &Path,
    input: Assess,
    at: i64,
    permit: Option<&super::advance::Permit>,
) -> Result<Value> {
    validate(&input)?;
    let hash = digest(&("assess_vacancy", &input))?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(permit) = permit {
        permit.check(&tx, at)?;
    }
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    let work = prepare(root, &tx, &input, at)?;
    record(tx, input.request_id, &hash, view(&work.receipt)?)
}

fn semantic_connection(root: &Path, policy: &Policy) -> Result<ProviderConnection> {
    let store =
        ProviderStore::open(&root.join(CATALOG)).map_err(|_| Error::ConnectionUnavailable)?;
    let connection = store
        .resolve(policy.connection_id, policy.connection_generation)
        .map_err(|_| Error::ConnectionUnavailable)?;
    if matches!(
        &connection.route,
        ProviderRoute::OpenAiApi { .. } | ProviderRoute::LocalServer { .. }
    ) {
        Ok(connection)
    } else {
        Err(Error::ConnectionUnavailable)
    }
}

pub(super) fn check_model(root: &Path, plan: &Plan) -> Result<()> {
    if let Some(policy) = plan
        .matching
        .as_ref()
        .and_then(|plan| plan.semantic.as_ref())
    {
        semantic_connection(root, policy)?;
    }
    Ok(())
}

fn debit_available(tx: &Transaction<'_>, input: &Assess, quota: u8) -> Result<()> {
    let (total, already): (i64, i64) = tx.query_row(
        "SELECT count(*), coalesce(sum(json_extract(receipt, '$.assessment.binding.verificationId')=?3),0)
         FROM (SELECT CASE WHEN json_valid(receipt) THEN receipt END AS receipt FROM requests)
         WHERE json_extract(receipt, '$.semanticState') IS NOT NULL
          AND json_extract(receipt, '$.assessment.binding.campaignId')=?1
          AND json_extract(receipt, '$.assessment.binding.revision')=?2",
        params![input.campaign_id.to_string(), input.expected_revision, input.verification_id.to_string()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ).map_err(database_error)?;
    if total >= i64::from(quota) || already != 0 {
        return Err(Error::ReviewUnavailable);
    }
    Ok(())
}

pub(super) async fn production_assessment(
    root: &Path,
    input: Assess,
    clock: impl Fn() -> i64,
) -> Result<Value> {
    production_assessment_guarded(root, input, clock, None).await
}

pub(super) async fn production_assessment_guarded(
    root: &Path,
    input: Assess,
    clock: impl Fn() -> i64,
    permit: Option<&super::advance::Permit>,
) -> Result<Value> {
    assess_semantic_guarded(
        root,
        input,
        clock,
        |policy| semantic_connection(root, policy),
        |connection, context| async move {
            generation::generate_assessment(
                &connection,
                &ModelTurn {
                    instruction: semantic::INSTRUCTION.into(),
                    context,
                },
                &SystemVault::default(),
            )
            .await
        },
        permit,
    )
    .await
}

#[cfg(test)]
pub(super) async fn assess_semantic<C, F>(
    root: &Path,
    input: Assess,
    clock: impl Fn() -> i64,
    connect: impl Fn(&Policy) -> Result<C>,
    generate: impl FnOnce(C, Value) -> F,
) -> Result<Value>
where
    F: Future<Output = std::result::Result<String, Failure>>,
{
    assess_semantic_guarded(root, input, clock, connect, generate, None).await
}

async fn assess_semantic_guarded<C, F>(
    root: &Path,
    input: Assess,
    clock: impl Fn() -> i64,
    connect: impl Fn(&Policy) -> Result<C>,
    generate: impl FnOnce(C, Value) -> F,
    permit: Option<&super::advance::Permit>,
) -> Result<Value>
where
    F: Future<Output = std::result::Result<String, Failure>>,
{
    validate(&input)?;
    let hash = digest(&("semantic_vacancy_assessment", &input))?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(permit) = permit {
        permit.check(&tx, clock())?;
    }
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    let mut work = prepare(root, &tx, &input, clock())?;
    let policy = work
        .receipt
        .assessment
        .plan
        .semantic
        .clone()
        .ok_or(Error::ReviewUnavailable)?;
    let source = work.source.as_ref().ok_or(Error::ReviewUnavailable)?;
    let stage = ReviewInput::new(&work.receipt.assessment.plan, source, &work.facts)
        .ok_or(Error::ReviewUnavailable)?;
    let context = stage.context();
    if wire(&context)?.len() > 30 * 1024 {
        return Err(Error::InvalidRequest);
    }
    let connection = connect(&policy)?;
    debit_available(&tx, &input, policy.max_interpretations)?;
    work.receipt.semantic_state = Some(SemanticState::Uncertain);
    record(tx, input.request_id, &hash, view(&work.receipt)?)?;
    let model = generate(connection, context).await;
    let proposal = model
        .as_ref()
        .ok()
        .and_then(|body| stage.attribute(input.request_id, body));
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let fresh = prepare(root, &tx, &input, clock()).is_ok_and(|fresh| {
        fresh.receipt.assessment.plan == work.receipt.assessment.plan
            && fresh.source.as_ref() == Some(source)
            && ReviewInput::new(&fresh.receipt.assessment.plan, source, &fresh.facts).is_some()
    }) && connect(&policy).is_ok();
    let state = match (fresh, model, proposal) {
        (false, _, _) => SemanticState::Stale,
        (true, Ok(_), Some(proposal)) => {
            work.receipt.assessment = semantic::merge(work.receipt.assessment, proposal, &policy);
            SemanticState::Completed
        }
        (true, Err(Failure::Unavailable | Failure::Timeout | Failure::Disconnected), _) => {
            SemanticState::Uncertain
        }
        (
            true,
            Err(Failure::NotConfigured | Failure::Unsupported | Failure::VaultUnavailable),
            _,
        ) => SemanticState::Unavailable,
        (true, _, _) => SemanticState::Refused,
    };
    work.receipt.semantic_state = Some(state);
    let result = view(&work.receipt)?;
    if tx.execute(
        "UPDATE requests SET receipt=?3 WHERE id=?1 AND digest=?2 AND json_extract(receipt,'$.semanticState')='uncertain'",
        params![input.request_id.to_string(), hash, wire(&result)?],
    ).map_err(database_error)? != 1 {
        return Err(Error::StoreUnavailable);
    }
    tx.commit().map_err(database_error)?;
    Ok(result)
}

pub(crate) fn get(root: &Path, input: Get) -> Result<Value> {
    ids(input.version, &[input.campaign_id, input.assessment_id])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let receipt = read_receipt(&tx, input.campaign_id, input.assessment_id)?;
    view(&receipt)
}

pub(crate) fn handoff(root: &Path, input: Get) -> Result<Value> {
    ids(input.version, &[input.campaign_id, input.assessment_id])?;
    let handoff = eligible_for_packet(root, input.campaign_id, input.assessment_id)?;
    Ok(json!({"version":1,"status":"eligible","eligibility":handoff}))
}

pub(crate) fn adopt(root: &Path, input: Get) -> Result<Value> {
    ids(input.version, &[input.campaign_id, input.assessment_id])?;
    let vacancy = adopt_for_packet(root, input.campaign_id, input.assessment_id)?;
    Ok(
        json!({"version":1,"status":"adopted","vacancyId":vacancy.vacancy_id,
        "selection":vacancy.selection,"eligibility":vacancy.eligibility}),
    )
}

/// Hold the campaign snapshot while the normal vacancy store adopts its
/// strong source identity and resolves the exact source revision.
pub(crate) fn adopt_for_packet(
    root: &Path,
    campaign_id: Uuid,
    assessment_id: Uuid,
) -> Result<AdoptedVacancy> {
    adopt_for_packet_if(root, campaign_id, assessment_id, |_| Ok(()))
}

fn adopt_for_packet_if(
    root: &Path,
    campaign_id: Uuid,
    assessment_id: Uuid,
    check: impl FnOnce(&Eligibility) -> Result<()>,
) -> Result<AdoptedVacancy> {
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let receipt = read_receipt(&tx, campaign_id, assessment_id)?;
    let at = now();
    if receipt.assessment_only_review_id.is_some() {
        let (adopted, _) =
            retained::adoption::approved(root, &tx, &receipt, at, Error::StoreUnavailable)?;
        check(&adopted.eligibility)?;
        return Ok(adopted);
    }
    let (eligibility, observation) = eligible_campaign_assessment(root, &tx, receipt, at)?;
    check(&eligibility)?;
    adopt_selection(root, &eligibility, &observation)
}

pub(super) fn adopt_selection(
    root: &Path,
    eligibility: &Eligibility,
    observation: &OfficialObservation,
) -> Result<AdoptedVacancy> {
    let goal_id = eligibility.goal_id.to_string();
    let saved = VacancyStore::new(root)
        .adopt_official(&goal_id, observation)
        .map_err(|error| {
            if error.code == "stale_evidence" {
                Error::ReviewUnavailable
            } else {
                Error::StoreUnavailable
            }
        })?;
    let choices = assessment_store::choices(
        root,
        GetInput {
            goal_id,
            vacancy_id: saved.vacancy_id.clone(),
        },
    )
    .map_err(|_| Error::StoreUnavailable)?;
    let [choice] = choices.as_slice() else {
        return Err(Error::StoreUnavailable);
    };
    if choice.source.official_source.as_ref() != saved.official_source.as_ref() {
        return Err(Error::ReviewUnavailable);
    }
    Ok(AdoptedVacancy {
        vacancy_id: saved.vacancy_id,
        selection: choice.selection.clone(),
        eligibility: eligibility.clone(),
    })
}

pub(super) fn candidate_digest(campaign: Uuid, eligibility: &Eligibility) -> Result<String> {
    digest(&("campaign-packet-candidate-v1", campaign, eligibility))
}

pub(super) fn adopt_candidate(
    root: &Path,
    goal: Uuid,
    campaign: Uuid,
    assessment: Uuid,
    expected: &str,
) -> Result<AdoptedVacancy> {
    adopt_for_packet_if(root, campaign, assessment, |eligibility| {
        if eligibility.goal_id != goal || candidate_digest(campaign, eligibility)? != expected {
            return Err(Error::ReviewUnavailable);
        }
        Ok(())
    })
}

pub(crate) fn eligible_for_packet(
    root: &Path,
    campaign_id: Uuid,
    assessment_id: Uuid,
) -> Result<Eligibility> {
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    eligible(root, &tx, campaign_id, assessment_id, now())
}

/// Call inside the claim's campaign transaction. The caller still checks its
/// expected packet, destination, history and mandate before any external action.
pub(crate) fn eligible(
    root: &Path,
    tx: &Transaction<'_>,
    campaign_id: Uuid,
    assessment_id: Uuid,
    at: i64,
) -> Result<Eligibility> {
    eligible_source(root, tx, campaign_id, assessment_id, at).map(|(eligibility, _)| eligibility)
}

pub(super) fn eligible_source(
    root: &Path,
    tx: &Transaction<'_>,
    campaign_id: Uuid,
    assessment_id: Uuid,
    at: i64,
) -> Result<(Eligibility, OfficialObservation)> {
    // A list shows an adopted vacancy whose saved job cannot be read as one to
    // review, and goes on.
    eligible_source_or(
        root,
        tx,
        campaign_id,
        assessment_id,
        at,
        Error::ReviewUnavailable,
    )
}

/// As [`eligible_source`], for a send: a saved job which cannot be read is a store
/// failure, so that the vacancy is not passed by for it.
pub(super) fn eligible_source_to_send(
    root: &Path,
    tx: &Transaction<'_>,
    campaign_id: Uuid,
    assessment_id: Uuid,
    at: i64,
) -> Result<(Eligibility, OfficialObservation)> {
    eligible_source_or(
        root,
        tx,
        campaign_id,
        assessment_id,
        at,
        Error::StoreUnavailable,
    )
}

fn eligible_source_or(
    root: &Path,
    tx: &Transaction<'_>,
    campaign_id: Uuid,
    assessment_id: Uuid,
    at: i64,
    unread_job: Error,
) -> Result<(Eligibility, OfficialObservation)> {
    let receipt = read_receipt(tx, campaign_id, assessment_id)?;
    if receipt.assessment_only_review_id.is_some() {
        let (adopted, observation) =
            retained::adoption::approved(root, tx, &receipt, at, unread_job)?;
        return Ok((adopted.eligibility, observation));
    }
    eligible_campaign_assessment(root, tx, receipt, at)
}

pub(super) fn draft_evidence(
    root: &Path,
    tx: &Transaction<'_>,
    campaign_id: Uuid,
    assessment_id: Uuid,
    at: i64,
) -> Result<DraftEvidence> {
    let receipt = read_receipt(tx, campaign_id, assessment_id)?;
    if receipt.assessment_only_review_id.is_some() {
        return retained::adoption::draft_evidence(root, tx, receipt, at);
    }
    let saved = receipt.assessment;
    let active = plan_for_use(tx, &saved).map_err(|error| match error {
        Error::ReviewUnavailable => Error::StaleRevision,
        error => error,
    })?;
    if source_check::withdrawn(tx, &saved.binding)?.is_some() {
        return Err(Error::StaleRevision);
    }
    GoalStore::new(root)
        .require_draft_goal(&active.goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let plan = active.matching.ok_or(Error::StaleRevision)?;
    let model = match (receipt.semantic_state, &saved.interpretation) {
        (None, None) => None,
        (Some(SemanticState::Completed), Some(_)) => {
            let policy = plan.semantic.as_ref().ok_or(Error::ReviewUnavailable)?;
            Some((policy.connection_id, policy.connection_generation))
        }
        _ => return Err(Error::ReviewUnavailable),
    };
    let observation =
        verify::load_for_draft(tx, &saved.binding)?.ok_or(Error::ReviewUnavailable)?;
    Ok(DraftEvidence {
        observation,
        adopted_selection: None,
        expires_at: NO_EXPIRY,
        model,
        certify: Box::new(move |source, facts| {
            saved
                .eligible(&saved.binding, NO_EXPIRY, at, &plan, source, facts)
                .ok_or(Error::StaleRevision)
        }),
    })
}

pub(super) fn with_draft_model<T>(
    root: &Path,
    id: Uuid,
    generation: Uuid,
    action: impl FnOnce() -> Result<T>,
) -> Result<T> {
    use crate::career_document_db::{check_read_snapshot, open_bound_initialized_read};
    let unavailable = |_| Error::ConnectionUnavailable;
    // Older and ordinary catalogs use their existing owner-bound file mode.
    let witness =
        StoreFile::bind(root, CATALOG, false).map_err(|_| Error::ConnectionUnavailable)?;
    let mut db = open_bound_initialized_read(&witness, root, CATALOG).map_err(unavailable)?;
    let tx = db.transaction().map_err(|_| Error::ConnectionUnavailable)?;
    let connection = ProviderStore::resolve_current_catalog(&tx, id, generation)
        .map_err(|_| Error::ConnectionUnavailable)?;
    if !matches!(
        connection.route,
        ProviderRoute::OpenAiApi { .. } | ProviderRoute::LocalServer { .. }
    ) {
        return Err(Error::ConnectionUnavailable);
    }
    check_read_snapshot(&witness, root, CATALOG).map_err(unavailable)?;
    action()
}

#[test]
fn draft_model_proof_requires_active_sql_and_embedded_configuration_identity() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let path = root.join(CATALOG);
    let config = ProviderConnection {
        id: Uuid::new_v4(),
        generation: Uuid::new_v4(),
        route: ProviderRoute::LocalServer {
            port: 11434,
            model: "synthetic-model".into(),
        },
    };
    ProviderStore::open(&path)
        .unwrap()
        .save(&config, None)
        .unwrap();
    assert_eq!(
        with_draft_model(root, config.id, config.generation, || Ok(42)),
        Ok(42)
    );
    let db = Connection::open(path).unwrap();
    let expected_id = config.id.to_string();
    let expected_generation = config.generation.to_string();
    let encoded = serde_json::to_string(&config).unwrap();
    let different_id = Uuid::new_v4().to_string();
    let different_generation = Uuid::new_v4().to_string();
    let embedded_mismatch = serde_json::to_string(&ProviderConnection {
        id: Uuid::new_v4(),
        ..config.clone()
    })
    .unwrap();
    for (id, generation, active, value) in [
        (&different_id, &expected_generation, true, &encoded),
        (&expected_id, &different_generation, true, &encoded),
        (&expected_id, &expected_generation, false, &encoded),
        (&expected_id, &expected_generation, true, &embedded_mismatch),
    ] {
        assert_eq!(
            db.execute(
                "UPDATE provider_connections SET id=?,generation=?,active=?,config=?",
                params![id, generation, active, value]
            )
            .unwrap(),
            1
        );
        assert_eq!(
            with_draft_model(root, config.id, config.generation, || -> Result<()> {
                panic!("no model work")
            }),
            Err(Error::ConnectionUnavailable)
        );
    }
}

pub(super) fn assessment_reference(
    tx: &Transaction<'_>,
    campaign_id: Uuid,
    assessment_id: Uuid,
) -> Result<super::retained_browser::Reference> {
    let binding = read_receipt(tx, campaign_id, assessment_id)?
        .assessment
        .binding;
    Ok(super::retained_browser::Reference {
        goal_id: binding.goal_id,
        campaign_id: binding.campaign_id,
        operation_id: binding.operation_id,
        verification_id: binding.verification_id,
    })
}

fn eligible_campaign_assessment(
    root: &Path,
    tx: &Transaction<'_>,
    receipt: Receipt,
    at: i64,
) -> Result<(Eligibility, OfficialObservation)> {
    let semantic = match (receipt.semantic_state, &receipt.assessment.interpretation) {
        (None, None) => false,
        (Some(SemanticState::Completed), Some(_)) => true,
        _ => return Err(Error::ReviewUnavailable),
    };
    let saved = receipt.assessment;
    let active = plan_for_use(tx, &saved)?;
    if source_check::withdrawn(tx, &saved.binding)?.is_some() {
        return Err(Error::ReviewUnavailable);
    }
    GoalStore::new(root)
        .get_existing_goal(&active.goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let plan = active.matching.as_ref().ok_or(Error::ReviewUnavailable)?;
    if semantic {
        check_model(root, &active)?;
    }
    let latest = verify::load_for_matching(tx, &saved.binding)?.ok_or(Error::ReviewUnavailable)?;
    let facts = selected_snapshot(root)?;
    let eligibility = saved
        .eligible(&saved.binding, NO_EXPIRY, at, plan, &latest, &facts)
        .ok_or(Error::ReviewUnavailable)?;
    Ok((eligibility, latest))
}

#[cfg(test)]
mod debit_tests {
    use super::*;

    #[test]
    fn a_saved_record_which_is_not_json_does_not_stop_the_count_of_model_questions() {
        let mut db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE requests(id TEXT PRIMARY KEY, digest TEXT, receipt TEXT);
             INSERT INTO requests VALUES('unreadable','digest','{');",
        )
        .unwrap();
        let input = Assess {
            version: 1,
            request_id: Uuid::new_v4(),
            campaign_id: Uuid::new_v4(),
            expected_revision: 1,
            operation_id: Uuid::new_v4(),
            verification_id: Uuid::new_v4(),
            proposed_quotes: Vec::new(),
        };
        let tx = db.transaction().unwrap();
        assert_eq!(debit_available(&tx, &input, 1), Ok(()));
    }
}
