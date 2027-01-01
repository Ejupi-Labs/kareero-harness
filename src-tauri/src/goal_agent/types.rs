use crate::vacancy_assessment::{Criteria, Finding};
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

pub(super) type Result<T> = std::result::Result<T, AgentError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) struct AgentError {
    pub code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    /// The saved letter version a refusal is about.
    #[serde(rename = "letterVersion", skip_serializing_if = "Option::is_none")]
    pub letter_version: Option<uuid::Uuid>,
    /// The application of a list which a refusal is about.
    #[serde(rename = "applicationId", skip_serializing_if = "Option::is_none")]
    pub application_id: Option<uuid::Uuid>,
}
impl AgentError {
    pub(super) fn new(code: &'static str) -> Self {
        Self {
            code,
            revision: None,
            letter_version: None,
            application_id: None,
        }
    }
    pub(super) fn personal_letter(file_version_id: &str) -> Self {
        Self {
            letter_version: uuid::Uuid::parse_str(file_version_id).ok(),
            ..Self::new("personal_letter_not_delivered")
        }
    }
    pub(super) fn about(self, application: &str) -> Self {
        Self {
            application_id: uuid::Uuid::parse_str(application).ok(),
            ..self
        }
    }
    pub(super) fn stale(revision: u64) -> Self {
        Self {
            code: "stale_revision",
            revision: Some(revision),
            letter_version: None,
            application_id: None,
        }
    }
}

pub(super) fn unavailable() -> AgentError {
    AgentError::new("store_unavailable")
}

impl From<rusqlite::Error> for AgentError {
    fn from(_: rusqlite::Error) -> Self {
        unavailable()
    }
}

pub(super) fn now() -> Result<String> {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|_| unavailable())
}

pub(super) fn new_id() -> String {
    Uuid::new_v4().to_string()
}

pub(super) fn uuid(id: &str) -> Result<()> {
    crate::goals::validate_id(id).map_err(|_| AgentError::new("validation"))
}

pub(super) fn text(input: &str, max: usize, empty: bool, multiline: bool) -> Result<String> {
    let value = input.trim();
    if (!empty && value.is_empty())
        || value.chars().count() > max
        || value
            .chars()
            .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\t')))
    {
        return Err(AgentError::new("validation"));
    }
    Ok(value.to_owned())
}

fn required_option<'de, D, T>(reader: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(reader)
}

#[derive(Clone, Copy)]
pub(super) struct Request<'a> {
    pub goal: &'a str,
    pub id: &'a str,
    pub revision: u64,
}

