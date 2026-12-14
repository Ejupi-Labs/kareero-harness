//! Reviewed deterministic assessment of an official Panta source occurrence.
use super::{local_context, matching, panta_intake, panta_official, panta_source, *};
use crate::vacancy_assessment::matching::{
    Decision, LocalAssessmentBinding, ObservationVersion, evaluate,
};

mod historical_adoption;
pub(crate) use historical_adoption::{
    HistoricalAdoption, HistoricalAdoptionError, read_historical_adoption,
};

const REVIEW: &str = "panta_local_assessment_review";
const ASSESSMENT: &str = "panta_local_assessment";
const ADOPTION_REVIEW: &str = "panta_local_adoption_review";
const ADOPTION: &str = "panta_local_adoption";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewInput {
    version: u8,
    request_id: Uuid,
    pub(super) goal_id: Uuid,
    operation_id: Uuid,
    verification_id: Uuid,
    expires_at: i64,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AuthorizeInput {
    version: u8,
    request_id: Uuid,
    pub(super) goal_id: Uuid,
    review_id: Uuid,
    review_digest: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GetInput {
    version: u8,
    pub(super) goal_id: Uuid,
    assessment_id: Uuid,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AdoptionReviewInput {
    version: u8,
    request_id: Uuid,
    pub(super) goal_id: Uuid,
    assessment_id: Uuid,
    expires_at: i64,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AdoptionInput {
    version: u8,
    request_id: Uuid,
    pub(super) goal_id: Uuid,
    review_id: Uuid,
    review_digest: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AdoptionStatusInput {
    version: u8,
    pub(super) goal_id: Uuid,
    adoption_id: Uuid,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AdoptionReview {
    version: u8,
    kind: String,
    status: String,
    review_id: Uuid,
    review_digest: String,
    input: AdoptionReviewInput,
    assessment_digest: String,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReviewReceipt {
    version: u8,
    kind: String,
    status: String,
    review_id: Uuid,
    review_digest: String,
    input: ReviewInput,
    binding: LocalAssessmentBinding,
    observation: ObservationVersion,
    matching: MatchingPlan,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AssessmentReceipt {
    version: u8,
    kind: String,
    status: String,
    review_id: Uuid,
    review_digest: String,
    assessment: Decision<LocalAssessmentBinding>,
}

fn expires(end: i64, at: i64) -> bool {
    end > at && end.checked_sub(at).is_some_and(|s| s <= 31 * 86400)
}
fn evidence(
    root: &Path,
    tx: &Transaction<'_>,
    input: &ReviewInput,
    at: i64,
) -> Result<(
    panta_source::Anchor,
    LocalAssessmentBinding,
    MatchingPlan,
    crate::vacancy_assessment::official_observation::OfficialObservation,
)> {
    let occurrence = panta_intake::load(tx, input.goal_id, input.operation_id)?;
    panta_intake::scope(tx, &occurrence.scope, input.goal_id, at)?;
    let panta_intake::Scope::Local {
        context_id,
        expected_revision,
    } = occurrence.scope
    else {
        return Err(Error::ReviewUnavailable);
    };
    let context =
        local_context::context(tx, context_id, input.goal_id)?.ok_or(Error::ReviewUnavailable)?;
    if context.revision != expected_revision || context.matching.semantic.is_some() {
        return Err(Error::ReviewUnavailable);
    }
    let saved = panta_official::load(tx, input.goal_id, input.operation_id, input.verification_id)?;
    let source = panta_official::observation(&saved)
        .filter(|o| o.has_adoptable_identity())
        .ok_or(Error::ReviewUnavailable)?
        .clone();
    GoalStore::new(root)
        .get_existing_goal(&input.goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    Ok((
        occurrence.anchor,
        LocalAssessmentBinding {
            goal_id: input.goal_id,
            context_id,
            context_revision: expected_revision,
            operation_id: input.operation_id,
            verification_id: input.verification_id,
        },
        context.matching,
        source,
    ))
}
fn review_digest(
    id: Uuid,
    input: &ReviewInput,
    binding: &LocalAssessmentBinding,
    matching: &MatchingPlan,
    observation: &ObservationVersion,
) -> Result<String> {
    digest(&(REVIEW, id, input, binding, matching, observation))
}
fn read_review(tx: &Transaction<'_>, id: Uuid) -> Result<ReviewReceipt> {
    let raw: Option<(String, String)> = tx
        .query_row(
            "SELECT digest,receipt FROM requests WHERE id=?1",
            [id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    let (hash, raw) = raw.ok_or(Error::ReviewUnavailable)?;
    let saved: ReviewReceipt = stored(&raw)?;
    if saved.version != 1
        || saved.kind != REVIEW
        || saved.status != "review"
        || saved.review_id != id
        || saved.input.request_id != id
        || hash != digest(&(REVIEW, &saved.input))?
        || saved.review_digest
            != review_digest(
                id,
                &saved.input,
                &saved.binding,
                &saved.matching,
                &saved.observation,
            )?
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(saved)
}
pub(super) fn review(root: &Path, input: ReviewInput) -> Result<Value> {
    ids(
        input.version,
        &[
            input.request_id,
            input.goal_id,
            input.operation_id,
            input.verification_id,
        ],
    )?;
    let hash = digest(&(REVIEW, &input))?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    let at = now();
    if !expires(input.expires_at, at) {
        return Err(Error::InvalidRequest);
    }
    let (anchor, binding, matching, source) = evidence(root, &tx, &input, at)?;
    let observation = ObservationVersion::from(&source);
    // Review is local and advisory; authorization rejoins under the source fence.
    let review = ReviewReceipt {
        version: 1,
        kind: REVIEW.into(),
        status: "review".into(),
        review_id: input.request_id,
        review_digest: review_digest(input.request_id, &input, &binding, &matching, &observation)?,
        input,
        binding,
        matching,
        observation,
    };
    drop(anchor);
    record(
        tx,
        review.review_id,
        &hash,
        serde_json::to_value(review).map_err(|_| Error::StoreUnavailable)?,
    )
}
pub(super) fn authorize(root: &Path, input: AuthorizeInput) -> Result<Value> {
    ids(
        input.version,
        &[input.request_id, input.goal_id, input.review_id],
    )?;
    let hash = digest(&(ASSESSMENT, &input))?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let initial = {
        let tx = db.transaction().map_err(database_error)?;
        if let Some(prior) = replay(&tx, input.request_id, &hash)? {
            return Ok(prior);
        }
        read_review(&tx, input.review_id)?
    };
    if initial.input.goal_id != input.goal_id || initial.review_digest != input.review_digest {
        return Err(Error::ReviewUnavailable);
    }
    let anchor = {
        let tx = db.transaction().map_err(database_error)?;
        evidence(root, &tx, &initial.input, now())?.0
    };
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    panta_source::with_rejoined(root, &anchor, || {
        let saved = read_review(&tx, input.review_id)?;
        if saved.input.goal_id != input.goal_id
            || saved.review_digest != input.review_digest
            || !expires(saved.input.expires_at, now())
        {
            return Err(Error::ReviewUnavailable);
        }
        let (current, binding, plan, source) = evidence(root, &tx, &saved.input, now())?;
        if current != anchor
            || binding != saved.binding
            || plan != saved.matching
            || ObservationVersion::from(&source) != saved.observation
        {
            return Err(Error::ReviewUnavailable);
        }
        let used:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM requests WHERE json_extract(receipt,'$.kind')=?1 AND json_extract(receipt,'$.reviewId')=?2)",params![ASSESSMENT,input.review_id.to_string()],|r|r.get(0)).map_err(database_error)?;
        if used {
            return Err(Error::RequestConflict);
        }
        let facts = matching::selected_snapshot(root)?;
        let decision = evaluate(input.request_id, binding, &plan, Some(&source), &facts, &[])
            .map_err(|_| Error::StoreUnavailable)?;
        if !expires(saved.input.expires_at, now()) {
            return Err(Error::ReviewUnavailable);
        }
        let receipt = AssessmentReceipt {
            version: 1,
            kind: ASSESSMENT.into(),
            status: "assessed".into(),
            review_id: input.review_id,
            review_digest: input.review_digest.clone(),
            assessment: decision,
        };
        record(
            tx,
            input.request_id,
            &hash,
            serde_json::to_value(receipt).map_err(|_| Error::StoreUnavailable)?,
        )
    })
}
pub(super) fn get(root: &Path, input: GetInput) -> Result<Value> {
    ids(input.version, &[input.goal_id, input.assessment_id])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let saved = load(&tx, input.goal_id, input.assessment_id)?;
    serde_json::to_value(saved).map_err(|_| Error::StoreUnavailable)
}

fn load(tx: &Transaction<'_>, goal_id: Uuid, assessment_id: Uuid) -> Result<AssessmentReceipt> {
    let raw: Option<(String, String)> = tx
        .query_row(
            "SELECT digest,receipt FROM requests WHERE id=?1",
            [assessment_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    let (hash, raw) = raw.ok_or(Error::ReviewUnavailable)?;
    let saved: AssessmentReceipt = stored(&raw)?;
    let review = read_review(tx, saved.review_id)?;
    let approval = AuthorizeInput {
        version: 1,
        request_id: assessment_id,
        goal_id,
        review_id: saved.review_id,
        review_digest: saved.review_digest.clone(),
    };
    if saved.version != 1
        || saved.kind != ASSESSMENT
        || saved.status != "assessed"
        || saved.assessment.assessment_id != assessment_id
        || saved.assessment.binding.goal_id != goal_id
        || saved.review_digest != review.review_digest
        || saved.assessment.binding != review.binding
        || saved.assessment.plan != review.matching
        || saved.assessment.observation.as_ref() != Some(&review.observation)
        || hash != digest(&(ASSESSMENT, &approval))?
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(saved)
}

fn eligible(
    root: &Path,
    tx: &Transaction<'_>,
    assessment: &AssessmentReceipt,
    expires_at: i64,
    at: i64,
) -> Result<(
    crate::vacancy_assessment::matching::Eligibility,
    crate::vacancy_assessment::official_observation::OfficialObservation,
)> {
    let (binding, plan, source) =
        eligibility_inputs(root, tx, assessment, at, Error::ReviewUnavailable)?;
    let facts = matching::selected_snapshot(root)?;
    let eligible = assessment
        .assessment
        .eligible_local(&binding, expires_at, at, &plan, &source, &facts)
        .ok_or(Error::ReviewUnavailable)?;
    Ok((eligible, source))
}

fn eligibility_inputs(
    root: &Path,
    tx: &Transaction<'_>,
    assessment: &AssessmentReceipt,
    at: i64,
    changed: Error,
) -> Result<(
    LocalAssessmentBinding,
    MatchingPlan,
    vacancy_assessment::official_observation::OfficialObservation,
)> {
    let review = read_review(tx, assessment.review_id)?;
    let (_, binding, plan, source) = evidence(root, tx, &review.input, at)?;
    let current = ObservationVersion::from(&source);
    if changed == Error::StaleRevision
        && current.verification_id == review.observation.verification_id
        && current != review.observation
    {
        return Err(Error::StoreUnavailable);
    }
    if binding != review.binding || plan != review.matching || current != review.observation {
        return Err(changed);
    }
    Ok((binding, plan, source))
}

fn adoption_digest(
    id: Uuid,
    input: &AdoptionReviewInput,
    assessment_digest: &str,
) -> Result<String> {
    digest(&(ADOPTION_REVIEW, id, input, assessment_digest))
}
fn read_adoption_review(tx: &Transaction<'_>, id: Uuid) -> Result<AdoptionReview> {
    let raw: Option<(String, String)> = tx
        .query_row(
            "SELECT digest,receipt FROM requests WHERE id=?1",
            [id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    let (hash, raw) = raw.ok_or(Error::ReviewUnavailable)?;
    let saved: AdoptionReview = stored(&raw)?;
    if saved.version != 1
        || saved.kind != ADOPTION_REVIEW
        || saved.status != "review"
        || saved.review_id != id
        || saved.input.request_id != id
        || hash != digest(&(ADOPTION_REVIEW, &saved.input))?
        || saved.review_digest != adoption_digest(id, &saved.input, &saved.assessment_digest)?
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(saved)
}
pub(super) fn review_adoption(root: &Path, input: AdoptionReviewInput) -> Result<Value> {
    ids(
        input.version,
        &[input.request_id, input.goal_id, input.assessment_id],
    )?;
    let hash = digest(&(ADOPTION_REVIEW, &input))?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    let at = now();
    if !expires(input.expires_at, at) {
        return Err(Error::InvalidRequest);
    }
    let assessment = load(&tx, input.goal_id, input.assessment_id)?;
    let _ = eligible(root, &tx, &assessment, input.expires_at, at)?;
    let assessment_digest = digest(&assessment)?;
    let reviewed = AdoptionReview {
        version: 1,
        kind: ADOPTION_REVIEW.into(),
        status: "review".into(),
        review_id: input.request_id,
        review_digest: adoption_digest(input.request_id, &input, &assessment_digest)?,
        input,
        assessment_digest,
    };
    record(
        tx,
        reviewed.review_id,
        &hash,
        serde_json::to_value(reviewed).map_err(|_| Error::StoreUnavailable)?,
    )
}
pub(super) fn adopt(root: &Path, input: AdoptionInput) -> Result<Value> {
    ids(
        input.version,
        &[input.request_id, input.goal_id, input.review_id],
    )?;
    let hash = digest(&(ADOPTION, &input))?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    let review = read_adoption_review(&tx, input.review_id)?;
    if review.input.goal_id != input.goal_id
        || review.review_digest != input.review_digest
        || !expires(review.input.expires_at, now())
    {
        return Err(Error::ReviewUnavailable);
    }
    let used = has_unexpired_adoption(&tx, input.goal_id, review.input.assessment_id, now())?;
    if used {
        return Err(Error::RequestConflict);
    }
    let assessment = load(&tx, input.goal_id, review.input.assessment_id)?;
    if digest(&assessment)? != review.assessment_digest {
        return Err(Error::ReviewUnavailable);
    }
    let (eligibility, source) = eligible(root, &tx, &assessment, review.input.expires_at, now())?;
    if !expires(review.input.expires_at, now()) {
        return Err(Error::ReviewUnavailable);
    }
    let adopted = matching::adopt_selection(root, &eligibility, &source)?;
    record(
        tx,
        input.request_id,
        &hash,
        json!({"version":1,"kind":ADOPTION,"status":"adopted","adoptionId":input.request_id,
        "goalId":input.goal_id,"assessmentId":review.input.assessment_id,"expiresAt":review.input.expires_at,"reviewId":input.review_id,"reviewDigest":input.review_digest,"vacancyId":adopted.vacancy_id,
        "selection":adopted.selection,"eligibility":adopted.eligibility}),
    )
}

fn has_unexpired_adoption(
    tx: &Transaction<'_>,
    goal: Uuid,
    assessment: Uuid,
    at: i64,
) -> Result<bool> {
    let last:Option<String>=tx.query_row("SELECT json_extract(a.receipt,'$.reviewId') FROM requests a WHERE json_extract(a.receipt,'$.kind')=?1 AND json_extract(a.receipt,'$.goalId')=?2 AND json_extract(a.receipt,'$.assessmentId')=?3 ORDER BY a.rowid DESC LIMIT 1",params![ADOPTION,goal.to_string(),assessment.to_string()],|r|r.get(0)).optional().map_err(database_error)?;
    let Some(last) = last else { return Ok(false) };
    let review_id = Uuid::parse_str(&last).map_err(|_| Error::StoreUnavailable)?;
    let review = read_adoption_review(tx, review_id)?;
    if review.input.goal_id != goal || review.input.assessment_id != assessment {
        return Err(Error::StoreUnavailable);
    }
    Ok(review.input.expires_at > at)
}

pub(super) fn adoption_status(root: &Path, input: AdoptionStatusInput) -> Result<Value> {
    ids(input.version, &[input.goal_id, input.adoption_id])?;
    let Some(mut db) = open(root, false)? else {
        return Ok(json!({"version":1,"status":"absent"}));
    };
    let tx = db.transaction().map_err(database_error)?;
    let row: Option<(String, String)> = tx
        .query_row(
            "SELECT digest,receipt FROM requests WHERE id=?1",
            [input.adoption_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    let Some((hash, raw)) = row else {
        return Ok(json!({"version":1,"status":"absent"}));
    };
    let value: Value = stored(&raw)?;
    let review_id: Uuid = serde_json::from_value(
        value
            .get("reviewId")
            .cloned()
            .ok_or(Error::StoreUnavailable)?,
    )
    .map_err(|_| Error::StoreUnavailable)?;
    let review = read_adoption_review(&tx, review_id)?;
    let request = AdoptionInput {
        version: 1,
        request_id: input.adoption_id,
        goal_id: input.goal_id,
        review_id,
        review_digest: review.review_digest.clone(),
    };
    if review.input.goal_id != input.goal_id
        || hash != digest(&(ADOPTION, &request))?
        || value.get("version") != Some(&json!(1))
        || value.get("kind") != Some(&json!(ADOPTION))
        || value.get("status") != Some(&json!("adopted"))
        || value.get("goalId") != Some(&json!(input.goal_id))
        || value.get("assessmentId") != Some(&json!(review.input.assessment_id))
        || value.get("expiresAt") != Some(&json!(review.input.expires_at))
        || value.get("adoptionId") != Some(&json!(input.adoption_id))
        || value.get("reviewDigest") != Some(&json!(review.review_digest))
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(value)
}

/// Rejoin an explicitly adopted local assessment for packet and delivery gates.
/// This is passive: it never adopts again or performs a provider request.
pub(super) fn eligible_source(
    root: &Path,
    tx: &Transaction<'_>,
    goal: Uuid,
    context: Uuid,
    assessment_id: Uuid,
    at: i64,
) -> Result<(
    crate::vacancy_assessment::matching::Eligibility,
    crate::vacancy_assessment::official_observation::OfficialObservation,
    crate::vacancy_assessment::Selection,
)> {
    packet_source(root, tx, goal, context, assessment_id, at, false)
}

pub(super) fn current_packet_source(
    root: &Path,
    tx: &Transaction<'_>,
    goal: Uuid,
    context: Uuid,
    assessment_id: Uuid,
    at: i64,
) -> Result<(
    crate::vacancy_assessment::matching::Eligibility,
    crate::vacancy_assessment::official_observation::OfficialObservation,
    crate::vacancy_assessment::Selection,
)> {
    packet_source(root, tx, goal, context, assessment_id, at, true)
}

fn packet_source(
    root: &Path,
    tx: &Transaction<'_>,
    goal: Uuid,
    context: Uuid,
    assessment_id: Uuid,
    at: i64,
    require_current: bool,
) -> Result<(
    crate::vacancy_assessment::matching::Eligibility,
    crate::vacancy_assessment::official_observation::OfficialObservation,
    crate::vacancy_assessment::Selection,
)> {
    let (assessment, expires_at, selection) = retained_adoption(tx, goal, context, assessment_id)?;
    if !expires(expires_at, at) {
        return Err(Error::ReviewUnavailable);
    }
    let (eligibility, source) = eligible(root, tx, &assessment, expires_at, at)?;
    let choice = if require_current {
        panta_official::require_current_for_draft(tx, goal, context, &source)?;
        crate::assessment_store::existing_adopted_choice(root, &selection)
            .map_err(|_| Error::ReviewUnavailable)?
    } else {
        let choices = crate::assessment_store::choices(
            root,
            crate::vacancies::GetInput {
                goal_id: goal.to_string(),
                vacancy_id: selection.vacancy_id.clone(),
            },
        )
        .map_err(|_| Error::ReviewUnavailable)?;
        let [choice] = <[_; 1]>::try_from(choices).map_err(|_| Error::ReviewUnavailable)?;
        choice
    };
    let expected = crate::vacancies::OfficialVacancySource {
        authority: source.identity.authority.clone(),
        tenant: source.identity.tenant.clone(),
        posting_id: source.identity.posting_id.clone(),
        verification_id: source.verification_id,
        response_sha256: source.response_sha256.clone(),
        content_sha256: source.content_sha256.clone(),
        text_sha256: source.text_sha256.clone(),
    };
    if choice.selection != selection || choice.source.official_source.as_ref() != Some(&expected) {
        return Err(Error::ReviewUnavailable);
    }
    Ok((eligibility, source, selection))
}

fn retained_adoption(
    tx: &Transaction<'_>,
    goal: Uuid,
    context: Uuid,
    assessment_id: Uuid,
) -> Result<(AssessmentReceipt, i64, vacancy_assessment::Selection)> {
    let assessment = load(tx, goal, assessment_id)?;
    if assessment.assessment.binding.context_id != context {
        return Err(Error::ReviewUnavailable);
    }
    let rows=tx.prepare("SELECT a.id,a.digest,a.receipt FROM requests a WHERE json_extract(a.receipt,'$.kind')=?1 AND json_extract(a.receipt,'$.goalId')=?2 AND json_extract(a.receipt,'$.assessmentId')=?3 ORDER BY a.rowid DESC LIMIT 1")
        .and_then(|mut q|q.query_map(params![ADOPTION,goal.to_string(),assessment_id.to_string()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()).map_err(database_error)?;
    let [(id, hash, raw)] = rows.as_slice() else {
        return Err(Error::ReviewUnavailable);
    };
    let value: Value = stored(raw)?;
    let review_id: Uuid = serde_json::from_value(
        value
            .get("reviewId")
            .cloned()
            .ok_or(Error::StoreUnavailable)?,
    )
    .map_err(|_| Error::StoreUnavailable)?;
    let review = read_adoption_review(tx, review_id)?;
    let adoption_id = Uuid::parse_str(id).map_err(|_| Error::StoreUnavailable)?;
    let request = AdoptionInput {
        version: 1,
        request_id: adoption_id,
        goal_id: goal,
        review_id,
        review_digest: review.review_digest.clone(),
    };
    if value.get("version") != Some(&json!(1))
        || review.input.goal_id != goal
        || review.input.assessment_id != assessment_id
        || *hash != digest(&(ADOPTION, &request))?
        || review.assessment_digest != digest(&assessment)?
        || value.get("status") != Some(&json!("adopted"))
        || value.get("expiresAt") != Some(&json!(review.input.expires_at))
        || value.get("adoptionId") != Some(&json!(adoption_id))
        || value.get("reviewDigest") != Some(&json!(review.review_digest))
    {
        return Err(Error::ReviewUnavailable);
    }
    let selection: crate::vacancy_assessment::Selection = serde_json::from_value(
        value
            .get("selection")
            .cloned()
            .ok_or(Error::StoreUnavailable)?,
    )
    .map_err(|_| Error::StoreUnavailable)?;
    let vacancy_id = value
        .get("vacancyId")
        .and_then(Value::as_str)
        .ok_or(Error::StoreUnavailable)?;
    if selection.goal_id != goal.to_string() || selection.vacancy_id != vacancy_id {
        return Err(Error::ReviewUnavailable);
    }
    Ok((assessment, review.input.expires_at, selection))
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RetainedShortlist {
    rows: Vec<RetainedShortlistRow>,
    unavailable: bool,
}

impl RetainedShortlist {
    pub(super) fn unavailable() -> Self {
        Self {
            unavailable: true,
            ..Self::default()
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RetainedShortlistRow {
    context_id: Uuid,
    assessment_id: Uuid,
    observation: ObservationVersion,
    selection: vacancy_assessment::Selection,
    eligible: bool,
}

pub(super) fn retained_shortlist(
    root: &Path,
    tx: &Transaction<'_>,
    goal: Uuid,
    at: i64,
) -> Result<RetainedShortlist> {
    let rows = tx
        .prepare(
            "SELECT DISTINCT json_extract(adoption.receipt,'$.assessmentId'),
            json_extract(assessment.receipt,'$.assessment.binding.contextId')
         FROM requests adoption LEFT JOIN requests assessment
            ON assessment.id=json_extract(adoption.receipt,'$.assessmentId')
         WHERE json_extract(adoption.receipt,'$.kind')=?1
           AND json_extract(adoption.receipt,'$.goalId')=?2 ORDER BY 1",
        )
        .and_then(|mut query| {
            query
                .query_map(params![ADOPTION, goal.to_string()], |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(database_error)?;
    let mut list = RetainedShortlist::default();
    for (assessment, context) in rows {
        let parse = |value: Option<String>| value.and_then(|id| Uuid::parse_str(&id).ok());
        let (Some(assessment_id), Some(context_id)) = (parse(assessment), parse(context)) else {
            list.unavailable = true;
            continue;
        };
        let row = match current_packet_source(root, tx, goal, context_id, assessment_id, at) {
            Ok((eligible, _, selection)) => Some((eligible.observation_revision, selection, true)),
            Err(_) => retained_adoption(tx, goal, context_id, assessment_id)
                .ok()
                .and_then(|(receipt, _, selection)| {
                    receipt
                        .assessment
                        .observation
                        .map(|observation| (observation, selection, false))
                }),
        };
        if let Some((observation, selection, eligible)) = row {
            list.rows.push(RetainedShortlistRow {
                context_id,
                assessment_id,
                observation,
                selection,
                eligible,
            });
        } else {
            list.unavailable = true;
        }
    }
    Ok(list)
}

pub(super) fn draft_evidence(
    root: &Path,
    tx: &Transaction<'_>,
    goal: Uuid,
    context: Uuid,
    assessment_id: Uuid,
    at: i64,
) -> Result<DraftEvidence> {
    let (assessment, expires_at, selection) = retained_adoption(tx, goal, context, assessment_id)?;
    if expires_at <= at {
        return Err(Error::StaleRevision);
    }
    if !expires(expires_at, at) {
        return Err(Error::StoreUnavailable);
    }
    GoalStore::new(root)
        .require_draft_goal(&goal.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let (binding, plan, observation) =
        eligibility_inputs(root, tx, &assessment, at, Error::StaleRevision)?;
    panta_official::require_current_for_draft(tx, goal, context, &observation)?;
    Ok(DraftEvidence {
        observation,
        adopted_selection: Some(selection),
        expires_at,
        model: None,
        certify: Box::new(move |source, facts| {
            assessment
                .assessment
                .eligible_local(&binding, expires_at, at, &plan, source, facts)
                .ok_or(Error::StaleRevision)
        }),
    })
}

#[cfg(test)]
mod expiry_tests {
    use super::*;
    #[test]
    fn adoption_rejects_overlap_but_allows_an_explicit_renewal_after_expiry() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE requests(id TEXT PRIMARY KEY,digest TEXT NOT NULL,receipt TEXT NOT NULL)",
        )
        .unwrap();
        let goal = Uuid::new_v4();
        let assessment = Uuid::new_v4();
        let review = Uuid::new_v4();
        let input = AdoptionReviewInput {
            version: 1,
            request_id: review,
            goal_id: goal,
            assessment_id: assessment,
            expires_at: 20,
        };
        let assessed = "a".repeat(64);
        let saved = AdoptionReview {
            version: 1,
            kind: ADOPTION_REVIEW.into(),
            status: "review".into(),
            review_id: review,
            review_digest: adoption_digest(review, &input, &assessed).unwrap(),
            input: input.clone(),
            assessment_digest: assessed,
        };
        db.execute(
            "INSERT INTO requests VALUES(?1,?2,?3)",
            params![
                review.to_string(),
                digest(&(ADOPTION_REVIEW, &input)).unwrap(),
                serde_json::to_string(&saved).unwrap()
            ],
        )
        .unwrap();
        db.execute(
            "INSERT INTO requests VALUES(?1,'x',?2)",
            params![
                Uuid::new_v4().to_string(),
                json!({"kind":ADOPTION,"goalId":goal,"assessmentId":assessment,"reviewId":review})
                    .to_string()
            ],
        )
        .unwrap();
        let tx = db.transaction().unwrap();
        assert!(has_unexpired_adoption(&tx, goal, assessment, 19).unwrap());
        assert!(!has_unexpired_adoption(&tx, goal, assessment, 20).unwrap());
        assert!(!has_unexpired_adoption(&tx, Uuid::new_v4(), assessment, 19).unwrap());
    }
}
