use crate::{
    goal_store::GoalStore,
    provider_connection_commands::CATALOG,
    store_file::{StoreFile, directory_exists},
    vacancy_assessment::matching::MatchingPlan,
};
pub use provider_connections::discovery::{DiscoveryOutcome as DiscoveryResult, Lead};
mod job_posting;
pub(crate) mod matching;
pub mod retained_browser;
mod verify;
mod worker;

use provider_connections::{
    config::{CatalogState, ProviderStore},
    discovery::{
        self, DiscoveryRequest, ObservedUsage, PartialReason, RejectionReason, SearchBudget,
    },
    discovery_diagnostics::{EnvelopeState, IncompleteReason, ProviderStatus, ResponseDiagnostic},
    vault::SystemVault,
};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    net::IpAddr,
    path::Path,
    time::Duration,
};
use time::OffsetDateTime;
use uuid::Uuid;

const FILE: &str = "campaigns.sqlite3";
const APPLICATION_ID: i64 = 1263752014;
const MAX_INPUT: u64 = 32 * 1024;
const SCHEMA: &str = "
CREATE TABLE campaigns(id TEXT PRIMARY KEY, revision INTEGER NOT NULL, plan TEXT NOT NULL, next_due INTEGER NOT NULL, used INTEGER NOT NULL CHECK(used >= 0)) STRICT;
CREATE TABLE reviews(digest TEXT PRIMARY KEY, campaign TEXT NOT NULL, revision INTEGER NOT NULL, plan TEXT NOT NULL) STRICT;
CREATE TABLE requests(id TEXT PRIMARY KEY, digest TEXT NOT NULL, receipt TEXT NOT NULL) STRICT;
CREATE TABLE attempts(id TEXT PRIMARY KEY, campaign TEXT NOT NULL REFERENCES campaigns(id), revision INTEGER NOT NULL, due INTEGER NOT NULL, started INTEGER NOT NULL, status TEXT NOT NULL CHECK(status IN ('claimed', 'completed', 'unavailable', 'invalid_response', 'uncertain')), evidence TEXT NOT NULL, UNIQUE(campaign, revision, due)) STRICT;
CREATE INDEX open_attempts ON attempts(campaign) WHERE status IN ('claimed', 'uncertain');";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    InvalidRequest,
    GoalUnavailable,
    ConnectionUnavailable,
    StaleRevision,
    RequestConflict,
    ReviewUnavailable,
    UncertainAttempt,
    StoreUnavailable,
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Plan {
    pub goal_id: Uuid,
    pub connection_id: Uuid,
    pub connection_generation: Uuid,
    pub query: String,
    pub allowed_domains: Vec<String>,
    pub max_candidates: u8,
    pub interval_minutes: u16,
    pub max_runs: u8,
    pub expires_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) matching: Option<MatchingPlan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_budget: Option<SearchBudget>,
}

impl Plan {
    fn effective_search_budget(&self) -> SearchBudget {
        self.search_budget.unwrap_or_default()
    }
}