macro_rules! mutation {
    ($name:ident { $($(#[$attr:meta])* $field:ident : $kind:ty),+ $(,)? }) => {
        #[derive(Deserialize, Serialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        pub(crate) struct $name {
            pub goal_id: String,
            pub request_id: String,
            pub expected_revision: u64,
            $($(#[$attr])* pub $field: $kind),+
        }
        impl $name {
            pub(super) fn request(&self) -> Request<'_> {
                Request { goal: &self.goal_id, id: &self.request_id, revision: self.expected_revision }
            }
        }
    };
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReadInput {
    pub goal_id: String,
}

pub(crate) struct CapturedPacketAttachmentsInput {
    pub operation: crate::application_packet::PacketOperation,
    pub version: u32,
}

// Serde's default struct reader also accepts positional arrays. The comparison
// command requires named fields for both the request and its saved operation.
pub(super) fn named_fields<'de, D, T>(reader: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
    use std::{fmt, marker::PhantomData};

    struct Named<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Named<T> {
        type Value = T;

        fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
            out.write_str("an object with named fields")
        }

        fn visit_map<M: MapAccess<'de>>(self, map: M) -> std::result::Result<T, M::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    reader.deserialize_map(Named(PhantomData))
}

impl<'de> Deserialize<'de> for CapturedPacketAttachmentsInput {
    fn deserialize<D: serde::Deserializer<'de>>(reader: D) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            #[serde(deserialize_with = "named_fields")]
            operation: crate::application_packet::PacketOperation,
            version: u32,
        }

        let Request { operation, version } = named_fields(reader)?;
        Ok(Self { operation, version })
    }
}

mutation!(UpdateInput {
    action: UpdateAction
});
mutation!(SendInput {
    application_id: String,
    mandate_id: String
});
mutation!(ReconcileInput {
    application_id: String
});
mutation!(BatchInput { applications: Vec<BatchItem>, expires_at: String });
mutation!(StopBatchInput { batch_id: String });
mutation!(RunTurnInput {
    model_id: String,
    connection_generation: String,
    instruction: String,
    context_scope: ContextScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    saved_vacancy_search: Option<SavedVacancySearch>
});
mutation!(ControlTurnInput {
    turn_id: String,
    action: TurnAction
});

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct BatchItem {
    pub application_id: String,
    pub review_digest: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ContextScope {
    pub include_session_note: bool,
    pub include_selected_vacancy: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedVacancySearch {
    pub terms: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TurnAction {
    Stop,
    Resume,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum UpdateAction {
    SaveContext {
        note: String,
    },
    SearchSavedVacancies {
        terms: String,
    },
    RecordVacancySearch {
        vacancy_id: String,
    },
    AssessVacancy {
        vacancy_id: String,
        criteria: Option<Box<Criteria>>,
    },
    PrepareMaterials {
        vacancy_id: String,
    },
    UseReviewedPacket {
        vacancy_id: String,
        packet_operation_id: String,
    },
    ReviewApplication {
        account_id: String,
        account_generation: String,
        recipient: String,
        subject: String,
        body: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        campaign_packet: Option<Box<CampaignMailPacket>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        panta_packet: Option<Box<PantaMailPacket>>,
    },
    ApproveApplication {
        application_id: String,
        review_digest: String,
    },
    RevokeApplication {
        application_id: String,
        mandate_id: String,
    },
    SaveFollowup {
        application_id: String,
        note: String,
        reminder_on: Option<String>,
    },
    RecordEmployerReply {
        application_id: String,
        review_digest: String,
        attempt_id: String,
        provider_ref: String,
        settled_at: String,
        response: EmployerResponse,
        #[serde(deserialize_with = "required_option")]
        received_on: Option<String>,
        note: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EmployerResponse {
    Reply,
    Interview,
    Offer,
    Rejection,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReportedReply {
    pub goal_id: String,
    pub request_id: String,
    pub revision: u64,
    pub application_id: String,
    pub review_digest: String,
    pub attempt_id: String,
    pub provider_ref: String,
    pub settled_at: String,
    pub response: EmployerResponse,
    #[serde(deserialize_with = "required_option")]
    pub received_on: Option<String>,
    pub note: String,
    pub recorded_at: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Context {
    pub note: String,
    pub selected_vacancy_id: Option<String>,
    #[serde(default)]
    pub selected_vacancy: Option<Vacancy>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Vacancy {
    pub id: String,
    pub title: String,
    pub employer: Option<String>,
    pub provider: String,
    pub observed_at: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Assessment {
    pub vacancy_id: String,
    pub source_revision: Option<String>,
    pub needs_review: bool,
    pub findings: Vec<Finding>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FactReference {
    pub id: String,
    pub revision: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Packet {
    pub vacancy_id: String,
    pub operation_id: Option<String>,
    pub version: Option<u32>,
    pub facts: Vec<FactReference>,
    pub draft: Option<crate::application_packet::PacketDraft>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Attachment {
    pub name: String,
    pub sha256: String,
    pub bytes: usize,
}

#[derive(Debug, Serialize)]
pub(crate) struct CapturedPacketAttachments {
    pub packet: crate::application_packet::PacketVersion,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CampaignMailPacket {
    pub campaign_id: uuid::Uuid,
    pub assessment_id: uuid::Uuid,
    pub operation: crate::campaign_document_packet::Operation,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PantaMailPacket {
    pub context_id: uuid::Uuid,
    pub assessment_id: uuid::Uuid,
    pub operation: crate::campaign_document_packet::Operation,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub(crate) enum MailPacketBinding {
    Campaign(CampaignMailPacket),
    Panta(PantaMailPacket),
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CampaignMailEvidence {
    pub packet: MailPacketBinding,
    pub verification_id: uuid::Uuid,
    pub source_url: String,
    pub evidence_digest: String,
    pub excerpt: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApplicationReview {
    pub account_id: String,
    pub account_label: String,
    pub account_generation: String,
    pub sender_key: String,
    pub recipient: String,
    pub subject: String,
    pub body: String,
    pub vacancy_id: String,
    pub vacancy_title: String,
    pub posting_identity: String,
    pub packet_operation_id: String,
    pub packet_version: u32,
    pub attachments: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign_mail: Option<Box<CampaignMailEvidence>>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DeliveryStatus {
    Review,
    Approved,
    Revoked,
    Sending,
    Sent,
    NotSent,
    Uncertain,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeliveryReceipt {
    pub attempt_id: String,
    pub provider_ref: String,
    pub settled_at: String,
}

#[derive(Debug, Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MailExpiryClosure {
    pub(super) attempt_id: String,
    pub(super) cutoff: String,
    pub(super) observed_at: String,
    pub(super) wall_elapsed_ns: u64,
    pub(super) monotonic_lower_ns: u64,
    pub(super) monotonic_upper_ns: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Followup {
    pub note: String,
    pub reminder_on: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Application {
    pub id: String,
    pub status: DeliveryStatus,
    pub review_digest: String,
    pub review: ApplicationReview,
    pub mandate_id: Option<String>,
    pub receipt: Option<DeliveryReceipt>,
    pub followup: Option<Followup>,
    pub(super) attempt_id: Option<String>,
    pub(super) approved_until: Option<String>,
    pub(super) batch_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) expiry_before_handoff: Option<MailExpiryClosure>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BatchStatus {
    Running,
    Completed,
    Stopped,
    Expired,
    Interrupted,
    Uncertain,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Batch {
    pub id: String,
    pub application_ids: Vec<String>,
    pub expires_at: String,
    pub status: BatchStatus,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TurnStatus {
    Running,
    Complete,
    Stopped,
    Disconnected,
    Interrupted,
    BudgetExhausted,
    ModelUnavailable,
    ModelOutputInvalid,
    ToolUnavailable,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TurnEntry {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub created_at: String,
    pub result: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Turn {
    pub id: String,
    pub goal_id: String,
    pub model_id: String,
    pub instruction: String,
    pub context_scope: ContextScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_vacancy_search: Option<SavedVacancySearch>,
    pub status: TurnStatus,
    pub model_calls: u8,
    pub tool_calls: u8,
    pub entries: Vec<TurnEntry>,
    pub(super) context_data: serde_json::Value,
    pub(super) model_binding: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) completed_tools: Vec<ToolCompletion>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) finish_without_tools: bool,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct ToolCompletion {
    pub proposal: [u8; 32],
    pub work: [u8; 32],
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Event {
    pub id: String,
    pub kind: String,
    pub detail: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct Step {
    pub id: &'static str,
    pub label: &'static str,
    pub status: &'static str,
    pub detail: &'static str,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Session {
    pub goal_id: String,
    pub revision: u64,
    pub context: Context,
    #[serde(skip_deserializing)]
    pub plan: Vec<Step>,
    pub events: Vec<Event>,
    pub vacancies: Vec<Vacancy>,
    pub assessment: Option<Assessment>,
    pub packet: Option<Packet>,
    pub applications: Vec<Application>,
    #[serde(skip_deserializing)]
    pub reported_replies: Option<Vec<ReportedReply>>,
    // The local state remembers only how many independently stored replies
    // must exist. Neither this count nor any serialized projection proves one.
    #[serde(default, skip_serializing)]
    pub(super) employer_reply_count: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub companion_applications: Vec<super::companion_application::Receipt>,
    pub batches: Vec<Batch>,
    pub turns: Vec<Turn>,
    /// The applications whose send this process still holds. It is set for each
    /// reply and never saved.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub running_sends: Option<Vec<String>>,
}

impl Session {
    pub(super) fn empty(goal: &str) -> Self {
        Self {
            goal_id: goal.into(),
            revision: 0,
            context: Context::default(),
            plan: Vec::new(),
            events: Vec::new(),
            vacancies: Vec::new(),
            assessment: None,
            packet: None,
            applications: Vec::new(),
            reported_replies: Some(Vec::new()),
            employer_reply_count: 0,
            companion_applications: Vec::new(),
            batches: Vec::new(),
            turns: Vec::new(),
            running_sends: None,
        }
    }

    pub(super) fn event(&mut self, kind: &str, detail: &str) -> Result<()> {
        if self.events.len() >= 64 {
            self.events.remove(0);
        }
        self.events.push(Event {
            id: new_id(),
            kind: kind.into(),
            detail: detail.into(),
            created_at: now()?,
        });
        Ok(())
    }

    pub(super) fn application(&mut self, id: &str) -> Result<&mut Application> {
        uuid(id)?;
        self.applications
            .iter_mut()
            .find(|app| app.id == id)
            .ok_or(AgentError::new("application_not_found"))
    }
}
