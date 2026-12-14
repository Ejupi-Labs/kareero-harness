use super::*;
use crate::{
    career_document_db::{check_read_snapshot, open_initialized_read},
    vacancy_assessment::{Selection, matching::Eligibility},
};

mod unrelated_requests;

const MAX_ADOPTION_CANDIDATES: usize = 128;
const MAX_REQUEST_RECORDS: i64 = 1024;
const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
const MAX_ADOPTION_RECORD_BYTES: i64 = 256 * 1024;

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct HistoricalAdoption {
    pub id: Uuid,
    pub request_digest: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HistoricalAdoptionError {
    ReadUnavailable,
    Missing,
    Crossed,
    Corrupt,
    Ambiguous,
    CandidateLimit,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AdoptionReceipt {
    version: u8,
    kind: String,
    status: String,
    adoption_id: Uuid,
    goal_id: Uuid,
    assessment_id: Uuid,
    expires_at: i64,
    review_id: Uuid,
    review_digest: String,
    vacancy_id: String,
    selection: Selection,
    eligibility: Value,
}

type HistoricalResult<T> = std::result::Result<T, HistoricalAdoptionError>;

/// Read the original Panta adoption under the Campaigns guard without consulting current
/// eligibility. The expected values come from the verified saved review and draft scope.
pub(crate) fn read_historical_adoption(
    root: &Path,
    context: Uuid,
    assessment_id: Uuid,
    selection: &Selection,
    publication: &ObservationVersion,
    frozen_eligibility: &Value,
) -> HistoricalResult<HistoricalAdoption> {
    use HistoricalAdoptionError::*;
    let goal = Uuid::parse_str(&selection.goal_id).map_err(|_| Crossed)?;
    ids(
        1,
        &[goal, context, assessment_id, publication.verification_id],
    )
    .map_err(|_| Crossed)?;
    let (mut db, witness) = open_initialized_read(root, FILE).map_err(|_| ReadUnavailable)?;
    let tx = db.transaction().map_err(|_| ReadUnavailable)?;
    validate_campaign_store(&tx).map_err(|_| ReadUnavailable)?;
    let result = lookup(
        &tx,
        goal,
        context,
        assessment_id,
        selection,
        publication,
        frozen_eligibility,
    );
    check_read_snapshot(&witness, root, FILE).map_err(|_| ReadUnavailable)?;
    tx.commit().map_err(|_| ReadUnavailable)?;
    check_read_snapshot(&witness, root, FILE).map_err(|_| ReadUnavailable)?;
    result
}

fn lookup(
    tx: &Transaction<'_>,
    goal: Uuid,
    context: Uuid,
    assessment_id: Uuid,
    selection: &Selection,
    publication: &ObservationVersion,
    frozen_eligibility: &Value,
) -> HistoricalResult<HistoricalAdoption> {
    use HistoricalAdoptionError::*;
    let assessment = load(tx, goal, assessment_id).map_err(|_| Corrupt)?;
    let binding = &assessment.assessment.binding;
    if binding.context_id != context || binding.verification_id != publication.verification_id {
        return Err(Crossed);
    }
    let original = historical_publication(tx, &assessment)?;
    if &original != publication {
        return Err(Crossed);
    }
    let assessment_digest = digest(&assessment).map_err(|_| Corrupt)?;

    // Every bounded row must be classified. A damaged adoption can lose all its JSON
    // markers while still occupying the original request key.
    let mut statement = tx
        .prepare(
            "SELECT CASE WHEN length(CAST(id AS BLOB))<=96 THEN id END,
                CASE WHEN length(CAST(digest AS BLOB))=64 THEN digest END,
                CASE WHEN length(CAST(receipt AS BLOB))<=?1 THEN receipt END
             FROM requests ORDER BY rowid LIMIT ?2",
        )
        .map_err(|_| ReadUnavailable)?;
    let mut rows = statement
        .query(params![MAX_ADOPTION_RECORD_BYTES, MAX_REQUEST_RECORDS + 1])
        .map_err(|_| ReadUnavailable)?;
    let mut unique = None;
    let mut multiple = false;
    let mut scanned = 0;
    let mut scanned_bytes = 0;
    let mut adoption_candidates = 0;
    let mut known = unrelated_requests::CheckedCampaignReviews::default();
    while let Some(row) = rows.next().map_err(|_| ReadUnavailable)? {
        scanned += 1;
        if scanned > MAX_REQUEST_RECORDS {
            return Err(CandidateLimit);
        }
        let fields: (Option<String>, Option<String>, Option<String>) = (
            row.get(0).map_err(|_| Corrupt)?,
            row.get(1).map_err(|_| Corrupt)?,
            row.get(2).map_err(|_| Corrupt)?,
        );
        let (Some(key), Some(hash), raw) = fields else {
            return Err(Corrupt);
        };
        let raw = raw.ok_or(CandidateLimit)?;
        scanned_bytes += raw.len();
        if scanned_bytes > MAX_REQUEST_BYTES {
            return Err(CandidateLimit);
        }
        if !digest_text(&hash) {
            return Err(Corrupt);
        }
        if verify::prove_historical_producer(tx, &key, &hash, &raw).map_err(|_| Corrupt)? {
            continue;
        }
        let id = Uuid::parse_str(&key).map_err(|_| Corrupt)?;
        let value: Value = stored(&raw).map_err(|_| Corrupt)?;
        if known
            .prove_unrelated(tx, id, &hash, &raw, &value)
            .map_err(|error| match error {
                Error::ReviewUnavailable | Error::StaleRevision | Error::GoalUnavailable => {
                    ReadUnavailable
                }
                _ => Corrupt,
            })?
        {
            continue;
        }
        let looks_like_adoption = value["kind"] == ADOPTION
            || value.get("adoptionId").is_some()
            || value["status"] == "adopted";
        if !looks_like_adoption {
            return Err(ReadUnavailable);
        }
        ids(1, &[id]).map_err(|_| Corrupt)?;
        adoption_candidates += 1;
        if adoption_candidates > MAX_ADOPTION_CANDIDATES {
            return Err(CandidateLimit);
        }
        let saved: AdoptionReceipt = stored(&raw).map_err(|_| Corrupt)?;
        let reviewed = checked_adoption(tx, id, &hash, &saved)?;
        if reviewed.input.goal_id != goal || reviewed.input.assessment_id != assessment_id {
            let other = load(tx, reviewed.input.goal_id, reviewed.input.assessment_id)
                .map_err(|_| Corrupt)?;
            if reviewed.assessment_digest != digest(&other).map_err(|_| Corrupt)? {
                return Err(Corrupt);
            }
            let other_publication = historical_publication(tx, &other)?;
            if !matches_frozen_eligibility(&saved.eligibility, &other, &other_publication) {
                return Err(Corrupt);
            }
            continue;
        }
        if reviewed.assessment_digest != assessment_digest {
            return Err(Corrupt);
        }
        if &saved.selection != selection
            || &saved.eligibility != frozen_eligibility
            || !matches_frozen_eligibility(&saved.eligibility, &assessment, publication)
        {
            return Err(Crossed);
        }
        multiple |= unique
            .replace(HistoricalAdoption {
                id,
                request_digest: hash,
            })
            .is_some();
    }
    if multiple {
        return Err(Ambiguous);
    }
    unique.ok_or(Missing)
}

fn matches_frozen_eligibility(
    saved: &Value,
    assessment: &AssessmentReceipt,
    publication: &ObservationVersion,
) -> bool {
    let decision = &assessment.assessment;
    decision.status == crate::vacancy_assessment::matching::Status::Eligible
        && decision.interpretation.is_none()
        && decision.plan.semantic.is_none()
        && *saved
            == json!(Eligibility {
                goal_id: decision.binding.goal_id,
                assessment_id: decision.assessment_id,
                vacancy_source_identity: publication.identity.clone(),
                observation_revision: publication.clone(),
                selected_facts: decision.plan.selected_facts.clone(),
                interpretation_id: None,
            })
}

fn checked_adoption(
    tx: &Transaction<'_>,
    id: Uuid,
    hash: &str,
    saved: &AdoptionReceipt,
) -> HistoricalResult<AdoptionReview> {
    use HistoricalAdoptionError::Corrupt;
    ids(1, &[saved.goal_id, saved.assessment_id, saved.review_id]).map_err(|_| Corrupt)?;
    let reviewed = read_adoption_review(tx, saved.review_id).map_err(|_| Corrupt)?;
    let approval = AdoptionInput {
        version: 1,
        request_id: id,
        goal_id: reviewed.input.goal_id,
        review_id: saved.review_id,
        review_digest: reviewed.review_digest.clone(),
    };
    if saved.version != 1
        || saved.kind != ADOPTION
        || saved.status != "adopted"
        || saved.adoption_id != id
        || saved.goal_id != reviewed.input.goal_id
        || saved.assessment_id != reviewed.input.assessment_id
        || saved.review_digest != reviewed.review_digest
        || saved.expires_at != reviewed.input.expires_at
        || saved.selection.goal_id != saved.goal_id.to_string()
        || saved.selection.vacancy_id != saved.vacancy_id
        || !digest_text(&saved.vacancy_id)
        || !digest_text(&saved.selection.revision)
        || hash != digest(&(ADOPTION, &approval)).map_err(|_| Corrupt)?
    {
        return Err(Corrupt);
    }
    Ok(reviewed)
}

fn digest_text(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn historical_publication(
    tx: &Transaction<'_>,
    assessment: &AssessmentReceipt,
) -> HistoricalResult<ObservationVersion> {
    use HistoricalAdoptionError::Corrupt;
    let binding = &assessment.assessment.binding;
    let review = read_review(tx, assessment.review_id).map_err(|_| Corrupt)?;
    let intake =
        panta_intake::load(tx, binding.goal_id, binding.operation_id).map_err(|_| Corrupt)?;
    let expected = panta_intake::Scope::Local {
        context_id: binding.context_id,
        expected_revision: binding.context_revision,
    };
    if intake.scope != expected
        || review.input.version != 1
        || review.input.goal_id != binding.goal_id
        || review.input.operation_id != binding.operation_id
        || review.input.verification_id != binding.verification_id
    {
        return Err(Corrupt);
    }
    let verified = panta_official::load(
        tx,
        binding.goal_id,
        binding.operation_id,
        binding.verification_id,
    )
    .map_err(|_| Corrupt)?;
    let observation = panta_official::observation(&verified)
        .filter(|value| value.has_adoptable_identity())
        .ok_or(Corrupt)?;
    let publication = ObservationVersion::from(observation);
    if assessment.assessment.observation.as_ref() != Some(&publication) {
        return Err(Corrupt);
    }
    Ok(publication)
}
