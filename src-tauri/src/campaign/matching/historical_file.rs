//! Passive proof for a saved direct Campaign assessment and its original official vacancy.
//! Replaying the current assessment or adopting the publication would change the question.
use super::*;
use crate::{
    career_document_db::{check_read_snapshot, open_initialized_read},
    vacancies::ObservationState,
    vacancy_assessment::{
        EvidenceSource,
        matching::{ObservationVersion, Status},
    },
};

const REQUEST_LIMIT: usize = 1024;
const RECEIPT_LIMIT: i64 = 256 * 1024;
const TOTAL_RECEIPT_LIMIT: usize = 16 * 1024 * 1024;

pub(crate) struct SavedCampaign<'a> {
    pub campaign_id: Uuid,
    pub assessment_id: Uuid,
    pub selection: &'a Selection,
    pub publication: &'a ObservationVersion,
    pub eligibility: &'a Value,
    pub source: &'a EvidenceSource,
    pub facts: &'a [ProfileFact],
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct CampaignAssessment {
    id: Uuid,
    request_digest: String,
}

pub(crate) fn read(root: &Path, saved: SavedCampaign<'_>) -> Result<CampaignAssessment> {
    let (mut db, witness) =
        open_initialized_read(root, FILE).map_err(|_| Error::StoreUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    validate_campaign_store(&tx)?;
    let proof = verify_file(&tx, saved)?;
    check_read_snapshot(&witness, root, FILE).map_err(|_| Error::StoreUnavailable)?;
    tx.commit().map_err(database_error)?;
    check_read_snapshot(&witness, root, FILE).map_err(|_| Error::StoreUnavailable)?;
    Ok(proof)
}

/// Hold the historic assessment and exact producer observation used by a saved packet.
pub(crate) fn with_packet_publication<T>(
    root: &Path,
    campaign: Uuid,
    assessment: Uuid,
    selection: &Selection,
    publication: &ObservationVersion,
    source: &EvidenceSource,
    action: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let (mut db, witness) =
        open_initialized_read(root, FILE).map_err(|_| Error::StoreUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    validate_campaign_store(&tx)?;
    let (hash, raw): (String, String) = tx
        .query_row(
            "SELECT digest,receipt FROM requests WHERE id=?1
         AND length(CAST(digest AS BLOB))=64 AND length(CAST(receipt AS BLOB))<=?2",
            params![assessment.to_string(), RECEIPT_LIMIT],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(database_error)?;
    let receipt: Receipt = stored(&raw)?;
    let decision = &receipt.assessment;
    let binding = &decision.binding;
    ids(
        receipt.version,
        &[
            campaign,
            assessment,
            binding.goal_id,
            binding.operation_id,
            binding.verification_id,
        ],
    )?;
    if decision.assessment_id != assessment
        || decision.status != Status::Eligible
        || binding.campaign_id != campaign
        || binding.goal_id.to_string() != selection.goal_id
        || binding.verification_id != publication.verification_id
        || decision.observation.as_ref() != Some(publication)
        || !verify_historical_assessment(&tx, assessment, &hash, "vacancy_assessment", &raw)?
    {
        return Err(Error::ReviewUnavailable);
    }
    let observation = verify::official_for_prior_application(&tx, binding)?;
    if ObservationVersion::from(&observation) != *publication {
        return Err(Error::ReviewUnavailable);
    }
    let (mut original, _) = VacancyStore::official_projection(&selection.goal_id, &observation)
        .map_err(|_| Error::ReviewUnavailable)?;
    if source.reference_state == "changed" {
        original.state = ObservationState::Changed;
    }
    let choice = assessment_store::choice(&source.goal_title, &original, selection.posting_index)
        .map_err(|_| Error::ReviewUnavailable)?;
    if &choice.source != source || &choice.selection != selection {
        return Err(Error::ReviewUnavailable);
    }
    if receipt.assessment_only_review_id.is_some() {
        retained::adoption::verify_packet_selection(&tx, decision, selection)?;
    }
    check_read_snapshot(&witness, root, FILE).map_err(|_| Error::StoreUnavailable)?;
    let result = action()?;
    check_read_snapshot(&witness, root, FILE).map_err(|_| Error::StoreUnavailable)?;
    Ok(result)
}

fn verify_file(tx: &Transaction<'_>, saved: SavedCampaign<'_>) -> Result<CampaignAssessment> {
    let unavailable = Error::ReviewUnavailable;
    let (hash, raw): (String, String) = tx
        .query_row(
            "SELECT digest, receipt FROM requests WHERE id=?1
         AND length(CAST(digest AS BLOB))=64 AND length(CAST(receipt AS BLOB))<=?2",
            params![saved.assessment_id.to_string(), RECEIPT_LIMIT],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(database_error)?;
    let receipt: Receipt = stored(&raw)?;
    let assessment = receipt.assessment;
    let binding = &assessment.binding;
    ids(
        receipt.version,
        &[
            binding.goal_id,
            binding.campaign_id,
            binding.operation_id,
            binding.verification_id,
            assessment.assessment_id,
        ],
    )?;
    if receipt.assessment_only_review_id.is_some()
        || receipt.semantic_state.is_some()
        || assessment.interpretation.is_some()
        || assessment.plan.semantic.is_some()
        || assessment.status != Status::Eligible
        || assessment.assessment_id != saved.assessment_id
        || binding.campaign_id != saved.campaign_id
        || binding.goal_id.to_string() != saved.selection.goal_id
        || binding.revision < 1
        || binding.verification_id != saved.publication.verification_id
        || assessment.observation.as_ref() != Some(saved.publication)
        || !verify_historical_assessment(
            tx,
            saved.assessment_id,
            &hash,
            "vacancy_assessment",
            &raw,
        )?
    {
        return Err(unavailable);
    }
    verify_discovery(tx, &assessment, &hash)?;
    let observation = verify::historical_greenhouse_observation(tx, binding)?.ok_or(unavailable)?;
    if !observation.has_adoptable_identity()
        || ObservationVersion::from(&observation) != *saved.publication
        || evaluate(
            saved.assessment_id,
            binding.clone(),
            &assessment.plan,
            Some(&observation),
            saved.facts,
            &[],
        )
        .map_err(|_| unavailable)?
            != assessment
    {
        return Err(unavailable);
    }
    let eligibility = Eligibility {
        goal_id: binding.goal_id,
        assessment_id: saved.assessment_id,
        vacancy_source_identity: observation.identity.clone(),
        observation_revision: saved.publication.clone(),
        selected_facts: assessment.plan.selected_facts.clone(),
        interpretation_id: None,
    };
    if *saved.eligibility != json!(eligibility) {
        return Err(unavailable);
    }

    // The current vacancy can now represent a later observation of the same posting.
    // Its historical reference state and goal title were frozen by the verified file review.
    let (mut vacancy, _) =
        VacancyStore::official_projection(&saved.selection.goal_id, &observation)
            .map_err(|_| unavailable)?;
    if saved.source.reference_state == "changed" {
        vacancy.state = ObservationState::Changed;
    }
    let expected = assessment_store::choice(&saved.source.goal_title, &vacancy, Some(0))
        .map_err(|_| unavailable)?;
    if expected.source != *saved.source || expected.selection != *saved.selection {
        return Err(unavailable);
    }
    Ok(CampaignAssessment {
        id: saved.assessment_id,
        request_digest: hash,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlanReview {
    version: u8,
    status: String,
    campaign_id: Uuid,
    revision: i64,
    review_digest: String,
    plan: Plan,
    effective_search_budget: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlanAuthorization {
    version: u8,
    status: String,
    campaign_id: Uuid,
    revision: i64,
    next_due: i64,
}

// Reuse the ordinary review input checks without consulting today's provider or goal.
fn reviewed_plan(review: PlanReview, request_id: Uuid) -> Result<Plan> {
    let approved = review.plan;
    let (_, _, _, normalized) = plan(Review {
        version: review.version,
        request_id,
        campaign_id: review.campaign_id,
        expected_revision: review.revision,
        goal_id: approved.goal_id,
        connection_id: approved.connection_id,
        connection_generation: approved.connection_generation,
        query: approved.query,
        allowed_domains: approved.allowed_domains,
        max_candidates: approved.max_candidates,
        interval_minutes: approved.interval_minutes,
        max_runs: approved.max_runs,
        expires_at: approved.expires_at,
        matching: approved.matching,
        search_budget: approved.search_budget,
        source_policy: approved.source_policy,
    })?;
    if review.review_digest
        != digest(&("review", review.campaign_id, review.revision, &normalized))?
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(normalized)
}

// This file reader supports full discovery only. A partial result can remain
// useful to other readers without establishing this direct saved-file proof.
fn verify_discovery(tx: &Transaction<'_>, assessment: &Decision, hash: &str) -> Result<()> {
    let binding = &assessment.binding;
    let unavailable = Error::ReviewUnavailable;
    let evidence = verify::historical_attempt(
        tx,
        binding.campaign_id,
        binding.operation_id,
        binding.revision,
    )?
    .ok_or(unavailable)?;
    let position = evidence
        .postings
        .iter()
        .position(|row| row.id == binding.verification_id)
        .ok_or(unavailable)?;
    let producer = verify::producer_key(binding.operation_id, position);
    let (approved, first_due) = verify_plan(tx, assessment, hash, &producer)?;
    verify_schedule(tx, binding, &approved, first_due)?;
    let budget = approved.effective_search_budget();
    let diagnostic = evidence.discovery_diagnostic.as_ref().ok_or(unavailable)?;
    let counts = &diagnostic.counts;
    // The completed writer accepts an exact model or a recognized alias.
    // Trust that historical relation, without reopening the provider or
    // applying today's alias list. Older receipts can omit either usage copy.
    use provider_connections::discovery_diagnostics::{ModelRelation, UsageState};
    let max_output = u64::from(budget.max_output_tokens);
    let recorded = evidence
        .usage
        .as_ref()
        .map(|row| (row.input_tokens, row.output_tokens, row.total_tokens));
    let reported = diagnostic
        .usage
        .as_ref()
        .map(|row| (row.input_tokens, row.output_tokens, row.total_tokens));
    let invalid_usage = recorded.zip(reported).is_some_and(|(a, b)| a != b)
        || [recorded, reported]
            .into_iter()
            .flatten()
            .any(|(input, output, total)| {
                input.checked_add(output) != Some(total) || output > max_output
            });
    // Older receipts can omit billing state. Its default is Missing, so only
    // an explicit field on this same bounded attempt contradicts a count.
    let billing_conflict = diagnostic.web_search_billing_state == UsageState::Missing
        && diagnostic.web_search_billable_requests.is_some()
        && tx.query_row(
            "SELECT json_type(evidence, '$.discoveryDiagnostic.webSearchBillingState') IS NOT NULL
             FROM attempts WHERE id=?1",
            [binding.operation_id.to_string()],
            |row| row.get::<_, bool>(0),
        ).map_err(database_error)?;
    let mut leads = std::collections::HashSet::new();
    if evidence.rejection.is_some()
        || evidence.lead_rejection.is_some()
        || evidence.partial.is_some()
        || evidence.prior_response_rejection().is_some()
        || evidence
            .model
            .as_deref()
            .is_none_or(|name| name.trim().is_empty())
        || !matches!(
            diagnostic.model_relation,
            ModelRelation::Exact | ModelRelation::KnownAlias
        )
        || diagnostic.usage_state == UsageState::Invalid
        || (diagnostic.usage_state == UsageState::Missing && reported.is_some())
        || billing_conflict
        || diagnostic.web_search_billing_state == UsageState::Invalid
        || invalid_usage
        || !(1..=u16::from(budget.max_web_calls)).contains(&counts.web_completed)
        || counts.web_completed != counts.web_calls
        || counts.web_incomplete != 0
        || evidence.leads.len() > usize::from(approved.max_candidates)
        || !evidence
            .leads
            .iter()
            .all(|lead| lead_is_valid(lead, &approved) && leads.insert(&lead.source_url))
    {
        return Err(unavailable);
    }
    Ok(())
}

// A claim spends one run, even on failure, unless it sent nothing. Its actual
// start sets the next due time. Only the selected run and its predecessors can
// affect this proof.
fn verify_schedule(
    tx: &Transaction<'_>,
    binding: &AssessmentBinding,
    approved: &Plan,
    mut expected_due: i64,
) -> Result<()> {
    let unavailable = Error::ReviewUnavailable;
    let mut statement = tx
        .prepare(
            "SELECT rowid, CASE WHEN length(CAST(id AS BLOB))=36 THEN id END, due, started, status,
             CASE WHEN json_valid(evidence) THEN json_extract(evidence,'$.notSentSinceDue') END
         FROM attempts WHERE campaign=?1 AND revision=?2
         AND due <= (SELECT due FROM attempts WHERE id=?3)
         ORDER BY due LIMIT ?4",
        )
        .map_err(database_error)?;
    let mut rows = statement
        .query(params![
            binding.campaign_id.to_string(),
            binding.revision,
            binding.operation_id.to_string(),
            // At most one record of unsent runs stands between two counted ones.
            2 * u16::from(approved.max_runs) + 1
        ])
        .map_err(database_error)?;
    let mut previous = None;
    let mut counted = 0_u16;
    while let Some(row) = rows.next().map_err(database_error)? {
        let position: i64 = row.get(0).map_err(database_error)?;
        let id: String = row.get(1).map_err(database_error)?;
        let due: i64 = row.get(2).map_err(database_error)?;
        let started: i64 = row.get(3).map_err(database_error)?;
        let status: String = row.get(4).map_err(database_error)?;
        let not_sent_since: Option<i64> = row.get(5).map_err(database_error)?;
        let operation = Uuid::parse_str(&id).map_err(|_| unavailable)?;
        ids(1, &[operation])?;
        counted += u16::from(not_sent_since.is_none());
        if counted > u16::from(approved.max_runs)
            || id != operation.to_string()
            || previous.is_some_and(|last| last >= position)
            || not_sent_since.unwrap_or(due) != expected_due
            || due < expected_due
            || due > started
            || started >= approved.expires_at
        {
            return Err(unavailable);
        }
        if operation == binding.operation_id {
            // A later due time cannot precede this claim in insertion order.
            // The opposite direction was checked while walking the due index.
            let misplaced: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM attempts
                  WHERE campaign=?1 AND revision=?2 AND rowid<?3 AND due>?4)",
                    params![
                        binding.campaign_id.to_string(),
                        binding.revision,
                        position,
                        due
                    ],
                    |row| row.get(0),
                )
                .map_err(database_error)?;
            return if status == "completed" && !misplaced {
                Ok(())
            } else {
                Err(unavailable)
            };
        }
        if !matches!(
            status.as_str(),
            "claimed" | "uncertain" | "completed" | "unavailable" | "invalid_response"
        ) {
            return Err(unavailable);
        }
        expected_due = started
            .checked_add(i64::from(approved.interval_minutes) * 60)
            .ok_or(unavailable)?;
        previous = Some(position);
    }
    Err(unavailable)
}

/// Authorizing a revision consumes its pending reviews. Recover the exact reviewed plan
/// and its unique authorization from the original request receipts in the same snapshot.
fn verify_plan(
    tx: &Transaction<'_>,
    assessment: &Decision,
    assessment_digest: &str,
    producer: &str,
) -> Result<(Plan, i64)> {
    let binding = &assessment.binding;
    let prior = binding.revision - 1;
    let unavailable = Error::ReviewUnavailable;
    let mut statement = tx
        .prepare(
            "SELECT CASE WHEN length(CAST(id AS BLOB))<=96 THEN id END,
                CASE WHEN length(CAST(digest AS BLOB))=64 THEN digest END,
                CASE WHEN length(CAST(receipt AS BLOB))<=?1 THEN receipt END
         FROM requests ORDER BY rowid LIMIT ?2",
        )
        .map_err(database_error)?;
    let mut rows = statement
        .query(params![RECEIPT_LIMIT, (REQUEST_LIMIT + 1) as i64])
        .map_err(database_error)?;
    let mut count = 0;
    let mut size = 0;
    let mut approvals = std::collections::HashMap::<String, Option<Plan>>::new();
    let mut requests = std::collections::HashMap::new();
    let mut renewals = std::collections::HashSet::new();
    let assessment_id = assessment.assessment_id.to_string();
    let campaign_id = binding.campaign_id.to_string();
    let mut authorized = None;
    let mut published = false;
    let mut assessed = false;
    while let Some(row) = rows.next().map_err(database_error)? {
        let id: String = row.get(0).map_err(database_error)?;
        let hash: String = row.get(1).map_err(database_error)?;
        let raw: String = row.get(2).map_err(database_error)?;
        size += raw.len();
        count += 1;
        if count > REQUEST_LIMIT || size > TOTAL_RECEIPT_LIMIT {
            return Err(unavailable);
        }
        if !assessed && renewals.contains(&hash) {
            return Err(unavailable);
        }
        *requests.entry(hash.clone()).or_insert(0_usize) += 1;
        let value: Value = stored(&raw)?;
        if id == producer {
            if authorized.is_none() {
                return Err(unavailable);
            }
            published = true;
        }
        if id == assessment_id {
            if !published {
                return Err(unavailable);
            }
            assessed = true;
        } else if hash == assessment_digest || value["assessment"]["assessmentId"] == assessment_id
        {
            // The assessment request digest includes its own request ID.
            return Err(unavailable);
        }
        if value["campaignId"] != campaign_id {
            continue;
        }
        // The direct assessment writer requires the selected revision to
        // remain active in the same transaction that records its result.
        if !assessed && value["status"] == "authorized" {
            let revision = value["revision"].as_i64().ok_or(unavailable)?;
            if revision > binding.revision || authorized.is_some() {
                return Err(unavailable);
            }
        }
        // A review may be pending during assessment. Its authorization
        // would replace the active revision even if the reply lost its
        // status or campaign. A renewal after assessment is independent.
        if !assessed && value["status"] == "review" {
            let revision = value["revision"].as_i64().ok_or(unavailable)?;
            if revision > binding.revision {
                return Err(unavailable);
            }
            if revision == binding.revision {
                let review: PlanReview = stored(&raw)?;
                let input = ("authorize", binding.campaign_id, revision, &hash);
                for key in [digest(&input)?, digest(&(input, review.plan.goal_id))?] {
                    if authorized.is_none() || requests.contains_key(&key) {
                        return Err(unavailable);
                    }
                    renewals.insert(key);
                }
            }
        }
        if value["status"] == "review" && value["revision"] == prior {
            let review: PlanReview = stored(&raw)?;
            let request_id = Uuid::parse_str(&id).map_err(|_| unavailable)?;
            ids(
                review.version,
                &[review.campaign_id, review.plan.goal_id, request_id],
            )?;
            if authorized.is_some()
                || review.status != "review"
                || review.campaign_id != binding.campaign_id
                || review.revision != prior
                || review.review_digest != hash
                || hash != digest(&("review", review.campaign_id, prior, &review.plan))?
                || review.effective_search_budget != json!(review.plan.effective_search_budget())
            {
                return Err(unavailable);
            }
            // Any sibling approval consumes this revision, even when its
            // goal or matching policy could not support this assessment.
            let goal = review.plan.goal_id;
            let input = ("authorize", review.campaign_id, prior, &hash);
            let candidate = if goal == binding.goal_id
                && review.plan.matching.as_ref() == Some(&assessment.plan)
            {
                Some(reviewed_plan(review, request_id)?)
            } else {
                None
            };
            approvals.insert(digest(&input)?, candidate.clone());
            approvals.insert(digest(&(input, goal))?, candidate);
        } else if value["status"] == "authorized" && value["revision"] == binding.revision {
            let approval: PlanAuthorization = stored(&raw)?;
            ids(
                approval.version,
                &[
                    approval.campaign_id,
                    Uuid::parse_str(&id).map_err(|_| unavailable)?,
                ],
            )?;
            if authorized.is_some()
                || approval.status != "authorized"
                || approval.campaign_id != binding.campaign_id
                || approval.revision != binding.revision
            {
                return Err(unavailable);
            }
            authorized = Some((
                approvals
                    .get(&hash)
                    .and_then(Option::as_ref)
                    .ok_or(unavailable)?
                    .clone(),
                approval.next_due,
            ));
        }
    }
    // The original revision can be authorized only once. A second matching
    // request must not disappear when its receipt loses its status or scope.
    let approval_count = approvals
        .keys()
        .filter_map(|hash| requests.get(hash))
        .sum::<usize>();
    if !assessed || approval_count != 1 {
        return Err(unavailable);
    }
    authorized.ok_or(unavailable)
}
