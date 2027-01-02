//! The native interface used by the installed Companion session.
use super::{
    companion_application::{self as ledger, Binding, ConfirmedEvidence, RequestBinding, State},
    delivery_reports::{Answer, Saved},
    employer_exclusions,
    store::sha_hex,
    types::{AgentError, text},
};
use crate::{
    campaign::{application_channel::current_inspection, retained_browser::Reference},
    campaign_document_packet::{Member, Operation, Role},
    career_documents::VerifiedMember,
    vacancy_assessment::official_observation::OfficialIdentity,
};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path};
use time::OffsetDateTime;
use uuid::Uuid;

const MAX_FILE_BYTES: usize = 1_048_576;
const MAX_FIELD_BYTES: usize = 2_000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Error {
    pub(crate) code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    revision: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    letter_version: Option<Uuid>,
}

impl Error {
    pub(crate) fn new(code: &'static str) -> Self {
        AgentError::new(code).into()
    }

    /// The installed host ended its session when it reported this.
    #[cfg(any(windows, test))]
    pub(crate) fn ends_session(&self) -> bool {
        matches!(
            self.code,
            "application_form_changed"
                | "chrome_unreached"
                | "companion_session_unavailable"
                | "address_not_checkable"
                | "attached_tab_lost"
                | "form_needs_person"
                | "other_page_attached"
                | "unsupported_form"
        )
    }

    /// A refusal the installed Windows host reported for its own step.
    #[cfg(any(windows, test))]
    pub(crate) fn from_host(error: &serde_json::Value) -> Self {
        let code = match error["code"].as_str() {
            Some("address_not_checkable") => "address_not_checkable",
            Some("application_form_changed") => "application_form_changed",
            Some("application_history_requires_review") => "application_history_requires_review",
            Some("application_not_found") => "application_not_found",
            Some("application_review_changed") => "application_review_changed",
            Some("attached_tab_lost") => "attached_tab_lost",
            Some("chrome_unreached") => "chrome_unreached",
            Some("companion_session_unavailable") => "companion_session_unavailable",
            Some("duplicate_application") => "duplicate_application",
            Some("employer_excluded") => "employer_excluded",
            Some("employer_match_needs_answer") => "employer_match_needs_answer",
            Some("employer_unknown") => "employer_unknown",
            Some("employer_exclusions_unavailable") => "employer_exclusions_unavailable",
            Some("form_needs_person") => "form_needs_person",
            Some("goal_unavailable") => "goal_unavailable",
            Some("history_source_unavailable") => "history_source_unavailable",
            Some("mandate_unavailable") => "mandate_unavailable",
            Some("other_page_attached") => "other_page_attached",
            Some("personal_letter_not_delivered") => "personal_letter_not_delivered",
            Some("request_conflict") => "request_conflict",
            Some("stale_packet") => "stale_packet",
            Some("stale_revision") => "stale_revision",
            Some("store_unavailable") => "store_unavailable",
            Some("unsupported_form") => "unsupported_form",
            Some("write_outcome_unknown") => "write_outcome_unknown",
            Some("validation") => "validation",
            Some("vacancy_changed") => "vacancy_changed",
            Some("vacancy_check_needed") => "vacancy_check_needed",
            Some("vacancy_closed") => "vacancy_closed",
            _ => "companion_unavailable",
        };
        Self {
            code,
            revision: error["revision"].as_u64(),
            letter_version: error["letterVersion"]
                .as_str()
                .and_then(|id| Uuid::parse_str(id).ok()),
        }
    }
}

/// Why the installed host ends a form session before it acts on the page. Each
/// is reported before anything is reserved, filled in or submitted.
#[derive(Clone, Copy)]
pub enum HostStop {
    SessionEnded,
    ChromeUnreached,
    FormChanged,
    FormUnsupported,
    PersonNeeded,
    OtherPage,
    /// The saved address has a part which the Companion never reports.
    AddressNotCheckable,
    TabLost,
}

impl HostStop {
    /// What a lost first reading of a page means, just after its tab was
    /// attached. The Companion reports a tab's address without its query and
    /// fragment, and ends the session when the tab has one.
    pub fn at_first_reading(self) -> Self {
        match self {
            Self::ChromeUnreached => Self::TabLost,
            stop => stop,
        }
    }
}

