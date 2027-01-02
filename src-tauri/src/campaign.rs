use crate::{
    goal_store::GoalStore,
    provider_connection_commands::CATALOG,
    store_file::{StoreFile, directory_exists},
    vacancy_assessment::matching::MatchingPlan,
};
pub use provider_connections::discovery::{DiscoveryOutcome as DiscoveryResult, Lead};
pub(crate) mod activity;
pub mod browser;
pub(crate) mod gmail_candidates;
mod job_posting;
mod local_context;
pub(crate) mod matching;
pub(crate) mod packet_picker;
mod panta_assessment;
mod panta_intake;
mod panta_official;
#[path = "prior_application_history/commands.rs"]
pub(crate) mod prior_application_history;
pub(crate) use panta_assessment::{
    HistoricalAdoption, HistoricalAdoptionError, read_historical_adoption,
};
pub mod panta_source;
pub mod retained_browser;
pub use verify::application_channel;
#[cfg(test)]
#[path = "campaign/activity/tests.rs"]
mod activity_tests;
mod advance;
mod verify;
#[cfg(test)]
pub(crate) use verify::RouteOutcome;
pub(crate) use verify::RouteRequest;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use verify::public_openings::assessment::personal::{
    ComputedPersonalOpening, personal_opening_fixture,
};
#[cfg(all(test, target_os = "linux", feature = "protected-employer-discovery"))]
pub(crate) use verify::public_openings::employer_search_tests::settle_employer_job;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use verify::public_openings::entry::{
    ComputedPublicRead, add_public_read_fixture_opening, complete_read, public_read_fixture,
    public_read_fixture_bytes, read_error,
};
#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(crate) use verify::public_openings::reviewed_application::{
    ReviewedApplication, with_reviewed_application,
};
pub(crate) use verify::source_check;
pub(crate) mod worker;
pub(crate) use worker::terminal_command as terminal_worker_command;
mod worker_report;
pub(crate) use worker_report::growing_delay;

use crate::vacancy_assessment;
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
use worker_report::{Passing, Subject};

const FILE: &str = "campaigns.sqlite3";
const APPLICATION_ID: i64 = 1263752014;
const MAX_INPUT: u64 = 32 * 1024;
/// A claim with no result this close to now may still belong to a waiting worker.
const RECENT_CLAIM_SECONDS: i64 = 10 * 60;
const LOST_REPLIES_BEFORE_PAUSE: usize = 3;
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
    OpenUnavailable,
    ConnectionUnavailable,
    StaleRevision,
    RequestConflict,
    StaleEvidence,
    StaleParent,
    DraftOwnsReview,
    ReviewUnavailable,
    PostingUnavailable,
    PacketUnavailable,
    PostingChanged,
    UncertainAttempt,
    StaleOccurrence,
    HistoryReviewChanged,
    HistorySourceUnavailable,
    HistoryConflict,
    WriteOutcomeUnknown,
    StoreUnavailable,
    /// A saved record holds something which only a later version reads.
    LaterVersion,
    /// A document which fits its limits only without the person's contact details.
    TooLongWithContactDetails,
    /// The details named by a request are not the ones which are saved.
    ContactDetailsChanged,
    ContactDetailsUnreadable,
    /// Two unequal columns for a document which has equal ones only.
    EqualColumnsOnly,
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SourcePolicy {
    OfficialBoardsV1,
}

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) source_policy: Option<SourcePolicy>,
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
    /// Set when nothing was sent. One record stands for an unbroken stretch of
    /// such runs, and this is the due time of the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    not_sent_since_due: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    loss_pause: Option<LossPause>,
}

