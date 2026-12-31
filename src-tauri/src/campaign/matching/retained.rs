use super::*;
use crate::vacancy_assessment::matching::ObservationVersion;

pub(crate) mod adoption;

const REVIEW_KIND: &str = "retained_assessment_review";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewInput {
    version: u8,
    request_id: Uuid,
    assessment_only: Scope,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Scope {
    goal_id: Uuid,
    campaign_id: Uuid,
    source_revision: i64,
    operation_id: Uuid,
    verification_id: Uuid,
    expires_at: i64,
    matching: MatchingPlan,
}

impl Scope {
    fn binding(&self) -> AssessmentBinding {
        AssessmentBinding {
            goal_id: self.goal_id,
            campaign_id: self.campaign_id,
            revision: self.source_revision,
            operation_id: self.operation_id,
            verification_id: self.verification_id,
        }
    }

    fn observation(&self, root: &Path, tx: &Transaction<'_>) -> Result<OfficialObservation> {
        self.observation_for(root, tx, false)
    }

    fn observation_for(
        &self,
        root: &Path,
        tx: &Transaction<'_>,
        draft: bool,
    ) -> Result<OfficialObservation> {
        let current: Option<(i64, String)> = tx
            .query_row(
                "SELECT revision,plan FROM campaigns WHERE id=?1",
                [self.campaign_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(database_error)?;
        let (revision, raw) = current.ok_or(Error::ReviewUnavailable)?;
        let plan: Plan = stored(&raw)?;
        if plan.goal_id != self.goal_id {
            return Err(Error::ReviewUnavailable);
        }
        if revision != self.source_revision {
            return Err(Error::StaleRevision);
        }
        let goals = GoalStore::new(root);
        let id = self.goal_id.to_string();
        let observation = if draft {
            goals
                .require_draft_goal(&id)
                .map_err(|_| Error::GoalUnavailable)?;
            verify::load_for_draft(tx, &self.binding())?
        } else {
            goals
                .get_existing_goal(&id)
                .map_err(|_| Error::GoalUnavailable)?;
            verify::load_for_matching(tx, &self.binding())?
        };
        if crate::campaign::source_check::withdrawn(tx, &self.binding())?.is_some() {
            return Err(if draft {
                Error::StaleRevision
            } else {
                Error::ReviewUnavailable
            });
        }
        observation
            .filter(OfficialObservation::has_adoptable_identity)
            .ok_or(Error::ReviewUnavailable)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AuthorizeInput {
    version: u8,
    request_id: Uuid,
    assessment_only: Approval,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Approval {
    goal_id: Uuid,
    review_id: Uuid,
    review_digest: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReviewReceipt {
    version: u8,
    kind: String,
    status: String,
    scope: String,
    review_id: Uuid,
    review_digest: String,
    assessment_only: Scope,
    observation: ObservationVersion,
}

fn review_digest(id: Uuid, scope: &Scope, observation: &ObservationVersion) -> Result<String> {
    digest(&(REVIEW_KIND, id, scope, observation))
}

fn valid_expiry(expires_at: i64, at: i64) -> bool {
    expires_at > at && expires_at <= at + 31 * 86400
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub(crate) fn review(root: &Path, input: ReviewInput, at: i64) -> Result<Value> {
    let scope = input.assessment_only;
    ids(
        input.version,
        &[
            input.request_id,
            scope.goal_id,
            scope.campaign_id,
            scope.operation_id,
            scope.verification_id,
        ],
    )?;
    if scope.source_revision < 1 || !scope.matching.validate() || scope.matching.semantic.is_some()
    {
        return Err(Error::InvalidRequest);
    }
    let hash = digest(&("review_retained_assessment", &scope))?;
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
    let observation = ObservationVersion::from(&scope.observation(root, &tx)?);
    let receipt = ReviewReceipt {
        version: 1,
        kind: REVIEW_KIND.into(),
        status: "review".into(),
        scope: "assessment_only".into(),
        review_id: input.request_id,
        review_digest: review_digest(input.request_id, &scope, &observation)?,
        assessment_only: scope,
        observation,
    };
    record(
        tx,
        input.request_id,
        &hash,
        serde_json::to_value(receipt).map_err(|_| Error::StoreUnavailable)?,
    )
}

fn read_review(tx: &Transaction<'_>, review_id: Uuid) -> Result<ReviewReceipt> {
    let json: Option<String> = tx
        .query_row(
            "SELECT receipt FROM requests WHERE id=?1 AND json_extract(receipt,'$.kind')=?2",
            params![review_id.to_string(), REVIEW_KIND],
            |row| row.get(0),
        )
        .optional()
        .map_err(database_error)?;
    let saved: ReviewReceipt = stored(&json.ok_or(Error::ReviewUnavailable)?)?;
    if saved.version != 1
        || saved.review_id != review_id
        || saved.review_digest
            != review_digest(saved.review_id, &saved.assessment_only, &saved.observation)?
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(saved)
}

pub(in crate::campaign) fn verify_historical_request(
    tx: &Transaction<'_>,
    id: Uuid,
    hash: &str,
    kind: &str,
) -> Result<bool> {
    if kind != REVIEW_KIND {
        return Ok(false);
    }
    let saved = read_review(tx, id)?;
    Ok(saved.kind == REVIEW_KIND
        && saved.status == "review"
        && saved.scope == "assessment_only"
        && hash == digest(&("review_retained_assessment", &saved.assessment_only))?)
}

pub(super) fn verify_historical_assessment(
    tx: &Transaction<'_>,
    hash: &str,
    assessment: &Decision,
    review_id: Uuid,
) -> Result<bool> {
    let saved = read_review(tx, review_id)?;
    let scope = saved.assessment_only;
    let approval = Approval {
        goal_id: scope.goal_id,
        review_id,
        review_digest: saved.review_digest,
    };
    Ok(assessment.binding == scope.binding()
        && assessment.plan == scope.matching
        && assessment.observation.as_ref() == Some(&saved.observation)
        && hash == digest(&("authorize_retained_assessment", &approval))?)
}

pub(crate) fn authorize(root: &Path, input: AuthorizeInput, at: i64) -> Result<Value> {
    let request = input.assessment_only;
    ids(
        input.version,
        &[input.request_id, request.goal_id, request.review_id],
    )?;
    if !valid_digest(&request.review_digest) {
        return Err(Error::InvalidRequest);
    }
    let hash = digest(&("authorize_retained_assessment", &request))?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    let saved = read_review(&tx, request.review_id)?;
    if saved.assessment_only.goal_id != request.goal_id
        || saved.assessment_only.expires_at <= at
        || saved.review_digest != request.review_digest
    {
        return Err(Error::ReviewUnavailable);
    }
    let already: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM requests WHERE json_extract(receipt,'$.kind')='vacancy_assessment'
          AND json_extract(receipt,'$.assessmentOnlyReviewId')=?1)",
        [request.review_id.to_string()],
        |row| row.get(0),
    ).map_err(database_error)?;
    if already {
        return Err(Error::RequestConflict);
    }
    let scope = saved.assessment_only;
    let source = scope.observation(root, &tx)?;
    if ObservationVersion::from(&source) != saved.observation {
        return Err(Error::ReviewUnavailable);
    }
    let assessment = evaluate(
        input.request_id,
        scope.binding(),
        &scope.matching,
        Some(&source),
        &selected_snapshot(root)?,
        &[],
    )
    .map_err(|_| Error::StoreUnavailable)?;
    let receipt = Receipt {
        version: 1,
        kind: ReceiptKind::VacancyAssessment,
        assessment,
        semantic_state: None,
        assessment_only_review_id: Some(request.review_id),
    };
    record(tx, input.request_id, &hash, view(&receipt)?)
}
