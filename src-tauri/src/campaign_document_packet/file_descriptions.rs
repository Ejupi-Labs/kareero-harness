//! What Kareero says about each file of a packet. It only explains: admission,
//! saving, approval and sending keep their own checks and never read it, and it
//! writes nothing.
use super::{
    Binding, Member, Operation, Role, Scope, check, selection_source, verified_members, with_scope,
};
use crate::{
    assessment_store,
    campaign::Error,
    campaign_materials::saved_file::{self, Prepared, PreparedKind},
    contact_details::{self, DocumentDetails, Stored},
    profile_fact_store::ProfileFactStore,
    profile_facts::ProfileFact,
    vacancies::GetInput,
    vacancy_assessment::Selection,
};
use serde::Serialize;
use std::path::Path;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Job {
    Current,
    Changed,
    Unreadable,
    /// An AI model assessed the job and its connection is not there any more.
    ModelUnavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FileKind {
    Imported,
    Cv,
    CoverLetter,
    EditedCv,
    EditedLetter,
    PersonalLetter,
    TwoColumnCv,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NotAdded {
    Details,
    Name,
    EmailOrPhone,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reason {
    Unreadable,
    LaterVersion,
    PersonalLetter,
    TwoColumnCv,
    OtherJob,
    WrongUse,
    ChangedBytes,
    UnfinishedSave,
    FactChanged,
    EarlierAssessment,
    EditedLetter,
    EditedCvForThisJob,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct File {
    pub(crate) file_version_id: String,
    pub(crate) filename: String,
    pub(crate) role: Role,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) kind: Option<FileKind>,
    pub(crate) not_added: Vec<NotAdded>,
    pub(crate) details_changed: bool,
    /// The file comes from a saved CV draft, which takes new details there.
    pub(crate) saved_draft: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reason: Option<Reason>,
    pub(crate) words: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Description {
    pub(crate) job: Job,
    pub(crate) details_unreadable: bool,
    /// What a document prepared now would lack.
    pub(crate) saved_not_added: Vec<NotAdded>,
    pub(crate) files: Vec<File>,
}

/// The files of a reviewed or saved packet.
pub(crate) fn describe_packet(root: &Path, operation: &Operation) -> Result<Description, Error> {
    let receipt = check(root, operation)?.ok_or(Error::ReviewUnavailable)?;
    let binding = &receipt.binding;
    describe(
        root,
        binding.scope()?,
        binding.assessment_id,
        &binding.selection,
        &binding.members,
        Some(binding),
    )
}

/// The files which a person chose for a packet which was not reviewed.
pub(crate) fn describe_choice(
    root: &Path,
    scope: Scope,
    assessment: Uuid,
    selection: &Selection,
    members: &[Member],
) -> Result<Description, Error> {
    if members.is_empty() || members.len() > 32 {
        return Err(Error::InvalidRequest);
    }
    describe(root, scope, assessment, selection, members, None)
}

fn describe(
    root: &Path,
    scope: Scope,
    assessment: Uuid,
    selection: &Selection,
    members: &[Member],
    packet: Option<&Binding>,
) -> Result<Description, Error> {
    // The job comes first, because after a change of it the checks of a packet
    // stop before they reach a file. Each file is then compared by itself.
    let mut job = job_state(root, scope, assessment, selection, packet);
    let saved_details = match contact_details::read(root) {
        Stored::None => Some(None),
        Stored::Saved { record } => Some(DocumentDetails::of(&record.details)),
        Stored::Unreadable { .. } => None,
    };
    let facts = ProfileFactStore::new(root).list().ok();
    let files = members
        .iter()
        .map(|member| {
            let read = verified_members(root, std::slice::from_ref(member)).and_then(|files| {
                let file = files.first().ok_or(Error::ReviewUnavailable)?;
                saved_file::read(root, file)
            });
            let mut answer = File {
                file_version_id: member.file_version_id.clone(),
                filename: member.filename.clone(),
                role: member.role.clone(),
                kind: None,
                not_added: Vec::new(),
                details_changed: false,
                saved_draft: false,
                reason: None,
                words: Vec::new(),
            };
            match read {
                Ok(None) => answer.kind = Some(FileKind::Imported),
                Ok(Some(prepared)) => {
                    if facts.is_none() {
                        job = Job::Unreadable;
                    }
                    answer.kind = Some(file_kind(prepared.kind));
                    answer.saved_draft = prepared.saved_draft;
                    answer.not_added = not_added(prepared.contact_details.as_ref());
                    answer.details_changed = saved_details
                        .as_ref()
                        .is_some_and(|saved| *saved != prepared.contact_details);
                    answer.reason = reason(
                        &prepared,
                        &member.role,
                        scope,
                        assessment,
                        selection,
                        facts.as_deref(),
                    );
                    answer.words = prepared.words;
                }
                Err(Error::LaterVersion) => answer.reason = Some(Reason::LaterVersion),
                Err(_) => answer.reason = Some(Reason::Unreadable),
            }
            answer
        })
        .collect();
    Ok(Description {
        job,
        details_unreadable: saved_details.is_none(),
        saved_not_added: saved_details
            .as_ref()
            .map_or_else(Vec::new, |saved| not_added(saved.as_ref())),
        files,
    })
}

fn job_state(
    root: &Path,
    scope: Scope,
    assessment: Uuid,
    selection: &Selection,
    packet: Option<&Binding>,
) -> Job {
    // The checks below answer a job which cannot be read as one which changed.
    let readable = assessment_store::choices(
        root,
        GetInput {
            goal_id: selection.goal_id.clone(),
            vacancy_id: selection.vacancy_id.clone(),
        },
    );
    if readable.is_err() {
        return Job::Unreadable;
    }
    let current = with_scope(root, scope, assessment, |eligibility, observation| {
        let source = selection_source(root, eligibility, observation, selection)?;
        let eligibility = serde_json::to_value(eligibility).map_err(|_| Error::StoreUnavailable)?;
        Ok(packet
            .is_none_or(|binding| binding.source == source && binding.eligibility == eligibility))
    });
    match current {
        Ok(true) => Job::Current,
        Err(Error::ConnectionUnavailable) => Job::ModelUnavailable,
        Err(Error::StoreUnavailable | Error::GoalUnavailable | Error::LaterVersion) => {
            Job::Unreadable
        }
        Ok(false) | Err(_) => Job::Changed,
    }
}

fn file_kind(kind: PreparedKind) -> FileKind {
    match kind {
        PreparedKind::Cv => FileKind::Cv,
        PreparedKind::CoverLetter => FileKind::CoverLetter,
        PreparedKind::EditedCv => FileKind::EditedCv,
        PreparedKind::EditedLetter => FileKind::EditedLetter,
        PreparedKind::PersonalLetter => FileKind::PersonalLetter,
        PreparedKind::TwoColumnCv => FileKind::TwoColumnCv,
    }
}

fn not_added(block: Option<&DocumentDetails>) -> Vec<NotAdded> {
    let Some(block) = block else {
        return vec![NotAdded::Details];
    };
    let details = block.details();
    let mut missing = Vec::new();
    if details.name.is_none() {
        missing.push(NotAdded::Name);
    }
    if details.email.is_none() && details.phone.is_none() {
        missing.push(NotAdded::EmailOrPhone);
    }
    missing
}

/// The first which holds. The reasons about the job come before those about what
/// a packet cannot take yet.
pub(crate) fn reason(
    prepared: &Prepared,
    role: &Role,
    scope: Scope,
    assessment: Uuid,
    selection: &Selection,
    facts: Option<&[ProfileFact]>,
) -> Option<Reason> {
    let request = &prepared.request;
    let letter = matches!(
        prepared.kind,
        PreparedKind::CoverLetter | PreparedKind::EditedLetter | PreparedKind::PersonalLetter
    );
    let wanted = if letter { Role::CoverLetter } else { Role::Cv };
    if prepared.kind == PreparedKind::PersonalLetter {
        Some(Reason::PersonalLetter)
    } else if prepared.kind == PreparedKind::TwoColumnCv {
        Some(Reason::TwoColumnCv)
    } else if request.scope().ok() != Some(scope)
        || request.selection.goal_id != selection.goal_id
        || request.selection.vacancy_id != selection.vacancy_id
    {
        Some(Reason::OtherJob)
    } else if *role != wanted {
        Some(Reason::WrongUse)
    } else if prepared.changed_bytes {
        Some(Reason::ChangedBytes)
    } else if prepared.unfinished_save {
        Some(Reason::UnfinishedSave)
    } else if facts.is_some_and(|current| prepared.facts.iter().any(|fact| !current.contains(fact)))
    {
        Some(Reason::FactChanged)
    } else if request.assessment_id != assessment || request.selection != *selection {
        Some(Reason::EarlierAssessment)
    } else if prepared.kind == PreparedKind::EditedLetter {
        Some(Reason::EditedLetter)
    } else if prepared.kind == PreparedKind::EditedCv && !matches!(scope, Scope::Campaign(_)) {
        Some(Reason::EditedCvForThisJob)
    } else {
        None
    }
}
