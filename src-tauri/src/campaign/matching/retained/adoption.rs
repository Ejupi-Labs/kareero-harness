use super::*;
use crate::vacancies::OfficialVacancySource;
use crate::vacancy_assessment::matching::FactRef;

const REVIEW_KIND: &str = "retained_vacancy_adoption_review";
const ADOPTION_KIND: &str = "retained_vacancy_adoption";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewInput {
    version: u8,
    request_id: Uuid,
    adopt_assessment_only: AdoptionScope,
}

#[derive(Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AdoptionScope {
    goal_id: Uuid,
    campaign_id: Uuid,
    assessment_id: Uuid,
    expires_at: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AuthorizeInput {
    version: u8,
    request_id: Uuid,
    adopt_assessment_only: Approval,
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Evidence {
    evaluation_review_id: Uuid,
    assessment_digest: String,
    binding: AssessmentBinding,
    observation: ObservationVersion,
    selected_facts: Vec<FactRef>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AdoptionReview {
    version: u8,
    kind: String,
    status: String,
    scope: String,
    review_id: Uuid,
    review_digest: String,
    adopt_assessment_only: AdoptionScope,
    evidence: Evidence,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedAdoption {
    version: u8,
    status: String,
    adoption_id: Uuid,
    review_id: Uuid,
    review_digest: String,
    vacancy_id: String,
    selection: Selection,
}

/// Establish that an adoption-shaped request belongs to a verified campaign scope.
pub(in crate::campaign) fn verify_campaign_adoption(
    tx: &Transaction<'_>,
    id: Uuid,
    hash: &str,
    value: &Value,
) -> Result<bool> {
    if value.get("kind") != Some(&json!(ADOPTION_KIND)) {
        return Ok(false);
    }
    let saved: SavedAdoption =
        serde_json::from_value(value.clone()).map_err(|_| Error::StoreUnavailable)?;
    let scope: AdoptionScope = serde_json::from_value(value["adoptAssessmentOnly"].clone())
        .map_err(|_| Error::StoreUnavailable)?;
    let reviewed = read_adoption_review(tx, saved.review_id)?;
    let review_hash = digest(&("review_retained_vacancy_adoption", &scope))?;
    let assessment = read_receipt(tx, scope.campaign_id, scope.assessment_id)?;
    let evidence = &reviewed.evidence;
    let eligibility = Eligibility {
        goal_id: scope.goal_id,
        assessment_id: scope.assessment_id,
        vacancy_source_identity: evidence.observation.identity.clone(),
        observation_revision: evidence.observation.clone(),
        selected_facts: evidence.selected_facts.clone(),
        interpretation_id: None,
    };
    let approval = Approval {
        goal_id: scope.goal_id,
        review_id: saved.review_id,
        review_digest: saved.review_digest.clone(),
    };
    if saved.version != 1
        || saved.status != "adopted"
        || saved.adoption_id != id
        || saved.review_digest != reviewed.review_digest
        || scope != reviewed.adopt_assessment_only
        || scope.goal_id != evidence.binding.goal_id
        || scope.campaign_id != evidence.binding.campaign_id
        || assessment.assessment_only_review_id != Some(evidence.evaluation_review_id)
        || assessment.assessment.binding != evidence.binding
        || assessment.assessment.observation.as_ref() != Some(&evidence.observation)
        || digest(&assessment.assessment)? != evidence.assessment_digest
        || saved.selection.goal_id != scope.goal_id.to_string()
        || saved.selection.vacancy_id != saved.vacancy_id
        || !valid_digest(&saved.vacancy_id)
        || !valid_digest(&saved.selection.revision)
        || value.get("eligibility") != Some(&json!(eligibility))
        || hash != digest(&("authorize_retained_vacancy_adoption", &approval))?
        || replay(tx, saved.review_id, &review_hash)?.is_none()
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(true)
}

struct Certification {
    evaluation_review_id: Uuid,
    binding: AssessmentBinding,
    matching: MatchingPlan,
    expires_at: i64,
    at: i64,
}

impl Certification {
    fn evaluate(
        &self,
        assessment: &Receipt,
        observation: &OfficialObservation,
        facts: &[ProfileFact],
        changed: Error,
    ) -> Result<(Evidence, Eligibility)> {
        let eligibility = assessment
            .assessment
            .eligible(
                &self.binding,
                self.expires_at,
                self.at,
                &self.matching,
                observation,
                facts,
            )
            .ok_or(changed)?;
        let evidence = Evidence {
            evaluation_review_id: self.evaluation_review_id,
            assessment_digest: digest(&assessment.assessment)?,
            binding: self.binding.clone(),
            observation: eligibility.observation_revision.clone(),
            selected_facts: eligibility.selected_facts.clone(),
        };
        Ok((evidence, eligibility))
    }
}

fn certify(
    root: &Path,
    tx: &Transaction<'_>,
    scope: &AdoptionScope,
    assessment: &Receipt,
    at: i64,
) -> Result<(Evidence, Eligibility, OfficialObservation)> {
    let (certification, observation) =
        certification_inputs(root, tx, scope, assessment, at, Error::ReviewUnavailable)?;
    let (evidence, eligibility) = certification.evaluate(
        assessment,
        &observation,
        &selected_snapshot(root)?,
        Error::ReviewUnavailable,
    )?;
    Ok((evidence, eligibility, observation))
}

fn certification_inputs(
    root: &Path,
    tx: &Transaction<'_>,
    scope: &AdoptionScope,
    assessment: &Receipt,
    at: i64,
    changed: Error,
) -> Result<(Certification, OfficialObservation)> {
    let evaluation_review_id = assessment
        .assessment_only_review_id
        .ok_or(Error::ReviewUnavailable)?;
    let evaluation = read_review(tx, evaluation_review_id)?;
    let evaluated = &evaluation.assessment_only;
    if scope.goal_id != evaluated.goal_id
        || scope.campaign_id != evaluated.campaign_id
        || scope.assessment_id != assessment.assessment.assessment_id
        || assessment.semantic_state.is_some()
        || assessment.assessment.interpretation.is_some()
    {
        return Err(Error::ReviewUnavailable);
    }
    if scope.expires_at <= at {
        return Err(changed);
    }
    let observation = evaluated.observation_for(root, tx, changed == Error::StaleRevision)?;
    let current = ObservationVersion::from(&observation);
    if current != evaluation.observation {
        if changed == Error::StaleRevision
            && current.verification_id == evaluation.observation.verification_id
        {
            return Err(Error::StoreUnavailable);
        }
        return Err(changed);
    }
    let certification = Certification {
        evaluation_review_id,
        binding: evaluated.binding(),
        matching: evaluated.matching.clone(),
        expires_at: scope.expires_at,
        at,
    };
    Ok((certification, observation))
}

/// Check whether the existing assessment can be presented for a separate adoption review.
pub(in crate::campaign) fn reviewable(
    root: &Path,
    tx: &Transaction<'_>,
    goal_id: Uuid,
    campaign_id: Uuid,
    assessment_id: Uuid,
    at: i64,
) -> Result<OfficialObservation> {
    let assessment = read_receipt(tx, campaign_id, assessment_id)?;
    let scope = AdoptionScope {
        goal_id,
        campaign_id,
        assessment_id,
        expires_at: at + 86400,
    };
    certify(root, tx, &scope, &assessment, at).map(|(_, _, observation)| observation)
}

fn adoption_digest(id: Uuid, scope: &AdoptionScope, evidence: &Evidence) -> Result<String> {
    digest(&(REVIEW_KIND, id, scope, evidence))
}

pub(crate) fn review(root: &Path, input: ReviewInput, at: i64) -> Result<Value> {
    let scope = input.adopt_assessment_only;
    ids(
        input.version,
        &[
            input.request_id,
            scope.goal_id,
            scope.campaign_id,
            scope.assessment_id,
        ],
    )?;
    let hash = digest(&("review_retained_vacancy_adoption", &scope))?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    if !valid_expiry(scope.expires_at, at) {
        return Err(Error::InvalidRequest);
    }
    let assessment = read_receipt(&tx, scope.campaign_id, scope.assessment_id)?;
    let (evidence, _, _) = certify(root, &tx, &scope, &assessment, at)?;
    let receipt = AdoptionReview {
        version: 1,
        kind: REVIEW_KIND.into(),
        status: "review".into(),
        scope: "adopt_assessment_only".into(),
        review_id: input.request_id,
        review_digest: adoption_digest(input.request_id, &scope, &evidence)?,
        adopt_assessment_only: scope,
        evidence,
    };
    record(
        tx,
        input.request_id,
        &hash,
        serde_json::to_value(receipt).map_err(|_| Error::StoreUnavailable)?,
    )
}

fn read_adoption_review(tx: &Transaction<'_>, review_id: Uuid) -> Result<AdoptionReview> {
    let raw: Option<String> = tx
        .query_row(
            "SELECT receipt FROM requests WHERE id=?1 AND json_extract(receipt,'$.kind')=?2",
            params![review_id.to_string(), REVIEW_KIND],
            |row| row.get(0),
        )
        .optional()
        .map_err(database_error)?;
    let saved: AdoptionReview = stored(&raw.ok_or(Error::ReviewUnavailable)?)?;
    if saved.version != 1
        || saved.status != "review"
        || saved.scope != "adopt_assessment_only"
        || saved.review_id != review_id
        || saved.review_digest
            != adoption_digest(review_id, &saved.adopt_assessment_only, &saved.evidence)?
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(saved)
}

pub(in crate::campaign) fn verify_historical_review(
    tx: &Transaction<'_>,
    id: Uuid,
    hash: &str,
    kind: &str,
) -> Result<bool> {
    if kind != REVIEW_KIND {
        return Ok(false);
    }
    let saved = read_adoption_review(tx, id)?;
    Ok(hash
        == digest(&(
            "review_retained_vacancy_adoption",
            &saved.adopt_assessment_only,
        ))?)
}

pub(crate) fn authorize(root: &Path, input: AuthorizeInput, at: i64) -> Result<Value> {
    let approval = input.adopt_assessment_only;
    ids(
        input.version,
        &[input.request_id, approval.goal_id, approval.review_id],
    )?;
    if !valid_digest(&approval.review_digest) {
        return Err(Error::InvalidRequest);
    }
    let hash = digest(&("authorize_retained_vacancy_adoption", &approval))?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    let reviewed = read_adoption_review(&tx, approval.review_id)?;
    let scope = &reviewed.adopt_assessment_only;
    if scope.goal_id != approval.goal_id || reviewed.review_digest != approval.review_digest {
        return Err(Error::ReviewUnavailable);
    }
    let used: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM requests WHERE json_extract(receipt,'$.kind')=?1
             AND json_extract(receipt,'$.reviewId')=?2)",
            params![ADOPTION_KIND, approval.review_id.to_string()],
            |row| row.get(0),
        )
        .map_err(database_error)?;
    if used {
        return Err(Error::RequestConflict);
    }
    let assessment = read_receipt(&tx, scope.campaign_id, scope.assessment_id)?;
    let (evidence, eligibility, observation) = certify(root, &tx, scope, &assessment, at)?;
    if evidence != reviewed.evidence {
        return Err(Error::ReviewUnavailable);
    }
    let adopted = adopt_selection(root, &eligibility, &observation)?;
    record(
        tx,
        input.request_id,
        &hash,
        json!({
            "version": 1,
            "kind": ADOPTION_KIND,
            "status": "adopted",
            "adoptionId": input.request_id,
            "reviewId": approval.review_id,
            "reviewDigest": approval.review_digest,
            "adoptAssessmentOnly": scope,
            "vacancyId": adopted.vacancy_id,
            "selection": adopted.selection,
            "eligibility": adopted.eligibility
        }),
    )
}

pub(in crate::campaign::matching) fn approved(
    root: &Path,
    tx: &Transaction<'_>,
    assessment: &Receipt,
    at: i64,
    unread_job: Error,
) -> Result<(AdoptedVacancy, OfficialObservation)> {
    let (saved, reviewed, _) = retained_adoption(tx, assessment)?;
    let (evidence, eligibility, observation) =
        certify(root, tx, &reviewed.adopt_assessment_only, assessment, at)?;
    if evidence != reviewed.evidence {
        return Err(Error::ReviewUnavailable);
    }
    let expected = OfficialVacancySource {
        authority: observation.identity.authority.clone(),
        tenant: observation.identity.tenant.clone(),
        posting_id: observation.identity.posting_id.clone(),
        verification_id: observation.verification_id,
        response_sha256: observation.response_sha256.clone(),
        content_sha256: observation.content_sha256.clone(),
        text_sha256: observation.text_sha256.clone(),
    };
    let choices = assessment_store::choices(
        root,
        GetInput {
            goal_id: saved.selection.goal_id.clone(),
            vacancy_id: saved.vacancy_id.clone(),
        },
    )
    .map_err(|error| {
        if error.code == "store_unavailable" {
            unread_job
        } else {
            Error::ReviewUnavailable
        }
    })?;
    let [choice] = choices.as_slice() else {
        return Err(Error::ReviewUnavailable);
    };
    if choice.selection != saved.selection
        || choice.source.official_source.as_ref() != Some(&expected)
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok((
        AdoptedVacancy {
            vacancy_id: saved.vacancy_id,
            selection: saved.selection,
            eligibility,
        },
        observation,
    ))
}

/// Verify the one retained authorization for the packet's exact selection
/// without replaying the approval against a newer publication.
pub(in crate::campaign) fn verify_packet_selection(
    tx: &Transaction<'_>,
    assessment: &Decision,
    selection: &Selection,
) -> Result<()> {
    let binding = &assessment.binding;
    let mut statement = tx
        .prepare(
            "SELECT CASE WHEN length(CAST(id AS BLOB))=36 THEN id END,
                CASE WHEN length(CAST(digest AS BLOB))=64 THEN digest END,
                CASE WHEN length(CAST(receipt AS BLOB))<=262144 THEN receipt END
         FROM (SELECT id,digest,
             CASE WHEN json_valid(receipt) THEN receipt END AS receipt FROM requests)
         WHERE json_extract(receipt,'$.kind')=?1
           AND json_extract(receipt,'$.adoptAssessmentOnly.goalId')=?2
           AND json_extract(receipt,'$.adoptAssessmentOnly.campaignId')=?3
           AND json_extract(receipt,'$.adoptAssessmentOnly.assessmentId')=?4
         LIMIT 2",
        )
        .map_err(database_error)?;
    let mut rows = statement
        .query(params![
            ADOPTION_KIND,
            binding.goal_id.to_string(),
            binding.campaign_id.to_string(),
            assessment.assessment_id.to_string(),
        ])
        .map_err(database_error)?;
    let row = rows
        .next()
        .map_err(database_error)?
        .ok_or(Error::ReviewUnavailable)?;
    let id: String = row.get(0).map_err(database_error)?;
    let hash: String = row.get(1).map_err(database_error)?;
    let raw: String = row.get(2).map_err(database_error)?;
    if rows.next().map_err(database_error)?.is_some() {
        return Err(Error::StoreUnavailable);
    }
    let identity = Uuid::parse_str(&id).map_err(|_| Error::StoreUnavailable)?;
    ids(1, &[identity])?;
    if identity.to_string() != id {
        return Err(Error::StoreUnavailable);
    }
    let record: Value = stored(&raw)?;
    let saved: SavedAdoption =
        serde_json::from_value(record.clone()).map_err(|_| Error::StoreUnavailable)?;
    if saved.selection != *selection || !verify_campaign_adoption(tx, identity, &hash, &record)? {
        return Err(Error::ReviewUnavailable);
    }
    Ok(())
}

fn retained_adoption(
    tx: &Transaction<'_>,
    assessment: &Receipt,
) -> Result<(SavedAdoption, AdoptionReview, String)> {
    let decision = &assessment.assessment;
    let raw: Option<(String, String, String)> = tx
        .query_row(
            "SELECT id,receipt,digest FROM (SELECT rowid AS position,id,digest,
                 CASE WHEN json_valid(receipt) THEN receipt END AS receipt FROM requests)
             WHERE json_extract(receipt,'$.kind')=?1
             AND json_extract(receipt,'$.adoptAssessmentOnly.goalId')=?2
             AND json_extract(receipt,'$.adoptAssessmentOnly.campaignId')=?3
             AND json_extract(receipt,'$.adoptAssessmentOnly.assessmentId')=?4
             ORDER BY position DESC LIMIT 1",
            params![
                ADOPTION_KIND,
                decision.binding.goal_id.to_string(),
                decision.binding.campaign_id.to_string(),
                decision.assessment_id.to_string()
            ],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(database_error)?;
    let (id, raw, hash) = raw.ok_or(Error::ReviewUnavailable)?;
    let saved: SavedAdoption = stored(&raw)?;
    let reviewed = read_adoption_review(tx, saved.review_id)?;
    if saved.version != 1
        || saved.status != "adopted"
        || saved.adoption_id.to_string() != id
        || saved.review_digest != reviewed.review_digest
        || saved.selection.vacancy_id != saved.vacancy_id
        || saved.selection.goal_id != decision.binding.goal_id.to_string()
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok((saved, reviewed, hash))
}

/// Whether a record which only an adopted result has cannot be read: the adoption,
/// the review of it or the review of the older assessment.
pub(in crate::campaign) fn records_unreadable(tx: &Transaction<'_>, assessment: &Receipt) -> bool {
    assessment.assessment_only_review_id.is_some_and(|review| {
        matches!(
            retained_adoption(tx, assessment),
            Err(Error::StoreUnavailable)
        ) || matches!(read_review(tx, review), Err(Error::StoreUnavailable))
    })
}

pub(in crate::campaign::matching) fn draft_evidence(
    root: &Path,
    tx: &Transaction<'_>,
    assessment: Receipt,
    at: i64,
) -> Result<DraftEvidence> {
    let (saved, reviewed, hash) = retained_adoption(tx, &assessment)?;
    let approval = Approval {
        goal_id: assessment.assessment.binding.goal_id,
        review_id: saved.review_id,
        review_digest: saved.review_digest,
    };
    if hash != digest(&("authorize_retained_vacancy_adoption", &approval))? {
        return Err(Error::StoreUnavailable);
    }
    let (certification, observation) = certification_inputs(
        root,
        tx,
        &reviewed.adopt_assessment_only,
        &assessment,
        at,
        Error::StaleRevision,
    )?;
    Ok(DraftEvidence {
        observation,
        adopted_selection: Some(saved.selection),
        expires_at: certification.expires_at,
        model: None,
        certify: Box::new(move |source, facts| {
            let (evidence, eligibility) =
                certification.evaluate(&assessment, source, facts, Error::StaleRevision)?;
            if evidence != reviewed.evidence {
                return Err(Error::StaleRevision);
            }
            Ok(eligibility)
        }),
    })
}
