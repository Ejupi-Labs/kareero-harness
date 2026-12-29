//! A separately reviewed, once-claimed official read of a Panta occurrence.
use super::{job_posting, panta_intake, panta_source, verify, *};
use crate::vacancy_assessment::official_observation::OfficialObservation;
use provider_connections::ats_posting::{self, Outcome, Target};

const KIND: &str = "panta_official_read";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewInput {
    version: u8,
    pub(super) goal_id: Uuid,
    operation_id: Uuid,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReadInput {
    version: u8,
    request_id: Uuid,
    pub(super) goal_id: Uuid,
    operation_id: Uuid,
    review_digest: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GetInput {
    version: u8,
    pub(super) goal_id: Uuid,
    operation_id: Uuid,
    verification_id: Uuid,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Receipt {
    version: u8,
    kind: String,
    status: String,
    goal_id: Uuid,
    operation_id: Uuid,
    verification_id: Uuid,
    review_digest: String,
    source_url: String,
    api_url: String,
    authority: String,
    tenant: String,
    posting_id: String,
    observation: Option<OfficialObservation>,
    application_url: Option<String>,
    generic_summary: Option<job_posting::Summary>,
    generic_channels: Option<job_posting::PrivateChannels>,
}

fn target(occurrence: &panta_intake::Occurrence) -> Result<Target> {
    target_url(&occurrence.anchor.source_url)
}

fn target_url(source: &str) -> Result<Target> {
    if let Some(target) = ats_posting::target(source) {
        return Ok(target);
    }
    if let Some((tenant, posting_id)) =
        provider_connections::greenhouse::publication_identity(source)
    {
        return Ok(Target {
            authority: "greenhouse".into(),
            api_url: format!(
                "https://boards-api.greenhouse.io/v1/boards/{tenant}/jobs/{posting_id}"
            ),
            tenant,
            posting_id,
            source_url: source.to_owned(),
        });
    }
    let url = reqwest::Url::parse(source).map_err(|_| Error::InvalidRequest)?;
    let host = url.host_str().ok_or(Error::InvalidRequest)?.to_owned();
    let _ = job_posting::request(source, std::slice::from_ref(&host))?;
    Ok(Target {
        authority: "job_posting_url_only".into(),
        tenant: host,
        posting_id: format!("{:x}", Sha256::digest(source.as_bytes())),
        source_url: source.to_owned(),
        api_url: source.to_owned(),
    })
}
fn route(target: &Target) -> Result<verify::RouteRequest> {
    match target.authority.as_str() {
        "greenhouse" => {
            let url = reqwest::Url::parse(&target.source_url).map_err(|_| Error::InvalidRequest)?;
            let host = url.host_str().ok_or(Error::InvalidRequest)?.to_owned();
            Ok(verify::RouteRequest::Greenhouse(
                provider_connections::greenhouse::VerifyRequest {
                    source_url: target.source_url.clone(),
                    allowed_hosts: vec![host, "boards-api.greenhouse.io".into()],
                },
            ))
        }
        "job_posting_url_only" => Ok(verify::RouteRequest::JobPosting(job_posting::request(
            &target.source_url,
            std::slice::from_ref(&target.tenant),
        )?)),
        _ => Ok(verify::RouteRequest::OfficialApi(target.clone())),
    }
}

fn review_digest(occurrence: &panta_intake::Occurrence, target: &Target) -> Result<String> {
    digest(&(
        "panta-official-read-v1",
        occurrence,
        &target.source_url,
        &target.api_url,
        &target.authority,
        &target.tenant,
        &target.posting_id,
    ))
}

pub(super) fn get(root: &Path, input: GetInput) -> Result<Value> {
    ids(
        input.version,
        &[input.goal_id, input.operation_id, input.verification_id],
    )?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let receipt = load(
        &tx,
        input.goal_id,
        input.operation_id,
        input.verification_id,
    )?;
    serde_json::to_value(receipt).map_err(|_| Error::StoreUnavailable)
}

/// Local receipt loader for assessment; no provider or browser access occurs.
pub(super) fn load(
    tx: &Transaction<'_>,
    goal_id: Uuid,
    operation_id: Uuid,
    verification_id: Uuid,
) -> Result<Receipt> {
    let occurrence = panta_intake::load(tx, goal_id, operation_id)?;
    load_from_intake(tx, &occurrence, verification_id)
}

pub(super) fn verify_historical_request(
    tx: &Transaction<'_>,
    id: Uuid,
    kind: &str,
    raw: &str,
) -> Result<bool> {
    if kind != KIND {
        return Ok(false);
    }
    let saved: Receipt = stored(raw)?;
    load(tx, saved.goal_id, saved.operation_id, id).map(|_| true)
}

fn read_binding(
    occurrence: &panta_intake::Occurrence,
    verification_id: Uuid,
) -> Result<(Target, ReadInput)> {
    let target = target(occurrence)?;
    let input = ReadInput {
        version: 1,
        request_id: verification_id,
        goal_id: occurrence.goal_id,
        operation_id: occurrence.operation_id,
        review_digest: review_digest(occurrence, &target)?,
    };
    Ok((target, input))
}

fn load_from_intake(
    tx: &Transaction<'_>,
    occurrence: &panta_intake::Occurrence,
    verification_id: Uuid,
) -> Result<Receipt> {
    let goal_id = occurrence.goal_id;
    let operation_id = occurrence.operation_id;
    let (target, request) = read_binding(occurrence, verification_id)?;
    let value = replay(tx, verification_id, &digest_for_read(&request)?)?
        .ok_or(Error::ReviewUnavailable)?;
    let receipt: Receipt =
        serde_json::from_value(value.clone()).map_err(|_| Error::StoreUnavailable)?;
    if receipt.version != 1
        || receipt.kind != KIND
        || receipt.goal_id != goal_id
        || receipt.operation_id != operation_id
        || receipt.verification_id != verification_id
        || receipt.review_digest != request.review_digest
        || receipt.source_url != target.source_url
        || receipt.api_url != target.api_url
        || receipt.authority != target.authority
        || receipt.tenant != target.tenant
        || receipt.posting_id != target.posting_id
    {
        return Err(Error::StoreUnavailable);
    }
    match (receipt.status.as_str(), &receipt.observation) {
        ("verified", Some(obs))
            if obs.validate()
                && obs.verification_id == verification_id
                && obs.source_url == target.source_url
                && obs.api_url == target.api_url
                && obs.identity.authority == target.authority
                && obs.identity.tenant == target.tenant
                && obs.identity.posting_id == target.posting_id
                && if target.authority == "job_posting_url_only" {
                    receipt.generic_summary.is_some()
                        && receipt.generic_channels.is_some()
                        && receipt.application_url.is_none()
                } else {
                    receipt.generic_summary.is_none() && receipt.generic_channels.is_none()
                } => {}
        (
            "pending" | "not_dispatched" | "unavailable" | "refused" | "invalid_response"
            | "unsupported" | "needs_review" | "requires_companion",
            None,
        ) if receipt.application_url.is_none()
            && receipt.generic_summary.is_none()
            && receipt.generic_channels.is_none() => {}
        _ => return Err(Error::StoreUnavailable),
    }
    Ok(receipt)
}

struct FrozenReadBinding {
    intake: panta_intake::Occurrence,
    target: Target,
    review_digest: String,
}

impl FrozenReadBinding {
    fn request_digest(&self, verification_id: Uuid) -> Result<String> {
        digest_for_read(&ReadInput {
            version: 1,
            request_id: verification_id,
            goal_id: self.intake.goal_id,
            operation_id: self.intake.operation_id,
            review_digest: self.review_digest.clone(),
        })
    }

    fn concerns(&self, context_id: Uuid, current: &OfficialObservation) -> bool {
        matches!(self.intake.scope, panta_intake::Scope::Local { context_id: id, .. } if id == context_id)
            && self.target.authority == current.identity.authority
            && self.target.tenant == current.identity.tenant
            && self.target.posting_id == current.identity.posting_id
    }
}

fn verification_id(raw: &str) -> Option<Uuid> {
    Uuid::parse_str(raw)
        .ok()
        .filter(|id| id.get_version_num() == 4 && id.to_string() == raw)
}

fn frozen_read_bindings(
    tx: &Transaction<'_>,
    goal_id: Uuid,
    same_goal: bool,
) -> Result<Vec<FrozenReadBinding>> {
    let mut statement = tx
        .prepare(
            "WITH intake(id, value) AS (
                SELECT id, CASE WHEN json_valid(receipt) THEN receipt END FROM requests
            )
            SELECT id, json_extract(value,'$.goalId') FROM intake
            WHERE json_extract(value,'$.kind')=?1
              AND json_type(value,'$.goalId')='text'
              AND (json_extract(value,'$.goalId')=?2) IS ?3",
        )
        .map_err(database_error)?;
    let operations = statement
        .query_map(
            params![panta_intake::INTAKE, goal_id.to_string(), same_goal],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .map_err(database_error)?;
    let mut bindings = Vec::new();
    for operation in operations {
        let (operation, intake_goal) = operation.map_err(database_error)?;
        let (Some(id), Some(intake_goal)) =
            (verification_id(&operation), verification_id(&intake_goal))
        else {
            continue;
        };
        let Ok(intake) = panta_intake::load(tx, intake_goal, id) else {
            continue;
        };
        let Ok(target) = target(&intake) else {
            continue;
        };
        let review_digest = review_digest(&intake, &target)?;
        bindings.push(FrozenReadBinding {
            intake,
            target,
            review_digest,
        });
    }
    Ok(bindings)
}

fn identifies_current_posting(receipt: &Value, current: &OfficialObservation) -> bool {
    [receipt, &receipt["observation"]["identity"]]
        .into_iter()
        .any(|identity| {
            identity["authority"] == current.identity.authority
                && identity["tenant"] == current.identity.tenant
                && identity["postingId"] == current.identity.posting_id
        })
        || [receipt, &receipt["observation"]]
            .into_iter()
            .any(|output| {
                output["apiUrl"] == current.api_url
                    || output["sourceUrl"]
                        .as_str()
                        .and_then(|source| target_url(source).ok())
                        .is_some_and(|target| {
                            target.authority == current.identity.authority
                                && target.tenant == current.identity.tenant
                                && target.posting_id == current.identity.posting_id
                        })
            })
}

/// Resolve native request and frozen intake identity before inspecting mutable output.
/// Positively disjoint receipts cannot affect the current draft.
pub(super) fn require_current_for_draft(
    tx: &Transaction<'_>,
    goal_id: Uuid,
    context_id: Uuid,
    current: &OfficialObservation,
) -> Result<()> {
    let bindings = frozen_read_bindings(tx, goal_id, true)?;
    let mut foreign_bindings = None;
    let mut statement = tx
        .prepare("SELECT id,digest,receipt FROM requests WHERE id<>?1")
        .map_err(database_error)?;
    let mut candidates = statement
        .query([current.verification_id.to_string()])
        .map_err(database_error)?;
    let goal = goal_id.to_string();
    let mut superseded = false;
    while let Some(row) = candidates.next().map_err(database_error)? {
        let id: String = row.get(0).map_err(database_error)?;
        let expected_digest: String = row.get(1).map_err(database_error)?;
        let raw: String = row.get(2).map_err(database_error)?;
        let raw: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
        let hint = raw["operationId"].as_str().and_then(verification_id);
        let hinted = hint.and_then(|id| {
            bindings
                .iter()
                .find(|entry| entry.intake.operation_id == id)
        });
        let identifies_read = raw["kind"] == KIND
            || raw["verificationId"] == id
            || raw["observation"]["verificationId"] == id;
        let material = identifies_read
            && (raw["goalId"] == goal || hinted.is_some())
            && (identifies_current_posting(&raw, current)
                || hinted.is_some_and(|entry| entry.concerns(context_id, current)));
        let Some(id) = verification_id(&id) else {
            if material {
                return Err(Error::StoreUnavailable);
            }
            continue;
        };
        // The mutable operation is a useful first lookup, never negative proof.
        let mut matched = None;
        for binding in hinted.into_iter().chain(
            bindings
                .iter()
                .filter(|binding| Some(binding.intake.operation_id) != hint),
        ) {
            if binding.request_digest(id)? == expected_digest {
                matched = Some(binding);
                break;
            }
        }
        let Some(binding) = matched else {
            if !material {
                continue;
            }
            // Consult other goals only to prove disjointness. Their mutable proof
            // never contributes eligibility or publication evidence to this goal.
            if foreign_bindings.is_none() {
                foreign_bindings = Some(frozen_read_bindings(tx, goal_id, false)?);
            }
            let mut disjoint = false;
            for foreign in foreign_bindings.as_deref().unwrap_or_default() {
                if foreign.request_digest(id)? == expected_digest {
                    disjoint = true;
                    break;
                }
            }
            if disjoint {
                continue;
            }
            return Err(Error::StoreUnavailable);
        };
        if !binding.concerns(context_id, current) {
            continue;
        }
        let receipt =
            load_from_intake(tx, &binding.intake, id).map_err(|_| Error::StoreUnavailable)?;
        // Exact incomplete and unsuccessful receipts are validated before
        // allowing the absence of an observation.
        let Some(changed) = observation(&receipt) else {
            continue;
        };
        if changed.identity != current.identity || changed.conflicts_for_same_response(current) {
            return Err(Error::StoreUnavailable);
        }
        if changed.observed_at > current.observed_at
            || (changed.observed_at == current.observed_at
                && changed.response_sha256 != current.response_sha256)
        {
            superseded = true;
        }
    }
    if superseded {
        return Err(Error::StaleRevision);
    }
    Ok(())
}

pub(super) fn observation(receipt: &Receipt) -> Option<&OfficialObservation> {
    receipt
        .observation
        .as_ref()
        .filter(|_| receipt.status == "verified")
}

fn digest_for_read(input: &ReadInput) -> Result<String> {
    digest(&(KIND, input))
}

pub(super) fn review(root: &Path, input: ReviewInput) -> Result<Value> {
    ids(input.version, &[input.goal_id, input.operation_id])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let occurrence = panta_intake::load(&tx, input.goal_id, input.operation_id)?;
    panta_intake::scope(&tx, &occurrence.scope, input.goal_id, now())?;
    drop(tx);
    panta_source::rejoin(root, &occurrence.anchor)?;
    let target = target(&occurrence)?;
    let digest = review_digest(&occurrence, &target)?;
    let request_url = if target.authority == "job_posting_url_only" {
        let mut url = reqwest::Url::parse(&target.source_url).map_err(|_| Error::InvalidRequest)?;
        url.set_fragment(None);
        url.to_string()
    } else {
        target.api_url.clone()
    };
    Ok(json!({"version":1,"status":"review","sourceKind":"panta",
        "goalId":input.goal_id,"operationId":input.operation_id,"reviewDigest":digest,
        "sourceUrl":target.source_url,"apiUrl":target.api_url,"requestUrl":request_url,"authority":target.authority,
        "tenant":target.tenant,"postingId":target.posting_id}))
}

pub(super) async fn read<F>(
    root: &Path,
    input: ReadInput,
    clock: impl Fn() -> i64,
    reader: impl FnOnce(verify::RouteRequest) -> F,
) -> Result<Value>
where
    F: Future<Output = verify::RouteOutcome>,
{
    ids(
        input.version,
        &[input.request_id, input.goal_id, input.operation_id],
    )?;
    let hash = digest_for_read(&input)?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let occurrence = {
        let tx = db.transaction().map_err(database_error)?;
        if let Some(prior) = replay(&tx, input.request_id, &hash)? {
            return Ok(prior);
        }
        panta_intake::load(&tx, input.goal_id, input.operation_id)?
    };
    let (claimed, request) = {
        let mut request = None;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database_error)?;
        if let Some(prior) = replay(&tx, input.request_id, &hash)? {
            return Ok(prior);
        }
        let claimed = panta_source::with_rejoined(root, &occurrence.anchor, || {
            let saved = panta_intake::load(&tx, input.goal_id, input.operation_id)?;
            if wire(&saved)? != wire(&occurrence)? {
                return Err(Error::ReviewUnavailable);
            }
            panta_intake::scope(&tx, &saved.scope, input.goal_id, clock())?;
            let target = target(&saved)?;
            if input.review_digest != review_digest(&saved, &target)? {
                return Err(Error::ReviewUnavailable);
            }
            let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM requests WHERE json_extract(receipt,'$.kind')=?1 AND json_extract(receipt,'$.operationId')=?2)",
            params![KIND, input.operation_id.to_string()], |row| row.get(0)
        ).map_err(database_error)?;
            if exists {
                return Err(Error::RequestConflict);
            }
            let claim = Receipt {
                version: 1,
                kind: KIND.into(),
                status: "pending".into(),
                goal_id: input.goal_id,
                operation_id: input.operation_id,
                verification_id: input.request_id,
                review_digest: input.review_digest.clone(),
                source_url: target.source_url.clone(),
                api_url: target.api_url.clone(),
                authority: target.authority.clone(),
                tenant: target.tenant.clone(),
                posting_id: target.posting_id.clone(),
                observation: None,
                application_url: None,
                generic_summary: None,
                generic_channels: None,
            };
            request = Some(target);
            record(
                tx,
                input.request_id,
                &hash,
                serde_json::to_value(claim).map_err(|_| Error::StoreUnavailable)?,
            )
        })?;
        (claimed, request)
    };
    let Some(target) = request else {
        return Ok(claimed);
    };
    // The durable claim is not permission to use a changed source or context.
    // Rejoin after claiming, release both local locks, then issue at most one read.
    let dispatchable = {
        let tx = db.transaction().map_err(database_error)?;
        panta_source::with_rejoined(root, &occurrence.anchor, || {
            let saved = panta_intake::load(&tx, input.goal_id, input.operation_id)?;
            panta_intake::scope(&tx, &saved.scope, input.goal_id, clock())?;
            if review_digest(&saved, &target)? != input.review_digest {
                return Err(Error::ReviewUnavailable);
            }
            Ok(())
        })
        .is_ok()
    };
    let outcome = if dispatchable {
        Some(reader(route(&target)?).await.without_reported_page())
    } else {
        None
    };
    let mut receipt: Receipt =
        serde_json::from_value(claimed).map_err(|_| Error::StoreUnavailable)?;
    receipt.status = match outcome {
        Some(verify::RouteOutcome::OfficialApi(Outcome::Verified(posting)))
            if matches!(
                target.authority.as_str(),
                "lever" | "lever_eu" | "smartrecruiters"
            ) && posting.target == target =>
        {
            match OfficialObservation::from_ats(input.request_id, clock(), &posting)
                .filter(OfficialObservation::validate)
            {
                Some(observation) => {
                    receipt.observation = Some(observation);
                    receipt.application_url = posting.apply_url;
                    "verified"
                }
                None => "invalid_response",
            }
        }
        Some(verify::RouteOutcome::OfficialApi(Outcome::Unavailable)) => "unavailable",
        Some(verify::RouteOutcome::OfficialApi(Outcome::Refused)) => "refused",
        Some(verify::RouteOutcome::Greenhouse(
            provider_connections::greenhouse::VerifyOutcome::Verified(posting),
        )) if target.authority == "greenhouse" => {
            let observation =
                OfficialObservation::from_greenhouse(input.request_id, clock(), &posting);
            if observation.validate()
                && observation.source_url == target.source_url
                && observation.api_url == target.api_url
                && observation.identity.authority == target.authority
                && observation.identity.tenant == target.tenant
                && observation.identity.posting_id == target.posting_id
            {
                receipt.observation = Some(observation);
                "verified"
            } else {
                "invalid_response"
            }
        }
        Some(verify::RouteOutcome::Greenhouse(
            provider_connections::greenhouse::VerifyOutcome::Unsupported,
        )) => "unsupported",
        Some(verify::RouteOutcome::Greenhouse(
            provider_connections::greenhouse::VerifyOutcome::Unavailable,
        )) => "unavailable",
        Some(verify::RouteOutcome::Greenhouse(
            provider_connections::greenhouse::VerifyOutcome::Refused,
        )) => "refused",
        Some(verify::RouteOutcome::JobPosting(
            provider_connections::job_posting::ReadOutcome::Observed(posting),
        )) if target.authority == "job_posting_url_only" => {
            if let Some((summary, observation, channels)) =
                job_posting::project(input.request_id, &target.source_url, *posting, clock())
            {
                receipt.observation = Some(observation);
                receipt.generic_summary = Some(summary);
                receipt.generic_channels = Some(channels);
                "verified"
            } else {
                "invalid_response"
            }
        }
        Some(verify::RouteOutcome::JobPosting(
            provider_connections::job_posting::ReadOutcome::NeedsReview,
        )) => "needs_review",
        Some(verify::RouteOutcome::JobPosting(
            provider_connections::job_posting::ReadOutcome::RequiresCompanion,
        )) => "requires_companion",
        Some(verify::RouteOutcome::JobPosting(
            provider_connections::job_posting::ReadOutcome::Unavailable,
        )) => "unavailable",
        Some(verify::RouteOutcome::JobPosting(
            provider_connections::job_posting::ReadOutcome::Refused,
        )) => "refused",
        None => "not_dispatched",
        _ => "invalid_response",
    }
    .into();
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let prior = replay(&tx, input.request_id, &hash)?.ok_or(Error::StoreUnavailable)?;
    let prior: Receipt = serde_json::from_value(prior).map_err(|_| Error::StoreUnavailable)?;
    if prior.status != "pending"
        || prior.goal_id != input.goal_id
        || prior.operation_id != input.operation_id
        || prior.verification_id != input.request_id
        || prior.review_digest != input.review_digest
        || prior.source_url != target.source_url
        || prior.api_url != target.api_url
        || prior.authority != target.authority
        || prior.tenant != target.tenant
        || prior.posting_id != target.posting_id
    {
        return Err(Error::StoreUnavailable);
    }
    let value = serde_json::to_value(&receipt).map_err(|_| Error::StoreUnavailable)?;
    if tx
        .execute(
            "UPDATE requests SET receipt=?2 WHERE id=?1",
            params![input.request_id.to_string(), wire(&value)?],
        )
        .map_err(database_error)?
        != 1
    {
        return Err(Error::StoreUnavailable);
    }
    tx.commit().map_err(database_error)?;
    Ok(value)
}