#[derive(Debug)]
pub struct Discovery {
    pub operation_id: Uuid,
    pub plan: Plan,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Evidence {
    leads: Vec<Lead>,
    model: Option<String>,
    usage: Option<Usage>,
    #[serde(default)]
    rejection: Option<Rejection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    discovery_diagnostic: Option<ResponseDiagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lead_rejection: Option<LeadRejection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    partial: Option<PartialAdmission>,
    #[serde(default)]
    postings: Vec<verify::Receipt>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum LeadRejection {
    CampaignScopeOrLimit,
    ResponseEnvelope,
    EnvelopeUnverified,
    Citation,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PartialAdmission {
    reason: PartialReason,
    search_budget: SearchBudget,
}

impl Evidence {
    fn outcome<'a>(&self, stored: &'a str) -> &'a str {
        match stored {
            "claimed" => "uncertain",
            "unavailable" if self.rejection.is_some() => "rejected",
            "completed" if self.partial.is_some() => "partial",
            state => state,
        }
    }

    fn prior_response_rejection(&self) -> Option<LeadRejection> {
        response_rejection(self.discovery_diagnostic.as_ref(), self.partial)
    }
}

fn response_rejection(
    diagnostic: Option<&ResponseDiagnostic>,
    partial: Option<PartialAdmission>,
) -> Option<LeadRejection> {
    let Some(diagnostic) = diagnostic else {
        return Some(LeadRejection::EnvelopeUnverified);
    };
    if diagnostic.provider_status != ProviderStatus::Completed
        || diagnostic.envelope_state == Some(EnvelopeState::Conflict)
        || diagnostic.provider_error_present
        || diagnostic.incomplete_reason != IncompleteReason::Missing
    {
        return Some(LeadRejection::ResponseEnvelope);
    }
    if partial.is_none() && diagnostic.counts.malformed_urls > 0 {
        return Some(LeadRejection::Citation);
    }
    let allowed = match partial {
        Some(admission) => {
            let budget = admission.search_budget;
            budget.valid()
                && diagnostic.partial_allows_source_read(admission.reason, budget.max_web_calls)
                && diagnostic
                    .usage
                    .as_ref()
                    .is_none_or(|usage| usage.output_tokens <= u64::from(budget.max_output_tokens))
        }
        None => diagnostic.envelope_allows_source_read(),
    };
    (!allowed).then_some(LeadRejection::EnvelopeUnverified)
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Rejection {
    Authentication,
    AccessDenied,
    RateLimited,
    RequestRejected,
}

impl From<RejectionReason> for Rejection {
    fn from(reason: RejectionReason) -> Self {
        match reason {
            RejectionReason::Authentication => Self::Authentication,
            RejectionReason::AccessDenied => Self::AccessDenied,
            RejectionReason::RateLimited => Self::RateLimited,
            RejectionReason::RequestRejected => Self::RequestRejected,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Usage {
    input_tokens: u64,
    output_tokens: u64,
    total_tokens: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Review {
    version: u8,
    request_id: Uuid,
    campaign_id: Uuid,
    expected_revision: i64,
    goal_id: Uuid,
    connection_id: Uuid,
    connection_generation: Uuid,
    query: String,
    allowed_domains: Vec<String>,
    max_candidates: u8,
    interval_minutes: u16,
    max_runs: u8,
    expires_at: i64,
    matching: Option<MatchingPlan>,
    search_budget: Option<SearchBudget>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Authorize {
    version: u8,
    request_id: Uuid,
    campaign_id: Uuid,
    expected_revision: i64,
    review_digest: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Status {
    version: u8,
    campaign_id: Option<Uuid>,
    #[serde(default)]
    include_choices: bool,
    goal_after_id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunDue {
    version: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SavedPosting {
    version: u8,
    campaign_id: Uuid,
    operation_id: Uuid,
    verification_id: Uuid,
}

#[derive(Clone, Copy)]
pub enum Command {
    Review,
    Authorize,
    RunDue,
    Status,
    VerifyLead,
    Posting,
    ReviewCompanionRead,
    CompanionReadStatus,
    ReviewAutoCompanionRead,
    AuthorizeAutoCompanionRead,
    ControlAutoCompanionRead,
    AutoCompanionGrantStatus,
    Control,
    Assess,
    AssessSemantic,
    Assessment,
    Eligibility,
    AdoptVacancy,
}

impl Command {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "review" => Some(Self::Review),
            "authorize" => Some(Self::Authorize),
            "run-due" => Some(Self::RunDue),
            "status" => Some(Self::Status),
            "verify-lead" => Some(Self::VerifyLead),
            "posting" => Some(Self::Posting),
            "review-companion-read" => Some(Self::ReviewCompanionRead),
            "companion-read-status" => Some(Self::CompanionReadStatus),
            "review-auto-companion-read" => Some(Self::ReviewAutoCompanionRead),
            "authorize-auto-companion-read" => Some(Self::AuthorizeAutoCompanionRead),
            "control-auto-companion-read" => Some(Self::ControlAutoCompanionRead),
            "auto-companion-grant-status" => Some(Self::AutoCompanionGrantStatus),
            "control" => Some(Self::Control),
            "assess" => Some(Self::Assess),
            "assess-semantic" => Some(Self::AssessSemantic),
            "assessment" => Some(Self::Assessment),
            "eligibility" => Some(Self::Eligibility),
            "adopt-vacancy" => Some(Self::AdoptVacancy),
            _ => None,
        }
    }
}

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

fn database_error(_: rusqlite::Error) -> Error {
    Error::StoreUnavailable
}

fn read<T: DeserializeOwned>(input: impl Read) -> Result<T> {
    let mut bytes = Vec::new();
    input
        .take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::InvalidRequest)?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err(Error::InvalidRequest);
    }
    serde_json::from_slice(&bytes).map_err(|_| Error::InvalidRequest)
}

fn wire(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| Error::StoreUnavailable)
}

fn stored<T: DeserializeOwned>(value: &str) -> Result<T> {
    serde_json::from_str(value).map_err(|_| Error::StoreUnavailable)
}

fn digest(value: &impl Serialize) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(wire(value)?.as_bytes())))
}

fn open(root: &Path, create: bool) -> Result<Option<Connection>> {
    let unavailable = Error::StoreUnavailable;
    if !directory_exists(root).map_err(|_| unavailable)? {
        return if create { Err(unavailable) } else { Ok(None) };
    }
    let path = root.join(FILE);
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() && meta.len() >= 100 => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            for suffix in ["-wal", "-shm", "-journal"] {
                if !matches!(fs::symlink_metadata(root.join(format!("{FILE}{suffix}"))),
                    Err(error) if error.kind() == io::ErrorKind::NotFound)
                {
                    return Err(unavailable);
                }
            }
            if !create {
                return Ok(None);
            }
            let temp = tempfile::Builder::new()
                .prefix(".campaigns-init-")
                .tempfile_in(root)
                .map_err(|_| unavailable)?
                .into_temp_path();
            let connection = Connection::open_with_flags(&temp, flags).map_err(database_error)?;
            connection.execute_batch(SCHEMA).map_err(database_error)?;
            connection
                .pragma_update(None, "application_id", APPLICATION_ID)
                .map_err(database_error)?;
            connection
                .pragma_update(None, "user_version", 1_i64)
                .map_err(database_error)?;
            connection.close().map_err(|_| unavailable)?;
            match temp.persist_noclobber(&path) {
                Ok(_) => {}
                Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err(unavailable),
            }
        }
        _ => return Err(unavailable),
    }
    let file = StoreFile::bind(root, FILE, true).map_err(|_| unavailable)?;
    #[cfg(not(unix))]
    file.rollback_header(false).map_err(|_| unavailable)?;
    let connection = Connection::open_with_flags(path, flags).map_err(database_error)?;
    #[cfg(unix)]
    file.rollback_header(&connection, false)
        .map_err(|_| unavailable)?;
    file.recheck().map_err(|_| unavailable)?;
    connection
        .busy_timeout(Duration::from_secs(2))
        .map_err(database_error)?;
    connection
        .execute_batch("PRAGMA foreign_keys=ON;PRAGMA synchronous=EXTRA;PRAGMA trusted_schema=OFF;")
        .map_err(database_error)?;
    let (application_id, version, mode): (i64, i64, String) = connection.query_row(
        "SELECT application_id,user_version,journal_mode FROM pragma_application_id,pragma_user_version,pragma_journal_mode",
        [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).map_err(database_error)?;
    let mut expected = SCHEMA
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if version >= 2 {
        expected.push(worker::CONTROL_SCHEMA);
    }
    if version == 3 {
        expected.push(worker::REVOCATION_SCHEMA);
    }
    expected.sort_unstable();
    let actual = connection.prepare(
        "SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL AND name NOT GLOB 'sqlite_*' ORDER BY sql",
    ).and_then(|mut q| q.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(database_error)?;
    if application_id != APPLICATION_ID
        || !matches!(version, 1..=3)
        || mode != "delete"
        || actual != expected
    {
        return Err(unavailable);
    }
    Ok(Some(connection))
}

fn ids(version: u8, ids: &[Uuid]) -> Result<()> {
    if version != 1 || ids.iter().any(|id| id.get_version_num() != 4) {
        return Err(Error::InvalidRequest);
    }
    Ok(())
}

fn domain(value: &str) -> bool {
    value.len() <= 253
        && value.contains('.')
        && value.parse::<IpAddr>().is_err()
        && ![".localhost", ".local", ".internal", ".invalid", ".onion"]
            .iter()
            .any(|s| value.ends_with(s))
        && value.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
        && value
            .rsplit('.')
            .next()
            .is_some_and(|s| s.bytes().any(|c| c.is_ascii_lowercase()))
}

fn plan(input: Review) -> Result<(Uuid, Uuid, i64, Plan)> {
    ids(
        input.version,
        &[
            input.request_id,
            input.campaign_id,
            input.goal_id,
            input.connection_id,
            input.connection_generation,
        ],
    )?;
    let query = input.query.trim().to_owned();
    let mut domains = input
        .allowed_domains
        .into_iter()
        .map(|s| s.to_ascii_lowercase())
        .collect::<Vec<_>>();
    domains.sort_unstable();
    if input.expected_revision < 0
        || query.is_empty()
        || query.chars().count() > 300
        || query.chars().any(|c| c.is_control())
        || domains.len() > 10
        || !domains.iter().all(|s| domain(s))
        || domains.windows(2).any(|s| s[0] == s[1])
        || !(1..=20).contains(&input.max_candidates)
        || !(1..=1440).contains(&input.interval_minutes)
        || !(1..=64).contains(&input.max_runs)
        || input
            .matching
            .as_ref()
            .is_some_and(|matching| !matching.validate())
        || !input.search_budget.unwrap_or_default().valid()
    {
        return Err(Error::InvalidRequest);
    }
    Ok((
        input.request_id,
        input.campaign_id,
        input.expected_revision,
        Plan {
            goal_id: input.goal_id,
            connection_id: input.connection_id,
            connection_generation: input.connection_generation,
            query,
            allowed_domains: domains,
            max_candidates: input.max_candidates,
            interval_minutes: input.interval_minutes,
            max_runs: input.max_runs,
            expires_at: input.expires_at,
            matching: input.matching,
            search_budget: input.search_budget,
        },
    ))
}

fn binding(root: &Path, plan: &Plan) -> Result<()> {
    GoalStore::new(root)
        .get_existing_goal(&plan.goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let catalog = root.join(CATALOG);
    if ProviderStore::read_catalog_state(&catalog) != Ok(CatalogState::CurrentOrAbsent) {
        return Err(Error::ConnectionUnavailable);
    }
    let status =
        ProviderStore::read_snapshot(&catalog).map_err(|_| Error::ConnectionUnavailable)?;
    if !status.iter().any(|row| {
        row.id == plan.connection_id
            && row.generation == plan.connection_generation
            && row.kind == "apiKey"
    }) {
        return Err(Error::ConnectionUnavailable);
    }
    Ok(())
}

fn review_binding(root: &Path, plan: &Plan) -> Result<()> {
    binding(root, plan)?;
    matching::check_model(root, plan)
}

fn replay(tx: &Transaction<'_>, id: Uuid, wanted: &str) -> Result<Option<Value>> {
    let saved: Option<(String, String)> = tx
        .query_row(
            "SELECT digest,receipt FROM requests WHERE id=?1",
            [id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    match saved {
        None => Ok(None),
        Some((digest, receipt)) if digest == wanted => stored(&receipt).map(Some),
        Some(_) => Err(Error::RequestConflict),
    }
}

fn record(tx: Transaction<'_>, id: Uuid, hash: &str, receipt: Value) -> Result<Value> {
    tx.execute(
        "INSERT INTO requests VALUES(?1,?2,?3)",
        params![id.to_string(), hash, wire(&receipt)?],
    )
    .map_err(database_error)?;
    tx.commit().map_err(database_error)?;
    Ok(receipt)
}

fn revision(tx: &Transaction<'_>, campaign: Uuid, expected: i64) -> Result<()> {
    let current: Option<i64> = tx
        .query_row(
            "SELECT revision FROM campaigns WHERE id=?1",
            [campaign.to_string()],
            |r| r.get(0),
        )
        .optional()
        .map_err(database_error)?;
    if current.unwrap_or(0) == expected {
        Ok(())
    } else {
        Err(Error::StaleRevision)
    }
}

fn review(
    root: &Path,
    input: Review,
    at: i64,
    check_binding: impl FnOnce(&Path, &Plan) -> Result<()>,
) -> Result<Value> {
    let (request, campaign, expected, plan) = plan(input)?;
    let hash = digest(&("review", campaign, expected, &plan))?;
    let mut db = open(root, true)?.ok_or(Error::StoreUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(receipt) = replay(&tx, request, &hash)? {
        return Ok(receipt);
    }
    if plan.expires_at <= at || plan.expires_at > at + 31 * 86400 {
        return Err(Error::InvalidRequest);
    }
    revision(&tx, campaign, expected)?;
    check_binding(root, &plan)?;
    tx.execute(
        "INSERT OR IGNORE INTO reviews VALUES(?1,?2,?3,?4)",
        params![hash, campaign.to_string(), expected, wire(&plan)?],
    )
    .map_err(database_error)?;
    record(
        tx,
        request,
        &hash,
        json!({"version":1,"status":"review","campaignId":campaign,
        "revision":expected,"reviewDigest":hash,"plan":plan,
        "effectiveSearchBudget":plan.effective_search_budget()}),
    )
}

fn authorize(
    root: &Path,
    input: Authorize,
    at: i64,
    check_binding: impl FnOnce(&Path, &Plan) -> Result<()>,
) -> Result<Value> {
    ids(input.version, &[input.request_id, input.campaign_id])?;
    if input.expected_revision < 0
        || input.review_digest.len() != 64
        || !input
            .review_digest
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(Error::InvalidRequest);
    }
    let hash = digest(&(
        "authorize",
        input.campaign_id,
        input.expected_revision,
        &input.review_digest,
    ))?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(receipt) = replay(&tx, input.request_id, &hash)? {
        return Ok(receipt);
    }
    revision(&tx, input.campaign_id, input.expected_revision)?;

    let unsettled: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM attempts WHERE campaign=?1 AND status IN ('claimed','uncertain'))",
        [input.campaign_id.to_string()],
        |row| row.get(0),
    ).map_err(database_error)?;
    if unsettled {
        return Err(Error::UncertainAttempt);
    }
    let text: String = tx
        .query_row(
            "SELECT plan FROM reviews WHERE digest=?1 AND campaign=?2 AND revision=?3",
            params![
                input.review_digest,
                input.campaign_id.to_string(),
                input.expected_revision
            ],
            |r| r.get(0),
        )
        .optional()
        .map_err(database_error)?
        .ok_or(Error::ReviewUnavailable)?;
    let approved: Plan = stored(&text)?;
    if approved.expires_at <= at
        || !approved.effective_search_budget().valid()
        || input.review_digest
            != digest(&(
                "review",
                input.campaign_id,
                input.expected_revision,
                &approved,
            ))?
    {
        return Err(Error::ReviewUnavailable);
    }
    check_binding(root, &approved)?;
    let next = input
        .expected_revision
        .checked_add(1)
        .ok_or(Error::StoreUnavailable)?;
    tx.execute("INSERT INTO campaigns VALUES(?1,?2,?3,?4,0)
        ON CONFLICT(id) DO UPDATE SET revision=excluded.revision, plan=excluded.plan, next_due=excluded.next_due, used=0",
        params![input.campaign_id.to_string(), next, text, at]).map_err(database_error)?;
    tx.execute(
        "DELETE FROM reviews WHERE campaign=?1 AND revision=?2",
        params![input.campaign_id.to_string(), input.expected_revision],
    )
    .map_err(database_error)?;
    record(
        tx,
        input.request_id,
        &hash,
        json!({"version":1,"status":"authorized","campaignId":input.campaign_id,
        "revision":next,"nextDue":at}),
    )
}

fn status(root: &Path, input: Status, at: i64) -> Result<Value> {
    let ids_to_check = input.campaign_id.as_slice();
    ids(input.version, ids_to_check)?;
    ids(input.version, input.goal_after_id.as_slice())?;
    if input.goal_after_id.is_some() && !input.include_choices {
        return Err(Error::InvalidRequest);
    }
    let mut rows = Vec::new();
    if let Some(mut db) = open(root, false)? {
        let tx = db.transaction().map_err(database_error)?;
        let mut query = tx.prepare("SELECT id,revision,plan,next_due,used,
            EXISTS(SELECT 1 FROM attempts WHERE campaign=campaigns.id AND status IN ('claimed','uncertain'))
            FROM campaigns WHERE (?1 IS NULL OR id=?1) ORDER BY next_due,id LIMIT 20").map_err(database_error)?;
        let mapped = query
            .query_map([input.campaign_id.map(|id| id.to_string())], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, u8>(4)?,
                    r.get::<_, bool>(5)?,
                ))
            })
            .map_err(database_error)?;
        for row in mapped {
            let (id, revision, plan, due, used, uncertain) = row.map_err(database_error)?;
            let plan: Plan = stored(&plan)?;
            let mut query = tx
                .prepare(
                    "SELECT id,revision,started,status,evidence FROM attempts
                WHERE campaign=?1 ORDER BY started DESC,rowid DESC LIMIT 5",
                )
                .map_err(database_error)?;
            let attempts = query
                .query_map([&id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                })
                .map_err(database_error)?;
            let attempts = attempts
                .map(|attempt| {
                    let (id, revision, at, status, evidence) = attempt.map_err(database_error)?;
                    let evidence: Evidence = stored(&evidence)?;
                    let scope = evidence.outcome(&status);
                    let prior_rejection = if status == "completed" {
                        evidence.prior_response_rejection()
                    } else {
                        None
                    };
                    let verified = evidence.postings.iter().map(verify::Receipt::view).collect::<Vec<_>>();
                    let (leads, postings, historical_postings) = if prior_rejection.is_some() {
                        (&[][..], Vec::new(), verified)
                    } else {
                        (evidence.leads.as_slice(), verified, Vec::new())
                    };
                    let lead_rejection = prior_rejection.or(evidence.lead_rejection);
                    Ok(json!({
                        "operationId": id, "revision": revision, "startedAt": at, "status": scope,
                        "leads": leads, "model": evidence.model, "usage": evidence.usage,
                        "rejection": evidence.rejection, "discoveryDiagnostic": evidence.discovery_diagnostic,
                        "leadRejection": lead_rejection,
                        "partialReason": evidence.partial.map(|value| value.reason),
                        "admittedSearchBudget": evidence.partial.map(|value| value.search_budget),
                        "postings": postings,
                        "historicalPostings": historical_postings
                    }))
                })
                .collect::<Result<Vec<_>>>()?;
            let state = if uncertain {
                "uncertain"
            } else if plan.expires_at <= at {
                "expired"
            } else if used >= plan.max_runs {
                "budget_exhausted"
            } else {
                "active"
            };
            rows.push(
                json!({"campaignId":id,"revision":revision,"plan":plan,"nextDue":due,
                "used":used,"status":state,"attempts":attempts,
                "effectiveSearchBudget":plan.effective_search_budget()}),
            );
        }
    }
    let mut reply = json!({"version":1,"status":"ok","campaigns":rows});
    if input.include_choices {
        let cursor = input.goal_after_id.map(|id| id.to_string());
        let goals = GoalStore::new(root)
            .list_saved_goals(cursor.as_deref())
            .map_err(|_| Error::GoalUnavailable)?;
        let catalog = root.join(CATALOG);
        if ProviderStore::read_catalog_state(&catalog) != Ok(CatalogState::CurrentOrAbsent) {
            return Err(Error::ConnectionUnavailable);
        }
        let connections = ProviderStore::read_snapshot(&catalog)
            .map_err(|_| Error::ConnectionUnavailable)?
            .into_iter()
            .filter(|row| row.kind == "apiKey")
            .take(20)
            .map(|row| json!({"id": row.id,"generation":row.generation,"model":row.model}))
            .collect::<Vec<_>>();
        reply["choices"] =
            json!({"goals":goals.goals,"nextGoalId":goals.next_goal_id,"connections":connections});
    }
    Ok(reply)
}

struct Claim {
    id: Uuid,
    campaign: String,
    revision: i64,
    plan: Plan,
}

fn claim(root: &Path, at: i64) -> Result<Option<Claim>> {
    let Some(mut db) = open(root, false)? else {
        return Ok(None);
    };
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let filter = worker::claim_filter(&tx)?;
    let row: Option<(String, i64, String, i64)> = tx.query_row(
        &format!("SELECT id,revision,plan,next_due FROM campaigns WHERE next_due<=?1
        AND json_extract(plan,'$.expiresAt')>?1 AND used<json_extract(plan,'$.maxRuns')
        AND NOT EXISTS(SELECT 1 FROM attempts WHERE campaign=campaigns.id AND status IN ('claimed','uncertain'))
        {filter} ORDER BY next_due,id LIMIT 1"), [at], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))
    ).optional().map_err(database_error)?;
    let Some((campaign, revision, raw, due)) = row else {
        return Ok(None);
    };
    let id = Uuid::new_v4();
    let plan: Plan = stored(&raw)?;
    if !plan.effective_search_budget().valid() {
        return Err(Error::StoreUnavailable);
    }
    tx.execute(
        "INSERT INTO attempts VALUES(?1,?2,?3,?4,?5,'claimed',?6)",
        params![
            id.to_string(),
            campaign,
            revision,
            due,
            at,
            wire(&Evidence::default())?
        ],
    )
    .map_err(database_error)?;
    tx.execute(
        "UPDATE campaigns SET next_due=?2, used=used+1 WHERE id=?1",
        params![campaign, at + i64::from(plan.interval_minutes) * 60],
    )
    .map_err(database_error)?;
    tx.commit().map_err(database_error)?;
    Ok(Some(Claim {
        id,
        campaign,
        revision,
        plan,
    }))
}

fn lead_is_valid(lead: &Lead, plan: &Plan) -> bool {
    if lead.title.trim().is_empty()
        || lead.title.len() > 512
        || lead.title.chars().any(char::is_control)
        || lead.source_url.len() > 2048
    {
        return false;
    }
    let Ok(url) = reqwest::Url::parse(&lead.source_url) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && domain(host)
        && (plan.allowed_domains.is_empty()
            || plan.allowed_domains.iter().any(|item| {
                host == item
                    || host
                        .strip_suffix(item)
                        .is_some_and(|prefix| prefix.ends_with('.'))
            }))
}

fn candidate_evidence(
    claim: &Claim,
    leads: Vec<Lead>,
    model: String,
    usage: Option<ObservedUsage>,
    diagnostic: ResponseDiagnostic,
    partial: Option<PartialAdmission>,
) -> (&'static str, Evidence) {
    let rejection = response_rejection(Some(&diagnostic), partial).or_else(|| {
        let mut unique = std::collections::BTreeSet::new();
        let valid = leads.len() <= usize::from(claim.plan.max_candidates)
            && leads.iter().all(|lead| {
                lead_is_valid(lead, &claim.plan) && unique.insert(lead.source_url.clone())
            });
        (!valid).then_some(LeadRejection::CampaignScopeOrLimit)
    });
    let mut evidence = Evidence {
        discovery_diagnostic: Some(diagnostic),
        lead_rejection: rejection,
        ..Evidence::default()
    };
    if rejection.is_some() {
        return ("invalid_response", evidence);
    }
    evidence.leads = leads;
    evidence.model = Some(model);
    evidence.usage = usage.map(|usage| Usage {
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        total_tokens: usage.total_tokens,
    });
    evidence.partial = partial;
    ("completed", evidence)
}

fn finish(root: &Path, claim: Claim, result: DiscoveryResult) -> Result<Value> {
    let (status, evidence) = match result {
        DiscoveryResult::Completed {
            leads,
            model,
            usage,
            diagnostic,
        } => candidate_evidence(&claim, leads, model, usage, diagnostic, None),
        DiscoveryResult::Partial {
            leads,
            model,
            usage,
            diagnostic,
            reason,
        } => {
            let partial = PartialAdmission {
                reason,
                search_budget: claim.plan.effective_search_budget(),
            };
            candidate_evidence(&claim, leads, model, usage, diagnostic, Some(partial))
        }
        DiscoveryResult::InvalidResponse { diagnostic } => (
            "invalid_response",
            Evidence {
                discovery_diagnostic: Some(diagnostic),
                ..Evidence::default()
            },
        ),
        DiscoveryResult::NotDispatched => ("unavailable", Evidence::default()),
        DiscoveryResult::Rejected { reason } => (
            "unavailable",
            Evidence {
                rejection: Some(reason.into()),
                ..Evidence::default()
            },
        ),
        DiscoveryResult::Uncertain => ("uncertain", Evidence::default()),
    };
    let db = open(root, false)?.ok_or(Error::StoreUnavailable)?;
    if db
        .execute(
            "UPDATE attempts SET status=?2,evidence=?3 WHERE id=?1 AND status='claimed'",
            params![claim.id.to_string(), status, wire(&evidence)?],
        )
        .map_err(database_error)?
        != 1
    {
        return Err(Error::StoreUnavailable);
    }
    let display_status = evidence.outcome(status);
    Ok(
        json!({"version":1,"status":display_status,"campaignId":claim.campaign,
        "revision":claim.revision,"operationId":claim.id,"leads":evidence.leads,
        "model":evidence.model,"usage":evidence.usage,"rejection":evidence.rejection,
        "discoveryDiagnostic":evidence.discovery_diagnostic,"leadRejection":evidence.lead_rejection,
        "partialReason":evidence.partial.map(|value| value.reason),
        "admittedSearchBudget":evidence.partial.map(|value| value.search_budget)}),
    )
}

async fn run_due<F>(
    root: &Path,
    input: RunDue,
    clock: impl Fn() -> i64,
    check_binding: impl FnOnce(&Path, &Plan) -> Result<()>,
    discover: impl FnOnce(Discovery) -> F,
) -> Result<Value>
where
    F: Future<Output = DiscoveryResult>,
{
    ids(input.version, &[])?;
    let Some(claim) = claim(root, clock())? else {
        return Ok(json!({"version":1,"status":"idle"}));
    };
    let result = if check_binding(root, &claim.plan).is_ok() && clock() < claim.plan.expires_at {
        discover(Discovery {
            operation_id: claim.id,
            plan: claim.plan.clone(),
        })
        .await
    } else {
        DiscoveryResult::NotDispatched
    };
    finish(root, claim, result)
}

/// Use the configured native connector after the caller has reserved an occurrence.
pub async fn production_discovery(root: &Path, work: Discovery) -> DiscoveryResult {
    let catalog = root.join(CATALOG);
    if !matches!(fs::symlink_metadata(&catalog), Ok(metadata) if metadata.is_file()) {
        return DiscoveryResult::NotDispatched;
    }
    let Ok(store) = ProviderStore::open(&catalog) else {
        return DiscoveryResult::NotDispatched;
    };
    let vault = SystemVault::default();
    let search_budget = work.plan.effective_search_budget();
    discovery::discover(
        &store,
        &vault,
        DiscoveryRequest {
            operation_id: work.operation_id,
            connection_id: work.plan.connection_id,
            connection_generation: work.plan.connection_generation,
            query: work.plan.query,
            allowed_domains: work.plan.allowed_domains,
            max_candidates: u16::from(work.plan.max_candidates),
            search_budget,
        },
    )
    .await
}

/// Hold the campaign snapshot while a native consumer binds its own packet or claim.
pub(crate) fn with_eligible_vacancy<T>(
    root: &Path,
    campaign_id: Uuid,
    assessment_id: Uuid,
    use_eligibility: impl FnOnce(
        &crate::vacancy_assessment::matching::Eligibility,
        &crate::vacancy_assessment::official_observation::OfficialObservation,
    ) -> Result<T>,
) -> Result<T> {
    ids(1, &[campaign_id, assessment_id])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let (eligibility, observation) =
        matching::eligible_source(root, &tx, campaign_id, assessment_id, now())?;
    use_eligibility(&eligibility, &observation)
}

/// Run the same closed request from an installed CLI or a native caller.
pub async fn execute<F>(
    root: &Path,
    command: Command,
    input: impl Read,
    discover: impl FnOnce(Discovery) -> F,
) -> Result<Value>
where
    F: Future<Output = DiscoveryResult>,
{
    execute_with_reader(root, command, input, discover, verify::dispatch).await
}

async fn execute_with_reader<F, R>(
    root: &Path,
    command: Command,
    input: impl Read,
    discover: impl FnOnce(Discovery) -> F,
    reader: impl FnOnce(verify::RouteRequest) -> R,
) -> Result<Value>
where
    F: Future<Output = DiscoveryResult>,
    R: Future<Output = verify::RouteOutcome>,
{
    let at = now();
    match command {
        Command::Review => review(root, read(input)?, at, review_binding),
        Command::Authorize => authorize(root, read(input)?, at, review_binding),
        Command::RunDue => run_due(root, read(input)?, now, binding, discover).await,
        Command::Status => status(root, read(input)?, at),
        Command::Assess => matching::assess(root, read(input)?, at),
        Command::AssessSemantic => matching::production_assessment(root, read(input)?, now).await,
        Command::Assessment => matching::get(root, read(input)?),
        Command::Eligibility => matching::handoff(root, read(input)?),
        Command::AdoptVacancy => matching::adopt(root, read(input)?),
        Command::Posting => verify::saved_posting(root, read(input)?, None),
        Command::ReviewCompanionRead => retained_browser::review(root, read(input)?),
        Command::CompanionReadStatus => retained_browser::status(root, read(input)?),
        Command::ReviewAutoCompanionRead => retained_browser::automatic::review(root, read(input)?),
        Command::AuthorizeAutoCompanionRead => Ok(json!(retained_browser::automatic::authorize(
            root,
            read(input)?
        )?)),
        Command::ControlAutoCompanionRead => Ok(json!(retained_browser::automatic::control(
            root,
            read(input)?
        )?)),
        Command::AutoCompanionGrantStatus => Ok(json!(retained_browser::automatic::status(
            root,
            read(input)?
        )?)),
        Command::Control => worker::change(root, read(input)?, at),
        Command::VerifyLead => verify::execute(root, read(input)?, now, reader).await,
    }
}

#[cfg(test)]
mod tests;
