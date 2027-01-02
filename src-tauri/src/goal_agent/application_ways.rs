//! Answer which ways there are to apply a saved packet. This is for showing
//! only: it writes nothing, contacts nobody, and no check before a send reads it.
use super::{
    companion_application::State as FormState,
    companion_delivery::{self, PacketContextInput},
    delivery_reports, gmail_mandate, history,
    store::Store,
    tools,
    types::{AgentError, DeliveryStatus, Result, Session, unavailable},
};
use crate::{
    application_actions::{self, ActionState},
    application_packet::{self, PacketVersion, VersionId},
    campaign,
    campaign_document_packet::{self as documents, Operation, Scope},
    controlled_portal::{self, PortalPairing},
    goal_store::GoalStore,
    packet_store::PacketStore,
    vacancy_assessment::{
        EvidenceSource, is_manual_source, official_observation::OfficialIdentity,
    },
    vacancy_store::VacancyStore,
};
use provider_connections::gmail;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::path::Path;
use uuid::Uuid;

/// The saved packet a person is looking at.
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum SavedPacket {
    /// Saved documents of a Campaign or Panta job.
    Documents { operation: Operation },
    /// A saved version of a captured, typed or older packet.
    Version { version: VersionId },
}

/// What this computer offers for a browser form.
#[derive(Clone, Copy)]
#[allow(dead_code, reason = "Each system answers with its own values")]
pub(crate) enum Browser {
    Unsupported,
    NotPaired,
    Paired,
    Unknown,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApplicationWays {
    pub gmail: Gmail,
    pub form: Form,
    pub posting: Posting,
    pub test_portal: TestPortal,
    pub earlier: Earlier,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Gmail {
    Ready { address: String },
    UnverifiedAddress,
    NoPublishedAddress,
    TypedListing,
    VacancyClosed,
    VacancyChanged,
    VacancyCheckNeeded,
    VacancyUnavailable,
    DocumentsChanged,
    UnsupportedAttachments,
    DocumentsLocal,
    CampaignPacketNeeded,
    Unreadable,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Form {
    NotOffered,
    UnsupportedHere,
    NeedsSetup,
    ToInspect,
    Ready,
    #[serde(rename = "no_supported_form")]
    NoneSupported,
    SearchPlanInactive,
    Filled,
    AttemptRecorded,
    DocumentsLocal,
    DocumentsChanged,
    VacancyClosed,
    VacancyChanged,
    VacancyUnavailable,
    Unreadable,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Posting {
    Ready { address: String },
    NoAddress,
}

#[derive(Debug, Serialize)]
pub(crate) struct TestPortal {
    pub state: Portal,
    pub attempt: PortalAttempt,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Portal {
    NotPaired,
    Damaged,
    Paired,
    DocumentsChanged,
    NotOffered,
    TypedListing,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PortalAttempt {
    Recorded,
    None,
    Unreadable,
}

#[derive(Debug, Serialize)]
pub(crate) struct Earlier {
    pub applications: Vec<Listed>,
    /// False when a record could not be read, so there may be more.
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Sent {
    pub goal_id: String,
    pub goal_title: Option<String>,
    pub confirmed: bool,
}

/// Where an earlier application of the same job is listed.
#[derive(Debug, PartialEq, Serialize)]
#[serde(
    tag = "listed",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Listed {
    GoalApplications(Sent),
    GmailApprovals(Sent),
    TestPortalApplications(Sent),
    FormPage {
        #[serde(flatten)]
        sent: Sent,
        packet: Operation,
        /// Kareero did not submit this form, so Today does not list it.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        filled_only: bool,
    },
    Unlisted(Sent),
    ImportedHistory,
}

/// What makes two applications applications for the same job.
pub(super) struct Job {
    /// A typed listing has no identity of its own, only its address.
    posting: Option<String>,
    addresses: [Option<String>; 2],
    publication: Option<String>,
}

impl Job {
    #[cfg(test)]
    pub(super) fn posting(posting: String) -> Self {
        Self {
            posting: Some(posting),
            addresses: [None, None],
            publication: None,
        }
    }

    fn of(source: &EvidenceSource) -> Result<Self> {
        let publication = match &source.manual_observation {
            Some(listing) if is_manual_source(source) => Some(listing.url.clone()),
            _ => history::owned_publication(source),
        };
        Ok(Self {
            posting: (!is_manual_source(source))
                .then(|| tools::posting_identity(source))
                .transpose()?,
            addresses: history::publication_aliases(publication.as_deref()),
            publication,
        })
    }
}

enum Saved {
    Documents(Box<documents::Receipt>),
    Version(Box<PacketVersion>),
}

impl Saved {
    fn open(root: &Path, packet: &SavedPacket) -> Result<Self> {
        let missing = || AgentError::new("packet_not_found");
        match packet {
            SavedPacket::Documents { operation } => documents::check(root, operation)
                .map_err(|error| match error {
                    campaign::Error::InvalidRequest | campaign::Error::RequestConflict => missing(),
                    _ => unavailable(),
                })?
                .filter(|receipt| receipt.state == documents::State::Saved)
                .map(|receipt| Self::Documents(Box::new(receipt)))
                .ok_or_else(missing),
            SavedPacket::Version { version } => {
                crate::goals::validate_id(&version.operation_id).map_err(|_| missing())?;
                PacketStore::new(root)
                    .get(version)
                    .map_err(tools::vacancy_error)?
                    .map(|version| Self::Version(Box::new(version)))
                    .ok_or_else(missing)
            }
        }
    }

    fn source(&self) -> &EvidenceSource {
        match self {
            Self::Documents(receipt) => receipt.source(),
            Self::Version(version) => &version.reviewed.source,
        }
    }

    /// The address saved with this job. Only an `https` address is used.
    fn posting_address(&self) -> Option<String> {
        let saved = match self {
            Self::Documents(receipt) => receipt.posting_address(),
            Self::Version(version) => {
                let source = &version.reviewed.source;
                source
                    .browser_observation
                    .as_ref()
                    .map(|item| item.payload.source.original_url.as_str())
                    .or(source
                        .manual_observation
                        .as_ref()
                        .map(|listing| listing.url.as_str()))
                    .or_else(|| source.source.as_ref()?.source_url.as_deref())
            }
        }?;
        let url = reqwest::Url::parse(saved).ok()?;
        (url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none())
        .then(|| url.into())
    }
}

/// `browser` is asked only for a job which can have a browser form.
pub(crate) fn describe(
    root: &Path,
    packet: &SavedPacket,
    browser: impl FnOnce() -> Browser,
) -> Result<ApplicationWays> {
    let saved = Saved::open(root, packet)?;
    let source = saved.source();
    let (goal, vacancy) = (source.goal_id.as_str(), source.vacancy_id.as_str());
    let attempt = match application_actions::application_history(root) {
        Ok(items)
            if items
                .iter()
                .any(|item| item.goal_id == goal && item.vacancy_id == vacancy) =>
        {
            PortalAttempt::Recorded
        }
        Ok(_) => PortalAttempt::None,
        Err(_) => PortalAttempt::Unreadable,
    };
    // Asked first: a saved job which cannot be read says nothing about the
    // documents, and nothing below may open a store of 0 bytes.
    let readable = !in_job_store(source) || VacancyStore::new(root).can_read(goal, vacancy);
    let (gmail, form, state) = match &saved {
        Saved::Documents(receipt) => (
            if readable {
                documents_gmail(root, receipt)
            } else {
                Gmail::Unreadable
            },
            documents_form(root, receipt, readable, browser),
            Portal::NotOffered,
        ),
        Saved::Version(version) => (
            version_gmail(root, version, readable),
            Form::NotOffered,
            version_portal(root, version, readable),
        ),
    };
    Ok(ApplicationWays {
        gmail,
        form,
        posting: saved
            .posting_address()
            .map_or(Posting::NoAddress, |address| Posting::Ready { address }),
        test_portal: TestPortal { state, attempt },
        earlier: Job::of(source).map_or(
            Earlier {
                applications: Vec::new(),
                complete: false,
            },
            |job| earlier(root, &job),
        ),
    })
}

/// Open the posting saved with this packet. Nothing is sent.
pub(crate) fn open_posting(
    root: &Path,
    packet: &SavedPacket,
    open: impl FnOnce(&str) -> std::io::Result<()>,
) -> Result<()> {
    let address = Saved::open(root, packet)?
        .posting_address()
        .ok_or(AgentError::new("source_unavailable"))?;
    open(&address).map_err(|_| AgentError::new("open_unavailable"))
}

/// Whether the record of this job is kept with the saved vacancies. A browser
/// or typed listing has its own.
fn in_job_store(source: &EvidenceSource) -> bool {
    source.browser_observation.is_none() && !is_manual_source(source)
}

enum Withdrawn {
    Closed,
    Changed,
    CheckNeeded,
    No,
}

fn withdrawn(
    root: &Path,
    campaign_id: Uuid,
    assessment: Uuid,
) -> std::result::Result<Withdrawn, campaign::Error> {
    let hold = campaign::source_check::send_hold(root, campaign_id, assessment, campaign::now())?;
    Ok(match hold {
        Some("vacancy_closed") => Withdrawn::Closed,
        Some("vacancy_changed") => Withdrawn::Changed,
        Some(_) => Withdrawn::CheckNeeded,
        None => Withdrawn::No,
    })
}

/// What the saved job says, with the packet check which a send and a form make
/// before they use the saved documents.
struct Checked {
    mailbox: Option<String>,
    identity: OfficialIdentity,
    title: String,
    documents: std::result::Result<(), campaign::Error>,
}

fn check_documents(
    root: &Path,
    scope: Scope,
    receipt: &documents::Receipt,
) -> std::result::Result<Checked, campaign::Error> {
    let assessment = receipt.assessment_id();
    documents::with_scope(root, scope, assessment, |eligibility, observation| {
        let documents = match scope {
            Scope::Campaign(id) => {
                documents::verify_for_claim(root, id, &receipt.operation, eligibility, observation)
            }
            Scope::Panta { goal, context } => documents::verify_panta_for_claim(
                root,
                goal,
                context,
                &receipt.operation,
                eligibility,
                observation,
            ),
        }
        .map(|_| ());
        Ok(Checked {
            mailbox: observation
                .application_email
                .as_ref()
                .map(|email| email.mailbox.clone()),
            identity: observation.identity.clone(),
            title: observation.title.clone(),
            documents,
        })
    })
}

/// A store which cannot be read is not a vacancy which is gone.
fn cannot_read(error: campaign::Error) -> bool {
    matches!(
        error,
        campaign::Error::StoreUnavailable | campaign::Error::GoalUnavailable
    )
}

fn documents_gmail(root: &Path, receipt: &documents::Receipt) -> Gmail {
    let files = match receipt.files(root) {
        Ok(files) => files,
        Err(error) if error.code == "store_unavailable" => return Gmail::Unreadable,
        Err(_) => return Gmail::DocumentsChanged,
    };
    match receipt.allows_channel_context(root) {
        Ok(true) => {}
        Ok(false) => return Gmail::DocumentsLocal,
        Err(campaign::Error::StoreUnavailable) => return Gmail::Unreadable,
        Err(_) => return Gmail::DocumentsChanged,
    }
    let Ok(scope) = receipt.scope() else {
        return Gmail::Unreadable;
    };
    let assessment = receipt.assessment_id();
    // Panta checks have no age rule of their own.
    let check = match scope {
        Scope::Campaign(id) => match withdrawn(root, id, assessment) {
            Ok(Withdrawn::Closed) => return Gmail::VacancyClosed,
            Ok(Withdrawn::Changed) => return Gmail::VacancyChanged,
            Ok(check) => check,
            Err(campaign::Error::StoreUnavailable) => return Gmail::Unreadable,
            Err(_) => return Gmail::VacancyUnavailable,
        },
        Scope::Panta { .. } => Withdrawn::No,
    };
    let checked = match check_documents(root, scope, receipt) {
        Ok(checked) => checked,
        Err(error) if cannot_read(error) => return Gmail::Unreadable,
        Err(_) => return Gmail::VacancyUnavailable,
    };
    let Some(address) = checked.mailbox else {
        return Gmail::NoPublishedAddress;
    };
    match checked.documents {
        Ok(()) => {}
        Err(error) if cannot_read(error) => return Gmail::Unreadable,
        Err(_) => return Gmail::DocumentsChanged,
    }
    // The limits of the review, before a message is written.
    let attachments = files.iter().map(|file| {
        let name = file.member.filename.as_str();
        let content_type = gmail_mandate::original_content_type(name).unwrap_or_default();
        (name, content_type, file.bytes.len())
    });
    if !gmail::supports_attachments(0, attachments) {
        return Gmail::UnsupportedAttachments;
    }
    match check {
        Withdrawn::CheckNeeded => Gmail::VacancyCheckNeeded,
        _ => Gmail::Ready { address },
    }
}

fn documents_form(
    root: &Path,
    receipt: &documents::Receipt,
    readable: bool,
    browser: impl FnOnce() -> Browser,
) -> Form {
    let Ok(Scope::Campaign(campaign_id)) = receipt.scope() else {
        return Form::NotOffered;
    };
    let assessment = receipt.assessment_id();
    let Ok(goal) = Uuid::parse_str(&receipt.selection().goal_id) else {
        return Form::Unreadable;
    };
    let Ok(session) = Store::new(root).read(&goal.to_string()) else {
        return Form::Unreadable;
    };
    if session.companion_applications.iter().any(|row| {
        row.binding.reference.campaign_id == campaign_id
            && row.binding.assessment_id == assessment
            && matches!(
                row.state,
                FormState::PlacementUncertain | FormState::Placed | FormState::Approved
            )
    }) {
        return Form::Filled;
    }
    let browser = browser();
    if matches!(browser, Browser::Unsupported) {
        return Form::UnsupportedHere;
    }
    // The page of the form shows this record instead of opening a new form.
    if session.companion_applications.iter().any(|row| {
        row.binding.reference.campaign_id == campaign_id
            && row.binding.assessment_id == assessment
            && row.binding.packet == receipt.operation
            // A stopped form was not sent, so a new one can follow.
            && !matches!(row.state, FormState::Stopped | FormState::PlacementStopped)
    }) {
        return Form::AttemptRecorded;
    }
    if !readable {
        return Form::Unreadable;
    }
    match receipt.files(root) {
        Ok(_) => {}
        Err(error) if error.code == "store_unavailable" => return Form::Unreadable,
        Err(_) => return Form::DocumentsChanged,
    }
    match receipt.allows_channel_context(root) {
        Ok(true) => {}
        Ok(false) => return Form::DocumentsLocal,
        Err(campaign::Error::StoreUnavailable) => return Form::Unreadable,
        Err(_) => return Form::DocumentsChanged,
    }
    match withdrawn(root, campaign_id, assessment) {
        Ok(Withdrawn::Closed) => return Form::VacancyClosed,
        Ok(Withdrawn::Changed) => return Form::VacancyChanged,
        Ok(Withdrawn::CheckNeeded | Withdrawn::No) => {}
        Err(error) if cannot_read(error) => return Form::Unreadable,
        Err(_) => return Form::VacancyUnavailable,
    }
    let checked = match check_documents(root, Scope::Campaign(campaign_id), receipt) {
        Ok(checked) => checked,
        Err(error) if cannot_read(error) => return Form::Unreadable,
        Err(_) => return Form::VacancyUnavailable,
    };
    match checked.documents {
        Ok(()) => {}
        Err(error) if cannot_read(error) => return Form::Unreadable,
        Err(_) => return Form::DocumentsChanged,
    }
    if !companion_delivery::fills_forms_of(&checked.identity) {
        return Form::NoneSupported;
    }
    // The same read as the form's own page.
    let Ok(context) = companion_delivery::packet_context(
        root,
        PacketContextInput {
            goal_id: goal,
            campaign_id,
            assessment_id: assessment,
            packet: companion_delivery::Packet {
                packet_version_id: receipt.operation.packet_version_id,
                review_digest: receipt.operation.review_digest.clone(),
            },
        },
    ) else {
        return Form::Unreadable;
    };
    // The job is one Kareero can fill in, so only its plan withholds the form.
    if context.channel_review.is_none() {
        return Form::SearchPlanInactive;
    }
    // What the browser host asks before it requests a tab.
    let takes_form = context.saved_address.as_deref().is_some_and(|address| {
        companion_delivery::fillable_page(&checked.identity, &checked.title, address).is_ok()
            && companion_delivery::check_saved_address(address).is_ok()
    });
    if !takes_form {
        return Form::NoneSupported;
    }
    // An inspected form is put to the host's own question.
    if let (Some(reference), Some(inspection_id)) = (context.reference, context.inspection_id) {
        let selection = companion_delivery::Selection {
            reference,
            assessment_id: assessment,
            inspection_id,
            packet: companion_delivery::Packet {
                packet_version_id: receipt.operation.packet_version_id,
                review_digest: receipt.operation.review_digest.clone(),
            },
        };
        match companion_delivery::hosted_route(root, &selection) {
            Ok(_) => {}
            Err(refusal) if refusal.code == "unsupported_form" => return Form::NoneSupported,
            // The inspection no longer holds, so the form is inspected again.
            Err(refusal) if refusal.code == "application_review_changed" => {
                return match browser {
                    Browser::Paired => Form::ToInspect,
                    Browser::NotPaired => Form::NeedsSetup,
                    Browser::Unsupported => Form::UnsupportedHere,
                    Browser::Unknown => Form::Unreadable,
                };
            }
            Err(_) => return Form::Unreadable,
        }
    }
    match browser {
        Browser::Unsupported => Form::UnsupportedHere,
        Browser::Unknown => Form::Unreadable,
        Browser::NotPaired => Form::NeedsSetup,
        Browser::Paired if context.inspection_id.is_some() => Form::Ready,
        Browser::Paired => Form::ToInspect,
    }
}

pub(super) fn version_gmail(root: &Path, version: &PacketVersion, readable: bool) -> Gmail {
    let source = &version.reviewed.source;
    if is_manual_source(source) {
        return Gmail::TypedListing;
    }
    if source.official_source.is_some() {
        return Gmail::CampaignPacketNeeded;
    }
    if !readable {
        return Gmail::Unreadable;
    }
    match tools::documents(
        root,
        &source.goal_id,
        &source.vacancy_id,
        &version.operation.operation_id,
    ) {
        Ok(_) => Gmail::UnverifiedAddress,
        Err(error) if error.code == "store_unavailable" => Gmail::Unreadable,
        Err(_) => Gmail::DocumentsChanged,
    }
}

fn version_portal(root: &Path, version: &PacketVersion, readable: bool) -> Portal {
    if is_manual_source(&version.reviewed.source) {
        return Portal::TypedListing;
    }
    match controlled_portal::pairing(root) {
        PortalPairing::Missing => Portal::NotPaired,
        PortalPairing::Damaged => Portal::Damaged,
        // Not offered: nothing here says that the documents changed.
        PortalPairing::Paired if !readable => Portal::NotOffered,
        PortalPairing::Paired
            if application_packet::validate_delivery_source(root, version).is_err() =>
        {
            Portal::DocumentsChanged
        }
        PortalPairing::Paired => Portal::Paired,
    }
}

struct Row {
    attempt: String,
    goal: String,
    mail: bool,
    confirmed: bool,
    approval: bool,
}

#[derive(Default)]
struct History {
    rows: Vec<Row>,
    /// Each with whether Kareero did not submit it.
    forms: Vec<(String, Operation, bool)>,
    imported: bool,
    incomplete: bool,
}

/// Every record which makes the send of a second application refuse.
pub(super) fn earlier(root: &Path, job: &Job) -> Earlier {
    let mut found = History::default();
    let read = Store::new(root).read_any_history(|db| {
        found = History::default();
        read_history(db, job, &mut found)
    });
    let mut complete = read.is_ok() && !found.incomplete;
    let portal = application_actions::application_history(root).unwrap_or_else(|_| {
        complete = false;
        Vec::new()
    });
    for item in portal
        .iter()
        .filter(|item| matches!(item.state, ActionState::Unconfirmed | ActionState::Sent))
        .filter(|item| !found.rows.iter().any(|row| row.attempt == item.attempt_id))
        .collect::<Vec<_>>()
    {
        if cut_job_store(root) {
            complete = false;
            continue;
        }
        let packet = application_packet::get(
            root,
            &VersionId {
                goal_id: item.goal_id.clone(),
                vacancy_id: item.vacancy_id.clone(),
                operation_id: item.packet_version.clone(),
            },
        );
        match packet {
            Ok(Some(packet)) => match Job::of(&packet.reviewed.source) {
                Ok(other) if same_job(job, &other) => found.rows.push(Row {
                    attempt: item.attempt_id.clone(),
                    goal: item.goal_id.clone(),
                    mail: false,
                    confirmed: item.state == ActionState::Sent,
                    approval: false,
                }),
                Ok(_) => {}
                Err(_) => complete = false,
            },
            Ok(None) => {}
            Err(_) => complete = false,
        }
    }
    let goals = GoalStore::new(root);
    let test_portal_listed = controlled_portal::lists_attempts(root);
    let mut applications: Vec<_> = found
        .rows
        .into_iter()
        .map(|row| {
            let sent = Sent {
                goal_title: goals
                    .get_existing_goal(&row.goal)
                    .ok()
                    .map(|goal| goal.title),
                goal_id: row.goal,
                confirmed: row.confirmed,
            };
            if row.approval {
                Listed::GmailApprovals(sent)
            } else if row.mail {
                Listed::GoalApplications(sent)
            } else if let Some((_, packet, filled_only)) =
                found.forms.iter().find(|(id, ..)| *id == row.attempt)
            {
                Listed::FormPage {
                    sent,
                    packet: packet.clone(),
                    filled_only: *filled_only,
                }
            } else if test_portal_listed && portal.iter().any(|item| item.attempt_id == row.attempt)
            {
                Listed::TestPortalApplications(sent)
            } else {
                Listed::Unlisted(sent)
            }
        })
        .collect();
    if found.imported {
        applications.push(Listed::ImportedHistory);
    }
    Earlier {
        applications,
        complete,
    }
}

/// A store of saved vacancies cut to nothing, which opening would set up.
fn cut_job_store(root: &Path) -> bool {
    std::fs::metadata(root.join("goal-vacancies.sqlite3")).is_ok_and(|file| file.len() == 0)
}

fn same_job(job: &Job, other: &Job) -> bool {
    job.posting.is_some() && job.posting == other.posting
        || other.addresses[0]
            .as_ref()
            .is_some_and(|address| job.addresses.iter().flatten().any(|own| own == address))
}

/// The rows found stay when a later record cannot be read.
fn read_history(db: &Connection, job: &Job, found: &mut History) -> Result<()> {
    let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let posting = job.posting.as_deref();
    if version >= 2 {
        let [address, alias] = &job.addresses;
        let mut query = db.prepare(
            "SELECT attempt,goal,channel='mail',settled FROM submission_sources
             WHERE posting_key=?1 OR url_key IN (?2,?3)",
        )?;
        for row in query.query_map(params![posting, address, alias], |row| {
            Ok(Row {
                attempt: row.get(0)?,
                goal: row.get(1)?,
                mail: row.get(2)?,
                confirmed: row.get(3)?,
                approval: false,
            })
        })? {
            found.rows.push(row?);
        }
        // A form which may have been submitted, without the reservation.
        for (goal, attempt) in delivery_reports::sent_forms(db, posting, &job.addresses)? {
            if !found.rows.iter().any(|row| row.attempt == attempt) {
                found.rows.push(Row {
                    attempt,
                    goal,
                    mail: false,
                    confirmed: false,
                    approval: false,
                });
            }
        }
        match history::check_delivery(db, posting.unwrap_or_default(), job.publication.as_deref()) {
            Ok(()) => {}
            Err(error) if error.code == "application_history_requires_review" => {
                found.imported = true;
            }
            Err(error) => return Err(error),
        }
    }
    // Applications saved before every send reserved its job.
    if let Some(posting) = posting {
        let mut query = db.prepare("SELECT state FROM sessions")?;
        for state in query.query_map([], |row| row.get::<_, String>(0))? {
            let Ok(session) = serde_json::from_str::<Session>(&state?) else {
                found.incomplete = true;
                continue;
            };
            for application in &session.applications {
                let confirmed = application.status == DeliveryStatus::Sent;
                if application.review.posting_identity != posting
                    || !(confirmed
                        || matches!(
                            application.status,
                            DeliveryStatus::Sending | DeliveryStatus::Uncertain
                        ))
                {
                    continue;
                }
                let attempt = application.attempt_id.as_ref().unwrap_or(&application.id);
                if !found.rows.iter().any(|row| row.attempt == *attempt) {
                    found.rows.push(Row {
                        attempt: attempt.clone(),
                        goal: session.goal_id.clone(),
                        mail: true,
                        confirmed,
                        approval: false,
                    });
                }
            }
        }
    }
    let approvals: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='gmail_mandate_attempts')",
        [],
        |row| row.get(0),
    )?;
    for row in &mut found.rows {
        if row.mail {
            if approvals {
                row.approval = db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM gmail_mandate_attempts WHERE id=?1)",
                    [&row.attempt],
                    |saved| saved.get(0),
                )?;
            }
            continue;
        }
        let state: String = db.query_row(
            "SELECT coalesce((SELECT state FROM sessions WHERE goal_id=?1),'')",
            [&row.goal],
            |saved| saved.get(0),
        )?;
        if state.is_empty() {
            continue;
        }
        let Ok(session) = serde_json::from_str::<Session>(&state) else {
            found.incomplete = true;
            continue;
        };
        if let Some(form) = session
            .companion_applications
            .into_iter()
            .find(|form| form.attempt_id.to_string() == row.attempt)
        {
            let filled_only = !matches!(form.state, FormState::Uncertain | FormState::Confirmed);
            found
                .forms
                .push((row.attempt.clone(), form.binding.packet, filled_only));
        }
    }
    Ok(())
}
