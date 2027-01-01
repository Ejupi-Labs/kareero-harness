//! Passive application-channel review and observation on the normal paired reader.
use super::*;
use crate::campaign::retained_browser::Reference;
use sha2::{Digest, Sha256};
use std::io::Read;
use url::{Host, Url};

const KIND: &str = "official_application_form_inspection";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReviewInput {
    version: u8,
    reference: Reference,
    assessment_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StatusInput {
    version: u8,
    reference: Reference,
    assessment_id: Uuid,
    request_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StartInput {
    version: u8,
    reference: Reference,
    assessment_id: Uuid,
    request_id: Uuid,
    review_digest: String,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum FieldKind {
    Text,
    Email,
    Tel,
    Url,
    File,
    Textarea,
    Select,
    Checkbox,
    Radio,
    Number,
    Date,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Field {
    kind: FieldKind,
    required: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    action: String,
    fields: Vec<Field>,
}

impl Form {
    pub fn valid_for(&self, origin: &str) -> bool {
        canonical(&self.action).is_some_and(|url| {
            url.origin().ascii_serialization() == origin
                && url.query().is_none()
                && url.fragment().is_none()
        }) && (2..=16).contains(&self.fields.len())
            && self.fields.iter().any(|f| f.kind == FieldKind::Email)
            && self.fields.iter().any(|f| f.kind == FieldKind::File)
    }
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Pending,
    Observed,
    Ambiguous,
    NoForm,
    AwaitingPerson,
    PermissionRequired,
    WrongDocument,
    Unavailable,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Record {
    version: u8,
    kind: String,
    reference: Reference,
    assessment_id: Uuid,
    request_id: Uuid,
    source_url: String,
    destination: String,
    revision: i64,
    expires_at: i64,
    dispatched: bool,
    status: Outcome,
    form: Option<Form>,
    authorizes_send: bool,
}

struct Target {
    revision: i64,
    source: String,
    address: Option<Url>,
    digest: String,
    identity: crate::vacancy_assessment::official_observation::OfficialIdentity,
    title: String,
}

fn canonical(raw: &str) -> Option<Url> {
    if raw.len() > 1024
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && matches!(url.host(), Some(Host::Domain(_)))
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.as_str() == raw)
        .then_some(url)
}

fn display(address: &Url) -> String {
    let mut address = address.clone();
    address.set_query(None);
    address.set_fragment(None);
    address.to_string()
}

fn resolve(
    root: &Path,
    tx: &Transaction<'_>,
    reference: Reference,
    assessment_id: Uuid,
) -> Result<Target> {
    let (observed, revision, evidence) =
        posting_evidence(tx, &reference.posting(), Some(reference.goal_id))?;
    if observed != revision {
        return Err(Error::StaleRevision);
    }
    let control =
        crate::campaign::worker::settings(tx, &reference.campaign_id.to_string(), revision)?;
    if control.paused || control.revoked || evidence.prior_response_rejection().is_some() {
        return Err(Error::ReviewUnavailable);
    }
    let row = evidence
        .postings
        .iter()
        .find(|row| row.id == reference.verification_id)
        .ok_or(Error::ReviewUnavailable)?;
    let api = row
        .official_api
        .as_ref()
        .filter(|_| row.state == State::Verified)
        .ok_or(Error::ReviewUnavailable)?;
    official_api::validate_saved(
        row,
        &evidence,
        reference.campaign_id,
        reference.operation_id,
        revision,
        Some(reference.goal_id),
    )?;
    let obs = row.observation.as_ref().ok_or(Error::StoreUnavailable)?;
    let (eligibility, current) = crate::campaign::matching::eligible_source(
        root,
        tx,
        reference.campaign_id,
        assessment_id,
        now(),
    )?;
    if eligibility.goal_id != reference.goal_id
        || current.verification_id != reference.verification_id
        || current.identity != obs.identity
        || current.response_sha256 != obs.response_sha256
        || current.content_sha256 != obs.content_sha256
        || current.text_sha256 != obs.text_sha256
    {
        return Err(Error::ReviewUnavailable);
    }
    let source = canonical(&row.source_url)
        .map(|url| display(&url))
        .ok_or(Error::ReviewUnavailable)?;
    let address = api.apply_url.as_deref().and_then(canonical);
    let hash = digest(&(
        KIND,
        reference,
        assessment_id,
        revision,
        &row.approval,
        &obs.response_sha256,
        &obs.content_sha256,
        &obs.text_sha256,
        &eligibility.selected_facts,
        eligibility.interpretation_id,
        address.as_ref().map(Url::as_str),
    ))?;
    Ok(Target {
        revision,
        source,
        address,
        digest: hash,
        identity: obs.identity.clone(),
        title: obs.title.clone(),
    })
}

pub fn review(root: &Path, input: impl Read) -> Result<Value> {
    let input: ReviewInput = read(input)?;
    input.reference.validate(input.version)?;
    ids(input.version, &[input.assessment_id])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let target = resolve(root, &tx, input.reference, input.assessment_id)?;
    Ok(channel_view(input.reference, input.assessment_id, target))
}

fn channel_view(reference: Reference, assessment_id: Uuid, target: Target) -> Value {
    json!({"version":1,"status":"channel_review","reference":reference,"assessmentId":assessment_id,
        "campaignRevision":target.revision,"sourceUrl":target.source,"identity":target.identity,"grade":"source_reported",
        "authorizesSend":false,"reason":if target.address.is_some() {"form_observation_required"} else {"no_safe_official_application_link"},
        "destination":target.address.as_ref().map(display),"reviewDigest":target.address.as_ref().map(|_| target.digest)})
}

pub(crate) struct PacketChannel {
    pub reference: Reference,
    pub review: Value,
    pub inspection_id: Option<Uuid>,
    /// The application address as saved. The review shows it without its query.
    pub address: Option<String>,
}

pub(crate) fn for_packet(
    root: &Path,
    goal_id: Uuid,
    campaign_id: Uuid,
    assessment_id: Uuid,
) -> Result<Option<PacketChannel>> {
    ids(1, &[goal_id, campaign_id, assessment_id])?;
    let Some(mut db) = open(root, false)? else {
        return Ok(None);
    };
    let tx = db.transaction().map_err(database_error)?;
    let reference =
        crate::campaign::matching::assessment_reference(&tx, campaign_id, assessment_id)?;
    if reference.goal_id != goal_id {
        return Err(Error::ReviewUnavailable);
    }
    let target = resolve(root, &tx, reference, assessment_id)?;
    let selected: Option<String> = tx.query_row(
        "SELECT id FROM requests WHERE digest=?1 AND json_extract(receipt,'$.kind')=?2
          AND json_extract(receipt,'$.assessmentId')=?3 AND json_extract(receipt,'$.status')='observed'
         ORDER BY rowid DESC LIMIT 1",
        params![target.digest, KIND, assessment_id.to_string()],
        |row| row.get(0),
    ).optional().map_err(database_error)?;
    let address = target.address.as_ref().map(Url::to_string);
    let review = channel_view(reference, assessment_id, target);
    drop(tx);
    let inspection_id = if let Some(selected) = selected {
        let id = Uuid::parse_str(&selected).map_err(|_| Error::StoreUnavailable)?;
        match current_inspection(root, reference, assessment_id, id) {
            Ok(_) => Some(id),
            Err(Error::ReviewUnavailable | Error::StaleRevision) => None,
            Err(error) => return Err(error),
        }
    } else {
        None
    };
    Ok(Some(PacketChannel {
        reference,
        review,
        inspection_id,
        address,
    }))
}

pub(in crate::campaign) fn prove_historical_request(
    tx: &Transaction<'_>,
    id: Uuid,
    hash: &str,
    kind: &str,
    plans: &std::collections::BTreeMap<(Uuid, i64), Plan>,
) -> Result<bool> {
    if kind != KIND {
        return Ok(false);
    }
    let (_, record) = saved(tx, id)?.ok_or(Error::ReviewUnavailable)?;
    let reference = record.reference;
    reference.validate(record.version)?;
    let Some(plan) = plans.get(&(reference.campaign_id, record.revision)) else {
        return Ok(false);
    };
    let Some(evidence) = historical_attempt(
        tx,
        reference.campaign_id,
        reference.operation_id,
        record.revision,
    )?
    else {
        return Ok(false);
    };
    let row = evidence
        .postings
        .iter()
        .find(|row| row.id == reference.verification_id)
        .ok_or(Error::ReviewUnavailable)?;
    official_api::validate_saved(
        row,
        &evidence,
        reference.campaign_id,
        reference.operation_id,
        record.revision,
        Some(reference.goal_id),
    )?;
    let observation = row.observation.as_ref().ok_or(Error::ReviewUnavailable)?;
    let decision =
        crate::campaign::matching::read_receipt(tx, reference.campaign_id, record.assessment_id)?
            .assessment;
    let binding = &decision.binding;
    if row.state != State::Verified
        || plan.goal_id != reference.goal_id
        || binding.goal_id != reference.goal_id
        || binding.revision != record.revision
        || binding.operation_id != reference.operation_id
        || binding.verification_id != reference.verification_id
        || decision.observation.as_ref()
            != Some(&crate::vacancy_assessment::matching::ObservationVersion::from(observation))
        || decision.status != crate::vacancy_assessment::matching::Status::Eligible
    {
        return Err(Error::StoreUnavailable);
    }
    let source = canonical(&row.source_url).ok_or(Error::ReviewUnavailable)?;
    let address = row
        .official_api
        .as_ref()
        .and_then(|api| api.apply_url.as_deref())
        .and_then(canonical)
        .ok_or(Error::ReviewUnavailable)?;
    let interpretation = decision
        .interpretation
        .as_ref()
        .map(|value| value.operation_id);
    let expected = digest(&(
        KIND,
        reference,
        record.assessment_id,
        record.revision,
        &row.approval,
        &observation.response_sha256,
        &observation.content_sha256,
        &observation.text_sha256,
        &decision.plan.selected_facts,
        interpretation,
        Some(address.as_str()),
    ))?;
    Ok(hash == expected
        && record.source_url == display(&source)
        && record.destination == display(&address))
}

fn saved(tx: &Connection, id: Uuid) -> Result<Option<(String, Record)>> {
    let row: Option<(String, String)> = tx
        .query_row(
            "SELECT digest,receipt FROM requests WHERE id=?1",
            [id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    row.map(|(hash, raw)| {
        let record: Record = stored(&raw).map_err(|_| Error::RequestConflict)?;
        if record.kind != KIND
            || record.version != 1
            || record.request_id != id
            || record.authorizes_send
        {
            return Err(Error::RequestConflict);
        }
        Ok((hash, record))
    })
    .transpose()
}

fn current_status(mut record: Record) -> Record {
    if record.status == Outcome::Pending && record.expires_at <= now() {
        record.status = Outcome::Unavailable;
    }
    record
}

pub fn status(root: &Path, input: impl Read) -> Result<Value> {
    let input: StatusInput = read(input)?;
    input.reference.validate(input.version)?;
    ids(input.version, &[input.assessment_id, input.request_id])?;
    match open(root, false)?
        .map(|db| saved(&db, input.request_id))
        .transpose()?
        .flatten()
    {
        Some((_, record))
            if record.reference == input.reference
                && record.assessment_id == input.assessment_id =>
        {
            serde_json::to_value(current_status(record)).map_err(|_| Error::StoreUnavailable)
        }
        Some(_) => Err(Error::RequestConflict),
        None => Ok(json!({"version":1,"status":"not_observed","requestId":input.request_id})),
    }
}

pub struct Lease {
    record: Record,
    digest: String,
    address: Url,
}
impl Lease {
    pub fn request_id(&self) -> Uuid {
        self.record.request_id
    }
    pub fn goal_id(&self) -> Uuid {
        self.record.reference.goal_id
    }
    pub fn expires_at(&self) -> i64 {
        self.record.expires_at
    }
    pub fn origin(&self) -> String {
        self.address.origin().ascii_serialization()
    }
    pub fn selection_digest(&self) -> String {
        format!(
            "{:x}",
            Sha256::digest(
                format!(
                    "kareero-retained-tab-v1\0{}\0{}",
                    self.request_id(),
                    self.address
                )
                .as_bytes()
            )
        )
    }
}

pub enum Admission {
    Ready(Box<Lease>),
    Existing(Box<Record>),
}

pub fn admit(root: &Path, input: impl Read) -> Result<Admission> {
    let input: StartInput = read(input)?;
    input.reference.validate(input.version)?;
    ids(input.version, &[input.assessment_id, input.request_id])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some((hash, record)) = saved(&tx, input.request_id)? {
        if hash != input.review_digest
            || record.reference != input.reference
            || record.assessment_id != input.assessment_id
        {
            return Err(Error::RequestConflict);
        }
        return Ok(Admission::Existing(Box::new(current_status(record))));
    }
    let target = resolve(root, &tx, input.reference, input.assessment_id)?;
    if target.digest != input.review_digest {
        return Err(Error::ReviewUnavailable);
    }
    let address = target.address.ok_or(Error::ReviewUnavailable)?;
    let pending: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM requests WHERE digest=?1 AND json_extract(receipt,'$.kind')=?2
        AND json_extract(receipt,'$.status')='pending' AND json_extract(receipt,'$.expiresAt')>?3)",
        params![target.digest, KIND, now()], |row| row.get(0)).map_err(database_error)?;
    if pending {
        return Err(Error::ReviewUnavailable);
    }
    let record = Record {
        version: 1,
        kind: KIND.into(),
        reference: input.reference,
        assessment_id: input.assessment_id,
        request_id: input.request_id,
        source_url: target.source,
        destination: display(&address),
        revision: target.revision,
        expires_at: now() + 60,
        dispatched: false,
        status: Outcome::Pending,
        form: None,
        authorizes_send: false,
    };
    tx.execute(
        "INSERT INTO requests VALUES(?1,?2,?3)",
        params![input.request_id.to_string(), target.digest, wire(&record)?],
    )
    .map_err(database_error)?;
    tx.commit().map_err(database_error)?;
    Ok(Admission::Ready(Box::new(Lease {
        record,
        digest: target.digest,
        address,
    })))
}

fn still_current(tx: &Transaction<'_>, root: &Path, lease: &Lease) -> Result<bool> {
    if lease.expires_at() <= now() {
        return Ok(false);
    }
    match resolve(root, tx, lease.record.reference, lease.record.assessment_id) {
        Ok(target) => {
            Ok(target.digest == lease.digest && target.address.as_ref() == Some(&lease.address))
        }
        Err(Error::ReviewUnavailable | Error::StaleRevision | Error::GoalUnavailable) => Ok(false),
        Err(error) => Err(error),
    }
}

fn update(tx: Transaction<'_>, record: &Record) -> Result<()> {
    tx.execute(
        "UPDATE requests SET receipt=?2 WHERE id=?1",
        params![record.request_id.to_string(), wire(record)?],
    )
    .map_err(database_error)?;
    tx.commit().map_err(database_error)
}

pub fn claim_navigation<'a>(root: &Path, lease: &'a Lease) -> Result<&'a str> {
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let (hash, mut record) = saved(&tx, lease.request_id())?.ok_or(Error::ReviewUnavailable)?;
    if hash != lease.digest
        || record.status != Outcome::Pending
        || record.dispatched
        || !still_current(&tx, root, lease)?
    {
        return Err(Error::ReviewUnavailable);
    }
    record.dispatched = true;
    update(tx, &record)?;
    Ok(lease.address.as_str())
}

pub fn finish(root: &Path, lease: Lease, outcome: Outcome, form: Option<Form>) -> Result<Record> {
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let (hash, mut record) = saved(&tx, lease.request_id())?.ok_or(Error::ReviewUnavailable)?;
    if hash != lease.digest || record.status != Outcome::Pending || outcome == Outcome::Pending {
        return Err(Error::RequestConflict);
    }
    if outcome == Outcome::Observed
        && form.as_ref().is_some_and(|f| f.valid_for(&lease.origin()))
        && record.dispatched
        && still_current(&tx, root, &lease)?
    {
        record.status = Outcome::Observed;
        record.form = form;
    } else if outcome != Outcome::Observed
        && form.is_none()
        && (record.dispatched
            || matches!(outcome, Outcome::PermissionRequired | Outcome::Unavailable))
    {
        record.status = outcome;
    } else {
        record.status = Outcome::Unavailable;
    }
    update(tx, &record)?;
    Ok(record)
}

/// Local view for the claim owner. It contains no live browser witness or raw address.
#[derive(PartialEq, Eq)]
pub(crate) struct CurrentInspection {
    pub reference: Reference,
    pub assessment_id: Uuid,
    pub inspection_id: Uuid,
    pub campaign_revision: i64,
    pub control_revision: i64,
    pub passive_digest: String,
    pub destination_digest: String,
    pub page_url: String,
    pub post_url: String,
    pub title: String,
    pub identity: crate::vacancy_assessment::official_observation::OfficialIdentity,
}

pub(crate) fn current_inspection(
    root: &Path,
    reference: Reference,
    assessment_id: Uuid,
    inspection_id: Uuid,
) -> Result<CurrentInspection> {
    reference.validate(1)?;
    ids(1, &[assessment_id, inspection_id])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let (review_digest, record) = saved(&tx, inspection_id)?.ok_or(Error::ReviewUnavailable)?;
    if record.status != Outcome::Observed
        || !record.dispatched
        || record.reference != reference
        || record.assessment_id != assessment_id
    {
        return Err(Error::ReviewUnavailable);
    }
    let target = resolve(root, &tx, reference, assessment_id)?;
    let address = target.address.as_ref().ok_or(Error::ReviewUnavailable)?;
    let origin = address.origin().ascii_serialization();
    let form = record
        .form
        .as_ref()
        .filter(|form| form.valid_for(&origin))
        .ok_or(Error::ReviewUnavailable)?;
    if review_digest != target.digest
        || record.revision != target.revision
        || record.source_url != target.source
        || record.destination != display(address)
    {
        return Err(Error::ReviewUnavailable);
    }
    let control = crate::campaign::worker::settings(
        &tx,
        &reference.campaign_id.to_string(),
        target.revision,
    )?;
    Ok(CurrentInspection {
        reference,
        assessment_id,
        inspection_id,
        campaign_revision: target.revision,
        control_revision: control.control_revision,
        passive_digest: digest(&(
            "official-application-inspection-v1",
            &review_digest,
            &record,
        ))?,
        destination_digest: format!("{:x}", Sha256::digest(form.action.as_bytes())),
        page_url: address.to_string(),
        post_url: form.action.clone(),
        title: target.title,
        identity: target.identity,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal_agent::application_ways::{
        self as ways, ApplicationWays, Browser, Gmail, SavedPacket, describe,
    };
    use crate::{campaign_document_packet, career_documents, goal_agent};
    use provider_connections::ats_posting;
    use provider_connections::discovery_diagnostics::{
        EnvelopeState, ProviderStatus, ResponseDiagnostic,
    };

    const SOURCE: &str = "https://jobs.lever.co/fixture/3e4be417-5d1b-4797-a7fe-48ef6c20f5aa";
    const APPLY: &str = "https://jobs.lever.co/fixture/3e4be417-5d1b-4797-a7fe-48ef6c20f5aa/apply?source=official#form";
    const POST: &str = "https://jobs.lever.co/fixture/3e4be417-5d1b-4797-a7fe-48ef6c20f5aa/apply";

    async fn call(root: &Path, job: &FixtureJob, command: &str, body: Value) -> Result<Value> {
        crate::campaign::execute_with_reader(
            root,
            crate::campaign::Command::from_name(command).unwrap(),
            body.to_string().as_bytes(),
            |_| async { panic!("the fixture has no discovery transport") },
            |request| async move {
                match request {
                    RouteRequest::JobPosting(_) => {
                        RouteOutcome::JobPosting(ReadOutcome::NeedsReview)
                    }
                    RouteRequest::OfficialApi(target) => RouteOutcome::OfficialApi(
                        ats_posting::Outcome::Verified(Box::new(ats_posting::Posting {
                            target,
                            title: "Synthetic bakery".into(),
                            organization: None,
                            location: None,
                            content: format!(
                                "{}<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p>",
                                job.line
                            ),
                            response_sha256: "d".repeat(64),
                            apply_url: Some(job.apply.into()),
                        })),
                    ),
                    RouteRequest::Greenhouse(_) => panic!("foreign transport"),
                }
            },
        )
        .await
    }

    /// A posting of the fixture and the application page its source names.
    struct FixtureJob {
        host: &'static str,
        source: &'static str,
        apply: &'static str,
        /// A line of the posting beside its hours and requirements.
        line: &'static str,
    }

    const LEVER_JOB: FixtureJob = FixtureJob {
        host: "jobs.lever.co",
        source: SOURCE,
        apply: APPLY,
        line: "",
    };

    /// A saved, eligible job of a search, as its reader left it.
    async fn saved_job(root: &Path, job: &FixtureJob) -> (Reference, Uuid) {
        let goal_id = Uuid::new_v4();
        let campaign_id = Uuid::new_v4();
        let operation_id = Uuid::new_v4();
        let assessment_id = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: goal_id.to_string(),
                title: "Synthetic bakery goal".into(),
                aim: None,
            })
            .unwrap();
        let plan = Plan { goal_id, connection_id: Uuid::new_v4(), connection_generation: Uuid::new_v4(),
            query: "synthetic bakery".into(), allowed_domains: vec![job.host.into()], max_candidates: 1,
            interval_minutes: 15, max_runs: 1, expires_at: now() + 900, search_budget: None, source_policy: None,
            matching: Some(stored(&json!({"criteria":[{"key":"hours","label":"Weekly hours","mode":"required",
                "rule":{"kind":"offer","phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],
                "accepted":"18 to 22 hours","values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}}],
                "selectedFacts":[],"unknownEvidence":"ask","coverage":{"headings":["Requirements"],
                    "obligationMarkers":["must"],"contextSentences":[],"noRequirementsSentences":["None"]}}).to_string()).unwrap()),
        };
        let db = open(root, true).unwrap().unwrap();
        let at = now();
        db.execute(
            "INSERT INTO campaigns VALUES(?1,1,?2,?3,1)",
            params![campaign_id.to_string(), wire(&plan).unwrap(), at],
        )
        .unwrap();
        let evidence = Evidence {
            leads: vec![Lead {
                source_url: job.source.into(),
                title: "Synthetic bakery".into(),
            }],
            discovery_diagnostic: Some(ResponseDiagnostic {
                provider_status: ProviderStatus::Completed,
                envelope_state: Some(EnvelopeState::Consistent),
                ..ResponseDiagnostic::default()
            }),
            ..Evidence::default()
        };
        db.execute(
            "INSERT INTO attempts VALUES(?1,?2,1,?3,?3,'completed',?4)",
            params![
                operation_id.to_string(),
                campaign_id.to_string(),
                at,
                wire(&evidence).unwrap()
            ],
        )
        .unwrap();
        drop(db);
        let html = call(
            root,
            job,
            "verify-lead",
            json!({"version":1,"campaignId":campaign_id,"operationId":operation_id,
            "sourceUrl":job.source,"sourceReader":"job_posting","allowedHosts":[job.host]}),
        )
        .await
        .unwrap();
        let reference = Reference {
            goal_id,
            campaign_id,
            operation_id,
            verification_id: serde_json::from_value(html["verificationId"].clone()).unwrap(),
        };
        let official_review = call(
            root,
            job,
            "review-official-source",
            json!({"version":1,"reference":reference}),
        )
        .await
        .unwrap();
        let official = call(
            root,
            job,
            "read-official-source",
            json!({"version":1,"reference":reference,
            "reviewDigest":official_review["reviewDigest"]}),
        )
        .await
        .unwrap();
        let reference = Reference {
            verification_id: serde_json::from_value(official["verificationId"].clone()).unwrap(),
            ..reference
        };
        let assessed = call(root, job, "assess", json!({"version":1,"campaignId":campaign_id,"requestId":assessment_id,
            "expectedRevision":1,"operationId":operation_id,"verificationId":reference.verification_id})).await.unwrap();
        assert_eq!(assessed["assessment"]["status"], "eligible");
        (reference, assessment_id)
    }

    /// The saved documents of a job of the fixture, with one file of that name.
    fn saved_documents(
        root: &Path,
        reference: Reference,
        assessment_id: Uuid,
        filename: &str,
    ) -> campaign_document_packet::Operation {
        let adopted =
            crate::campaign::matching::adopt_for_packet(root, reference.campaign_id, assessment_id)
                .unwrap();
        let document =
            career_documents::inspect(filename, b"%PDF-1.7\nSynthetic CV".to_vec()).unwrap();
        let saved = career_documents::DocumentStore::new(root)
            .import(
                &document,
                &document.metadata().token,
                &document.metadata().content_digest,
                "document",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let reviews = campaign_document_packet::Reviews::default();
        let reviewed = reviews
            .review(
                root,
                reference.campaign_id,
                assessment_id,
                &adopted.selection,
                &[campaign_document_packet::Member {
                    role: campaign_document_packet::Role::Cv,
                    file_version_id: saved.file_version_id,
                    filename: saved.filename,
                    content_digest: saved.content_digest,
                }],
            )
            .unwrap();
        reviews.save(root, &reviewed.operation).unwrap().operation
    }

    /// Reading the ways leaves every saved file as it was.
    fn ways(
        root: &Path,
        operation: &campaign_document_packet::Operation,
        browser: Browser,
    ) -> ApplicationWays {
        let before = goal_agent::tests::saved_files(root);
        let operation = operation.clone();
        let ways = describe(root, &SavedPacket::Documents { operation }, || browser).unwrap();
        assert!(
            goal_agent::tests::saved_files(root) == before,
            "the read changed a saved file"
        );
        ways
    }

    /// Inspect the application form of a job, as the paired reader reports it.
    fn inspect(root: &Path, reference: Reference, assessment_id: Uuid) {
        inspect_posting_to(root, reference, assessment_id, POST);
    }

    /// The same for a form which posts to `action`.
    fn inspect_posting_to(root: &Path, reference: Reference, assessment_id: Uuid, action: &str) {
        let selection = json!({"version":1,"reference":reference,"assessmentId":assessment_id});
        let mut start = selection.clone();
        start["requestId"] = json!(Uuid::new_v4());
        start["reviewDigest"] =
            review(root, selection.to_string().as_bytes()).unwrap()["reviewDigest"].clone();
        let Admission::Ready(lease) = admit(root, start.to_string().as_bytes()).unwrap() else {
            panic!("expected one inspection")
        };
        claim_navigation(root, &lease).unwrap();
        let form: Form = serde_json::from_value(json!({"action":action,"fields":[
            {"kind":"email","required":true},{"kind":"file","required":true}]}))
        .unwrap();
        finish(root, *lease, Outcome::Observed, Some(form)).unwrap();
    }

    /// What the status answer of the saved documents says about their address.
    fn asks_for_no_tab(
        root: &Path,
        reference: Reference,
        assessment_id: Uuid,
        packet: &campaign_document_packet::Operation,
    ) -> bool {
        use crate::reviewed_application::{self as delivery, Packet, PacketContextInput};
        delivery::packet_context(
            root,
            PacketContextInput {
                goal_id: reference.goal_id,
                campaign_id: reference.campaign_id,
                assessment_id,
                packet: Packet {
                    packet_version_id: packet.packet_version_id,
                    review_digest: packet.review_digest.clone(),
                },
            },
        )
        .unwrap()
        .address_not_checkable
    }

    const EVERY_BROWSER: [Browser; 3] = [Browser::Paired, Browser::NotPaired, Browser::Unknown];

    #[test]
    fn a_browser_form_is_offered_only_where_the_host_would_open_one() {
        tauri::async_runtime::block_on(async {
            // The host refuses both before it asks for a tab: an address with
            // a query and a fragment, and a page of Lever's European service.
            let europe = FixtureJob {
                host: "jobs.eu.lever.co",
                source: "https://jobs.eu.lever.co/fixture/3e4be417-5d1b-4797-a7fe-48ef6c20f5aa",
                apply: "https://jobs.eu.lever.co/fixture/3e4be417-5d1b-4797-a7fe-48ef6c20f5aa/apply",
                line: "",
            };
            for job in [&LEVER_JOB, &europe] {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path();
                let (reference, assessment_id) = saved_job(root, job).await;
                let packet = saved_documents(root, reference, assessment_id, "synthetic.pdf");
                // The page hears of the query before it asks for a tab.
                assert!(
                    asks_for_no_tab(root, reference, assessment_id, &packet)
                        == job.apply.contains('?'),
                    "{}",
                    job.host
                );
                for browser in EVERY_BROWSER {
                    assert!(
                        ways(root, &packet, browser).form == ways::Form::NoneSupported,
                        "{}",
                        job.host
                    );
                }
            }

            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let job = FixtureJob {
                apply: POST,
                ..LEVER_JOB
            };
            let (reference, assessment_id) = saved_job(root, &job).await;
            let packet = saved_documents(root, reference, assessment_id, "synthetic.pdf");
            let form = |browser| ways(root, &packet, browser).form;
            assert!(!asks_for_no_tab(root, reference, assessment_id, &packet));
            assert!(form(Browser::NotPaired) == ways::Form::NeedsSetup);
            assert!(form(Browser::Paired) == ways::Form::ToInspect);
            assert!(form(Browser::Unsupported) == ways::Form::UnsupportedHere);
            inspect(root, reference, assessment_id);
            assert!(form(Browser::Paired) == ways::Form::Ready);

            // A store which cannot be read is not changed documents or a lost
            // vacancy.
            for store in ["career-documents.sqlite3", "goals.sqlite3"] {
                let path = root.join(store);
                let saved = std::fs::read(&path).unwrap();
                std::fs::write(&path, "not a store").unwrap();
                let read = ways(root, &packet, Browser::Paired);
                assert!(read.gmail == Gmail::Unreadable, "{store}");
                assert!(read.form == ways::Form::Unreadable, "{store}");
                std::fs::write(&path, saved).unwrap();
            }

            // A saved job which cannot be read is not changed documents, and the
            // read leaves its store as it is, also one cut to nothing.
            let vacancies = root.join("goal-vacancies.sqlite3");
            let saved = std::fs::read(&vacancies).unwrap();
            for broken in [Some(&b"not a store"[..]), Some(&[]), None] {
                match broken {
                    Some(bytes) => std::fs::write(&vacancies, bytes).unwrap(),
                    None => std::fs::remove_file(&vacancies).unwrap(),
                }
                let read = ways(root, &packet, Browser::Paired);
                assert!(read.gmail == Gmail::Unreadable);
                assert!(read.form == ways::Form::Unreadable);
                std::fs::write(&vacancies, &saved).unwrap();
            }

            // A paused or revoked plan allows no form, a resumed one does again.
            let control = |revision: i64, action: &str| {
                let input = stored(
                    &json!({"version":1,"requestId":Uuid::new_v4(),"goalId":reference.goal_id,
                        "campaignId":reference.campaign_id,"expectedRevision":1,
                        "expectedControlRevision":revision,"action":action})
                    .to_string(),
                )
                .unwrap();
                crate::campaign::worker::change(root, input, now()).unwrap();
            };
            control(0, "pause");
            assert!(form(Browser::Paired) == ways::Form::SearchPlanInactive);
            control(1, "resume");
            assert!(form(Browser::Paired) == ways::Form::Ready);

            // A later revision of the search plan allows no form.
            let db = open(root, false).unwrap().unwrap();
            let revise = |revision: i64| {
                db.execute(
                    "UPDATE campaigns SET revision=?1 WHERE id=?2",
                    params![revision, reference.campaign_id.to_string()],
                )
                .unwrap();
            };
            revise(2);
            assert!(form(Browser::Paired) == ways::Form::SearchPlanInactive);
            revise(1);
            assert!(form(Browser::Paired) == ways::Form::Ready);

            let identity = review(
                root,
                json!({"version":1,"reference":reference,"assessmentId":assessment_id})
                    .to_string()
                    .as_bytes(),
            )
            .unwrap()["identity"]
                .clone();
            let identity = serde_json::from_value(identity).unwrap();
            crate::campaign::source_check::save_answer(
                root,
                &identity,
                now(),
                crate::campaign::source_check::Found::Changed,
            );
            let read = ways(root, &packet, Browser::Paired);
            assert!(read.gmail == Gmail::VacancyChanged);
            assert!(read.form == ways::Form::VacancyChanged);

            control(2, "revoke");
            assert!(form(Browser::Paired) != ways::Form::Ready);
        });
    }

    #[test]
    fn an_inspected_form_which_posts_elsewhere_is_answered_as_the_host_answers_it() {
        use crate::reviewed_application::{self as delivery, Packet, Selection};
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let job = FixtureJob {
                apply: POST,
                ..LEVER_JOB
            };
            let (reference, assessment_id) = saved_job(root, &job).await;
            let packet = saved_documents(root, reference, assessment_id, "synthetic.pdf");
            inspect_posting_to(root, reference, assessment_id, &format!("{POST}/elsewhere"));
            for browser in EVERY_BROWSER {
                assert!(ways(root, &packet, browser).form == ways::Form::NoneSupported);
            }
            let context = delivery::packet_context(
                root,
                delivery::PacketContextInput {
                    goal_id: reference.goal_id,
                    campaign_id: reference.campaign_id,
                    assessment_id,
                    packet: Packet {
                        packet_version_id: packet.packet_version_id,
                        review_digest: packet.review_digest.clone(),
                    },
                },
            )
            .unwrap();
            let refusal = delivery::hosted_route(
                root,
                &Selection {
                    reference,
                    assessment_id,
                    inspection_id: context.inspection_id.unwrap(),
                    packet: Packet {
                        packet_version_id: packet.packet_version_id,
                        review_digest: packet.review_digest.clone(),
                    },
                },
            )
            .err()
            .unwrap();
            assert_eq!(refusal.code, "unsupported_form");
        });
    }

    #[test]
    fn gmail_reads_ready_only_for_files_it_can_send() {
        tauri::async_runtime::block_on(async {
            let job = FixtureJob {
                line: "<p>Apply by email: hiring@example.invalid</p>",
                ..LEVER_JOB
            };
            for (filename, sendable) in [
                ("synthetic.pdf", true),
                ("Curr\u{ed}culo.pdf", false),
                ("synthetic; final.pdf", false),
            ] {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path();
                let (reference, assessment_id) = saved_job(root, &job).await;
                let packet = saved_documents(root, reference, assessment_id, filename);
                let gmail = ways(root, &packet, Browser::Unsupported).gmail;
                let expected = if sendable {
                    Gmail::Ready {
                        address: "hiring@example.invalid".into(),
                    }
                } else {
                    Gmail::UnsupportedAttachments
                };
                assert!(gmail == expected, "sendable: {sendable}");
            }
        });
    }

    /// How a reviewed delivery ends.
    #[derive(Clone, Copy, PartialEq)]
    enum Journey {
        Confirmed,
        UnmatchedReceipt,
        /// The goals cannot be read after the first field was written.
        GoalsLostFillingIn,
        /// The goals cannot be read after the form was sent.
        GoalsLostSubmitting,
        /// The provider's confirmation cannot be saved.
        ConfirmationNotSaved,
        /// Forms are filled, stopped and submitted in every order.
        FilledForms,
    }

    fn exercise_bound_claim(root: &Path, inspection: CurrentInspection, delivery: Option<Journey>) {
        let CurrentInspection {
            reference,
            assessment_id,
            inspection_id,
            campaign_revision,
            control_revision,
            passive_digest,
            destination_digest,
            ..
        } = inspection;
        let adopted =
            crate::campaign::matching::adopt_for_packet(root, reference.campaign_id, assessment_id)
                .unwrap();
        let document = career_documents::inspect(
            "synthetic.pdf",
            b"%PDF-1.7\nSynthetic CV for the observed form".to_vec(),
        )
        .unwrap();
        let saved = career_documents::DocumentStore::new(root)
            .import(
                &document,
                &document.metadata().token,
                &document.metadata().content_digest,
                "document",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let member = campaign_document_packet::Member {
            role: campaign_document_packet::Role::Cv,
            file_version_id: saved.file_version_id.clone(),
            filename: saved.filename,
            content_digest: saved.content_digest,
        };
        let reviews = campaign_document_packet::Reviews::default();
        let reviewed = reviews
            .review(
                root,
                reference.campaign_id,
                assessment_id,
                &adopted.selection,
                &[member],
            )
            .unwrap();
        let packet = reviews.save(root, &reviewed.operation).unwrap().operation;
        if let Some(journey) = delivery {
            exercise_reviewed_delivery(
                root,
                reference,
                assessment_id,
                inspection_id,
                packet,
                &saved.file_version_id,
                journey,
            );
            return;
        }
        let identity = current_inspection(root, reference, assessment_id, inspection_id)
            .unwrap()
            .identity;
        let posting_closed = |closed| {
            use crate::campaign::source_check::{Found, save_answer};
            let found = if closed {
                Found::Closed
            } else {
                Found::Unchanged
            };
            save_answer(root, &identity, now(), found);
        };
        goal_agent::tests::exercise_companion_claim(
            root,
            goal_agent::companion_application::Binding {
                reference,
                assessment_id,
                inspection_id,
                campaign_revision,
                control_revision,
                passive_digest,
                destination_digest,
                packet,
                form_digest: "b".repeat(64),
                form_witness_digest: "c".repeat(64),
                placement_digest: "d".repeat(64),
                expires_at: now() + 120,
            },
            &posting_closed,
        );
    }

    #[test]
    fn official_channel_reopens_form_and_guards_the_native_claim() {
        exercise_official_channel(None);
    }

    #[test]
    fn reviewed_companion_delivery_verifies_placement_and_settles_only_a_matching_receipt() {
        exercise_official_channel(Some(Journey::Confirmed));
        exercise_official_channel(Some(Journey::UnmatchedReceipt));
    }

    #[test]
    fn a_filled_form_keeps_its_job_reserved_until_the_person_answers() {
        exercise_official_channel(Some(Journey::FilledForms));
    }

    #[test]
    fn a_filled_or_sent_form_never_reads_as_refused_when_the_goals_cannot_be_read() {
        exercise_official_channel(Some(Journey::GoalsLostFillingIn));
        exercise_official_channel(Some(Journey::GoalsLostSubmitting));
        exercise_official_channel(Some(Journey::ConfirmationNotSaved));
    }

    fn exercise_reviewed_delivery(
        root: &Path,
        reference: Reference,
        assessment_id: Uuid,
        inspection_id: Uuid,
        packet: campaign_document_packet::Operation,
        file_version_id: &str,
        journey: Journey,
    ) {
        use crate::reviewed_application::{
            self as delivery, Approval, Choice, Control, ControlKind, Disclosure, MediaType,
            Packet, PacketContextInput, ProviderReceipt, ReviewedApplication, Selection,
            WitnessedForm,
        };
        let selection = Selection {
            reference,
            assessment_id,
            inspection_id,
            packet: Packet {
                packet_version_id: packet.packet_version_id,
                review_digest: packet.review_digest,
            },
        };
        let form = WitnessedForm {
            session_id: Uuid::new_v4(),
            grant_revision: 1,
            inspection_sequence: 1,
            witness: Uuid::new_v4(),
            form_digest: "0".repeat(64),
            destination: POST.into(),
            controls: vec![
                Control {
                    id: "email".into(),
                    kind: ControlKind::Email,
                    label: "Contact email".into(),
                    required: true,
                    accepted_media_types: Vec::new(),
                },
                Control {
                    id: "cv".into(),
                    kind: ControlKind::File,
                    label: "Resume".into(),
                    required: true,
                    accepted_media_types: vec![MediaType::Pdf],
                },
                Control {
                    id: "submit".into(),
                    kind: ControlKind::Activate,
                    label: "Submit".into(),
                    required: false,
                    accepted_media_types: Vec::new(),
                },
            ],
            expires_at: now() + 90,
        };
        let choices = || {
            vec![
                Choice::Answer {
                    control_id: "email".into(),
                    value: "candidate@example.invalid".into(),
                },
                Choice::Document {
                    control_id: "cv".into(),
                    file_version_id: file_version_id.into(),
                },
            ]
        };
        assert_eq!(delivery::page_to_attach(root, &selection).unwrap(), APPLY);
        let route = delivery::hosted_route(root, &selection).unwrap();
        assert_eq!(route.page_url, APPLY);
        assert_eq!(route.destination, POST);
        let expected_packet = selection.packet.clone();
        let context_input = || PacketContextInput {
            goal_id: reference.goal_id,
            campaign_id: reference.campaign_id,
            assessment_id,
            packet: expected_packet.clone(),
        };
        let context = delivery::packet_context(root, context_input()).unwrap();
        assert_eq!(context.reference, Some(reference));
        assert_eq!(context.inspection_id, Some(inspection_id));
        assert_eq!(context.channel_review.unwrap()["authorizesSend"], false);
        assert!(context.status.attempt.is_none());
        let identity = current_inspection(root, reference, assessment_id, inspection_id)
            .unwrap()
            .identity;
        let check = |found| {
            crate::campaign::source_check::save_answer(root, &identity, now(), found);
        };
        use crate::campaign::source_check::Found;
        let code = |error| serde_json::to_value(error).unwrap()["code"].clone();
        for (found, reason) in [
            (Found::Closed, "vacancy_closed"),
            (Found::Changed, "vacancy_changed"),
        ] {
            check(found);
            let refused =
                ReviewedApplication::review(root, selection.clone(), form.clone(), choices())
                    .err()
                    .unwrap();
            assert_eq!(code(refused), reason);
            let refused = delivery::hosted_route(root, &selection).err().unwrap();
            assert_eq!(code(refused), reason);
            let refused = delivery::page_to_attach(root, &selection).err().unwrap();
            assert_eq!(code(refused), reason);
        }
        check(Found::Unchanged);
        // An excluded employer is refused when the form is opened, before
        // anything is typed, and again when the entries are reviewed.
        delivery::check_employer(root, &selection).unwrap();
        // The command which opens a form asks before it reaches the browser.
        #[cfg(target_os = "linux")]
        let open_form = || crate::companion_delivery_commands::open_code(root, &selection);
        #[cfg(target_os = "linux")]
        assert_ne!(open_form(), "employer_excluded");
        let vacancy =
            crate::campaign_document_packet::check(root, &selection.packet.clone().into())
                .unwrap()
                .unwrap()
                .source()
                .vacancy_id
                .clone();
        let excluded =
            crate::goal_agent::tests::exclude_employer_of(root, reference.goal_id, &vacancy);
        for refused in [
            delivery::check_employer(root, &selection).unwrap_err(),
            ReviewedApplication::review(root, selection.clone(), form.clone(), choices())
                .err()
                .unwrap(),
        ] {
            assert_eq!(
                serde_json::to_value(refused).unwrap()["code"],
                "employer_excluded"
            );
        }
        // With the posting closed as well, the excluded employer is named first.
        let named = || {
            [
                delivery::check_employer(root, &selection).unwrap_err(),
                ReviewedApplication::review(root, selection.clone(), form.clone(), choices())
                    .err()
                    .unwrap(),
                delivery::hosted_route(root, &selection).err().unwrap(),
                delivery::page_to_attach(root, &selection).err().unwrap(),
            ]
            .map(code)
        };
        check(Found::Closed);
        assert_eq!(named(), ["employer_excluded"; 4]);
        #[cfg(target_os = "linux")]
        assert_eq!(open_form(), "employer_excluded");
        // A vacancy check which finds the posting unchanged lifts no exclusion.
        check(Found::Unchanged);
        assert_eq!(
            code(
                ReviewedApplication::review(root, selection.clone(), form.clone(), choices())
                    .err()
                    .unwrap()
            ),
            "employer_excluded"
        );
        #[cfg(target_os = "linux")]
        assert_eq!(open_form(), "employer_excluded");
        crate::goal_agent::tests::allow_employer_again(root, reference.goal_id, excluded);
        #[cfg(target_os = "linux")]
        assert_ne!(open_form(), "employer_excluded");
        if journey == Journey::FilledForms {
            crate::goal_agent::tests::filled_forms::exercise(root, &selection, &form, &choices);
            return;
        }
        assert!(
            ReviewedApplication::review(root, selection.clone(), form.clone(), Vec::new()).is_err()
        );
        let session =
            ReviewedApplication::review(root, selection, form.clone(), choices()).unwrap();
        let review = session.view(root).unwrap();
        let grant = |request_id, expected_revision| Approval {
            request_id,
            attempt_id: review.attempt_id,
            expected_revision,
            review_digest: review.review_digest.to_owned(),
        };
        let mut stale = form.clone();
        stale.witness = Uuid::new_v4();
        assert!(
            session
                .place(
                    root,
                    &stale,
                    grant(Uuid::new_v4(), review.expected_revision),
                    |_| { panic!("changed witness reached the browser") }
                )
                .is_err()
        );
        check(Found::Closed);
        let refused = session
            .place(
                root,
                &form,
                grant(Uuid::new_v4(), review.expected_revision),
                |_| panic!("a closed posting reached the browser"),
            )
            .err()
            .unwrap();
        assert_eq!(code(refused), "vacancy_closed");
        check(Found::Unchanged);
        let goals = root.join("goals.sqlite3");
        let hidden = root.join("goals.hidden");
        let saved_state = || {
            delivery::status(root, reference.goal_id, review.attempt_id)
                .unwrap()
                .attempt
                .unwrap()
                .state
        };
        if journey == Journey::GoalsLostFillingIn {
            let mut written = 0;
            let request = grant(Uuid::new_v4(), review.expected_revision);
            let error = session
                .place(root, &form, request, |_| {
                    written += 1;
                    if written == 1 {
                        std::fs::rename(&goals, &hidden).unwrap();
                    }
                    written == 1
                })
                .err()
                .unwrap();
            assert_eq!(code(error), "write_outcome_unknown");
            assert_eq!(written, 2);
            std::fs::rename(&hidden, &goals).unwrap();
            assert_eq!(saved_state(), "placement_uncertain");
            return;
        }
        let place_id = Uuid::new_v4();
        let mut placements = 0;
        let placed = session
            .place(
                root,
                &form,
                grant(place_id, review.expected_revision),
                |item| {
                    placements += 1;
                    match item.disclosure {
                        Disclosure::Document { role, sha256, .. } => {
                            assert_eq!(*role, "cv");
                            assert_eq!(
                                item.bytes,
                                Some(b"%PDF-1.7\nSynthetic CV for the observed form".as_slice())
                            );
                            assert_eq!(
                                *sha256,
                                format!("{:x}", Sha256::digest(item.bytes.unwrap()))
                            );
                        }
                        Disclosure::Answer { value, .. } => {
                            assert_eq!(value, "candidate@example.invalid");
                            assert!(item.bytes.is_none());
                        }
                    }
                    true
                },
            )
            .unwrap();
        assert_eq!(placements, 2);
        assert_eq!(placed.attempt.unwrap().state, "placed");
        session
            .place(
                root,
                &form,
                grant(place_id, review.expected_revision),
                |_| panic!("placement replay reached the browser"),
            )
            .unwrap();
        crate::goal_agent::tests::before_submission(root, reference.goal_id, review.attempt_id);
        let send_id = Uuid::new_v4();
        let accepted = journey == Journey::Confirmed;
        if journey == Journey::GoalsLostSubmitting {
            let error = session
                .submit(
                    root,
                    &form,
                    grant(send_id, placed.revision),
                    |attempt, _| {
                        std::fs::rename(&goals, &hidden).unwrap();
                        Some(ProviderReceipt {
                            attempt_id: attempt,
                            provider_reference: "synthetic-acceptance".into(),
                        })
                    },
                )
                .err()
                .unwrap();
            assert_eq!(code(error), "write_outcome_unknown");
            std::fs::rename(&hidden, &goals).unwrap();
            assert_eq!(saved_state(), "confirmed");
            return;
        }
        if journey == Journey::ConfirmationNotSaved {
            // A reference which the record refuses. The form has left by then.
            let error = session
                .submit(
                    root,
                    &form,
                    grant(send_id, placed.revision),
                    |attempt, _| {
                        Some(ProviderReceipt {
                            attempt_id: attempt,
                            provider_reference: String::new(),
                        })
                    },
                )
                .err()
                .unwrap();
            assert_eq!(code(error), "write_outcome_unknown");
            assert_eq!(saved_state(), "uncertain");
            return;
        }
        let sent = session
            .submit(
                root,
                &form,
                grant(send_id, placed.revision),
                |attempt, disclosures| {
                    assert_eq!(attempt, review.attempt_id);
                    assert_eq!(disclosures.len(), 2);
                    crate::goal_agent::tests::provider_reached();
                    Some(ProviderReceipt {
                        attempt_id: if accepted { attempt } else { Uuid::new_v4() },
                        provider_reference: "synthetic-acceptance".into(),
                    })
                },
            )
            .unwrap();
        let observed = if accepted { "confirmed" } else { "uncertain" };
        assert_eq!(sent.attempt.unwrap().state, observed);
        let cold = delivery::packet_context(root, context_input()).unwrap();
        let cold_attempt = cold.status.attempt.unwrap();
        assert_eq!(cold_attempt.state, observed);
        assert_eq!(cold_attempt.documents.len(), 1);
        assert_eq!(cold_attempt.documents[0].file_version_id, file_version_id);
        assert_eq!(cold_attempt.documents[0].filename, "synthetic.pdf");
        assert_eq!(
            delivery::status(root, reference.goal_id, review.attempt_id)
                .unwrap()
                .attempt
                .unwrap()
                .state,
            observed
        );
        assert_eq!(
            session
                .submit(root, &form, grant(send_id, placed.revision), |_, _| {
                    panic!("submission replay reached the browser")
                })
                .unwrap()
                .attempt
                .unwrap()
                .state,
            observed
        );
        open(root, false)
            .unwrap()
            .unwrap()
            .execute(
                "UPDATE campaigns SET revision=2 WHERE id=?1",
                [reference.campaign_id.to_string()],
            )
            .unwrap();
        let archived = delivery::packet_context(root, context_input()).unwrap();
        assert!(archived.reference.is_none());
        assert!(archived.inspection_id.is_none());
        assert_eq!(archived.status.attempt.unwrap().state, observed);
    }

    fn exercise_official_channel(delivery: Option<Journey>) {
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let (reference, assessment_id) = saved_job(root, &LEVER_JOB).await;
            let campaign_id = reference.campaign_id;
            let selection = json!({"version":1,"reference":reference,"assessmentId":assessment_id});
            let reviewed = review(root, selection.to_string().as_bytes()).unwrap();
            assert_eq!(reviewed["identity"]["authority"], "lever");
            assert_eq!(reviewed["destination"], APPLY.split_once('?').unwrap().0);
            assert!(!reviewed.to_string().contains("source=official"));
            assert_eq!(reviewed["authorizesSend"], false);
            let mut foreign = selection.clone();
            foreign["reference"]["goalId"] = json!(Uuid::new_v4());
            assert!(review(root, foreign.to_string().as_bytes()).is_err());
            let mut wrong_assessment = selection.clone();
            wrong_assessment["assessmentId"] = json!(Uuid::new_v4());
            assert!(review(root, wrong_assessment.to_string().as_bytes()).is_err());
            let mut start = selection.clone();
            start["requestId"] = json!(Uuid::new_v4());
            start["reviewDigest"] = reviewed["reviewDigest"].clone();
            let Admission::Ready(lease) = admit(root, start.to_string().as_bytes()).unwrap() else {
                panic!("expected one inspection")
            };
            assert!(matches!(
                admit(root, start.to_string().as_bytes()).unwrap(),
                Admission::Existing(_)
            ));
            assert_eq!(claim_navigation(root, &lease).unwrap(), APPLY);
            assert!(claim_navigation(root, &lease).is_err());
            let settled = finish(root, *lease, Outcome::Ambiguous, None).unwrap();
            let mut lookup = selection;
            lookup["requestId"] = start["requestId"].clone();
            let reopened = status(root, lookup.to_string().as_bytes()).unwrap();
            assert_eq!(reopened, serde_json::to_value(settled).unwrap());
            assert_eq!(reopened["status"], "ambiguous");
            assert_eq!(reopened["authorizesSend"], false);
            assert!(reopened["form"].is_null());
            let withheld = serde_json::from_value(lookup["requestId"].clone()).unwrap();
            assert!(current_inspection(root, reference, assessment_id, withheld).is_err());

            let inspection_id = Uuid::new_v4();
            start["requestId"] = json!(inspection_id);
            let Admission::Ready(lease) = admit(root, start.to_string().as_bytes()).unwrap() else {
                panic!("expected a new synthetic inspection")
            };
            assert_eq!(claim_navigation(root, &lease).unwrap(), APPLY);
            let form: Form = serde_json::from_value(json!({"action":POST,"fields":[
                {"kind":"email","required":true},{"kind":"file","required":true}]}))
            .unwrap();
            finish(root, *lease, Outcome::Observed, Some(form)).unwrap();
            let current =
                current_inspection(root, reference, assessment_id, inspection_id).unwrap();
            assert_eq!(
                current.destination_digest,
                format!("{:x}", Sha256::digest(POST.as_bytes()))
            );
            assert_ne!(
                current.destination_digest,
                format!("{:x}", Sha256::digest(APPLY.as_bytes()))
            );
            assert_eq!(current.passive_digest.len(), 64);
            assert!(
                current
                    == current_inspection(root, reference, assessment_id, inspection_id).unwrap()
            );
            assert!(current_inspection(root, reference, Uuid::new_v4(), inspection_id).is_err());
            exercise_bound_claim(root, current, delivery);
            let db = open(root, false).unwrap().unwrap();
            db.execute(
                "UPDATE campaigns SET revision=2 WHERE id=?1",
                [campaign_id.to_string()],
            )
            .unwrap();
            assert!(current_inspection(root, reference, assessment_id, inspection_id).is_err());
        });
    }
}