/// Whether the address a tab reports can be compared with this saved one. A
/// query often names the job, so it is never left out of the comparison.
pub fn check_saved_address(saved: &str) -> std::result::Result<(), HostStop> {
    if saved.contains(['?', '#']) {
        return Err(HostStop::AddressNotCheckable);
    }
    Ok(())
}

impl From<HostStop> for Error {
    fn from(stop: HostStop) -> Self {
        Self::new(match stop {
            HostStop::SessionEnded => "companion_session_unavailable",
            HostStop::ChromeUnreached => "chrome_unreached",
            HostStop::FormChanged => "application_form_changed",
            HostStop::FormUnsupported => "unsupported_form",
            HostStop::PersonNeeded => "form_needs_person",
            HostStop::OtherPage => "other_page_attached",
            HostStop::AddressNotCheckable => "address_not_checkable",
            HostStop::TabLost => "attached_tab_lost",
        })
    }
}

/// A form as the Companion read it from the attached page.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObservedForm {
    pub witness: Uuid,
    pub form_digest: String,
    pub destination: String,
    pub controls: Vec<Control>,
}

/// Read what the Companion answered about the form. It gives no other field
/// with an answer which is not a form, so that answer decides the reason.
pub fn read_form(
    mut reply: serde_json::Value,
    destination: &str,
) -> std::result::Result<ObservedForm, HostStop> {
    let outcome = reply
        .as_object_mut()
        .and_then(|fields| fields.remove("outcome"));
    match outcome.as_ref().and_then(serde_json::Value::as_str) {
        Some("observed") => {}
        Some("unsupported") => return Err(HostStop::FormUnsupported),
        Some("awaiting_person") => return Err(HostStop::PersonNeeded),
        Some("busy") => return Err(HostStop::ChromeUnreached),
        _ => return Err(HostStop::FormChanged),
    }
    serde_json::from_value::<ObservedForm>(reply)
        .ok()
        .filter(|form| form.destination == destination)
        .ok_or(HostStop::FormChanged)
}

impl From<AgentError> for Error {
    fn from(error: AgentError) -> Self {
        Self {
            code: error.code,
            revision: error.revision,
            letter_version: error.letter_version,
        }
    }
}