/// Marks the newest of the lost replies which paused a plan. Counting of later
/// losses starts after it.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum LossPause {
    Paused,
    Resumed,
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
            "unavailable" if self.not_sent_since_due.is_some() => "not_sent",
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
pub(crate) struct Review {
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
    source_policy: Option<SourcePolicy>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Authorize {
    version: u8,
    request_id: Uuid,
    campaign_id: Uuid,
    expected_revision: i64,
    review_digest: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Status {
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
#[serde(untagged)]
enum PlanReview {
    AssessmentOnly(Box<matching::retained::ReviewInput>),
    AdoptAssessmentOnly(matching::retained::adoption::ReviewInput),
    Search(Box<Review>),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PlanAuthorization {
    AssessmentOnly(matching::retained::AuthorizeInput),
    AdoptAssessmentOnly(matching::retained::adoption::AuthorizeInput),
    Search(Authorize),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GoalRun {
    version: u8,
    request_id: Uuid,
    campaign_id: Uuid,
    expected_revision: i64,
    expected_due: i64,
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum GoalCampaignSearch {
    CurrentVerifiedOpening {
        entry: Uuid,
        request: verify::public_opening_request::Read,
    },
    PersonalOpeningAssessment {
        entry: Uuid,
        request: verify::public_opening_request::Personal,
    },
    PreviouslyVerifiedOpenings {
        #[serde(rename = "goalId")]
        _goal_id: Uuid,
        #[serde(rename = "request")]
        _request: verify::public_opening_request::Search,
    },
    PreviewPreviouslyVerifiedOpening {
        #[serde(rename = "goalId")]
        _goal_id: Uuid,
        #[serde(rename = "request")]
        _request: verify::public_opening_request::Preview,
    },
    ReviewPublicOpeningAssessment {
        #[serde(rename = "goalId")]
        _goal_id: Uuid,
        #[serde(rename = "request")]
        _request: verify::public_opening_request::ReviewInput,
    },
    AssessPreviouslyVerifiedOpening {
        #[serde(rename = "goalId")]
        _goal_id: Uuid,
        #[serde(rename = "request")]
        _request: verify::public_opening_request::AssessInput,
    },
    CheckPublicOpeningAssessment {
        #[serde(rename = "goalId")]
        _goal_id: Uuid,
        #[serde(rename = "request")]
        _request: verify::public_opening_request::AssessInput,
    },
    ReviewCandidates {
        goal_id: Uuid,
        request: advance::Occurrence,
    },
    AdvanceCandidates {
        goal_id: Uuid,
        request: advance::Approval,
    },
    CandidateStatus {
        goal_id: Uuid,
        request: advance::Occurrence,
    },
    #[serde(deserialize_with = "advance::recorded::envelope")]
    RecordedCandidates {
        goal_id: Uuid,
        request: advance::recorded::Request,
    },
    PantaAdoptionStatus {
        goal_id: Uuid,
        request: panta_assessment::AdoptionStatusInput,
    },
    ReviewPantaAdoption {
        goal_id: Uuid,
        request: panta_assessment::AdoptionReviewInput,
    },
    AdoptPanta {
        goal_id: Uuid,
        request: panta_assessment::AdoptionInput,
    },
    ReviewPantaAssessment {
        goal_id: Uuid,
        request: panta_assessment::ReviewInput,
    },
    AuthorizePantaAssessment {
        goal_id: Uuid,
        request: panta_assessment::AuthorizeInput,
    },
    PantaAssessment {
        goal_id: Uuid,
        request: panta_assessment::GetInput,
    },
    ReviewPantaOfficial {
        goal_id: Uuid,
        request: panta_official::ReviewInput,
    },
    ReadPantaOfficial {
        goal_id: Uuid,
        request: panta_official::ReadInput,
    },
    PantaOfficial {
        goal_id: Uuid,
        request: panta_official::GetInput,
    },
    ReviewPantaIntake {
        goal_id: Uuid,
        request: panta_intake::ReviewInput,
    },
    AuthorizePantaIntake {
        goal_id: Uuid,
        request: panta_intake::AuthorizeInput,
    },
    PantaIntake {
        goal_id: Uuid,
        request: panta_intake::GetInput,
    },
    ReviewLocalContext {
        goal_id: Uuid,
        request: local_context::ReviewInput,
    },
    AuthorizeLocalContext {
        goal_id: Uuid,
        request: local_context::AuthorizeInput,
    },
    LocalContext {
        goal_id: Uuid,
        request: local_context::GetInput,
    },
    Review {
        goal_id: Uuid,
        request: Review,
    },
    Authorize {
        goal_id: Uuid,
        request: Authorize,
    },
    RunDue {
        goal_id: Uuid,
        request: GoalRun,
    },
    Status {
        goal_id: Uuid,
        request: Status,
    },
    Posting {
        goal_id: Uuid,
        request: SavedPosting,
    },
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
    PantaAdoptionStatus,
    ReviewPantaAdoption,
    AdoptPanta,
    ReviewPantaAssessment,
    AuthorizePantaAssessment,
    PantaAssessment,
    ReviewPantaOfficial,
    ReadPantaOfficial,
    PantaOfficial,
    ReviewPantaIntake,
    AuthorizePantaIntake,
    PantaIntake,
    ReviewLocalContext,
    AuthorizeLocalContext,
    LocalContext,
    Review,
    Authorize,
    RunDue,
    Status,
    VerifyLead,
    ReviewBrowser,
    ReviewBrowserApplication,
    ReviewCandidates,
    AdvanceCandidates,
    CandidateStatus,
    ReviewOfficialSource,
    ReadOfficialSource,
    OpenRetainedSource,
    Posting,
    ReviewCompanionRead,
    CompanionReadStatus,
    ReviewAutoCompanionRead,
    AuthorizeAutoCompanionRead,
    ControlAutoCompanionRead,
    AutoCompanionGrantStatus,
    Assess,
    AssessSemantic,
    Assessment,
    Eligibility,
    AdoptVacancy,
    ReviewHistory,
    StageHistory,
    HistoryStatus,
    ReviewHistoryDraft,
    StageHistoryDraft,
    HistoryDraftStatus,
    Control,
    Worker,
}

impl Command {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "panta-adoption-status" => Some(Self::PantaAdoptionStatus),
            "review-panta-adoption" => Some(Self::ReviewPantaAdoption),
            "adopt-panta" => Some(Self::AdoptPanta),
            "review-panta-assessment" => Some(Self::ReviewPantaAssessment),
            "authorize-panta-assessment" => Some(Self::AuthorizePantaAssessment),
            "panta-assessment" => Some(Self::PantaAssessment),
            "review-panta-official" => Some(Self::ReviewPantaOfficial),
            "read-panta-official" => Some(Self::ReadPantaOfficial),
            "panta-official" => Some(Self::PantaOfficial),
            "review-panta-intake" => Some(Self::ReviewPantaIntake),
            "authorize-panta-intake" => Some(Self::AuthorizePantaIntake),
            "panta-intake" => Some(Self::PantaIntake),
            "review-local-context" => Some(Self::ReviewLocalContext),
            "authorize-local-context" => Some(Self::AuthorizeLocalContext),
            "local-context" => Some(Self::LocalContext),
            "review" => Some(Self::Review),
            "authorize" => Some(Self::Authorize),
            "run-due" => Some(Self::RunDue),
            "status" => Some(Self::Status),
            "verify-lead" => Some(Self::VerifyLead),
            "review-browser" => Some(Self::ReviewBrowser),
            "review-browser-application" => Some(Self::ReviewBrowserApplication),
            "review-candidates" => Some(Self::ReviewCandidates),
            "advance-candidates" => Some(Self::AdvanceCandidates),
            "candidate-status" => Some(Self::CandidateStatus),
            "review-official-source" => Some(Self::ReviewOfficialSource),
            "read-official-source" => Some(Self::ReadOfficialSource),
            "open-retained-source" => Some(Self::OpenRetainedSource),
            "posting" => Some(Self::Posting),
            "review-companion-read" => Some(Self::ReviewCompanionRead),
            "companion-read-status" => Some(Self::CompanionReadStatus),
            "review-auto-companion-read" => Some(Self::ReviewAutoCompanionRead),
            "authorize-auto-companion-read" => Some(Self::AuthorizeAutoCompanionRead),
            "control-auto-companion-read" => Some(Self::ControlAutoCompanionRead),
            "auto-companion-grant-status" => Some(Self::AutoCompanionGrantStatus),
            "assess" => Some(Self::Assess),
            "assess-semantic" => Some(Self::AssessSemantic),
            "assessment" => Some(Self::Assessment),
            "eligibility" => Some(Self::Eligibility),
            "adopt-vacancy" => Some(Self::AdoptVacancy),
            "review-history" => Some(Self::ReviewHistory),
            "stage-history" => Some(Self::StageHistory),
            "history-status" => Some(Self::HistoryStatus),
            "review-history-draft" => Some(Self::ReviewHistoryDraft),
            "stage-history-draft" => Some(Self::StageHistoryDraft),
            "history-draft-status" => Some(Self::HistoryDraftStatus),
            "control" => Some(Self::Control),
            "worker" => Some(Self::Worker),
            _ => None,
        }
    }
}

pub(crate) fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

fn database_error(_: rusqlite::Error) -> Error {
    Error::StoreUnavailable
}

fn history_error(error: crate::goal_agent::AgentError) -> Error {
    match error.code {
        "invalid_history_input" | "validation" => Error::InvalidRequest,
        "request_conflict" => Error::RequestConflict,
        "history_review_changed" => Error::HistoryReviewChanged,
        "history_source_unavailable" => Error::HistorySourceUnavailable,
        "history_conflict" => Error::HistoryConflict,
        "write_outcome_unknown" => Error::WriteOutcomeUnknown,
        _ => Error::StoreUnavailable,
    }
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
    validate_campaign_store(&connection)?;
    Ok(Some(connection))
}

fn validate_campaign_store(connection: &Connection) -> Result<()> {
    let application_id: i64 = connection
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(database_error)?;
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(database_error)?;
    let mode: String = connection
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .map_err(database_error)?;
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
        "SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL AND substr(name,1,7) != 'sqlite_' ORDER BY sql",
    ).and_then(|mut q| q.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(database_error)?;
    if application_id != APPLICATION_ID
        || !matches!(version, 1..=3)
        || mode != "delete"
        || actual != expected
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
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
            source_policy: input.source_policy,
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
    authorize_in_goal(root, input, at, None, check_binding)
}

fn authorize_in_goal(
    root: &Path,
    input: Authorize,
    at: i64,
    goal: Option<Uuid>,
    check_binding: impl FnOnce(&Path, &Plan) -> Result<()>,
) -> Result<Value> {
    ids(input.version, &[input.request_id, input.campaign_id])?;
    ids(input.version, goal.as_slice())?;
    if input.expected_revision < 0
        || input.review_digest.len() != 64
        || !input
            .review_digest
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(Error::InvalidRequest);
    }
    let binding = (
        "authorize",
        input.campaign_id,
        input.expected_revision,
        &input.review_digest,
    );
    let hash = match goal {
        Some(goal) => digest(&(binding, goal))?,
        None => digest(&binding)?,
    };
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(receipt) = replay(&tx, input.request_id, &hash)? {
        return Ok(receipt);
    }
    revision(&tx, input.campaign_id, input.expected_revision)?;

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
    if goal.is_some_and(|goal| approved.goal_id != goal)
        || approved.expires_at <= at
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
    if recently_claimed(&tx, &input.campaign_id.to_string(), at)? {
        return Err(Error::UncertainAttempt);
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
    status_in_goal(root, input, at, None)
}

fn status_in_goal(root: &Path, input: Status, at: i64, goal: Option<Uuid>) -> Result<Value> {
    ids(input.version, goal.as_slice())?;
    let goal = goal.map(|goal| goal.to_string());
    let ids_to_check = input.campaign_id.as_slice();
    ids(input.version, ids_to_check)?;
    ids(input.version, input.goal_after_id.as_slice())?;
    if input.goal_after_id.is_some() && (!input.include_choices || goal.is_some()) {
        return Err(Error::InvalidRequest);
    }
    let mut rows = Vec::new();
    if let Some(mut db) = open(root, false)? {
        let tx = db.transaction().map_err(database_error)?;
        let mut query = tx.prepare("SELECT id,revision,plan,next_due,used
            FROM campaigns WHERE (?1 IS NULL OR id=?1) AND (?2 IS NULL OR json_extract(plan,'$.goalId')=?2)
            ORDER BY next_due,id LIMIT 20").map_err(database_error)?;
        let mapped = query
            .query_map(
                params![input.campaign_id.map(|id| id.to_string()), goal],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, u8>(4)?,
                    ))
                },
            )
            .map_err(database_error)?;
        for row in mapped {
            let (id, revision, plan, due, used) = row.map_err(database_error)?;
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
            let control = worker::settings(&tx, &id, revision)?;
            let paused_after_losses = control.paused
                && !control.revoked
                && worker::paused_after_losses(&tx, &id, revision)?;
            let state = if recently_claimed(&tx, &id, at)? {
                "uncertain"
            } else if control.revoked {
                "revoked"
            } else if control.paused {
                "paused"
            } else if plan.expires_at <= at {
                "expired"
            } else if used >= plan.max_runs {
                "budget_exhausted"
            } else {
                "active"
            };
            rows.push(
                json!({"campaignId":id,"revision":revision,"plan":plan,"nextDue":due,
                "used":used,"status":state,"control":control,"attempts":attempts,
                "pausedAfterLostReplies":paused_after_losses,
                "effectiveSearchBudget":plan.effective_search_budget()}),
            );
        }
    }
    let mut reply = json!({"version":1,"status":"ok","campaigns":rows});
    if input.include_choices {
        let goals = GoalStore::new(root);
        let (goals, next) = if let Some(goal) = goal {
            (
                vec![
                    goals
                        .get_existing_goal(&goal)
                        .map(crate::goals::GoalSummary::from)
                        .map_err(|_| Error::GoalUnavailable)?,
                ],
                None,
            )
        } else {
            let cursor = input.goal_after_id.map(|id| id.to_string());
            let page = goals
                .list_saved_goals(cursor.as_deref())
                .map_err(|_| Error::GoalUnavailable)?;
            (page.goals, page.next_goal_id)
        };
        let catalog = root.join(CATALOG);
        provider_connections::end_stopped_saves(root);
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
        reply["choices"] = json!({"goals":goals,"nextGoalId":next,"connections":connections});
    }
    Ok(reply)
}

struct Claim {
    id: Uuid,
    campaign: String,
    revision: i64,
    due: i64,
    at: i64,
    plan: Plan,
}

enum Admission {
    Idle,
    Claimed(Box<Claim>),
    Replayed(Value),
}

fn claim(root: &Path, at: i64, mode: worker::Mode) -> Result<Option<Claim>> {
    match claim_in_goal(root, at, mode, None, None)? {
        Admission::Idle => Ok(None),
        Admission::Claimed(claim) => Ok(Some(*claim)),
        Admission::Replayed(_) => Err(Error::StoreUnavailable),
    }
}

/// The worker's claim. Plans which are held or cannot be read are passed over, and
/// the next due one is claimed. With the claim comes what to hold if it fails.
fn claim_passing(
    root: &Path,
    at: i64,
    passing: &mut Passing<'_>,
) -> Result<Option<(Claim, Subject)>> {
    match claim_in_goal(
        root,
        at,
        worker::Mode::Background,
        None,
        Some(&mut *passing),
    )? {
        Admission::Idle => Ok(None),
        Admission::Claimed(claim) => {
            let subject = passing.claimed.take().ok_or(Error::StoreUnavailable)?;
            Ok(Some((*claim, subject)))
        }
        Admission::Replayed(_) => Err(Error::StoreUnavailable),
    }
}

fn search_subject(db: &Connection, campaign: &str, revision: i64) -> Subject {
    Subject {
        campaign: campaign.into(),
        revision,
        control_revision: worker::settings(db, campaign, revision)
            .map_or(0, |settings| settings.control_revision),
        operation: None,
    }
}

fn claim_in_goal(
    root: &Path,
    at: i64,
    mode: worker::Mode,
    scope: Option<(Uuid, &GoalRun)>,
    mut passing: Option<&mut Passing<'_>>,
) -> Result<Admission> {
    let Some(mut db) = open(root, false)? else {
        return if scope.is_some() {
            Err(Error::ReviewUnavailable)
        } else {
            Ok(Admission::Idle)
        };
    };
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let (selected_campaign, selected_revision, request) =
        if let Some((goal, run)) = scope {
            let campaign = run.campaign_id.to_string();
            let owned: Option<(String, i64, i64)> = tx.query_row(
            "SELECT json_extract(plan,'$.goalId'),revision,next_due FROM campaigns WHERE id=?1",
            [&campaign],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).optional().map_err(database_error)?;
            let (owner, current_revision, next_due) = owned.ok_or(Error::ReviewUnavailable)?;
            if owner != goal.to_string() {
                return Err(Error::ReviewUnavailable);
            }
            let prior: Option<(String, i64, i64, String, String)> = tx
                .query_row(
                    "SELECT campaign,revision,due,status,evidence FROM attempts WHERE id=?1",
                    [run.request_id.to_string()],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    },
                )
                .optional()
                .map_err(database_error)?;
            if let Some((prior_campaign, prior_revision, due, status, evidence)) = prior {
                if prior_campaign != campaign
                    || prior_revision != run.expected_revision
                    || due != run.expected_due
                {
                    return Err(Error::RequestConflict);
                }
                return Ok(Admission::Replayed(attempt_receipt(
                    &campaign,
                    prior_revision,
                    run.request_id,
                    &status,
                    &stored(&evidence)?,
                )));
            }
            if current_revision != run.expected_revision {
                return Err(Error::StaleRevision);
            }
            if next_due != run.expected_due {
                return Err(Error::StaleOccurrence);
            }
            (Some(campaign), Some(current_revision), Some(run.request_id))
        } else {
            (None, None, None)
        };
    let filter = worker::claim_filter(&tx, mode)?;
    // A plan which is not JSON is selected too, so that it is held and listed.
    let due_plans = tx
        .prepare(&format!(
            "SELECT id,revision,plan,next_due FROM campaigns WHERE next_due<=?1
            AND CASE WHEN json_valid(plan)
                THEN json_extract(plan,'$.expiresAt')>?1 AND used<json_extract(plan,'$.maxRuns')
                ELSE 1 END
            AND NOT EXISTS(SELECT 1 FROM attempts WHERE campaign=campaigns.id AND status='claimed' AND abs(started-?1)<?4)
            AND (?2 IS NULL OR (id=?2 AND revision=?3))
            {filter} ORDER BY next_due,id"
        ))
        .map_err(database_error)?
        .query_map(
            params![at, selected_campaign, selected_revision, RECENT_CLAIM_SECONDS],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get_ref(2)?.as_str().ok().map(str::to_owned),
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .map_err(database_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(database_error)?;
    let mut paused_any = false;
    let mut chosen = None;
    for (campaign, revision, raw, due) in due_plans {
        let subject = passing
            .as_ref()
            .map(|_| search_subject(&tx, &campaign, revision));
        if let (Some(passing), Some(subject)) = (&passing, &subject)
            && passing.held(subject)
        {
            continue;
        }
        let plan = match pause_after_losses(&tx, &campaign, revision, at) {
            // A process which stopped before recording its third lost reply.
            Ok(true) => {
                paused_any = true;
                continue;
            }
            Ok(false) => raw
                .ok_or(Error::StoreUnavailable)
                .and_then(|raw| stored::<Plan>(&raw))
                .and_then(|plan| {
                    plan.effective_search_budget()
                        .valid()
                        .then_some(plan)
                        .ok_or(Error::StoreUnavailable)
                }),
            Err(error) => Err(error),
        };
        match (plan, &mut passing) {
            (Ok(plan), passing) => {
                // Taken before the claim is saved: nothing may fail between the two.
                if let Some(passing) = passing {
                    passing.claimed = subject;
                }
                chosen = Some((campaign, revision, plan, due));
                break;
            }
            (Err(_), Some(passing)) => passing.failed.extend(subject),
            (Err(error), None) => return Err(error),
        }
    }
    let Some((campaign, revision, plan, due)) = chosen else {
        if paused_any {
            tx.commit().map_err(database_error)?;
        }
        return Ok(Admission::Idle);
    };
    let id = request.unwrap_or_else(Uuid::new_v4);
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
    Ok(Admission::Claimed(Box::new(Claim {
        id,
        campaign,
        revision,
        due,
        at,
        plan,
    })))
}

fn recently_claimed(db: &Connection, campaign: &str, at: i64) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM attempts WHERE campaign=?1 AND status='claimed' AND abs(started-?2)<?3)",
        params![campaign, at, RECENT_CLAIM_SECONDS],
        |row| row.get(0),
    )
    .map_err(database_error)
}

