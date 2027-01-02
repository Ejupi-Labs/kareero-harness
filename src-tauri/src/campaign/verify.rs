use super::*;
pub mod application_channel;
mod employer_opening;
pub(super) mod official_api;
pub(super) mod public_opening_request;
#[cfg(any(test, target_os = "linux"))]
pub(super) mod public_openings;
pub(crate) mod source_check;
use crate::vacancy_assessment::{
    matching::AssessmentBinding, official_observation::OfficialObservation,
};
use provider_connections::greenhouse::{
    PostingObservation, ReportedPage, VerifyOutcome, VerifyRequest,
};
use provider_connections::job_posting::{ReadOutcome, ReadRequest};
use serde_json::value::RawValue;

const API_HOST: &str = "boards-api.greenhouse.io";
const PRODUCER_KEY: &str = "campaign-publication-producer";
const MAX_PRODUCER_BYTES: i64 = 16 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Input {
    version: u8,
    campaign_id: Uuid,
    operation_id: Uuid,
    source_url: String,
    allowed_hosts: Vec<String>,
    #[serde(default)]
    source_reader: Option<Reader>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reader {
    JobPosting,
}

pub(crate) enum RouteRequest {
    Greenhouse(VerifyRequest),
    JobPosting(ReadRequest),
    OfficialApi(provider_connections::ats_posting::Target),
}
pub(crate) enum RouteOutcome {
    Greenhouse(VerifyOutcome),
    GreenhouseWithPage(VerifyOutcome, Option<Box<ReportedPage>>),
    JobPosting(ReadOutcome),
    OfficialApi(provider_connections::ats_posting::Outcome),
}

impl RouteOutcome {
    pub(super) fn without_reported_page(self) -> Self {
        match self {
            Self::GreenhouseWithPage(outcome, _) => Self::Greenhouse(outcome),
            ordinary => ordinary,
        }
    }
}

pub(super) async fn dispatch(request: RouteRequest) -> RouteOutcome {
    match request {
        RouteRequest::OfficialApi(target) => {
            RouteOutcome::OfficialApi(provider_connections::ats_posting::read(target).await)
        }
        RouteRequest::Greenhouse(request) if cfg!(feature = "verified-employer-openings") => {
            let (outcome, page) = provider_connections::greenhouse::verify_with_page(request).await;
            RouteOutcome::GreenhouseWithPage(outcome, page.map(Box::new))
        }
        RouteRequest::Greenhouse(request) => {
            RouteOutcome::Greenhouse(provider_connections::greenhouse::verify(request).await)
        }
        RouteRequest::JobPosting(request) => RouteOutcome::JobPosting(
            provider_connections::job_posting::read(
                request,
                std::time::Instant::now() + Duration::from_secs(15),
            )
            .await,
        ),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    Pending,
    Verified,
    Unsupported,
    Refused,
    Unavailable,
    InvalidResponse,
    NeedsReview,
    RequiresCompanion,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Posting {
    api_url: String,
    tenant: String,
    posting_id: String,
    title: String,
    company_name: Option<String>,
    location: Option<String>,
    response_sha256: String,
    content_sha256: String,
    observed_at: i64,
}

impl Posting {
    fn agrees_with(
        &self,
        observation: &OfficialObservation,
        receipt: &Receipt,
        authority: &str,
    ) -> bool {
        observation.identity.authority == authority
            && observation.identity.tenant == self.tenant
            && observation.identity.posting_id == self.posting_id
            && observation.source_url == receipt.source_url
            && observation.api_url == self.api_url
            && observation.observed_at == self.observed_at
            && observation.verification_id == receipt.id
            && observation.title == self.title
            && observation.organization == self.company_name
            && observation.location == self.location
            && observation.response_sha256 == self.response_sha256
            && observation.content_sha256 == self.content_sha256
            && observation.validate()
    }
}

fn greenhouse_target_matches(posting: &Posting, source: &str) -> bool {
    provider_connections::greenhouse::publication_identity(source).is_some_and(|(tenant, id)| {
        posting.tenant == tenant
            && posting.posting_id == id
            && posting.api_url == format!("https://{API_HOST}/v1/boards/{tenant}/jobs/{id}")
    })
}

fn source_names_publication(source: &str, authority: &str, posting: &Posting) -> bool {
    if authority == "greenhouse" {
        return provider_connections::greenhouse::publication_identity(source)
            .is_some_and(|(tenant, id)| tenant == posting.tenant && id == posting.posting_id);
    }
    provider_connections::ats_posting::target(source).is_some_and(|target| {
        target.authority == authority
            && target.tenant == posting.tenant
            && target.posting_id == posting.posting_id
    })
}

fn greenhouse_approval_matches(source: &str, approval: &str) -> Result<bool> {
    if provider_connections::greenhouse::publication_identity(source).is_none() {
        return Ok(false);
    }
    let source_url = reqwest::Url::parse(source).map_err(|_| Error::StoreUnavailable)?;
    let host = source_url.host_str().ok_or(Error::StoreUnavailable)?;
    // The direct producer accepts either order of the exact approved host pair.
    Ok(approval == digest(&(source, [host, API_HOST]))?
        || approval == digest(&(source, [API_HOST, host]))?)
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ProducerRoute {
    Greenhouse,
    JobPosting,
    OfficialApi,
}

// Captured at admission with the actual receipt UUID, before its mutable result exists.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PublicationProducer {
    verification_id: Uuid,
    source_url: String,
    approval: String,
    route: ProducerRoute,
    admission_digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    employer_opening: Option<Box<RawValue>>,
}

impl PublicationProducer {
    pub(super) fn new(
        campaign: Uuid,
        operation: Uuid,
        verification_id: Uuid,
        source_url: &str,
        approval: &str,
        route: ProducerRoute,
    ) -> Result<Self> {
        let admission_digest = digest(&(
            "campaign-publication-producer-v1",
            campaign,
            operation,
            verification_id,
            source_url,
            approval,
            route,
        ))?;
        Ok(Self {
            verification_id,
            source_url: source_url.into(),
            approval: approval.into(),
            route,
            admission_digest,
            employer_opening: None,
        })
    }

    fn belongs_to(&self, campaign: Uuid, operation: Uuid, receipt: Uuid) -> Result<bool> {
        Ok(receipt == self.verification_id
            && self.admission_digest
                == Self::new(
                    campaign,
                    operation,
                    self.verification_id,
                    &self.source_url,
                    &self.approval,
                    self.route,
                )?
                .admission_digest)
    }

    fn matches_receipt(
        &self,
        campaign: Uuid,
        operation: Uuid,
        receipt: &Receipt,
        route: ProducerRoute,
    ) -> Result<bool> {
        Ok(self.route == route
            && self.approval == receipt.approval
            && self.source_url == receipt.source_url
            && self.belongs_to(campaign, operation, receipt.id)?)
    }

    pub(super) fn record(
        &self,
        tx: &Transaction<'_>,
        operation: Uuid,
        position: usize,
    ) -> Result<()> {
        // The attempt's posting list appends at admission and settles in place.
        // Keep its ordinary closed JSON compatible with earlier readers. They
        // ignore this namespaced native request row without a schema migration.
        tx.execute(
            "INSERT INTO requests VALUES (?1,?2,?3)",
            params![
                producer_key(operation, position),
                self.admission_digest,
                wire(self)?
            ],
        )
        .map_err(database_error)?;
        Ok(())
    }
}

pub(super) fn producer_key(operation: Uuid, position: usize) -> String {
    format!("{PRODUCER_KEY}:{operation}:{position}")
}

pub(super) fn prove_historical_producer(
    tx: &Transaction<'_>,
    key: &str,
    hash: &str,
    raw: &str,
) -> Result<bool> {
    let mut parts = key.split(':');
    if parts.next() != Some(PRODUCER_KEY) {
        return Ok(false);
    }
    let operation = parts.next().and_then(|part| Uuid::parse_str(part).ok());
    let position = parts.next().and_then(|part| part.parse::<usize>().ok());
    let (Some(operation), Some(position)) = (operation, position) else {
        return Err(Error::StoreUnavailable);
    };
    if key != producer_key(operation, position) {
        return Err(Error::StoreUnavailable);
    }
    let producer: PublicationProducer = stored(raw)?;
    let path = format!("$.postings[{position}]");
    let (campaign, posting): (String, String) = tx
        .query_row(
            "SELECT campaign,json_extract(evidence,?2) FROM attempts WHERE id=?1",
            params![operation.to_string(), path],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(database_error)?;
    let campaign = Uuid::parse_str(&campaign).map_err(|_| Error::StoreUnavailable)?;
    let posting: Receipt = stored(&posting)?;
    Ok(producer.admission_digest == hash
        && producer.matches_receipt(campaign, operation, &posting, producer.route)?)
}

fn stored_producer(raw: &str, digest: Option<&str>) -> Option<PublicationProducer> {
    let record: PublicationProducer = stored(raw).ok()?;
    (digest == Some(record.admission_digest.as_str())).then_some(record)
}

fn selected_producer(
    tx: &Connection,
    evidence: &Value,
    binding: &AssessmentBinding,
) -> Result<Option<PublicationProducer>> {
    let verification = binding.verification_id.to_string();
    let position = evidence["postings"]
        .as_array()
        .and_then(|rows| rows.iter().position(|row| row["id"] == verification));
    let Some(position) = position else {
        return Ok(None);
    };
    let saved: Option<(String, String)> = tx
        .query_row(
            "SELECT digest, receipt FROM requests WHERE id=?1",
            [producer_key(binding.operation_id, position)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    saved
        .map(|(digest, raw)| stored_producer(&raw, Some(&digest)).ok_or(Error::StoreUnavailable))
        .transpose()
}

fn publication_evidence(mut evidence: Value, id: &str) -> Result<Evidence> {
    // Load only this producer and its exact prerequisite. Unrelated mutable results
    // must not prevent a related receipt from being read.
    if let Some(rows) = evidence.get_mut("postings") {
        let rows = rows.as_array_mut().ok_or(Error::StoreUnavailable)?;
        let parent = rows
            .iter()
            .find(|row| row["id"] == id)
            .and_then(|row| row["officialApi"]["reference"]["verificationId"].as_str())
            .map(str::to_owned);
        rows.retain(|row| {
            row["id"] == id || parent.as_deref().is_some_and(|parent| row["id"] == parent)
        });
    }
    serde_json::from_value(evidence).map_err(|_| Error::StoreUnavailable)
}

fn legacy_producer(
    evidence: &Value,
    candidate: &Value,
    attempt: Option<super::retained_browser::Reference>,
    revision: i64,
) -> Result<Option<ProducerRoute>> {
    let (Some(source), Some(approval), Some(leads)) = (
        candidate["sourceUrl"].as_str(),
        candidate["approval"].as_str(),
        evidence["leads"].as_array(),
    ) else {
        return Ok(None);
    };
    if !leads.iter().any(|lead| lead["sourceUrl"] == source) {
        return Ok(None);
    }
    if !candidate["officialApi"].is_null() {
        let parent = attempt.and_then(|attempt| {
            official_api::producer_source(evidence, attempt, revision, approval)
        });
        return Ok(parent.and_then(|(approved_source, reference)| {
            (approved_source == source
                && serde_json::from_value(candidate["officialApi"]["reference"].clone()).ok()
                    == Some(reference))
            .then_some(ProducerRoute::OfficialApi)
        }));
    }
    if greenhouse_approval_matches(source, approval)? {
        return Ok(Some(ProducerRoute::Greenhouse));
    }
    if legacy_generic_output(candidate)
        && evidence["postings"].as_array().is_some_and(|rows| {
            rows.iter()
                .filter(|row| row["sourceUrl"] == source && row["officialApi"].is_null())
                .take(2)
                .count()
                == 1
        })
        && let Ok(url) = reqwest::Url::parse(source)
        && let Some(host) = url.host_str()
        && approval == digest(&("job_posting", source, host))?
    {
        return Ok(Some(ProducerRoute::JobPosting));
    }
    Ok(None)
}

fn legacy_generic_output(candidate: &Value) -> bool {
    let Ok(receipt) = serde_json::from_value::<Receipt>(candidate.clone()) else {
        return false;
    };
    if receipt.posting.is_some() || receipt.official_api.is_some() {
        return false;
    }
    match (
        receipt.state,
        receipt.generic_posting,
        receipt.generic_channels,
        receipt.observation,
    ) {
        (State::Verified, Some(summary), Some(_), Some(proof)) => {
            summary.matches_observation(&receipt.source_url, receipt.id, &proof)
        }
        (
            State::Pending
            | State::NeedsReview
            | State::RequiresCompanion
            | State::Refused
            | State::Unavailable
            | State::InvalidResponse,
            None,
            None,
            None,
        ) => true,
        _ => false,
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Receipt {
    pub(super) id: Uuid,
    approval: String,
    pub(super) source_url: String,
    pub(super) state: State,
    posting: Option<Posting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) observation: Option<OfficialObservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generic_posting: Option<super::job_posting::Summary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generic_channels: Option<super::job_posting::PrivateChannels>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) official_api: Option<official_api::SourceRead>,
    /// The person's latest check of this posting, after it was verified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    later_check: Option<source_check::LaterCheck>,
}

impl Receipt {
    /// What the person's latest check found against this posting, if anything.
    pub(super) fn withdrawn(&self) -> Option<source_check::Found> {
        self.later_check
            .and_then(source_check::LaterCheck::withdrawn)
    }

    /// The complete official observation of a posting which no later check
    /// found changed or closed.
    fn complete_greenhouse_observation(&self) -> Option<&OfficialObservation> {
        if self.withdrawn().is_some() {
            return None;
        }
        self.read_greenhouse_observation()
    }

    /// The complete official observation as it was read, whatever a later
    /// check found.
    fn read_greenhouse_observation(&self) -> Option<&OfficialObservation> {
        let Receipt {
            state: State::Verified,
            posting: Some(posting),
            observation: Some(observation),
            official_api: None,
            generic_posting: None,
            generic_channels: None,
            ..
        } = self
        else {
            return None;
        };
        (greenhouse_target_matches(posting, &self.source_url)
            && posting.agrees_with(observation, self, "greenhouse")
            && observation.text_complete
            && observation.transport.is_none())
        .then_some(observation)
    }

    pub(super) fn browser_posting(&self, id: Uuid) -> Option<super::browser::Posting> {
        let posting = self.posting.as_ref()?;
        if self.id != id || self.state != State::Verified {
            return None;
        }
        Some(super::browser::Posting {
            verification_id: id,
            source_url: self.source_url.clone(),
            posting_id: posting.posting_id.clone(),
            tenant: posting.tenant.clone(),
            title: posting.title.clone(),
            organization: posting.company_name.clone(),
            response_sha256: posting.response_sha256.clone(),
        })
    }

    pub(super) fn view(&self) -> Value {
        let state = match self.state {
            State::Pending => json!("uncertain"),
            result => json!(result),
        };
        let posting = match &self.generic_posting {
            Some(value) => json!(value),
            None => json!(self.posting),
        };
        let mut view = json!({"verificationId":self.id,"sourceUrl":self.source_url,"status":state,"posting":posting});
        if let Some(api) = &self.official_api {
            view["parentVerificationId"] = json!(api.reference.verification_id);
            view["authority"] = json!(api.authority);
        }
        view
    }

    /// Local-only projection; the owning runtime must first bind the exact IDs.
    pub(super) fn detail(&self) -> Value {
        let mut result = self.view();
        result["status"] = json!(self.state);
        result["description"] = match &self.observation {
            Some(value) if self.state == State::Verified && value.validate() => json!({
                "text":value.text, "textSha256":value.text_sha256,
                "complete":value.text_complete, "normalization":"official_observation_v1",
                "offsetUnit":"utf8_bytes", "headings":value.heading_spans,
                "sourceUrl":self.source_url, "responseSha256":value.response_sha256
            }),
            _ => Value::Null,
        };
        if let Some((observation, evidence, evidence_digest)) = self
            .observation
            .as_ref()
            .filter(|value| self.state == State::Verified && value.validate())
            .and_then(|value| {
                Some((
                    value,
                    value.application_email.as_ref()?,
                    value.application_email_digest()?,
                ))
            })
        {
            result["applicationEmail"] = json!({
                "evidence": evidence, "evidenceDigest": evidence_digest,
                "sourceUrl": observation.source_url, "verificationId": observation.verification_id,
                "authorizesSend": false,
            });
        }
        result["channels"] = match &self.generic_channels {
            Some(value) if self.state == State::Verified => value.detail(&self.source_url),
            _ => Value::Null,
        };
        if let (State::Verified, Some(api), Some(obs)) =
            (self.state, &self.official_api, &self.observation)
            && let Some(url) = &api.apply_url
        {
            result["channels"] = json!({"candidates":[{"kind":"application_link",
                "value":url,"sourceUrl":obs.api_url,"responseSha256":obs.response_sha256,
                "jsonPointer":"/applyUrl","grade":"source_reported","authorizesSend":false}]});
        }
        result
    }
}

pub(super) fn saved_posting(root: &Path, input: SavedPosting, goal: Option<Uuid>) -> Result<Value> {
    ids(
        input.version,
        &[input.campaign_id, input.operation_id, input.verification_id],
    )?;
    ids(input.version, goal.as_slice())?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let (observed_revision, current_revision, evidence) = posting_evidence(&tx, &input, goal)?;
    let receipt = evidence
        .postings
        .iter()
        .find(|receipt| receipt.id == input.verification_id)
        .ok_or(Error::ReviewUnavailable)?;
    if receipt.observation.as_ref().is_some_and(|observation| {
        receipt.state != State::Verified
            || observation.verification_id != receipt.id
            || observation.source_url != receipt.source_url
            || !observation.validate()
    }) {
        return Err(Error::StoreUnavailable);
    }
    if receipt.official_api.is_some() {
        official_api::validate_saved(
            receipt,
            &evidence,
            input.campaign_id,
            input.operation_id,
            observed_revision,
            goal,
        )?;
    }
    let mut view = receipt.detail();
    view["version"] = json!(1);
    view["campaignId"] = json!(input.campaign_id);
    view["operationId"] = json!(input.operation_id);
    view["historical"] = json!(
        observed_revision != current_revision || evidence.prior_response_rejection().is_some()
    );
    Ok(view)
}

fn posting_evidence(
    tx: &Transaction<'_>,
    input: &SavedPosting,
    goal: Option<Uuid>,
) -> Result<(i64, i64, Evidence)> {
    let row: Option<(i64, i64, String)> = tx
        .query_row(
            "SELECT attempts.revision,campaigns.revision,attempts.evidence
         FROM attempts JOIN campaigns ON campaigns.id=attempts.campaign
         WHERE attempts.id=?1 AND attempts.campaign=?2 AND attempts.status='completed'
           AND (?3 IS NULL OR json_extract(campaigns.plan,'$.goalId')=?3)",
            params![
                input.operation_id.to_string(),
                input.campaign_id.to_string(),
                goal.map(|id| id.to_string())
            ],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(database_error)?;
    let (observed_revision, current_revision, raw) = row.ok_or(Error::ReviewUnavailable)?;
    Ok((observed_revision, current_revision, stored(&raw)?))
}

pub(super) fn historical_attempt(
    tx: &Transaction<'_>,
    campaign: Uuid,
    operation: Uuid,
    revision: i64,
) -> Result<Option<Evidence>> {
    let raw: Option<Option<String>> = tx
        .query_row(
            "SELECT CASE WHEN length(CAST(evidence AS BLOB))<=4194304 THEN evidence END
         FROM attempts WHERE id=?1 AND campaign=?2 AND revision=?3 AND status='completed'",
            params![operation.to_string(), campaign.to_string(), revision],
            |row| row.get(0),
        )
        .optional()
        .map_err(database_error)?;
    raw.flatten().map(|value| stored(&value)).transpose()
}

/// Positive native Greenhouse evidence for historical quote readback, without a current
/// publication, plan, or eligibility check. Other producers need their own exact proof.
pub(super) fn historical_greenhouse_observation(
    tx: &Transaction<'_>,
    binding: &AssessmentBinding,
) -> Result<Option<OfficialObservation>> {
    let Some(evidence) = historical_attempt(
        tx,
        binding.campaign_id,
        binding.operation_id,
        binding.revision,
    )?
    else {
        return Ok(None);
    };
    let mut matching = evidence
        .postings
        .iter()
        .filter(|row| row.id == binding.verification_id);
    let Some(receipt) = matching.next() else {
        return Ok(None);
    };
    if matching.next().is_some() {
        return Err(Error::StoreUnavailable);
    }
    if receipt.state != State::Verified
        || receipt.official_api.is_some()
        || receipt.generic_posting.is_some()
        || evidence.prior_response_rejection().is_some()
        || !evidence
            .leads
            .iter()
            .any(|lead| lead.source_url == receipt.source_url)
    {
        return Ok(None);
    }
    let raw = serde_json::to_value(&evidence).map_err(|_| Error::StoreUnavailable)?;
    let Some(producer) = selected_producer(tx, &raw, binding)? else {
        return Ok(None);
    };
    let (Some(posting), Some(observation)) = (&receipt.posting, &receipt.observation) else {
        return Ok(None);
    };
    if !producer.matches_receipt(
        binding.campaign_id,
        binding.operation_id,
        receipt,
        ProducerRoute::Greenhouse,
    )? || !greenhouse_target_matches(posting, &receipt.source_url)
        || !observation.validate()
        || !posting.agrees_with(observation, receipt, "greenhouse")
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(Some(observation.clone()))
}

pub(super) fn retained_for_companion(
    tx: &Transaction<'_>,
    input: &SavedPosting,
    goal: Uuid,
) -> Result<(i64, String)> {
    let (observed_revision, current_revision, evidence) = posting_evidence(tx, input, Some(goal))?;
    if observed_revision != current_revision {
        return Err(Error::StaleRevision);
    }
    Ok((
        current_revision,
        companion_source(&evidence, input.verification_id)?,
    ))
}

pub(super) fn companion_source(evidence: &Evidence, id: Uuid) -> Result<String> {
    let receipt = evidence
        .postings
        .iter()
        .find(|receipt| receipt.id == id)
        .ok_or(Error::ReviewUnavailable)?;
    if receipt.state != State::RequiresCompanion
        || evidence.prior_response_rejection().is_some()
        || !evidence
            .leads
            .iter()
            .any(|lead| lead.source_url == receipt.source_url)
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(receipt.source_url.clone())
}

/// Other verified reads of one posting which are newer than the given one, or
/// disagree with it at the same moment. What is saved where a posting belongs and
/// is not one is passed over, so that it fails no other vacancy.
const COMPETING: &str = "FROM attempts, json_each(CASE WHEN json_valid(attempts.evidence)
        THEN attempts.evidence ELSE '{}' END, '$.postings') AS receipts
      WHERE attempts.status='completed'
        AND CASE WHEN receipts.type='object' THEN
          json_extract(receipts.value, '$.state')='verified'
          AND json_extract(receipts.value, '$.id')<>?1
          AND COALESCE(json_extract(receipts.value, '$.officialApi.authority'), 'greenhouse')=?6
          AND json_extract(receipts.value, '$.posting.tenant')=?2
          AND json_extract(receipts.value, '$.posting.postingId')=?3
          AND (json_extract(receipts.value, '$.posting.observedAt')>?4
            OR (json_extract(receipts.value, '$.posting.observedAt')=?4
              AND json_extract(receipts.value, '$.posting.responseSha256')<>?5))
        END";

/// The plan whose newer read of the same posting replaced a saved one.
pub(super) fn replaced_by(tx: &Connection, receipt: &Receipt) -> Result<Option<Uuid>> {
    use rusqlite::OptionalExtension;
    let Some(posting) = receipt.posting.as_ref() else {
        return Ok(None);
    };
    let authority = receipt
        .official_api
        .as_ref()
        .map_or("greenhouse", |api| api.authority.as_str());
    tx.query_row(
        &format!(
            "SELECT attempts.campaign {COMPETING}
             ORDER BY json_extract(receipts.value, '$.posting.observedAt') DESC LIMIT 1"
        ),
        params![
            receipt.id.to_string(),
            posting.tenant,
            posting.posting_id,
            posting.observed_at,
            posting.response_sha256,
            authority,
        ],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .map_err(database_error)?
    .map(|campaign| Uuid::parse_str(&campaign).map_err(|_| Error::StoreUnavailable))
    .transpose()
}

pub(super) fn load_for_matching(
    tx: &Transaction<'_>,
    binding: &AssessmentBinding,
) -> Result<Option<OfficialObservation>> {
    load_matching_observation(tx, binding, ObservationUse::Matching, || {
        super::retained_browser::matching_observation(tx, binding)
    })
}

pub(super) fn load_for_draft(
    tx: &Transaction<'_>,
    binding: &AssessmentBinding,
) -> Result<Option<OfficialObservation>> {
    load_matching_observation(tx, binding, ObservationUse::Draft, || {
        super::retained_browser::matching_observation(tx, binding)
    })
}

/// A saved official source can still identify an application after its next preparation action expires.
pub(super) fn official_for_prior_application(
    db: &Connection,
    binding: &AssessmentBinding,
) -> Result<OfficialObservation> {
    load_matching_observation(db, binding, ObservationUse::PriorApplication, || Ok(None))?
        .filter(OfficialObservation::has_adoptable_identity)
        .ok_or(Error::ReviewUnavailable)
}

fn prior_application_evidence(tx: &Connection, binding: &AssessmentBinding) -> Result<String> {
    // The private read-only snapshot permits ordinary field reads. Decode the held
    // plan's goal in Rust, without enabling SQLite JSON functions in that snapshot.
    const MAX_ATTEMPT_BYTES: i64 = 8 * 1024 * 1024;
    const MAX_PLAN_BYTES: i64 = 16 * 1024;
    let original: Option<(String, String)> = tx.query_row(
        "SELECT attempts.evidence, campaigns.plan FROM attempts JOIN campaigns ON campaigns.id=attempts.campaign
         WHERE attempts.id=?1 AND attempts.campaign=?2 AND attempts.revision=?3 AND attempts.status='completed'
           AND length(CAST(attempts.evidence AS BLOB)) <= ?4 AND length(CAST(campaigns.plan AS BLOB)) <= ?5",
        params![binding.operation_id.to_string(), binding.campaign_id.to_string(), binding.revision, MAX_ATTEMPT_BYTES, MAX_PLAN_BYTES],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional().map_err(database_error)?;
    let (raw, plan) = original.ok_or(Error::ReviewUnavailable)?;
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct CampaignGoal {
        goal_id: Uuid,
    }
    if stored::<CampaignGoal>(&plan)?.goal_id != binding.goal_id {
        return Err(Error::ReviewUnavailable);
    }
    Ok(raw)
}

#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(super) fn employer_opening_for_prior_application(
    db: &Connection,
    binding: &AssessmentBinding,
    version: &crate::vacancy_assessment::matching::ObservationVersion,
) -> Result<(
    String,
    String,
    crate::vacancy_assessment::official_observation::ApplicationEmail,
)> {
    let full: Value = stored(&prior_application_evidence(db, binding)?)?;
    let id = binding.verification_id.to_string();
    let mut slots = full["postings"]
        .as_array()
        .ok_or(Error::StoreUnavailable)?
        .iter()
        .enumerate()
        .filter(|(_, row)| row["id"] == id);
    let (position, _) = slots.next().ok_or(Error::ReviewUnavailable)?;
    if slots.next().is_some() {
        return Err(Error::StoreUnavailable);
    }
    let producer = selected_producer(db, &full, binding)?.ok_or(Error::ReviewUnavailable)?;
    let evidence = publication_evidence(full, &id)?;
    let receipt = evidence
        .postings
        .iter()
        .find(|receipt| receipt.id == binding.verification_id && receipt.state == State::Verified)
        .ok_or(Error::ReviewUnavailable)?;
    let observation = receipt
        .observation
        .as_ref()
        .ok_or(Error::ReviewUnavailable)?;
    if version != &crate::vacancy_assessment::matching::ObservationVersion::from(observation) {
        return Err(Error::ReviewUnavailable);
    }
    let checked = employer_opening::checked(
        employer_opening::ProducerSlot {
            campaign: binding.campaign_id,
            operation: binding.operation_id,
            revision: binding.revision,
            position,
        },
        &producer,
        receipt,
    )
    .ok_or(Error::ReviewUnavailable)?;
    let digest = observation
        .application_email_digest()
        .ok_or(Error::ReviewUnavailable)?;
    let email = observation
        .application_email
        .clone()
        .ok_or(Error::ReviewUnavailable)?;
    Ok((checked.company_url().to_owned(), digest, email))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ObservationUse {
    Matching,
    Draft,
    PriorApplication,
}

fn load_matching_observation(
    tx: &Connection,
    binding: &AssessmentBinding,
    purpose: ObservationUse,
    retained_browser: impl FnOnce() -> Result<Option<OfficialObservation>>,
) -> Result<Option<OfficialObservation>> {
    let raw = if purpose == ObservationUse::PriorApplication {
        prior_application_evidence(tx, binding)?
    } else {
        tx.query_row(
            "SELECT attempts.evidence FROM attempts JOIN campaigns ON campaigns.id=attempts.campaign
             WHERE attempts.id=?1 AND attempts.campaign=?2 AND attempts.revision=?3 AND attempts.status='completed'
               AND json_extract(campaigns.plan,'$.goalId')=?4",
            params![binding.operation_id.to_string(), binding.campaign_id.to_string(), binding.revision, binding.goal_id.to_string()],
            |row| row.get::<_, String>(0),
        ).optional().map_err(database_error)?.ok_or(Error::ReviewUnavailable)?
    };
    let (evidence, selected_producer, strict_evidence) = if purpose == ObservationUse::Matching {
        (stored::<Evidence>(&raw)?, None, None)
    } else {
        let evidence = stored(&raw)?;
        let producer = selected_producer(tx, &evidence, binding)?;
        (
            publication_evidence(evidence.clone(), &binding.verification_id.to_string())?,
            producer,
            Some(evidence),
        )
    };
    let mut receipts = evidence
        .postings
        .iter()
        .filter(|receipt| receipt.id == binding.verification_id);
    let receipt = receipts.next();
    if receipts.next().is_some() {
        return Err(Error::StoreUnavailable);
    }
    let Some(receipt) = receipt.filter(|receipt| receipt.state == State::Verified) else {
        return retained_browser();
    };
    if evidence.prior_response_rejection().is_some()
        || !evidence
            .leads
            .iter()
            .any(|lead| lead.source_url == receipt.source_url)
    {
        return Err(Error::ReviewUnavailable);
    }
    if let Some(summary) = &receipt.generic_posting {
        let observation = receipt
            .observation
            .as_ref()
            .ok_or(Error::StoreUnavailable)?;
        if receipt.posting.is_some()
            || receipt.official_api.is_some()
            || !summary.matches_observation(&receipt.source_url, receipt.id, observation)
        {
            return Err(Error::StoreUnavailable);
        }
        if let Some(full) = strict_evidence {
            let original_route = if let Some(producer) = &selected_producer {
                producer.matches_receipt(
                    binding.campaign_id,
                    binding.operation_id,
                    receipt,
                    ProducerRoute::JobPosting,
                )?
            } else {
                let id = receipt.id.to_string();
                let original = full["postings"]
                    .as_array()
                    .and_then(|rows| rows.iter().find(|row| row["id"] == id))
                    .ok_or(Error::StoreUnavailable)?;
                legacy_producer(&full, original, None, binding.revision)?
                    == Some(ProducerRoute::JobPosting)
            };
            if !original_route {
                return Err(Error::StoreUnavailable);
            }
        }
        return Ok(Some(observation.clone()));
    }
    let authority = if let Some(api) = &receipt.official_api {
        official_api::validate_saved(
            receipt,
            &evidence,
            binding.campaign_id,
            binding.operation_id,
            binding.revision,
            Some(binding.goal_id),
        )?;
        api.authority.as_str()
    } else {
        "greenhouse"
    };
    let posting = receipt.posting.as_ref().ok_or(Error::StoreUnavailable)?;
    let Some(observation) = receipt.observation.as_ref() else {
        return Ok(None);
    };
    if !posting.agrees_with(observation, receipt, authority) {
        return Err(Error::StoreUnavailable);
    }
    let args = params![
        binding.verification_id.to_string(),
        posting.tenant,
        posting.posting_id,
        posting.observed_at,
        posting.response_sha256,
        authority,
    ];
    if purpose == ObservationUse::Matching {
        let superseded: bool = tx
            .query_row(
                &format!("SELECT EXISTS(SELECT 1 {COMPETING})"),
                args,
                |row| row.get(0),
            )
            .map_err(database_error)?;
        return if superseded {
            Err(Error::ReviewUnavailable)
        } else {
            Ok(Some(observation.clone()))
        };
    }
    if authority == "greenhouse" && !greenhouse_target_matches(posting, &receipt.source_url) {
        return Err(Error::StoreUnavailable);
    }
    let route = if receipt.official_api.is_some() {
        ProducerRoute::OfficialApi
    } else {
        ProducerRoute::Greenhouse
    };
    if route == ProducerRoute::Greenhouse
        && !greenhouse_approval_matches(&receipt.source_url, &receipt.approval)?
        || matches!(&selected_producer, Some(producer)
            if !producer.matches_receipt(binding.campaign_id, binding.operation_id, receipt, route)?)
    {
        return Err(Error::StoreUnavailable);
    }
    if purpose == ObservationUse::PriorApplication {
        // Historical identity uses this specific admitted official publication, irrespective
        // of a later refresh. Legacy attempts retain their original route in their evidence.
        if selected_producer.is_none() {
            let full = strict_evidence.as_ref().ok_or(Error::StoreUnavailable)?;
            let id = receipt.id.to_string();
            let original = full["postings"]
                .as_array()
                .and_then(|rows| rows.iter().find(|row| row["id"] == id))
                .ok_or(Error::StoreUnavailable)?;
            let attempt = super::retained_browser::Reference {
                goal_id: binding.goal_id,
                campaign_id: binding.campaign_id,
                operation_id: binding.operation_id,
                verification_id: Uuid::nil(),
            };
            if legacy_producer(full, original, Some(attempt), binding.revision)? != Some(route) {
                return Err(Error::StoreUnavailable);
            }
        }
        return Ok(Some(observation.clone()));
    }
    // Resolve the retained producer before examining status or publication
    // output. A damaged receipt may no longer advertise that it completed.
    let mut statement = tx
        .prepare(
            "WITH posting_slots(attempt, position) AS (
                SELECT attempts.id, CAST(receipts.key AS TEXT)
                FROM attempts CROSS JOIN json_each(CASE WHEN json_valid(attempts.evidence)
                    THEN attempts.evidence ELSE '{}' END,'$.postings') AS receipts
                WHERE receipts.type='object'
                UNION
                SELECT substr(requests.id,length(?3)+2,36), substr(requests.id,length(?3)+39)
                FROM requests WHERE requests.id GLOB (?3 || ':*:*')
                    AND substr(requests.id,length(?3)+38,1)=':'
             )
             SELECT attempts.campaign, attempts.id, attempts.revision, attempts.status,
                CASE WHEN json_valid(attempts.evidence) THEN attempts.evidence ELSE '{}' END,
                CASE WHEN receipts.type='object' THEN receipts.value ELSE 'null' END,
                CASE WHEN json_valid(campaigns.plan)
                    THEN json_extract(campaigns.plan,'$.goalId') END,
                producer.digest, producer.receipt
         FROM posting_slots slots JOIN attempts ON attempts.id=slots.attempt
         JOIN campaigns ON campaigns.id=attempts.campaign
         LEFT JOIN json_each(CASE WHEN json_valid(attempts.evidence)
             THEN attempts.evidence ELSE '{}' END,'$.postings') AS receipts ON CAST(receipts.key AS TEXT)=slots.position
         LEFT JOIN requests producer ON producer.id=?3 || ':' || attempts.id || ':' || slots.position
         WHERE attempts.id IS NOT ?1
            OR json_extract(CASE WHEN receipts.type='object' THEN receipts.value ELSE 'null' END,'$.id') IS NOT ?2",
        )
        .map_err(database_error)?;
    let mut candidates = statement
        .query(params![
            binding.operation_id.to_string(),
            binding.verification_id.to_string(),
            PRODUCER_KEY,
        ])
        .map_err(database_error)?;
    let mut superseded = false;
    while let Some(row) = candidates.next().map_err(database_error)? {
        let campaign: String = row.get(0).map_err(database_error)?;
        let operation: String = row.get(1).map_err(database_error)?;
        let revision = row.get(2).map_err(database_error)?;
        let raw: String = row.get(4).map_err(database_error)?;
        let evidence: Value = stored(&raw)?;
        let candidate: String = row.get(5).map_err(database_error)?;
        let candidate: Value = stored(&candidate)?;
        let approval = candidate["approval"].as_str();
        let embedded = &candidate["observation"];
        let mirrored = (candidate["officialApi"]["authority"]
            .as_str()
            .unwrap_or("greenhouse")
            == authority
            && candidate["posting"]["tenant"] == posting.tenant
            && candidate["posting"]["postingId"] == posting.posting_id)
            || (embedded["identity"]["authority"] == authority
                && embedded["identity"]["tenant"] == posting.tenant
                && embedded["identity"]["postingId"] == posting.posting_id);

        let source_signal = [&candidate["sourceUrl"], &embedded["sourceUrl"]]
            .into_iter()
            .filter_map(Value::as_str)
            .any(|source| source_names_publication(source, authority, posting));
        let goal: Option<String> = row.get(6).map_err(database_error)?;
        let attempt_reference = || {
            Some(super::retained_browser::Reference {
                campaign_id: Uuid::parse_str(&campaign).ok()?,
                operation_id: Uuid::parse_str(&operation).ok()?,
                goal_id: Uuid::parse_str(goal.as_deref()?).ok()?,
                verification_id: Uuid::nil(),
            })
        };
        let producer_digest: Option<String> = row.get(7).map_err(database_error)?;
        let producer_receipt: Option<String> = row.get(8).map_err(database_error)?;
        let original: Value = producer_receipt
            .as_deref()
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_default();
        let producer = producer_receipt
            .as_deref()
            .and_then(|raw| stored_producer(raw, producer_digest.as_deref()));
        let original_source = original["sourceUrl"].as_str();
        let original_signal = original_source
            .is_some_and(|source| source_names_publication(source, authority, posting));
        let unique_id = candidate["id"].as_str().is_some_and(|id| {
            evidence["postings"].as_array().is_some_and(|receipts| {
                receipts
                    .iter()
                    .filter(|receipt| receipt["id"] == id)
                    .take(2)
                    .count()
                    == 1
            })
        });
        let mut original_producer = None;
        if unique_id
            && let Some(producer) = &producer
            && let (Ok(campaign), Ok(operation), Some(id)) = (
                Uuid::parse_str(&campaign),
                Uuid::parse_str(&operation),
                candidate["id"]
                    .as_str()
                    .and_then(|id| Uuid::parse_str(id).ok()),
            )
            && producer.belongs_to(campaign, operation, id)?
        {
            original_producer = Some((producer.source_url.as_str(), producer.route));
        }
        let publisher = if producer_receipt.is_none() && unique_id {
            candidate["sourceUrl"].as_str().zip(legacy_producer(
                &evidence,
                &candidate,
                attempt_reference(),
                revision,
            )?)
        } else {
            original_producer
        };
        let Some((producer_source, route)) = publisher else {
            if mirrored || source_signal || original_signal {
                return Err(Error::StoreUnavailable);
            }
            continue;
        };
        if route == ProducerRoute::JobPosting {
            continue;
        }
        if !source_names_publication(producer_source, authority, posting) {
            if original_producer.is_some() || !mirrored && !source_signal {
                continue;
            }
            // Legacy receipts lack an admission stamp. A conflicting embedded mirror
            // can be discarded only when independent direct posting fields corroborate
            // the foreign route from this candidate's own source and approval.
            if route == ProducerRoute::Greenhouse
                && serde_json::from_value::<Posting>(candidate["posting"].clone())
                    .is_ok_and(|stored| greenhouse_target_matches(&stored, producer_source))
            {
                continue;
            }
            return Err(Error::StoreUnavailable);
        }
        let attempt_state: String = row.get(3).map_err(database_error)?;
        if attempt_state != "completed" {
            return Err(Error::StoreUnavailable);
        }
        let id = Uuid::parse_str(candidate["id"].as_str().ok_or(Error::StoreUnavailable)?)
            .map_err(|_| Error::StoreUnavailable)?;
        let evidence = publication_evidence(
            evidence,
            candidate["id"].as_str().ok_or(Error::StoreUnavailable)?,
        )?;
        let mut rows = evidence.postings.iter().filter(|row| row.id == id);
        let competing = rows.next().ok_or(Error::StoreUnavailable)?;
        if id == binding.verification_id
            || rows.next().is_some()
            || evidence.prior_response_rejection().is_some()
            || !evidence
                .leads
                .iter()
                .any(|lead| lead.source_url == competing.source_url)
        {
            return Err(Error::StoreUnavailable);
        }
        if competing.source_url != producer_source
            || competing.generic_posting.is_some()
            || competing.official_api.is_some() != (route == ProducerRoute::OfficialApi)
            || producer
                .as_ref()
                .is_some_and(|producer| approval != Some(producer.approval.as_str()))
        {
            return Err(Error::StoreUnavailable);
        }
        if competing.official_api.is_some() {
            official_api::validate_saved(
                competing,
                &evidence,
                Uuid::parse_str(&campaign).map_err(|_| Error::StoreUnavailable)?,
                Uuid::parse_str(&operation).map_err(|_| Error::StoreUnavailable)?,
                revision,
                None,
            )
            .map_err(|_| Error::StoreUnavailable)?;
        }
        if competing.state != State::Verified {
            if competing.posting.is_none()
                && competing.observation.is_none()
                && competing.generic_channels.is_none()
            {
                continue;
            }
            return Err(Error::StoreUnavailable);
        }
        let changed_posting = competing.posting.as_ref().ok_or(Error::StoreUnavailable)?;
        let changed = competing
            .observation
            .as_ref()
            .ok_or(Error::StoreUnavailable)?;
        if !changed_posting.agrees_with(changed, competing, authority)
            || (authority == "greenhouse"
                && !greenhouse_target_matches(changed_posting, &competing.source_url))
            || changed.identity != observation.identity
            || changed.conflicts_for_same_response(observation)
        {
            return Err(Error::StoreUnavailable);
        }
        if changed.observed_at > observation.observed_at
            || (changed.observed_at == observation.observed_at
                && changed.response_sha256 != observation.response_sha256)
        {
            superseded = true;
        }
    }
    if superseded {
        return Err(Error::StaleRevision);
    }
    Ok(Some(observation.clone()))
}

fn approved(input: &Input) -> Result<Option<RouteRequest>> {
    ids(input.version, &[input.campaign_id, input.operation_id])?;
    if input.source_url.len() > 2048 || input.source_url.chars().any(char::is_control) {
        return Err(Error::InvalidRequest);
    }
    let source = reqwest::Url::parse(&input.source_url).map_err(|_| Error::InvalidRequest)?;
    let host = source.host_str().ok_or(Error::InvalidRequest)?;
    if matches!(input.source_reader, Some(Reader::JobPosting)) {
        return super::job_posting::request(&input.source_url, &input.allowed_hosts)
            .map(RouteRequest::JobPosting)
            .map(Some);
    }
    if !matches!(host, "boards.greenhouse.io" | "job-boards.greenhouse.io") {
        return Ok(None);
    }
    if source.scheme() != "https"
        || !source.username().is_empty()
        || source.password().is_some()
        || source.port().is_some()
        || input.allowed_hosts.len() != 2
        || !input.allowed_hosts.iter().any(|name| name == host)
        || !input.allowed_hosts.iter().any(|name| name == API_HOST)
    {
        return Err(Error::InvalidRequest);
    }
    Ok(Some(RouteRequest::Greenhouse(VerifyRequest {
        source_url: input.source_url.clone(),
        allowed_hosts: vec![host.to_owned(), API_HOST.to_owned()],
    })))
}

fn evidence(tx: &Transaction<'_>, input: &Input) -> Result<(i64, Evidence)> {
    let saved: Option<(i64, String)> = tx
        .query_row(
            "SELECT revision,evidence FROM attempts WHERE campaign=?1 AND id=?2 AND status='completed'",
            params![
                input.campaign_id.to_string(),
                input.operation_id.to_string()
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    let (revision, saved) = saved.ok_or(Error::ReviewUnavailable)?;
    let saved = stored::<Evidence>(&saved)?;
    if saved.prior_response_rejection().is_some()
        || !saved
            .leads
            .iter()
            .any(|item| item.source_url == input.source_url)
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok((revision, saved))
}

fn update(
    tx: Transaction<'_>,
    campaign_id: Uuid,
    operation_id: Uuid,
    saved: &Evidence,
) -> Result<()> {
    if tx
        .execute(
            "UPDATE attempts SET evidence=?2 WHERE id=?1 AND campaign=?3 AND status='completed'",
            params![
                operation_id.to_string(),
                wire(saved)?,
                campaign_id.to_string()
            ],
        )
        .map_err(database_error)?
        != 1
    {
        return Err(Error::StoreUnavailable);
    }
    tx.commit().map_err(database_error)
}

fn view(input: &Input, receipt: &Receipt) -> Value {
    let mut reply = receipt.view();
    reply["version"] = json!(1);
    reply["campaignId"] = json!(input.campaign_id);
    reply["operationId"] = json!(input.operation_id);
    reply
}

fn posting(
    verification_id: Uuid,
    source_url: &str,
    observation: PostingObservation,
    at: i64,
) -> Option<(Posting, Option<OfficialObservation>)> {
    if observation.source_url != source_url
        || observation.response_sha256.len() != 64
        || !observation
            .response_sha256
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return None;
    }
    let extracted = OfficialObservation::from_greenhouse(verification_id, at, &observation);
    let summary = Posting {
        api_url: observation.api_url,
        tenant: observation.tenant,
        posting_id: observation.posting_id,
        title: observation.title,
        company_name: observation.company_name,
        location: observation.location,
        response_sha256: observation.response_sha256,
        content_sha256: extracted.content_sha256.clone(),
        observed_at: at,
    };
    Some((summary, extracted.validate().then_some(extracted)))
}

pub(super) async fn execute<F>(
    root: &Path,
    input: Input,
    clock: impl Fn() -> i64,
    verify: impl FnOnce(RouteRequest) -> F,
) -> Result<Value>
where
    F: Future<Output = RouteOutcome>,
{
    execute_guarded(root, input, clock, verify, None).await
}

pub(super) async fn execute_guarded<F>(
    root: &Path,
    input: Input,
    clock: impl Fn() -> i64,
    verify: impl FnOnce(RouteRequest) -> F,
    permit: Option<&super::advance::Permit>,
) -> Result<Value>
where
    F: Future<Output = RouteOutcome>,
{
    let request = approved(&input)?;
    let original = if cfg!(any(test, feature = "verified-employer-openings"))
        && matches!(&request, Some(RouteRequest::Greenhouse(_)))
    {
        StoreFile::bind(root, FILE, true).ok()
    } else {
        None
    };
    let Some(mut db) = open(root, false)? else {
        return Err(Error::ReviewUnavailable);
    };
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(permit) = permit {
        permit.check(&tx, clock())?;
    }
    let (admitted_revision, mut saved) = evidence(&tx, &input)?;
    let Some(request) = request else {
        return Ok(
            json!({"version":1,"status":"unsupported","campaignId":input.campaign_id,
            "operationId":input.operation_id,"sourceUrl":input.source_url}),
        );
    };
    let (approval, route) = match &request {
        RouteRequest::OfficialApi(_) => return Err(Error::InvalidRequest),
        RouteRequest::Greenhouse(request) => (
            digest(&(&request.source_url, &request.allowed_hosts))?,
            ProducerRoute::Greenhouse,
        ),
        RouteRequest::JobPosting(request) => (
            digest(&("job_posting", &request.source_url, &request.approved_host))?,
            ProducerRoute::JobPosting,
        ),
    };
    if let Some(prior) = saved
        .postings
        .iter()
        .find(|row| row.official_api.is_none() && row.source_url == input.source_url)
    {
        if prior.approval != approval {
            return Err(Error::RequestConflict);
        }
        return Ok(view(&input, prior));
    }
    let id = Uuid::new_v4();
    let slot = employer_opening::ProducerSlot {
        campaign: input.campaign_id,
        operation: input.operation_id,
        revision: admitted_revision,
        position: saved.postings.len(),
    };
    let producer = PublicationProducer::new(
        input.campaign_id,
        input.operation_id,
        id,
        &input.source_url,
        &approval,
        route,
    )?;
    producer.record(&tx, slot.operation, slot.position)?;
    saved.postings.push(Receipt {
        id,
        approval,
        source_url: input.source_url.clone(),
        state: State::Pending,
        posting: None,
        observation: None,
        generic_posting: None,
        generic_channels: None,
        official_api: None,
        later_check: None,
    });
    update(tx, input.campaign_id, input.operation_id, &saved)?;

    let outcome = verify(request).await;
    let company_url = match (&outcome, route) {
        (
            RouteOutcome::GreenhouseWithPage(VerifyOutcome::Verified(posting), Some(page)),
            ProducerRoute::Greenhouse,
        ) => page.company_url_for(posting).map(str::to_owned),
        _ => None,
    };
    let (state, posting, observation, generic_posting, generic_channels) = match outcome
        .without_reported_page()
    {
        RouteOutcome::OfficialApi(_) | RouteOutcome::GreenhouseWithPage(_, _) => {
            return Err(Error::StoreUnavailable);
        }
        RouteOutcome::Greenhouse(VerifyOutcome::Verified(value)) => {
            match posting(id, &input.source_url, *value, clock()) {
                Some((posting, observation)) => {
                    (State::Verified, Some(posting), observation, None, None)
                }
                None => (State::InvalidResponse, None, None, None, None),
            }
        }
        RouteOutcome::Greenhouse(VerifyOutcome::Unsupported) => {
            (State::Unsupported, None, None, None, None)
        }
        RouteOutcome::Greenhouse(VerifyOutcome::Refused) => {
            (State::Refused, None, None, None, None)
        }
        RouteOutcome::Greenhouse(VerifyOutcome::Unavailable) => {
            (State::Unavailable, None, None, None, None)
        }
        RouteOutcome::Greenhouse(VerifyOutcome::InvalidResponse) => {
            (State::InvalidResponse, None, None, None, None)
        }
        RouteOutcome::JobPosting(ReadOutcome::Observed(value)) => {
            match super::job_posting::project(id, &input.source_url, *value, clock()) {
                Some((summary, observation, channels)) => (
                    State::Verified,
                    None,
                    Some(observation),
                    Some(summary),
                    Some(channels),
                ),
                None => (State::InvalidResponse, None, None, None, None),
            }
        }
        RouteOutcome::JobPosting(ReadOutcome::NeedsReview) => {
            (State::NeedsReview, None, None, None, None)
        }
        RouteOutcome::JobPosting(ReadOutcome::RequiresCompanion) => {
            (State::RequiresCompanion, None, None, None, None)
        }
        RouteOutcome::JobPosting(ReadOutcome::Refused) => (State::Refused, None, None, None, None),
        RouteOutcome::JobPosting(ReadOutcome::Unavailable) => {
            (State::Unavailable, None, None, None, None)
        }
    };
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let (settled_revision, mut saved) = evidence(&tx, &input)?;
    let position = saved
        .postings
        .iter()
        .position(|row| row.id == id && row.state == State::Pending)
        .ok_or(Error::StoreUnavailable)?;
    let unique = company_url.is_some()
        && saved
            .postings
            .iter()
            .filter(|row| row.id == id)
            .take(2)
            .count()
            == 1;
    let row = &mut saved.postings[position];
    let exact_pending = row.posting.is_none()
        && row.observation.is_none()
        && row.generic_posting.is_none()
        && row.generic_channels.is_none()
        && row.official_api.is_none();
    row.state = state;
    row.posting = posting;
    row.observation = observation;
    row.generic_posting = generic_posting;
    row.generic_channels = generic_channels;
    if let Some(company_url) = company_url
        && row.complete_greenhouse_observation().is_some()
    {
        if !unique
            || !exact_pending
            || slot.position != position
            || slot.revision != settled_revision
        {
            return Err(Error::StoreUnavailable);
        }
        let original = original.as_ref().ok_or(Error::StoreUnavailable)?;
        original.recheck().map_err(|_| Error::StoreUnavailable)?;
        revision(&tx, slot.campaign, slot.revision)?;
        if let Some(permit) = permit {
            permit.check(&tx, clock())?;
        }
        employer_opening::settle(&tx, slot, producer, row, &company_url)?;
        original.recheck().map_err(|_| Error::StoreUnavailable)?;
    }
    let reply = view(&input, row);
    update(tx, input.campaign_id, input.operation_id, &saved)?;
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, future::ready};

    fn generic_source_case(
        host: &str,
        source: &str,
        title: &str,
        org: &str,
        description: &str,
        normalized: &str,
    ) {
        use provider_connections::{
            job_posting,
            source_text::{NormalizationVersion, OffsetUnit, SourceField, SourceText},
        };
        tauri::async_runtime::block_on(async {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let campaign = Uuid::new_v4();
            let operation = Uuid::new_v4();
            let goal = Uuid::new_v4();
            GoalStore::new(root)
                .create_goal(crate::goals::CreateGoalInput {
                    id: goal.to_string(),
                    title: "Synthetic source review".into(),
                    aim: None,
                })
                .unwrap();
            let (heading, requirement) = normalized.split_once('\n').unwrap();
            let plan = Plan {
                goal_id: goal,
                connection_id: Uuid::new_v4(),
                connection_generation: Uuid::new_v4(),
                query: "synthetic".into(),
                allowed_domains: Vec::new(),
                max_candidates: 1,
                interval_minutes: 15,
                max_runs: 1,
                expires_at: now() + 300,
                matching: Some(
                    stored(
                        &json!({
                            "criteria":[{
                                "key":"title","label":"Position title","mode":"required",
                                "rule":{"kind":"metadata","field":"title","accepted":title,
                                    "values":{"kind":"choice","terms":[title]}}
                            }],
                            "selectedFacts":[],"unknownEvidence":"ask","coverage":{
                                "headings":[heading],"obligationMarkers":["must"],
                                "contextSentences":[requirement],"noRequirementsSentences":[]
                            }
                        })
                        .to_string(),
                    )
                    .unwrap(),
                ),
                source_policy: None,
                search_budget: None,
            };
            let db = open(root, true).unwrap().unwrap();
            db.execute(
                "INSERT INTO campaigns VALUES(?1,1,?2,10,1)",
                params![campaign.to_string(), wire(&plan).unwrap()],
            )
            .unwrap();
            db.execute(
                "INSERT INTO attempts VALUES(?1,?2,1,10,10,'completed',?3)",
                params![
                    operation.to_string(),
                    campaign.to_string(),
                    wire(&Evidence {
                        leads: vec![Lead {
                            source_url: source.into(),
                            title: title.into()
                        }],
                        discovery_diagnostic: Some(ResponseDiagnostic {
                            provider_status: ProviderStatus::Completed,
                            envelope_state: Some(EnvelopeState::Consistent),
                            ..ResponseDiagnostic::default()
                        }),
                        ..Evidence::default()
                    })
                    .unwrap()
                ],
            )
            .unwrap();
            drop(db);
            let input = json!({"version":1,"campaignId":campaign,"operationId":operation,
                    "sourceUrl":source,"sourceReader":"job_posting","allowedHosts":[host]})
            .to_string();
            let reads = Cell::new(0);
            let run = super::super::execute_with_reader(
                root,
                Command::from_name("verify-lead").unwrap(),
                input.as_bytes(),
                |_| -> std::future::Ready<DiscoveryResult> { panic!("discovery must not run") },
                |request| {
                    let RouteRequest::JobPosting(request) = request else {
                        panic!("wrong reader")
                    };
                    assert_eq!(request.source_url, source);
                    assert_eq!(request.approved_host, host);
                    reads.set(reads.get() + 1);
                    let text = normalized.to_owned();
                    ready(RouteOutcome::JobPosting(ReadOutcome::Observed(Box::new(
                        job_posting::PostingObservation {
                            source_url: source.into(),
                            fetched_url: {
                                let mut url = reqwest::Url::parse(source).unwrap();
                                url.set_fragment(None);
                                url.to_string()
                            },
                            page_sha256: "d".repeat(64),
                            json_ld: json!({"directApply":true,"applicationContact":{"email":"contact@example.org"},
                                "potentialAction":{"@type":"ApplyAction","target":"https://apply.example.org/role"}}).to_string(),
                            posting_pointer: "".into(),
                            title: title.into(),
                            asserted_employer: Some(org.into()),
                            description: description.into(),
                            normalized_text: SourceText {
                                version: NormalizationVersion::HtmlTextV1,
                                field: SourceField::JobPostingDescription,
                                offset_unit: OffsetUnit::Utf8Bytes,
                                sha256: format!("{:x}", Sha256::digest(text.as_bytes())),
                                text,
                            },
                            contact_hints: Vec::new(),
                            channel_candidates: vec![
                                job_posting::ChannelCandidate {kind:job_posting::ChannelKind::DirectApply,
                                    value:source.into(),locator:"/directApply".into()},
                                job_posting::ChannelCandidate {kind:job_posting::ChannelKind::InformationalContact,
                                    value:"contact@example.org".into(),locator:"/applicationContact/email".into()},
                                job_posting::ChannelCandidate {kind:job_posting::ChannelKind::ApplyAction,
                                    value:"https://apply.example.org/role".into(),locator:"/potentialAction/target".into()},
                            ],
                        },
                    ))))
                },
            )
            .await
            .unwrap();
            assert_eq!(run["status"], "verified");
            assert_eq!(run["posting"]["identityScope"], "source_url_only");
            assert!(!run.to_string().contains(description));
            let again = super::super::execute_with_reader(
                root,
                Command::from_name("verify-lead").unwrap(),
                input.as_bytes(),
                |_| -> std::future::Ready<DiscoveryResult> { panic!("discovery must not run") },
                |_| -> std::future::Ready<RouteOutcome> { panic!("replayed source read") },
            )
            .await
            .unwrap();
            assert_eq!(again, run);
            assert_eq!(reads.get(), 1);
            let mut db = open(root, false).unwrap().unwrap();
            let raw: String = db
                .query_row(
                    "SELECT evidence FROM attempts WHERE id=?1",
                    [operation.to_string()],
                    |row| row.get(0),
                )
                .unwrap();
            let saved: Evidence = super::super::stored(&raw).unwrap();
            let observation = saved.postings[0].observation.as_ref().unwrap();
            assert!(observation.validate());
            assert!(!observation.has_adoptable_identity());
            assert_eq!(observation.identity.tenant, host);
            assert_eq!(observation.text, normalized);
            assert!(!raw.contains(description));
            let detail = saved.postings[0].detail();
            assert_eq!(detail["sourceUrl"], source);
            let mut fetched = reqwest::Url::parse(source).unwrap();
            fetched.set_fragment(None);
            assert_eq!(detail["posting"]["fetchedUrl"], fetched.as_str());
            assert_eq!(detail["description"]["text"], normalized);
            assert_eq!(detail["description"]["textSha256"], observation.text_sha256);
            assert_eq!(
                detail["channels"]["candidates"].as_array().unwrap().len(),
                3
            );
            assert_eq!(
                detail["channels"]["candidates"][0]["interpretation"],
                "listing_assertion_only"
            );
            assert_eq!(
                detail["channels"]["candidates"][1]["interpretation"],
                "contact_hint_only"
            );
            assert_eq!(
                detail["channels"]["candidates"][2]["interpretation"],
                "target_unverified"
            );
            assert_eq!(detail["channels"]["candidates"][2]["authorizesSend"], false);
            assert_eq!(
                detail["channels"]["candidates"][2]["jsonPointer"],
                "/potentialAction/target"
            );
            assert!(!detail.to_string().contains(description));
            let binding = AssessmentBinding {
                campaign_id: campaign,
                revision: 1,
                goal_id: goal,
                operation_id: operation,
                verification_id: saved.postings[0].id,
            };
            {
                let tx = db.transaction().unwrap();
                assert_eq!(
                    load_for_matching(&tx, &binding).unwrap().as_ref(),
                    Some(observation)
                );
                let foreign = AssessmentBinding {
                    goal_id: Uuid::new_v4(),
                    ..binding.clone()
                };
                assert!(matches!(
                    load_for_matching(&tx, &foreign),
                    Err(Error::ReviewUnavailable)
                ));
            }
            {
                let tx = db.transaction().unwrap();
                let mut changed: Value = stored(&raw).unwrap();
                changed["postings"][0]["genericPosting"]["fetchedUrl"] =
                    json!("https://other.example.org/posting");
                tx.execute(
                    "UPDATE attempts SET evidence=?2 WHERE id=?1",
                    params![operation.to_string(), changed.to_string()],
                )
                .unwrap();
                assert!(matches!(
                    load_for_matching(&tx, &binding),
                    Err(Error::StoreUnavailable)
                ));
            }
            drop(db);
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "campaign::verify::tests::cold_job_posting_advisory_child",
                ])
                .env("KAREERO_JOB_POSTING_COLD_ROOT", root)
                .env("KAREERO_JOB_POSTING_COLD_BINDING", wire(&binding).unwrap())
                .output()
                .unwrap();
            let output = String::from_utf8_lossy(&child.stdout);
            assert!(
                child.status.success() && output.contains("1 passed; 0 failed"),
                "{output}\n{}",
                String::from_utf8_lossy(&child.stderr)
            );
            assert_eq!(reads.get(), 1);
            let wrong = json!({"version":1,"campaignId":campaign,"operationId":operation,
                    "sourceUrl":source,"sourceReader":"job_posting","allowedHosts":["other.example.org"]}).to_string();
            assert_eq!(
                super::super::execute_with_reader(
                    root,
                    Command::from_name("verify-lead").unwrap(),
                    wrong.as_bytes(),
                    |_| -> std::future::Ready<DiscoveryResult> { panic!("discovery must not run") },
                    |_| -> std::future::Ready<RouteOutcome> { panic!("out of scope read") }
                )
                .await,
                Err(Error::InvalidRequest)
            );
            let unretained = json!({"version":1,"campaignId":campaign,"operationId":operation,
                    "sourceUrl":format!("https://{host}/not-retained"),"sourceReader":"job_posting","allowedHosts":[host]}).to_string();
            assert_eq!(
                super::super::execute_with_reader(
                    root,
                    Command::from_name("verify-lead").unwrap(),
                    unretained.as_bytes(),
                    |_| -> std::future::Ready<DiscoveryResult> { panic!("discovery must not run") },
                    |_| -> std::future::Ready<RouteOutcome> { panic!("unretained read") }
                )
                .await,
                Err(Error::ReviewUnavailable)
            );
        });
    }

    #[test]
    fn cold_job_posting_advisory_child() {
        let Some(root) = std::env::var_os("KAREERO_JOB_POSTING_COLD_ROOT") else {
            return;
        };
        let binding: AssessmentBinding =
            stored(&std::env::var("KAREERO_JOB_POSTING_COLD_BINDING").unwrap()).unwrap();
        let root = Path::new(&root);
        let assessment_id = Uuid::new_v4();
        let input = stored(
            &json!({
                "version":1,"requestId":assessment_id,"campaignId":binding.campaign_id,
                "expectedRevision":binding.revision,"operationId":binding.operation_id,
                "verificationId":binding.verification_id
            })
            .to_string(),
        )
        .unwrap();
        let assessment = super::super::matching::assess(root, input, now()).unwrap();
        let decision = &assessment["assessment"];
        assert_eq!(decision["status"], "needs_review");
        assert_eq!(decision["findings"][0]["reason"], "match");
        assert!(
            decision["holds"]
                .as_array()
                .unwrap()
                .contains(&json!("unverified_publication_identity"))
        );
        let get =
            json!({"version":1,"campaignId":binding.campaign_id,"assessmentId":assessment_id})
                .to_string();
        assert_eq!(
            super::super::matching::get(root, stored(&get).unwrap()).unwrap(),
            assessment
        );
        assert!(matches!(
            super::super::matching::handoff(root, stored(&get).unwrap()),
            Err(Error::ReviewUnavailable)
        ));
        assert!(matches!(
            super::super::matching::adopt(root, stored(&get).unwrap()),
            Err(Error::ReviewUnavailable)
        ));
    }

    #[test]
    fn normal_verify_command_accepts_a_bakery_source() {
        generic_source_case(
            "careers.example.org",
            "https://careers.example.org/jobs/bakery1",
            "Synthetic bakery",
            "Synthetic bakery org",
            "<h2>Requirements</h2><p>Part time.</p>",
            "Requirements\nPart time.",
        );
    }

    #[test]
    fn normal_verify_command_accepts_an_operations_source() {
        generic_source_case(
            "jobs.example.net",
            "https://jobs.example.net/vacancy/42",
            "Synthetic operations",
            "Synthetic operations org",
            "<h2>Conditions</h2><p>Different role.</p>",
            "Conditions\nDifferent role.",
        );
    }

    #[test]
    fn normal_verify_command_keeps_fragmented_citation_on_cold_readback() {
        generic_source_case(
            "jobs.example.net",
            "https://jobs.example.net/vacancy/42?ref=synthetic%2Bfixture#role-42",
            "Synthetic operations",
            "Synthetic operations org",
            "<h2>Conditions</h2><p>Different role.</p>",
            "Conditions\nDifferent role.",
        );
    }

    #[test]
    fn previously_stored_but_unqualified_leads_cannot_start_a_source_read() {
        tauri::async_runtime::block_on(async {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let source = "https://boards.greenhouse.io/example/jobs/42";
            let plan = Plan {
                goal_id: Uuid::new_v4(),
                connection_id: Uuid::new_v4(),
                connection_generation: Uuid::new_v4(),
                query: "fixture".into(),
                allowed_domains: Vec::new(),
                max_candidates: 1,
                interval_minutes: 15,
                max_runs: 1,
                expires_at: 20,
                matching: None,
                source_policy: None,
                search_budget: None,
            };

            for (diagnostic, reason) in [
                (
                    Some(ResponseDiagnostic {
                        provider_status: ProviderStatus::Completed,
                        incomplete_reason: IncompleteReason::MaxOutputTokens,
                        ..ResponseDiagnostic::default()
                    }),
                    "response_envelope",
                ),
                (
                    Some(ResponseDiagnostic {
                        provider_status: ProviderStatus::Completed,
                        provider_error_present: true,
                        ..ResponseDiagnostic::default()
                    }),
                    "response_envelope",
                ),
                (
                    Some(ResponseDiagnostic {
                        provider_status: ProviderStatus::Completed,
                        counts: provider_connections::discovery_diagnostics::Counts {
                            malformed_urls: 1,
                            ..Default::default()
                        },
                        ..ResponseDiagnostic::default()
                    }),
                    "citation",
                ),
                (
                    Some(ResponseDiagnostic {
                        provider_status: ProviderStatus::Completed,
                        ..ResponseDiagnostic::default()
                    }),
                    "envelope_unverified",
                ),
                (None, "envelope_unverified"),
            ] {
                let campaign = Uuid::new_v4();
                let operation = Uuid::new_v4();
                let verification = Uuid::new_v4();
                let response_digest = "d".repeat(64);
                let mut archived = json!(Evidence {
                    leads: vec![Lead {
                        source_url: source.into(),
                        title: "Fixture lead".into(),
                    }],
                    discovery_diagnostic: diagnostic,
                    postings: vec![Receipt {
                        id: verification,
                        approval: "c".repeat(64),
                        source_url: source.into(),
                        state: State::Verified,
                        posting: Some(Posting {
                            api_url: format!("https://{API_HOST}/v1/boards/example/jobs/42"),
                            tenant: "example".into(),
                            posting_id: "42".into(),
                            title: "Fixture posting".into(),
                            company_name: None,
                            location: None,
                            response_sha256: response_digest.clone(),
                            content_sha256: "e".repeat(64),
                            observed_at: 11,
                        }),
                        observation: None,
                        generic_posting: None,
                        generic_channels: None,
                        official_api: None,
                        later_check: None,
                    }],
                    ..Evidence::default()
                });
                if let Some(record) = archived["discoveryDiagnostic"].as_object_mut() {
                    record.remove("envelopeState");
                }
                let original = archived.to_string();
                {
                    let db = open(root, true).unwrap().unwrap();
                    db.execute(
                        "INSERT INTO campaigns VALUES(?1,1,?2,10,1)",
                        params![campaign.to_string(), wire(&plan).unwrap()],
                    )
                    .unwrap();
                    db.execute(
                        "INSERT INTO attempts VALUES(?1,?2,1,10,10,'completed',?3)",
                        params![operation.to_string(), campaign.to_string(), original],
                    )
                    .unwrap();
                }

                let stored = status(
                    root,
                    Status {
                        version: 1,
                        campaign_id: Some(campaign),
                        ..Status::default()
                    },
                    12,
                )
                .unwrap();
                let view = &stored["campaigns"][0]["attempts"][0];
                assert_eq!(view["status"], "completed");
                assert_eq!(view["leadRejection"], reason);
                assert_eq!(view["leads"], json!([]));
                assert_eq!(view["postings"], json!([]));
                let history = view["historicalPostings"].as_array().unwrap();
                assert_eq!(history.len(), 1);
                assert_eq!(history[0]["verificationId"], verification.to_string());
                assert_eq!(history[0]["status"], "verified");
                assert_eq!(history[0]["posting"]["postingId"], "42");
                assert_eq!(history[0]["posting"]["responseSha256"], response_digest);

                let result = execute(
                    root,
                    Input {
                        version: 1,
                        campaign_id: campaign,
                        operation_id: operation,
                        source_url: source.into(),
                        allowed_hosts: vec!["boards.greenhouse.io".into(), API_HOST.into()],
                        source_reader: None,
                    },
                    || 12,
                    |_| -> std::future::Ready<RouteOutcome> {
                        panic!("an unqualified lead must not enter the connector")
                    },
                )
                .await;
                assert_eq!(result, Err(Error::ReviewUnavailable));
                let db = open(root, false).unwrap().unwrap();
                let evidence: String = db
                    .query_row(
                        "SELECT evidence FROM attempts WHERE id=?1",
                        [operation.to_string()],
                        |row| row.get(0),
                    )
                    .unwrap();
                assert_eq!(evidence, original);
            }
        });
    }

    #[test]
    fn partial_response_reopens_the_original_budget_and_one_generic_source_receipt() {
        use provider_connections::discovery_diagnostics::{
            Counts, FinalMessagePhase, ModelRelation, PartialValidation,
        };
        use provider_connections::job_posting::{
            ChannelCandidate, ChannelKind, PostingObservation as GenericPosting,
        };
        use provider_connections::source_text::{
            NormalizationVersion, OffsetUnit, SourceField, SourceText,
        };
        tauri::async_runtime::block_on(async {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let campaign = Uuid::new_v4();
            let host = "careers.example.org";
            let source = "https://careers.example.org/jobs/42?ref=synthetic%2Bfixture#role-42";
            let fetched = "https://careers.example.org/jobs/42?ref=synthetic%2Bfixture";
            let mut plan = Plan {
                goal_id: Uuid::new_v4(),
                connection_id: Uuid::new_v4(),
                connection_generation: Uuid::new_v4(),
                query: "fixture".into(),
                allowed_domains: vec![host.into()],
                max_candidates: 1,
                interval_minutes: 15,
                max_runs: 1,
                expires_at: 20,
                matching: None,
                source_policy: None,
                search_budget: Some(SearchBudget {
                    max_web_calls: 4,
                    max_output_tokens: 2048,
                }),
            };
            {
                let db = open(root, true).unwrap().unwrap();
                db.execute(
                    "INSERT INTO campaigns VALUES(?1,1,?2,10,0)",
                    params![campaign.to_string(), wire(&plan).unwrap()],
                )
                .unwrap();
            }
            let work = claim(root, 10, worker::Mode::Manual).unwrap().unwrap();
            let operation = work.id;
            let reason = PartialReason::UnfinishedSearchItems;
            let result = finish(
                root,
                work,
                DiscoveryResult::Partial {
                    leads: vec![Lead {
                        source_url: source.into(),
                        title: "Fixture lead".into(),
                    }],
                    model: "fixture-model".into(),
                    usage: None,
                    reason,
                    diagnostic: ResponseDiagnostic {
                        provider_status: ProviderStatus::Completed,
                        envelope_state: Some(EnvelopeState::Consistent),
                        model_relation: ModelRelation::Exact,
                        partial_reason: Some(reason),
                        partial_validation: Some(PartialValidation {
                            phase: FinalMessagePhase::FinalAnswer,
                            commentary_messages: 1,
                            output_text: 1,
                            citations: 1,
                            outside_scope: 0,
                        }),
                        counts: Counts {
                            web_calls: 5,
                            web_completed: 4,
                            web_completed_search: 4,
                            web_action_search: 5,
                            web_searching: 1,
                            web_incomplete: 1,
                            assistant_messages: 2,
                            message_completed: 2,
                            output_text: 2,
                            citation: 2,
                            offset_scalar_valid: 2,
                            malformed_urls: 1,
                            ..Counts::default()
                        },
                        ..ResponseDiagnostic::default()
                    },
                },
            )
            .unwrap();
            assert_eq!(result["status"], "partial");
            assert!(result["leadRejection"].is_null());
            assert_eq!(result["discoveryDiagnostic"]["counts"]["malformedUrls"], 1);
            assert_eq!(result["partialReason"], "unfinished_search_items");
            assert_eq!(result["admittedSearchBudget"]["maxWebCalls"], 4);

            plan.search_budget = None;
            {
                let db = open(root, false).unwrap().unwrap();
                db.execute(
                    "UPDATE campaigns SET revision=2,plan=?2 WHERE id=?1",
                    params![campaign.to_string(), wire(&plan).unwrap()],
                )
                .unwrap();
            }
            let view = status(
                root,
                Status {
                    version: 1,
                    campaign_id: Some(campaign),
                    ..Status::default()
                },
                11,
            )
            .unwrap();
            assert_eq!(view["campaigns"][0]["used"], 1);
            let saved = &view["campaigns"][0]["attempts"][0];
            for key in [
                "status",
                "operationId",
                "leads",
                "partialReason",
                "admittedSearchBudget",
                "discoveryDiagnostic",
            ] {
                assert_eq!(saved[key], result[key], "{key}");
            }
            let request = |url: &str, host: &str| {
                json!({
                    "version":1,"campaignId":campaign,"operationId":operation,
                    "sourceUrl":url,"sourceReader":"job_posting","allowedHosts":[host]
                })
                .to_string()
            };
            let no_discovery = |_| -> std::future::Ready<DiscoveryResult> {
                panic!("a source check reran discovery")
            };
            let no_read = |_| -> std::future::Ready<RouteOutcome> {
                panic!("a refused or cold result entered the source reader")
            };
            assert_eq!(
                super::super::execute_with_reader(
                    root,
                    Command::VerifyLead,
                    request(source, "outside.example.org").as_bytes(),
                    no_discovery,
                    no_read,
                )
                .await,
                Err(Error::InvalidRequest)
            );
            assert_eq!(
                super::super::execute_with_reader(
                    root,
                    Command::VerifyLead,
                    request("https://careers.example.org/jobs/43", host).as_bytes(),
                    no_discovery,
                    no_read,
                )
                .await,
                Err(Error::ReviewUnavailable)
            );
            assert_eq!(
                super::super::execute_with_reader(
                    root,
                    Command::VerifyLead,
                    request(fetched, host).as_bytes(),
                    no_discovery,
                    no_read,
                )
                .await,
                Err(Error::ReviewUnavailable)
            );
            let approved = request(source, host);
            let reads = Cell::new(0);
            let verified = super::super::execute_with_reader(
                root,
                Command::VerifyLead,
                approved.as_bytes(),
                no_discovery,
                |request| {
                    let RouteRequest::JobPosting(request) = request else {
                        panic!("wrong reader")
                    };
                    assert_eq!(request.source_url, source);
                    assert_eq!(request.approved_host, host);
                    reads.set(reads.get() + 1);
                    let text = "Synthetic posting description".to_owned();
                    ready(RouteOutcome::JobPosting(ReadOutcome::Observed(Box::new(
                        GenericPosting {
                            source_url: source.into(),
                            fetched_url: fetched.into(),
                            page_sha256: "d".repeat(64),
                            json_ld: json!({"directApply":true,"applicationContact":{"email":"contact@example.org"},
                                "potentialAction":{"@type":"ApplyAction","target":"https://careers.example.org/apply"}}).to_string(),
                            posting_pointer: "".into(),
                            title: "Synthetic posting".into(),
                            asserted_employer: None,
                            description: text.clone(),
                            normalized_text: SourceText {
                                version: NormalizationVersion::HtmlTextV1,
                                field: SourceField::JobPostingDescription,
                                offset_unit: OffsetUnit::Utf8Bytes,
                                sha256: format!("{:x}", Sha256::digest(text.as_bytes())),
                                text,
                            },
                            contact_hints: Vec::new(),
                            channel_candidates: vec![
                                ChannelCandidate { kind: ChannelKind::ApplyAction, value: "https://careers.example.org/apply".into(), locator: "/potentialAction/target".into() },
                                ChannelCandidate { kind: ChannelKind::InformationalContact, value: "contact@example.org".into(), locator: "/applicationContact/email".into() },
                                ChannelCandidate { kind: ChannelKind::DirectApply, value: source.into(), locator: "/directApply".into() },
                            ],
                        },
                    ))))
                },
            )
            .await
            .unwrap();
            assert_eq!(verified["status"], "verified");
            assert_eq!(verified["posting"]["identityScope"], "source_url_only");
            let again = super::super::execute_with_reader(
                root,
                Command::VerifyLead,
                approved.as_bytes(),
                no_discovery,
                no_read,
            )
            .await
            .unwrap();
            assert_eq!(again, verified);
            let cold = super::super::execute_with_reader(
                root,
                Command::Status,
                json!({"version":1,"campaignId":campaign})
                    .to_string()
                    .as_bytes(),
                no_discovery,
                no_read,
            )
            .await
            .unwrap();
            let attempts = cold["campaigns"][0]["attempts"].as_array().unwrap();
            assert_eq!(attempts.len(), 1);
            assert_eq!(attempts[0]["admittedSearchBudget"]["maxOutputTokens"], 2048);
            let postings = attempts[0]["postings"].as_array().unwrap();
            assert_eq!(postings.len(), 1);
            assert_eq!(postings[0]["verificationId"], verified["verificationId"]);
            assert_eq!(postings[0]["sourceUrl"], source);
            let saved = super::super::execute_with_reader(
                root,
                Command::Posting,
                json!({"version":1,"campaignId":campaign,
                    "operationId":operation,"verificationId":verified["verificationId"]})
                .to_string()
                .as_bytes(),
                no_discovery,
                no_read,
            )
            .await
            .unwrap();
            assert_eq!(saved["sourceUrl"], source);
            assert_eq!(saved["posting"]["fetchedUrl"], fetched);
            assert_selected_generic_producer(
                root,
                campaign,
                operation,
                plan.goal_id,
                source,
                serde_json::from_value(verified["verificationId"].clone()).unwrap(),
            );
            let candidates = saved["channels"]["candidates"].as_array().unwrap();
            assert_eq!(candidates.len(), 3);
            for (candidate, interpretation) in candidates.iter().zip([
                "target_unverified",
                "contact_hint_only",
                "listing_assertion_only",
            ]) {
                assert_eq!(candidate["sourceUrl"], source);
                assert_eq!(candidate["grade"], "source_reported");
                assert_eq!(candidate["interpretation"], interpretation);
                assert_eq!(candidate["authorizesSend"], false);
                assert!(candidate["jsonPointer"].as_str().unwrap().starts_with('/'));
            }
            assert_eq!(
                saved["description"]["text"],
                "Synthetic posting description"
            );
            assert_eq!(saved["verificationId"], verified["verificationId"]);
            assert_eq!(reads.get(), 1);
        });
    }

    fn assert_selected_generic_producer(
        root: &Path,
        campaign_id: Uuid,
        operation_id: Uuid,
        goal_id: Uuid,
        source: &str,
        verification_id: Uuid,
    ) {
        let mut db = open(root, false).unwrap().unwrap();
        let revision = db
            .query_row(
                "SELECT revision FROM attempts WHERE id=?1",
                [operation_id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        let binding = AssessmentBinding {
            campaign_id,
            operation_id,
            goal_id,
            revision,
            verification_id,
        };
        let tx = db.transaction().unwrap();
        assert!(
            load_for_draft(&tx, &binding).unwrap().is_some(),
            "original generic stamp"
        );
        let key = producer_key(operation_id, 0);
        let raw: String = tx
            .query_row("SELECT receipt FROM requests WHERE id=?1", [&key], |row| {
                row.get(0)
            })
            .unwrap();
        let original: PublicationProducer = stored(&raw).unwrap();
        let other_route = PublicationProducer::new(
            campaign_id,
            operation_id,
            verification_id,
            source,
            &original.approval,
            ProducerRoute::Greenhouse,
        )
        .unwrap();
        tx.execute(
            "UPDATE requests SET digest=?1,receipt=?2 WHERE id=?3",
            params![
                other_route.admission_digest,
                wire(&other_route).unwrap(),
                &key
            ],
        )
        .unwrap();
        assert!(
            matches!(load_for_draft(&tx, &binding), Err(Error::StoreUnavailable)),
            "a self-consistent stamp from a different route cannot certify generic evidence"
        );
        tx.execute("DELETE FROM requests WHERE id=?1", [&key])
            .unwrap();
        assert!(
            load_for_draft(&tx, &binding).unwrap().is_some(),
            "single coherent unstamped generic shape"
        );
        tx.rollback().unwrap();
    }

    #[test]
    fn only_a_saved_exact_citation_can_receive_one_read_receipt() {
        tauri::async_runtime::block_on(async {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let campaign = Uuid::new_v4();
            let operation = Uuid::new_v4();
            let source = "https://boards.greenhouse.io/example/jobs/42";
            let plan = Plan {
                goal_id: Uuid::new_v4(),
                connection_id: Uuid::new_v4(),
                connection_generation: Uuid::new_v4(),
                query: "fixture".into(),
                allowed_domains: Vec::new(),
                max_candidates: 1,
                interval_minutes: 15,
                max_runs: 1,
                expires_at: 20,
                matching: None,
                source_policy: None,
                search_budget: None,
            };
            let db = open(root, true).unwrap().unwrap();
            db.execute(
                "INSERT INTO campaigns VALUES(?1,1,?2,10,1)",
                params![campaign.to_string(), wire(&plan).unwrap()],
            )
            .unwrap();
            db.execute(
                "INSERT INTO attempts VALUES(?1,?2,1,10,10,'completed',?3)",
                params![
                    operation.to_string(),
                    campaign.to_string(),
                    wire(&Evidence {
                        leads: vec![Lead {
                            source_url: source.into(),
                            title: "Fixture lead".into()
                        }],
                        discovery_diagnostic: Some(ResponseDiagnostic {
                            provider_status: ProviderStatus::Completed,
                            envelope_state: Some(EnvelopeState::Consistent),
                            ..ResponseDiagnostic::default()
                        }),
                        ..Evidence::default()
                    })
                    .unwrap()
                ],
            )
            .unwrap();
            drop(db);
            let request = |url: &str| Input {
                version: 1,
                campaign_id: campaign,
                operation_id: operation,
                source_url: url.into(),
                allowed_hosts: vec!["boards.greenhouse.io".into(), API_HOST.into()],
                source_reader: None,
            };
            assert_eq!(
                execute(
                    root,
                    request("https://boards.greenhouse.io/example/jobs/41"),
                    || 11,
                    |_| -> std::future::Ready<RouteOutcome> { panic!("foreign source read") }
                )
                .await,
                Err(Error::ReviewUnavailable)
            );
            let reads = Cell::new(0);
            let first = execute(
                root,
                request(source),
                || 11,
                |wanted| {
                    let RouteRequest::Greenhouse(wanted) = wanted else {
                        panic!("wrong reader")
                    };
                    assert_eq!(wanted.source_url, source);
                    reads.set(reads.get() + 1);
                    ready(RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(
                        PostingObservation {
                            source_url: source.into(),
                            api_url: "https://boards-api.greenhouse.io/v1/boards/example/jobs/42"
                                .into(),
                            tenant: "example".into(),
                            posting_id: "42".into(),
                            title: "Fixture posting".into(),
                            company_name: None,
                            location: None,
                            content:
                                "<b>Private raw fixture content</b><script>hidden-fixture</script>"
                                    .into(),
                            response_sha256: "d".repeat(64),
                            contact_hints: vec![provider_connections::greenhouse::ContactHint {
                                email: "synthetic-contact@example.com".into(),
                                start: 0,
                                end: 1,
                            }],
                            reported_posting_url: None,
                        },
                    ))))
                },
            )
            .await
            .unwrap();
            assert_eq!(first["status"], "verified");
            assert_eq!(first["posting"]["postingId"], "42");
            assert!(!first.to_string().contains("Private raw fixture content"));
            assert_eq!(
                execute(
                    root,
                    request(source),
                    || 12,
                    |_| -> std::future::Ready<RouteOutcome> { panic!("replayed source read") }
                )
                .await
                .unwrap(),
                first
            );
            assert_eq!(reads.get(), 1);
            let stored = status(
                root,
                Status {
                    version: 1,
                    campaign_id: Some(campaign),
                    ..Status::default()
                },
                12,
            )
            .unwrap();
            assert_eq!(
                stored["campaigns"][0]["attempts"][0]["postings"][0]["verificationId"],
                first["verificationId"]
            );
            assert_eq!(
                stored["campaigns"][0]["attempts"][0]["historicalPostings"],
                json!([])
            );
            assert!(!stored.to_string().contains("Private raw fixture content"));
            let db = open(root, false).unwrap().unwrap();
            let raw: String = db
                .query_row(
                    "SELECT evidence FROM attempts WHERE id=?1",
                    [operation.to_string()],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(!raw.contains("<b>"));
            assert!(!raw.contains("hidden-fixture"));
            assert!(!raw.contains("synthetic-contact@example.com"));
            let saved: Evidence = super::super::stored(&raw).unwrap();
            let observation = saved.postings[0].observation.as_ref().unwrap();
            assert!(observation.validate());
            assert_eq!(observation.text, "Private raw fixture content");
            assert_eq!(
                observation.verification_id.to_string(),
                first["verificationId"]
            );
            assert_eq!(
                observation.response_sha256,
                first["posting"]["responseSha256"]
            );
            assert_eq!(
                observation.content_sha256,
                first["posting"]["contentSha256"]
            );
        });
    }
}