fn changed() -> Error {
    AgentError::new("application_review_changed").into()
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selection {
    pub reference: Reference,
    pub assessment_id: Uuid,
    pub inspection_id: Uuid,
    pub packet: Packet,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Packet {
    pub packet_version_id: Uuid,
    pub review_digest: String,
}

impl From<Packet> for Operation {
    fn from(value: Packet) -> Self {
        Self {
            packet_version_id: value.packet_version_id,
            review_digest: value.review_digest,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PacketContextInput {
    pub goal_id: Uuid,
    pub campaign_id: Uuid,
    pub assessment_id: Uuid,
    pub packet: Packet,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PacketContext {
    pub reference: Option<Reference>,
    pub inspection_id: Option<Uuid>,
    pub channel_review: Option<serde_json::Value>,
    #[serde(skip)]
    pub(crate) saved_address: Option<String>,
    /// The browser host refuses this saved address, so no tab is asked for.
    pub address_not_checkable: bool,
    #[serde(flatten)]
    pub status: Status,
}

pub fn packet_context(root: &Path, input: PacketContextInput) -> Result<PacketContext> {
    let PacketContextInput {
        goal_id,
        campaign_id,
        assessment_id,
        packet,
    } = input;
    crate::goal_store::GoalStore::new(root)
        .get_existing_goal(&goal_id.to_string())
        .map_err(|_| Error::new("goal_unavailable"))?;
    let packet: Operation = packet.into();
    let status = with_report(
        root,
        &goal_id.to_string(),
        ledger::packet_status(root, goal_id, campaign_id, assessment_id, &packet)?,
    );
    let saved = crate::campaign_document_packet::check(root, &packet)
        .map_err(|_| Error::new("store_unavailable"))?;
    let channel_allowed = match saved {
        Some(receipt) if receipt.belongs_to(goal_id, campaign_id, assessment_id) => receipt
            .allows_channel_context(root)
            .map_err(|_| Error::new("store_unavailable"))?,
        _ => false,
    };
    let channel = if channel_allowed {
        match crate::campaign::application_channel::for_packet(
            root,
            goal_id,
            campaign_id,
            assessment_id,
        ) {
            Ok(channel) => channel,
            Err(
                crate::campaign::Error::ReviewUnavailable | crate::campaign::Error::StaleRevision,
            ) => None,
            Err(_) => return Err(Error::new("store_unavailable")),
        }
    } else {
        None
    };
    Ok(PacketContext {
        reference: channel.as_ref().map(|item| item.reference),
        inspection_id: channel.as_ref().and_then(|item| item.inspection_id),
        saved_address: channel.as_ref().and_then(|item| item.address.clone()),
        address_not_checkable: channel
            .as_ref()
            .and_then(|item| item.address.as_deref())
            .is_some_and(|address| check_saved_address(address).is_err()),
        channel_review: channel.map(|item| item.review),
        status,
    })
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlKind {
    Text,
    Email,
    Tel,
    Url,
    Textarea,
    File,
    Activate,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
pub enum MediaType {
    #[serde(rename = "application/pdf")]
    Pdf,
    #[serde(rename = "application/vnd.openxmlformats-officedocument.wordprocessingml.document")]
    Docx,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Control {
    pub id: String,
    pub kind: ControlKind,
    pub label: String,
    pub required: bool,
    pub accepted_media_types: Vec<MediaType>,
}

/// This object is built by the installed browser adapter from the correlated
/// live frame. It is not a request from the renderer.
#[derive(Clone, Eq, PartialEq)]
pub struct WitnessedForm {
    pub session_id: Uuid,
    pub grant_revision: u32,
    pub inspection_sequence: u32,
    pub witness: Uuid,
    pub form_digest: String,
    pub destination: String,
    pub controls: Vec<Control>,
    pub expires_at: i64,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Choice {
    Answer {
        control_id: String,
        value: String,
    },
    Document {
        control_id: String,
        file_version_id: String,
    },
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Disclosure {
    Answer {
        control_id: String,
        label: String,
        value: String,
    },
    Document {
        control_id: String,
        label: String,
        file_version_id: String,
        role: &'static str,
        filename: String,
        media_type: MediaType,
        size: usize,
        sha256: String,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewedDocument {
    pub control_id: String,
    pub role: String,
    pub file_version_id: String,
    pub filename: String,
    pub content_digest: String,
}

pub(super) fn role_name(role: &Role) -> &'static str {
    match role {
        Role::Cv => "cv",
        Role::CoverLetter => "cover_letter",
        Role::Other => "other",
    }
}

impl Disclosure {
    fn control(&self) -> &str {
        match self {
            Self::Answer { control_id, .. } | Self::Document { control_id, .. } => control_id,
        }
    }

    fn document(&self) -> Option<ReviewedDocument> {
        match self {
            Self::Document {
                control_id,
                role,
                file_version_id,
                filename,
                sha256,
                ..
            } => Some(ReviewedDocument {
                control_id: control_id.clone(),
                role: (*role).into(),
                file_version_id: file_version_id.clone(),
                filename: filename.clone(),
                content_digest: sha256.clone(),
            }),
            Self::Answer { .. } => None,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review<'a> {
    pub attempt_id: Uuid,
    pub expected_revision: u64,
    pub review_digest: &'a str,
    pub destination: &'a str,
    pub expires_at: i64,
    pub disclosures: &'a [Disclosure],
}

/// The UI supplies this binding only after the person confirms the named action.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Approval {
    pub request_id: Uuid,
    pub attempt_id: Uuid,
    pub expected_revision: u64,
    pub review_digest: String,
}

impl From<Approval> for RequestBinding {
    fn from(value: Approval) -> Self {
        Self {
            request_id: value.request_id,
            attempt_id: value.attempt_id,
            expected_revision: value.expected_revision,
            review_digest: value.review_digest,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub revision: u64,
    pub attempt: Option<Attempt>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub attempt_id: Uuid,
    pub review_digest: String,
    pub provider_reference: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub documents: Vec<ReviewedDocument>,
    pub state: &'static str,
    /// What the person answered about the form, when they stopped it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) report: Option<Reported>,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Reported {
    Answered { answer: Answer, at: String },
    Unreadable,
}

fn with_report(root: &Path, goal: &str, value: ledger::Status) -> Status {
    let mut status = Status::from(value);
    if let Some(attempt) = &mut status.attempt {
        attempt.report = match ledger::report(root, goal, attempt.attempt_id) {
            Saved::None => None,
            Saved::Answered(_, last) => Some(Reported::Answered {
                answer: last.answer,
                at: last.at,
            }),
            Saved::Unreadable => Some(Reported::Unreadable),
        };
    }
    status
}

impl From<ledger::Status> for Status {
    fn from(value: ledger::Status) -> Self {
        Self {
            revision: value.revision,
            attempt: value.receipt.map(|row| Attempt {
                attempt_id: row.attempt_id,
                review_digest: row.review_digest,
                provider_reference: row.confirmation.map(|receipt| receipt.provider_reference),
                documents: row.documents,
                state: match row.state {
                    State::PlacementUncertain => "placement_uncertain",
                    State::Placed => "placed",
                    State::PlacementStopped => "placement_stopped",
                    State::Approved => "approved",
                    State::Stopped => "stopped",
                    State::Uncertain => "uncertain",
                    State::Confirmed => "confirmed",
                },
                report: None,
            }),
        }
    }
}

/// Bytes exist in this frame only after the durable placement reservation.
pub struct Placement<'a> {
    pub disclosure: &'a Disclosure,
    pub bytes: Option<&'a [u8]>,
}

/// The native adapter constructs this only from positive provider evidence.
pub struct ProviderReceipt {
    pub attempt_id: Uuid,
    pub provider_reference: String,
}

pub struct ReviewedApplication {
    goal: String,
    attempt: Uuid,
    form: WitnessedForm,
    binding: Binding,
    review_digest: String,
    disclosures: Vec<Disclosure>,
}

fn stable_digest(value: &impl Serialize) -> Result<String> {
    Ok(sha_hex(&serde_json::to_vec(value).map_err(|_| changed())?))
}

fn validate_form(form: &WitnessedForm, expected_destination: &str) -> Result<()> {
    let mut ids = HashSet::new();
    let now = OffsetDateTime::now_utc().unix_timestamp();
    if form.session_id.get_version_num() != 4
        || form.witness.get_version_num() != 4
        || form.grant_revision == 0
        || form.inspection_sequence == 0
        || form.expires_at <= now
        || form.expires_at > now.saturating_add(300)
        || sha_hex(form.destination.as_bytes()) != expected_destination
        || form.form_digest.len() != 64
        || !form
            .form_digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || !(2..=16).contains(&form.controls.len())
        || form.controls.iter().any(|control| {
            !ids.insert(control.id.as_str())
                || text(&control.id, 128, false, false).as_deref() != Ok(control.id.as_str())
                || text(&control.label, 256, false, false).as_deref() != Ok(control.label.as_str())
                || control.accepted_media_types.len() > 2
                || (control.kind != ControlKind::File && !control.accepted_media_types.is_empty())
        })
        || form
            .controls
            .iter()
            .filter(|control| control.kind == ControlKind::Activate)
            .count()
            != 1
    {
        return Err(changed());
    }
    Ok(())
}

fn find_member<'a>(members: &'a [VerifiedMember], version: &str) -> Result<&'a VerifiedMember> {
    members
        .iter()
        .find(|file| file.member.file_version_id == version)
        .ok_or_else(changed)
}

fn document_media_type(filename: &str) -> Result<MediaType> {
    match filename
        .rsplit_once('.')
        .map(|(_, suffix)| suffix.to_ascii_lowercase())
        .as_deref()
    {
        Some("pdf") => Ok(MediaType::Pdf),
        Some("docx") => Ok(MediaType::Docx),
        _ => Err(changed()),
    }
}

fn select_disclosures(
    controls: &[Control],
    choices: Vec<Choice>,
    reviewed_members: &[Member],
    members: &[VerifiedMember],
) -> Result<Vec<Disclosure>> {
    if choices.len() > controls.len() {
        return Err(changed());
    }
    let mut selected = Vec::with_capacity(choices.len());
    for choice in choices {
        let id = match &choice {
            Choice::Answer { control_id, .. } | Choice::Document { control_id, .. } => control_id,
        };
        let control = controls
            .iter()
            .find(|control| control.id == *id)
            .ok_or_else(changed)?;
        if selected
            .iter()
            .any(|item: &Disclosure| item.control() == id)
        {
            return Err(changed());
        }
        let label = control.label.clone();
        let disclosure = match choice {
            Choice::Answer { control_id, value }
                if matches!(
                    control.kind,
                    ControlKind::Text
                        | ControlKind::Email
                        | ControlKind::Tel
                        | ControlKind::Url
                        | ControlKind::Textarea
                ) && value.len() <= MAX_FIELD_BYTES
                    && text(
                        &value,
                        MAX_FIELD_BYTES,
                        false,
                        control.kind == ControlKind::Textarea,
                    )
                    .as_deref()
                        == Ok(value.as_str()) =>
            {
                Disclosure::Answer {
                    control_id,
                    label,
                    value,
                }
            }
            Choice::Document {
                control_id,
                file_version_id,
            } if control.kind == ControlKind::File => {
                let file = find_member(members, &file_version_id)?;
                let member = reviewed_members
                    .iter()
                    .find(|member| member.file_version_id == file_version_id)
                    .ok_or_else(changed)?;
                let media_type = document_media_type(&file.member.filename)?;
                if !control.accepted_media_types.contains(&media_type)
                    || !(1..=MAX_FILE_BYTES).contains(&file.bytes.len())
                {
                    return Err(changed());
                }
                Disclosure::Document {
                    control_id,
                    label,
                    file_version_id,
                    role: role_name(&member.role),
                    filename: file.member.filename.clone(),
                    media_type,
                    size: file.bytes.len(),
                    sha256: file.member.content_digest.clone(),
                }
            }
            _ => return Err(changed()),
        };
        selected.push(disclosure);
    }
    if controls.iter().any(|control| {
        control.required
            && control.kind != ControlKind::Activate
            && !selected.iter().any(|item| item.control() == control.id)
    }) || !selected
        .iter()
        .any(|item| matches!(item, Disclosure::Document { role: "cv", .. }))
    {
        return Err(changed());
    }
    Ok(selected)
}

/// Name a changed or closed posting before the inspection check, which refuses
/// it too but cannot say why. Opening a form sends nothing, so an old check may
/// still open one.
fn refuse_withdrawn_posting(root: &Path, selection: &Selection) -> Result<()> {
    match crate::campaign::source_check::send_hold(
        root,
        selection.reference.campaign_id,
        selection.assessment_id,
        crate::campaign::now(),
    ) {
        Ok(Some(code @ ("vacancy_changed" | "vacancy_closed"))) => {
            Err(employer_exclusions::named_first(
                root,
                &selection.packet.clone().into(),
                None,
                AgentError::new(code),
            )
            .into())
        }
        _ => Ok(()),
    }
}

pub fn page_to_attach(root: &Path, selection: &Selection) -> Result<String> {
    refuse_withdrawn_posting(root, selection)?;
    current_inspection(
        root,
        selection.reference,
        selection.assessment_id,
        selection.inspection_id,
    )
    .map(|inspection| inspection.page_url)
    .map_err(|_| changed())
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostedRoute {
    adapter: &'static str,
    pub page_url: String,
    pub destination: String,
    pub title: String,
}

/// Ask about the employer before a form is opened, so that nothing is typed
/// for an application which would then be refused.
pub fn check_employer(root: &Path, selection: &Selection) -> Result<()> {
    let saved = crate::campaign_document_packet::check(root, &selection.packet.clone().into())
        .map_err(|_| Error::new("store_unavailable"))?
        .ok_or_else(changed)?;
    Ok(employer_exclusions::check_saved(root, saved.source())?)
}

pub fn hosted_route(root: &Path, selection: &Selection) -> Result<HostedRoute> {
    refuse_withdrawn_posting(root, selection)?;
    let inspection = current_inspection(
        root,
        selection.reference,
        selection.assessment_id,
        selection.inspection_id,
    )
    .map_err(|_| changed())?;
    let page = fillable_page(
        &inspection.identity,
        &inspection.title,
        &inspection.page_url,
    )?;
    let post = lever_page(&inspection.post_url)?;
    if page.origin() != post.origin()
        || page.path() != post.path()
        || post.fragment().is_some()
        || post
            .query()
            .is_some_and(|query| Some(query) != page.query())
    {
        return Err(Error::new("unsupported_form"));
    }
    Ok(HostedRoute {
        adapter: "lever_hosted",
        page_url: inspection.page_url,
        destination: inspection.post_url,
        title: inspection.title,
    })
}

/// Whether a browser form exists at all for the jobs of this source.
pub(crate) fn fills_forms_of(identity: &OfficialIdentity) -> bool {
    identity.authority == "lever"
}

/// The application page of a saved job, when a form can be filled in there.
/// Everything asked here is known from the saved job, before a tab is attached.
pub(crate) fn fillable_page(
    identity: &OfficialIdentity,
    title: &str,
    page_url: &str,
) -> Result<url::Url> {
    let page = lever_page(page_url)?;
    let expected = format!("/{}/{}/apply", identity.tenant, identity.posting_id);
    if !fills_forms_of(identity)
        || page.path() != expected
        || text(title, 200, false, false).as_deref() != Ok(title)
    {
        return Err(Error::new("unsupported_form"));
    }
    Ok(page)
}

pub fn lever_page(raw: &str) -> Result<url::Url> {
    let unavailable = || Error::new("unsupported_form");
    let parsed = url::Url::parse(raw).map_err(|_| unavailable())?;
    let Some(segments) = parsed.path_segments() else {
        return Err(unavailable());
    };
    let segments: Vec<_> = segments.take(4).collect();
    let [tenant, posting, "apply"] = segments.as_slice() else {
        return Err(unavailable());
    };
    if raw.len() > 1024
        || parsed.as_str() != raw
        || parsed.scheme() != "https"
        || !matches!(
            parsed.host_str(),
            Some("jobs.lever.co" | "jobs.eu.lever.co")
        )
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
        || !(1..=128).contains(&tenant.len())
        || !tenant
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || !tenant.as_bytes()[0].is_ascii_alphanumeric()
        || Uuid::parse_str(posting)
            .ok()
            .is_none_or(|id| id.to_string() != posting.to_ascii_lowercase())
    {
        return Err(unavailable());
    }
    Ok(parsed)
}

impl ReviewedApplication {
    pub fn review(
        root: &Path,
        selection: Selection,
        form: WitnessedForm,
        choices: Vec<Choice>,
    ) -> Result<Self> {
        refuse_withdrawn_posting(root, &selection)?;
        let inspection = current_inspection(
            root,
            selection.reference,
            selection.assessment_id,
            selection.inspection_id,
        )
        .map_err(|_| changed())?;
        validate_form(&form, &inspection.destination_digest)?;
        let mut binding = Binding {
            reference: inspection.reference,
            assessment_id: inspection.assessment_id,
            inspection_id: inspection.inspection_id,
            passive_digest: inspection.passive_digest,
            campaign_revision: inspection.campaign_revision,
            control_revision: inspection.control_revision,
            packet: selection.packet.into(),
            destination_digest: inspection.destination_digest,
            form_digest: form.form_digest.clone(),
            form_witness_digest: stable_digest(&(
                "companion-form-witness-v1",
                form.session_id,
                form.grant_revision,
                form.inspection_sequence,
                form.witness,
            ))?,
            placement_digest: String::new(),
            expires_at: form.expires_at,
        };
        let (packet, members) = binding.materials(root).map_err(|refusal| {
            employer_exclusions::named_first(root, &binding.packet, None, refusal)
        })?;
        // Also asked here: an exclusion can be saved while the form is open.
        employer_exclusions::check_saved(root, packet.source())?;
        let disclosures = select_disclosures(&form.controls, choices, packet.members(), &members)?;
        binding.placement_digest = stable_digest(&("companion-form-placement-v1", &disclosures))?;
        let review_digest = binding.digest()?;
        Ok(Self {
            goal: binding.reference.goal_id.to_string(),
            attempt: Uuid::new_v4(),
            form,
            binding,
            review_digest,
            disclosures,
        })
    }

    pub fn view(&self, root: &Path) -> Result<Review<'_>> {
        Ok(Review {
            attempt_id: self.attempt,
            expected_revision: ledger::status(root, &self.goal, self.attempt)?.revision,
            review_digest: &self.review_digest,
            destination: &self.form.destination,
            expires_at: self.binding.expires_at,
            disclosures: &self.disclosures,
        })
    }

    fn action(&self, current: &WitnessedForm, approval: Approval) -> Result<RequestBinding> {
        if current != &self.form
            || approval.attempt_id != self.attempt
            || approval.review_digest != self.review_digest
        {
            return Err(changed());
        }
        Ok(approval.into())
    }

    pub fn place(
        &self,
        root: &Path,
        current: &WitnessedForm,
        approval: Approval,
        place: impl FnMut(Placement<'_>) -> bool,
    ) -> Result<Status> {
        let request = self.action(current, approval)?;
        let documents = self
            .disclosures
            .iter()
            .filter_map(Disclosure::document)
            .collect();
        let Some(reserved) =
            ledger::reserve_placement(root, &self.goal, &request, self.binding.clone(), documents)?
        else {
            return unknown_on_failure(status(root, self.binding.reference.goal_id, self.attempt));
        };
        // The form is reserved and may hold part of the data from here on.
        unknown_on_failure(self.fill(root, reserved, place))
    }

    fn fill(
        &self,
        root: &Path,
        reserved: ledger::PlacementReservation,
        mut place: impl FnMut(Placement<'_>) -> bool,
    ) -> Result<Status> {
        if reserved.receipt.state != State::PlacementUncertain {
            return Err(changed());
        }
        for disclosure in &self.disclosures {
            let bytes = match disclosure {
                Disclosure::Document {
                    file_version_id,
                    size,
                    sha256,
                    ..
                } => {
                    let file = find_member(&reserved.members, file_version_id)?;
                    if file.bytes.len() != *size || &file.member.content_digest != sha256 {
                        return Err(changed());
                    }
                    Some(file.bytes.as_slice())
                }
                Disclosure::Answer { .. } => None,
            };
            if !place(Placement { disclosure, bytes }) {
                return status(root, self.binding.reference.goal_id, self.attempt);
            }
        }
        Ok(ledger::complete_placement(
            root,
            &self.goal,
            self.attempt,
            &self.review_digest,
            &self.binding.placement_digest,
        )?
        .into())
    }

    pub fn submit(
        &self,
        root: &Path,
        current: &WitnessedForm,
        approval: Approval,
        submit: impl FnOnce(Uuid, &[Disclosure]) -> Option<ProviderReceipt>,
    ) -> Result<Status> {
        let request = self.action(current, approval)?;
        let approved = ledger::approve(root, &self.goal, &request, self.binding.clone())?;
        if approved
            .receipt
            .as_ref()
            .is_none_or(|item| item.state != State::Approved)
        {
            return Ok(approved.into());
        }
        let claim = RequestBinding {
            request_id: Uuid::new_v4(),
            expected_revision: approved.revision,
            ..request
        };
        if ledger::claim(root, &self.goal, &claim, || Ok(self.binding.clone()))?.is_none() {
            return unknown_on_failure(status(root, self.binding.reference.goal_id, self.attempt));
        }
        if let Some(receipt) = submit(self.attempt, &self.disclosures)
            && receipt.attempt_id == self.attempt
        {
            unknown_on_failure(
                ledger::confirm(
                    root,
                    &self.goal,
                    ConfirmedEvidence {
                        attempt_id: self.attempt,
                        review_digest: self.review_digest.clone(),
                        destination_digest: self.binding.destination_digest.clone(),
                        provider_reference: receipt.provider_reference,
                        evidence_kind: Some("lever_application_redirect".into()),
                    },
                )
                .map_err(Error::from),
            )?;
        }
        unknown_on_failure(status(root, self.binding.reference.goal_id, self.attempt))
    }
}

/// Once the form is reserved for filling or its submission is claimed, data may
/// have left. No failure from then on may reach the page as a refusal.
fn unknown_on_failure<T>(result: Result<T>) -> Result<T> {
    result.map_err(|_| Error::new("write_outcome_unknown"))
}

pub fn status(root: &Path, goal_id: Uuid, attempt_id: Uuid) -> Result<Status> {
    if attempt_id.get_version_num() != 4 {
        return Err(Error::new("validation"));
    }
    crate::goal_store::GoalStore::new(root)
        .get_existing_goal(&goal_id.to_string())
        .map_err(|_| Error::new("goal_unavailable"))?;
    let goal = goal_id.to_string();
    Ok(with_report(
        root,
        &goal,
        ledger::status(root, &goal, attempt_id)?,
    ))
}

/// Stop a filled form with the person's answer whether they submitted it.
pub(crate) fn stop(
    root: &Path,
    goal_id: Uuid,
    approval: Approval,
    answer: Answer,
) -> Result<Status> {
    let goal = goal_id.to_string();
    let stopped = ledger::stop(root, &goal, &approval.into(), answer)?;
    Ok(with_report(root, &goal, stopped))
}

#[cfg(test)]
mod host_refusal_tests {
    use super::*;

    #[test]
    fn a_refused_vacancy_check_keeps_its_reason() {
        for code in ["vacancy_check_needed", "vacancy_changed", "vacancy_closed"] {
            let error = Error::from_host(&serde_json::json!({ "code": code }));
            assert_eq!(error.code, code);
        }
    }

    #[test]
    fn the_host_refusals_keep_their_own_codes() {
        for code in [
            "application_form_changed",
            "application_history_requires_review",
            "chrome_unreached",
            "companion_session_unavailable",
            "form_needs_person",
            "other_page_attached",
            "stale_packet",
            "unsupported_form",
        ] {
            let error = Error::from_host(&serde_json::json!({ "code": code }));
            assert_eq!(error.code, code);
        }
        for stop in [
            HostStop::SessionEnded,
            HostStop::ChromeUnreached,
            HostStop::FormChanged,
            HostStop::FormUnsupported,
            HostStop::PersonNeeded,
            HostStop::OtherPage,
            HostStop::AddressNotCheckable,
            HostStop::TabLost,
        ] {
            let sent = serde_json::to_value(Error::from(stop)).unwrap();
            let read = Error::from_host(&sent);
            assert!(read.ends_session());
            assert_eq!(Some(read.code), sent["code"].as_str());
        }
        assert!(!Error::new("vacancy_check_needed").ends_session());
    }

    #[test]
    fn an_address_which_a_tab_cannot_report_is_not_compared() {
        let code = |stop: HostStop| Error::from(stop).code;
        let saved = "https://jobs.lever.co/synthetic/apply";
        assert!(check_saved_address(saved).is_ok());
        for part in ["?source=official", "?", "#form"] {
            let stop = check_saved_address(&format!("{saved}{part}"));
            assert_eq!(code(stop.err().unwrap()), "address_not_checkable", "{part}");
        }
        assert_eq!(
            code(HostStop::ChromeUnreached.at_first_reading()),
            "attached_tab_lost"
        );
        assert_eq!(
            code(HostStop::FormUnsupported.at_first_reading()),
            "unsupported_form"
        );
    }

    #[test]
    fn a_form_which_cannot_be_filled_in_is_not_reported_as_a_changed_page() {
        let destination = "https://jobs.lever.co/synthetic/apply";
        let observed = serde_json::json!({
            "outcome":"observed","witness":Uuid::new_v4(),"formDigest":"0".repeat(64),
            "destination":destination,"controls":[]
        });
        assert!(read_form(observed.clone(), destination).is_ok());
        let code = |reply| {
            let stop = read_form(reply, destination).err().unwrap();
            let sent = serde_json::to_value(Error::from(stop)).unwrap();
            Error::from_host(&sent).code
        };
        for (outcome, expected) in [
            ("unsupported", "unsupported_form"),
            ("awaiting_person", "form_needs_person"),
            ("busy", "chrome_unreached"),
            ("stale", "application_form_changed"),
            ("uncertain", "application_form_changed"),
        ] {
            assert_eq!(code(serde_json::json!({ "outcome": outcome })), expected);
        }
        let mut elsewhere = observed;
        elsewhere["destination"] = "https://jobs.lever.co/another/apply".into();
        assert_eq!(code(elsewhere), "application_form_changed");
        assert_eq!(code(serde_json::json!({})), "application_form_changed");
    }

    #[test]
    fn nothing_after_the_claim_reads_as_a_refusal() {
        for code in ["application_receipt_changed", "goal_unavailable"] {
            let error = unknown_on_failure::<()>(Err(Error::new(code))).unwrap_err();
            assert_eq!(error.code, "write_outcome_unknown");
        }
    }

    #[test]
    fn a_personal_letter_refused_by_the_host_still_names_the_letter() {
        let letter = Uuid::new_v4().to_string();
        let sent = serde_json::to_value(Error::from(AgentError::personal_letter(&letter))).unwrap();
        assert_eq!(sent["letterVersion"], letter);
        assert_eq!(serde_json::to_value(Error::from_host(&sent)).unwrap(), sent);
    }
}