/// Pause the plan when its newest sent searches all went without a confirmed
/// reply. Runs which sent nothing neither count nor break the row.
fn pause_after_losses(db: &Connection, campaign: &str, revision: i64, at: i64) -> Result<bool> {
    let mut query = db
        .prepare(
            "SELECT id,status,started,evidence FROM attempts
             WHERE campaign=?1 AND revision=?2 ORDER BY due DESC",
        )
        .map_err(database_error)?;
    let mut rows = query
        .query(params![campaign, revision])
        .map_err(database_error)?;
    let mut newest = None;
    let mut lost = 0;
    while lost < LOST_REPLIES_BEFORE_PAUSE {
        let Some(row) = rows.next().map_err(database_error)? else {
            return Ok(false);
        };
        let status: String = row.get(1).map_err(database_error)?;
        if !matches!(status.as_str(), "claimed" | "uncertain" | "unavailable") {
            return Ok(false);
        }
        let started: i64 = row.get(2).map_err(database_error)?;
        let evidence: Evidence = stored(&row.get::<_, String>(3).map_err(database_error)?)?;
        if status == "unavailable" {
            if evidence.not_sent_since_due.is_some() {
                continue;
            }
            return Ok(false);
        }
        // A newer or recent claim may still be answered.
        if status == "claimed" && started > at - RECENT_CLAIM_SECONDS {
            continue;
        }
        if evidence.loss_pause.is_some() {
            return Ok(false);
        }
        if newest.is_none() {
            newest = Some((row.get::<_, String>(0).map_err(database_error)?, evidence));
        }
        lost += 1;
    }
    let Some((id, mut evidence)) = newest else {
        return Ok(false);
    };
    evidence.loss_pause = Some(LossPause::Paused);
    db.execute(
        "UPDATE attempts SET evidence=?2 WHERE id=?1",
        params![id, wire(&evidence)?],
    )
    .map_err(database_error)?;
    worker::pause(db, campaign, revision)?;
    Ok(true)
}