#[cfg(test)]
mod route_tests {
    use super::*;

    #[test]
    fn reviewed_source_routes_preserve_identity_and_never_promote_a_generic_page() {
        let lever =
            "https://jobs.lever.co/fixture/3e4be417-5d1b-4797-a7fe-48ef6c20f5aa?ref=synthetic";
        let target = target_url(lever).unwrap();
        assert_eq!(target.authority, "lever");
        assert_eq!(target.source_url, lever);
        assert!(matches!(
            route(&target).unwrap(),
            verify::RouteRequest::OfficialApi(_)
        ));

        let greenhouse = "https://boards.greenhouse.io/fixture/jobs/42";
        let target = target_url(greenhouse).unwrap();
        assert_eq!(
            (&*target.authority, &*target.tenant, &*target.posting_id),
            ("greenhouse", "fixture", "42")
        );
        assert!(matches!(
            route(&target).unwrap(),
            verify::RouteRequest::Greenhouse(_)
        ));

        let page = "https://careers.example.org/jobs/role?ref=synthetic%2Bfixture#duties";
        let target = target_url(page).unwrap();
        assert_eq!(target.authority, "job_posting_url_only");
        let verify::RouteRequest::JobPosting(request) = route(&target).unwrap() else {
            panic!("wrong route")
        };
        assert_eq!(request.source_url, page);
        assert_eq!(request.approved_host, "careers.example.org");
        assert!(target_url("http://careers.example.org/jobs/role").is_err());
        assert!(target_url("https://user@careers.example.org/jobs/role").is_err());
    }
}