/// Give back the run of a claim which sent nothing, and keep a single record
/// for an unbroken stretch of them.
fn return_unsent_run(db: &Connection, claim: &Claim) -> Result<()> {
    db.execute(
        "UPDATE campaigns SET used=used-1 WHERE id=?1 AND revision=?2 AND used>0",
        params![claim.campaign, claim.revision],
    )
    .map_err(database_error)?;
    let id = claim.id.to_string();
    let (due, raw): (i64, String) = db
        .query_row(
            "SELECT due,evidence FROM attempts WHERE id=?1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(database_error)?;
    let previous: Option<(String, String)> = db
        .query_row(
            "SELECT id,evidence FROM attempts WHERE campaign=?1 AND revision=?2 AND due<?3
             ORDER BY due DESC LIMIT 1",
            params![claim.campaign, claim.revision, due],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    let Some((previous, earlier)) = previous else {
        return Ok(());
    };
    // A damaged earlier record is left as it is.
    let Some(since) = stored::<Evidence>(&earlier)
        .ok()
        .and_then(|evidence| evidence.not_sent_since_due)
    else {
        return Ok(());
    };
    let mut evidence: Evidence = stored(&raw)?;
    evidence.not_sent_since_due = Some(since);
    db.execute("DELETE FROM attempts WHERE id=?1", [previous])
        .map_err(database_error)?;
    db.execute(
        "UPDATE attempts SET evidence=?2 WHERE id=?1",
        params![id, wire(&evidence)?],
    )
    .map_err(database_error)?;
    Ok(())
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

#[cfg(test)]
fn finish(root: &Path, claim: Claim, result: DiscoveryResult) -> Result<Value> {
    let (status, evidence) = answer(&claim, result);
    save_answer(root, &claim, status, evidence)
}

/// How long the saving of a claimed search's answer waits before each further try.
const ANSWER_SAVE_WAITS: [Duration; 3] = [
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

/// Save the answer of a claimed search, which was paid for. A save which fails is
/// made again, each time after the claim is read again. Nothing is searched again.
async fn keep_answer(root: &Path, claim: Claim, result: DiscoveryResult) -> Result<Value> {
    let (status, evidence) = answer(&claim, result);
    let saved = wire(&evidence)?;
    let mut outcome = save_answer(root, &claim, status, evidence);
    for wait in ANSWER_SAVE_WAITS {
        if !matches!(outcome, Err(Error::StoreUnavailable)) {
            break;
        }
        tokio::time::sleep(wait).await;
        outcome = match settled_answer(root, &claim) {
            Ok(Some(receipt)) => Ok(receipt),
            Ok(None) => save_answer(root, &claim, status, stored(&saved)?),
            Err(error) => Err(error),
        };
    }
    outcome
}

/// The receipt of a claim which an earlier try, or another save, already settled.
fn settled_answer(root: &Path, claim: &Claim) -> Result<Option<Value>> {
    let db = open(root, false)?.ok_or(Error::StoreUnavailable)?;
    let (status, evidence): (String, String) = db
        .query_row(
            "SELECT status,evidence FROM attempts WHERE id=?1",
            [claim.id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(database_error)?;
    if status == "claimed" {
        return Ok(None);
    }
    Ok(Some(attempt_receipt(
        &claim.campaign,
        claim.revision,
        claim.id,
        &status,
        &stored(&evidence)?,
    )))
}

fn answer(claim: &Claim, result: DiscoveryResult) -> (&'static str, Evidence) {
    match result {
        DiscoveryResult::Completed {
            leads,
            model,
            usage,
            diagnostic,
        } => candidate_evidence(claim, leads, model, usage, diagnostic, None),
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
            candidate_evidence(claim, leads, model, usage, diagnostic, Some(partial))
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
        DiscoveryResult::NotConnected => (
            "unavailable",
            Evidence {
                not_sent_since_due: Some(claim.due),
                ..Evidence::default()
            },
        ),
        DiscoveryResult::Uncertain => ("uncertain", Evidence::default()),
    }
}

fn save_answer(root: &Path, claim: &Claim, status: &str, mut evidence: Evidence) -> Result<Value> {
    let mut db = open(root, false)?.ok_or(Error::StoreUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    // A late result keeps the mark left on its claim while it had none.
    let earlier: String = tx
        .query_row(
            "SELECT evidence FROM attempts WHERE id=?1",
            [claim.id.to_string()],
            |row| row.get(0),
        )
        .map_err(database_error)?;
    evidence.loss_pause = stored::<Evidence>(&earlier)?.loss_pause;
    if tx
        .execute(
            "UPDATE attempts SET status=?2,evidence=?3 WHERE id=?1 AND status='claimed'",
            params![claim.id.to_string(), status, wire(&evidence)?],
        )
        .map_err(database_error)?
        != 1
    {
        return Err(Error::StoreUnavailable);
    }
    if status == "completed" {
        advance::admit_from_search_plan(&tx, claim, &evidence)?;
    }
    if evidence.not_sent_since_due.is_some() {
        return_unsent_run(&tx, claim)?;
    }
    if status == "uncertain"
        && Uuid::parse_str(&claim.campaign)
            .is_ok_and(|id| revision(&tx, id, claim.revision).is_ok())
    {
        // A damaged earlier run must not lose this answer. The next claim of the plan
        // meets it and holds the plan.
        tx.execute_batch("SAVEPOINT losses")
            .map_err(database_error)?;
        if pause_after_losses(&tx, &claim.campaign, claim.revision, claim.at).is_err() {
            tx.execute_batch("ROLLBACK TO losses")
                .map_err(database_error)?;
        }
        tx.execute_batch("RELEASE losses").map_err(database_error)?;
    }
    tx.commit().map_err(database_error)?;
    Ok(attempt_receipt(
        &claim.campaign,
        claim.revision,
        claim.id,
        status,
        &evidence,
    ))
}

fn attempt_receipt(
    campaign: &str,
    revision: i64,
    operation: Uuid,
    status: &str,
    evidence: &Evidence,
) -> Value {
    json!({"version":1,"status":evidence.outcome(status),"campaignId":campaign,
        "revision":revision,"operationId":operation,"leads":evidence.leads,
        "model":evidence.model,"usage":evidence.usage,"rejection":evidence.rejection,
        "discoveryDiagnostic":evidence.discovery_diagnostic,"leadRejection":evidence.lead_rejection,
        "partialReason":evidence.partial.map(|value| value.reason),
        "admittedSearchBudget":evidence.partial.map(|value| value.search_budget)})
}

async fn run_due<F>(
    root: &Path,
    input: RunDue,
    mode: worker::Mode,
    clock: impl Fn() -> i64,
    check_binding: impl FnOnce(&Path, &Plan) -> Result<()>,
    discover: impl FnOnce(Discovery) -> F,
) -> Result<Value>
where
    F: Future<Output = DiscoveryResult>,
{
    ids(input.version, &[])?;
    let Some(claim) = claim(root, clock(), mode)? else {
        return Ok(json!({"version":1,"status":"idle"}));
    };
    settle_due(root, claim, clock, check_binding, discover).await
}

async fn settle_due<F>(
    root: &Path,
    claim: Claim,
    clock: impl Fn() -> i64,
    check_binding: impl FnOnce(&Path, &Plan) -> Result<()>,
    discover: impl FnOnce(Discovery) -> F,
) -> Result<Value>
where
    F: Future<Output = DiscoveryResult>,
{
    let result = if check_binding(root, &claim.plan).is_ok() && clock() < claim.plan.expires_at {
        discover(Discovery {
            operation_id: claim.id,
            plan: claim.plan.clone(),
        })
        .await
    } else {
        DiscoveryResult::NotDispatched
    };
    keep_answer(root, claim, result).await
}

async fn run_goal_campaign<F>(
    root: &Path,
    goal: Uuid,
    request: GoalRun,
    clock: impl Fn() -> i64,
    check_binding: impl FnOnce(&Path, &Plan) -> Result<()>,
    discover: impl FnOnce(Discovery) -> F,
) -> Result<Value>
where
    F: Future<Output = DiscoveryResult>,
{
    ids(
        request.version,
        &[goal, request.request_id, request.campaign_id],
    )?;
    if request.expected_revision < 1 || request.expected_due < 0 {
        return Err(Error::InvalidRequest);
    }
    match claim_in_goal(
        root,
        clock(),
        worker::Mode::Manual,
        Some((goal, &request)),
        None,
    )? {
        Admission::Claimed(claim) => settle_due(root, *claim, clock, check_binding, discover).await,
        Admission::Idle => Ok(json!({"version":1,"status":"idle"})),
        Admission::Replayed(receipt) => Ok(receipt),
    }
}

/// Retire volatile personal assessment material when its native entry departs.
pub(crate) fn retire_personal_opening_reviews(child: Uuid) {
    #[cfg(target_os = "linux")]
    verify::public_openings::assessment::personal::retire_child(child);
    #[cfg(not(target_os = "linux"))]
    let _ = child;
}

#[tauri::command]
pub(crate) async fn goal_campaign_search(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    input: GoalCampaignSearch,
) -> Result<tauri::ipc::Response> {
    let ordinary = match input {
        GoalCampaignSearch::RecordedCandidates { .. } if window.label() != "main" => {
            return Err(Error::ReviewUnavailable);
        }
        GoalCampaignSearch::CurrentVerifiedOpening { entry, request } => {
            #[cfg(target_os = "linux")]
            return verify::public_openings::entry::read(window, entry, request).await;
            #[cfg(not(target_os = "linux"))]
            {
                let _ = (window, entry, request);
                return Err(Error::ReviewUnavailable);
            }
        }
        GoalCampaignSearch::PersonalOpeningAssessment { entry, request } => {
            #[cfg(target_os = "linux")]
            return verify::public_openings::assessment::personal::dispatch(window, entry, request)
                .await;
            #[cfg(not(target_os = "linux"))]
            {
                let _ = (window, entry, request);
                return Err(Error::ReviewUnavailable);
            }
        }
        other => other,
    };
    serde_json::to_string(&ordinary_goal_campaign_search(app, ordinary).await?)
        .map(tauri::ipc::Response::new)
        .map_err(|_| Error::StoreUnavailable)
}

async fn ordinary_goal_campaign_search(
    app: tauri::AppHandle,
    input: GoalCampaignSearch,
) -> Result<Value> {
    use tauri::Manager;

    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| Error::StoreUnavailable)?;
    let at = now();
    match input {
        // A goal ID from an older client cannot identify the current applicant or saved-goal entry.
        GoalCampaignSearch::CurrentVerifiedOpening { .. }
        | GoalCampaignSearch::PersonalOpeningAssessment { .. }
        | GoalCampaignSearch::PreviouslyVerifiedOpenings { .. }
        | GoalCampaignSearch::PreviewPreviouslyVerifiedOpening { .. }
        | GoalCampaignSearch::ReviewPublicOpeningAssessment { .. }
        | GoalCampaignSearch::AssessPreviouslyVerifiedOpening { .. }
        | GoalCampaignSearch::CheckPublicOpeningAssessment { .. } => Err(Error::ReviewUnavailable),
        GoalCampaignSearch::ReviewCandidates { goal_id, request } => {
            advance::inspect(&root, goal_id, request, at, true)
        }
        GoalCampaignSearch::CandidateStatus { goal_id, request } => {
            advance::inspect(&root, goal_id, request, at, false)
        }
        GoalCampaignSearch::RecordedCandidates { goal_id, request } => {
            tauri::async_runtime::spawn_blocking(move || {
                tauri::async_runtime::block_on(advance::recorded::execute(
                    &root,
                    goal_id,
                    request,
                    now,
                    verify::dispatch,
                ))
            })
            .await
            .map_err(|_| Error::StoreUnavailable)?
        }
        GoalCampaignSearch::AdvanceCandidates { goal_id, request } => {
            tauri::async_runtime::spawn_blocking(move || {
                tauri::async_runtime::block_on(advance::execute(
                    &root,
                    goal_id,
                    request,
                    now,
                    verify::dispatch,
                ))
            })
            .await
            .map_err(|_| Error::StoreUnavailable)?
        }
        GoalCampaignSearch::PantaAdoptionStatus { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            panta_assessment::adoption_status(&root, request)
        }
        GoalCampaignSearch::ReviewPantaAdoption { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            panta_assessment::review_adoption(&root, request)
        }
        GoalCampaignSearch::AdoptPanta { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            panta_assessment::adopt(&root, request)
        }
        GoalCampaignSearch::ReviewPantaAssessment { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            panta_assessment::review(&root, request)
        }
        GoalCampaignSearch::AuthorizePantaAssessment { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            panta_assessment::authorize(&root, request)
        }
        GoalCampaignSearch::PantaAssessment { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            panta_assessment::get(&root, request)
        }
        GoalCampaignSearch::ReviewPantaOfficial { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            panta_official::review(&root, request)
        }
        GoalCampaignSearch::ReadPantaOfficial { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            panta_official::read(&root, request, now, verify::dispatch).await
        }
        GoalCampaignSearch::PantaOfficial { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            panta_official::get(&root, request)
        }
        GoalCampaignSearch::ReviewPantaIntake { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            panta_intake::review(&root, request, at)
        }
        GoalCampaignSearch::AuthorizePantaIntake { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            panta_intake::authorize(&root, request, at)
        }
        GoalCampaignSearch::PantaIntake { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            panta_intake::get(&root, request)
        }
        GoalCampaignSearch::ReviewLocalContext { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            local_context::review(&root, request, at)
        }
        GoalCampaignSearch::AuthorizeLocalContext { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            local_context::authorize(&root, request, at)
        }
        GoalCampaignSearch::LocalContext { goal_id, request } => {
            if request.goal_id != goal_id {
                return Err(Error::InvalidRequest);
            }
            local_context::get(&root, request)
        }
        GoalCampaignSearch::Review { goal_id, request } => {
            if request.goal_id != goal_id || request.expected_revision != 0 {
                return Err(Error::InvalidRequest);
            }
            review(&root, request, at, review_binding)
        }
        GoalCampaignSearch::Authorize { goal_id, request } => {
            if request.expected_revision != 0 {
                return Err(Error::InvalidRequest);
            }
            authorize_in_goal(&root, request, at, Some(goal_id), review_binding)
        }
        GoalCampaignSearch::RunDue { goal_id, request } => {
            run_goal_campaign(&root, goal_id, request, now, binding, |work| {
                production_discovery(&root, work)
            })
            .await
        }
        GoalCampaignSearch::Status { goal_id, request } => {
            status_in_goal(&root, request, at, Some(goal_id))
        }
        GoalCampaignSearch::Posting { goal_id, request } => {
            verify::saved_posting(&root, request, Some(goal_id))
        }
    }
}

/// Use the normal campaign input bound and the same launcher as the desktop.
pub fn execute_installed_launcher(input: impl Read) -> std::result::Result<Value, &'static str> {
    #[cfg(windows)]
    {
        worker::manage_launcher(read(input).map_err(|_| "invalid_request")?)
    }
    #[cfg(not(windows))]
    {
        let _ = input;
        Err("platform_unsupported")
    }
}

/// Entry for the installed desktop binary's headless sign-in mode.
#[cfg(windows)]
pub fn run_installed_sign_in_worker() -> std::result::Result<(), campaign_launcher::BootstrapStage>
{
    use campaign_launcher::BootstrapStage as Stage;
    let local = dirs::data_local_dir().ok_or(Stage::LocalDirectory)?;
    let program = std::env::current_exe().map_err(|_| Stage::Executable)?;
    let worker =
        kareero_setup::installed_worker(&program, &local).map_err(|_| Stage::InstalledRelease)?;
    let identifier = env!("KAREERO_DESKTOP_IDENTIFIER");
    let root = local.join(identifier);
    crate::recover_stopped_application_history(&root);
    let scheduler = campaign_launcher::windows::WindowsScheduler::new(identifier);
    let managed = match campaign_launcher::enter_with_outcome(&root, &scheduler, &worker, now()) {
        Ok(managed) => managed,
        Err((_, campaign_launcher::Error::Busy | campaign_launcher::Error::StaleReview)) => {
            return Ok(());
        }
        Err((stage, _)) => return Err(stage),
    };
    tauri::async_runtime::block_on(worker::serve_installed(
        &root,
        managed,
        |expected| kareero_setup::worker_still_active(expected, &local),
        |work| production_discovery(&root, work),
    ))
    .map_err(|_| Stage::WorkerLoop)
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

/// Revalidate eligibility at the point where a native consumer binds its own
/// document or claim. The callback never receives authority to submit.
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

/// Local Panta scope is distinct from a campaign and never runs discovery.
pub(crate) fn with_eligible_panta<T>(
    root: &Path,
    goal_id: Uuid,
    context_id: Uuid,
    assessment_id: Uuid,
    use_eligibility: impl FnOnce(
        &crate::vacancy_assessment::matching::Eligibility,
        &crate::vacancy_assessment::official_observation::OfficialObservation,
    ) -> Result<T>,
) -> Result<T> {
    ids(1, &[goal_id, context_id, assessment_id])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let (eligibility, observation, _) =
        panta_assessment::eligible_source(root, &tx, goal_id, context_id, assessment_id, now())?;
    use_eligibility(&eligibility, &observation)
}

type CertifyDraft = dyn FnOnce(
    &vacancy_assessment::official_observation::OfficialObservation,
    &[crate::profile_facts::ProfileFact],
) -> Result<vacancy_assessment::matching::Eligibility>;

pub(crate) struct DraftEvidence {
    pub observation: vacancy_assessment::official_observation::OfficialObservation,
    pub adopted_selection: Option<vacancy_assessment::Selection>,
    pub expires_at: i64,
    model: Option<(Uuid, Uuid)>,
    pub certify: Box<CertifyDraft>,
}

pub(crate) fn with_draft_evidence<T>(
    root: &Path,
    scope: crate::campaign_document_packet::Scope,
    assessment_id: Uuid,
    action: impl FnOnce(DraftEvidence) -> Result<T>,
) -> Result<T> {
    use crate::career_document_db::{check_read_snapshot, open_initialized_read};
    #[cfg(test)]
    crate::campaign_materials::draft_order::tests::pause_at(root, "before-draft-campaign-read");
    let (mut db, witness) =
        open_initialized_read(root, FILE).map_err(|_| Error::StoreUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    validate_campaign_store(&tx)?;
    let evidence = match scope {
        crate::campaign_document_packet::Scope::Campaign(id) => {
            matching::draft_evidence(root, &tx, id, assessment_id, now())?
        }
        crate::campaign_document_packet::Scope::Panta { goal, context } => {
            panta_assessment::draft_evidence(root, &tx, goal, context, assessment_id, now())?
        }
    };
    check_read_snapshot(&witness, root, FILE).map_err(|_| Error::StoreUnavailable)?;
    if let Some((id, generation)) = evidence.model {
        return matching::with_draft_model(root, id, generation, || action(evidence));
    }
    action(evidence)
}

/// Hold campaign revisions stable while the application store commits its
/// durable claim. The callback completes locally before returning an envelope.
pub(crate) fn with_application_claim<T>(root: &Path, commit: impl FnOnce() -> T) -> Result<T> {
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let _reservation = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    Ok(commit())
}

/// Run the same closed request from an installed CLI or a native caller.
pub async fn execute<F>(
    root: &Path,
    command: Command,
    input: impl Read,
    discover: impl Fn(Discovery) -> F,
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
    discover: impl Fn(Discovery) -> F,
    reader: impl FnOnce(verify::RouteRequest) -> R,
) -> Result<Value>
where
    F: Future<Output = DiscoveryResult>,
    R: Future<Output = verify::RouteOutcome>,
{
    let at = now();
    match command {
        Command::ReviewCandidates | Command::CandidateStatus => {
            let input: advance::Envelope<advance::Occurrence> = read(input)?;
            advance::inspect(
                root,
                input.goal_id,
                input.request,
                at,
                matches!(command, Command::ReviewCandidates),
            )
        }
        Command::AdvanceCandidates => {
            let input: advance::Envelope<advance::Approval> = read(input)?;
            advance::execute(root, input.goal_id, input.request, now, reader).await
        }
        Command::PantaAdoptionStatus => panta_assessment::adoption_status(root, read(input)?),
        Command::ReviewPantaAdoption => panta_assessment::review_adoption(root, read(input)?),
        Command::AdoptPanta => panta_assessment::adopt(root, read(input)?),
        Command::ReviewPantaAssessment => panta_assessment::review(root, read(input)?),
        Command::AuthorizePantaAssessment => panta_assessment::authorize(root, read(input)?),
        Command::PantaAssessment => panta_assessment::get(root, read(input)?),
        Command::ReviewPantaOfficial => panta_official::review(root, read(input)?),
        Command::ReadPantaOfficial => panta_official::read(root, read(input)?, now, reader).await,
        Command::PantaOfficial => panta_official::get(root, read(input)?),
        Command::ReviewPantaIntake => panta_intake::review(root, read(input)?, at),
        Command::AuthorizePantaIntake => panta_intake::authorize(root, read(input)?, at),
        Command::PantaIntake => panta_intake::get(root, read(input)?),
        Command::ReviewLocalContext => local_context::review(root, read(input)?, at),
        Command::AuthorizeLocalContext => local_context::authorize(root, read(input)?, at),
        Command::LocalContext => local_context::get(root, read(input)?),
        Command::Review => match read(input)? {
            PlanReview::AssessmentOnly(request) => matching::retained::review(root, *request, at),
            PlanReview::AdoptAssessmentOnly(request) => {
                matching::retained::adoption::review(root, request, at)
            }
            PlanReview::Search(request) => review(root, *request, at, review_binding),
        },
        Command::Authorize => match read(input)? {
            PlanAuthorization::AssessmentOnly(request) => {
                matching::retained::authorize(root, request, at)
            }
            PlanAuthorization::AdoptAssessmentOnly(request) => {
                matching::retained::adoption::authorize(root, request, at)
            }
            PlanAuthorization::Search(request) => authorize(root, request, at, review_binding),
        },
        Command::RunDue => {
            run_due(
                root,
                read(input)?,
                worker::Mode::Manual,
                now,
                binding,
                discover,
            )
            .await
        }
        Command::Control => worker::change(root, read(input)?, at),
        Command::Worker => worker::serve(root, read(input)?, discover).await,
        Command::Status => status(root, read(input)?, at),
        Command::ReviewBrowser => {
            let review = browser::review(root, read(input)?)?;
            Ok(json!({"version":1,"status":"review","review":review}))
        }
        Command::ReviewBrowserApplication => {
            let review = browser::review_application(root, read(input)?)?;
            Ok(json!({"version":1,"status":"review","review":review}))
        }
        Command::ReviewOfficialSource => verify::official_api::review(root, read(input)?),
        Command::ReadOfficialSource => {
            verify::official_api::read_official(root, read(input)?, now, reader).await
        }
        Command::OpenRetainedSource => {
            verify::official_api::open_retained_source_with(root, read(input)?, webbrowser::open)
        }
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
        Command::Assess => matching::assess(root, read(input)?, at),
        Command::AssessSemantic => matching::production_assessment(root, read(input)?, now).await,
        Command::Assessment => matching::get(root, read(input)?),
        Command::Eligibility => matching::handoff(root, read(input)?),
        Command::AdoptVacancy => matching::adopt(root, read(input)?),
        Command::ReviewHistory => {
            crate::goal_agent::history::review(root, read(input)?, at).map_err(history_error)
        }
        Command::StageHistory => {
            crate::goal_agent::history::confirm(root, read(input)?, at).map_err(history_error)
        }
        Command::HistoryStatus => {
            crate::goal_agent::history::check(root, read(input)?).map_err(history_error)
        }
        Command::ReviewHistoryDraft | Command::StageHistoryDraft | Command::HistoryDraftStatus => {
            use crate::goal_agent::history::DraftAction;
            let action = match command {
                Command::ReviewHistoryDraft => DraftAction::Review,
                Command::StageHistoryDraft => DraftAction::Stage,
                _ => DraftAction::Status,
            };
            crate::goal_agent::history::manage_draft(root, read(input)?, Some(action), at)
                .map_err(history_error)
        }
        Command::VerifyLead => verify::execute(root, read(input)?, now, reader).await,
    }
}

#[cfg(test)]
pub(crate) mod draft_order_fixture;
#[cfg(all(test, target_os = "linux"))]
mod installed_source_input;
#[cfg(test)]
mod tests;
#[cfg(all(test, target_os = "linux", feature = "protected-employer-discovery"))]
pub(crate) use tests::review_employer_packets;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use tests::{
    save_accepted_report_email_occurrences, save_personal_report_occurrences,
    save_report_email_occurrences,
};
