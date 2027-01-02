//! Reviewed original documents for an eligible campaign vacancy.
//! This module neither shares documents nor authorizes an application.
use crate::{
    application_packet::evidence_digest,
    assessment_store,
    campaign::{self, Error},
    career_document_db::{self, BoundDatabase, StoreKind},
    career_documents::{DocumentMember, DocumentStore, VerifiedMember},
    goal_store::GoalStore,
    profile_fact_store::ProfileFactStore,
    profile_facts::ProfileFact,
    vacancies::{GetInput, ObservationState, OfficialVacancySource, VacancyError},
    vacancy_assessment::{
        EvidenceSource, Selection,
        matching::{Eligibility, ObservationVersion},
        official_observation::OfficialObservation,
    },
    vacancy_store::VacancyStore,
};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Mutex,
};
use uuid::Uuid;

pub(crate) mod file_descriptions;
#[cfg(target_os = "linux")]
pub(crate) mod original_history;
pub(crate) mod saved_cv;
pub(crate) mod saved_letters;
#[cfg(target_os = "linux")]
mod word_copy_folder;

const FILE: &str = "campaign-document-packets.sqlite3";
pub(crate) const APP: i64 = 0x4b434450;
const SCHEMA: &str = "CREATE TABLE packet_selections(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,review_digest TEXT NOT NULL,state TEXT NOT NULL CHECK(state IN ('reviewed','saved')),record TEXT NOT NULL) STRICT";
const RECORD_LIMIT: usize = 256 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Role {
    Cv,
    CoverLetter,
    Other,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Member {
    pub role: Role,
    pub file_version_id: String,
    pub filename: String,
    pub content_digest: String,
}
impl Member {
    fn could_be_edited_cv(&self) -> bool {
        self.role == Role::Cv && self.filename == crate::campaign_materials::CV_FILENAME
    }

    fn document(&self) -> DocumentMember {
        DocumentMember {
            file_version_id: self.file_version_id.clone(),
            filename: self.filename.clone(),
            content_digest: self.content_digest.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Operation {
    pub packet_version_id: Uuid,
    pub review_digest: String,
}
impl Operation {
    fn valid(&self) -> bool {
        self.packet_version_id.get_version_num() == 4
            && self.packet_version_id.get_variant() == uuid::Variant::RFC4122
            && self.review_digest.len() == 64
            && self
                .review_digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Binding {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    campaign_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    panta_context_id: Option<Uuid>,
    assessment_id: Uuid,
    eligibility: Value,
    selection: Selection,
    source: EvidenceSource,
    members: Vec<Member>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_local_preparation"
    )]
    local_preparation: Option<LocalPreparation>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum LocalPreparation {
    EditedCv,
}

fn present_local_preparation<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<LocalPreparation>, D::Error> {
    LocalPreparation::deserialize(deserializer).map(Some)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Campaign(Uuid),
    Panta { goal: Uuid, context: Uuid },
}
impl Scope {
    pub(crate) fn from_ids(
        campaign: Option<Uuid>,
        panta: Option<Uuid>,
        selection: &Selection,
    ) -> Option<Self> {
        match (campaign, panta) {
            (Some(id), None) => Some(Self::Campaign(id)),
            (None, Some(context)) => Some(Self::Panta {
                goal: Uuid::parse_str(&selection.goal_id).ok()?,
                context,
            }),
            _ => None,
        }
    }
}

impl Binding {
    fn scope(&self) -> Result<Scope, Error> {
        let scope = Scope::from_ids(self.campaign_id, self.panta_context_id, &self.selection)
            .ok_or(Error::StoreUnavailable)?;
        if self.local_preparation.is_some()
            && (!matches!(scope, Scope::Campaign(_))
                || !self.members.iter().any(Member::could_be_edited_cv))
        {
            return Err(Error::StoreUnavailable);
        }
        Ok(scope)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum PacketUse {
    Local(Scope),
    Contact(Scope),
}

impl PacketUse {
    pub(crate) fn scope(self) -> Scope {
        match self {
            Self::Local(scope) | Self::Contact(scope) => scope,
        }
    }

    pub(crate) fn permits_edited_cv(self) -> bool {
        matches!(self, Self::Local(Scope::Campaign(_)))
    }
}

pub(crate) fn with_scope<T>(
    root: &Path,
    scope: Scope,
    assessment: Uuid,
    callback: impl FnOnce(&Eligibility, &OfficialObservation) -> Result<T, Error>,
) -> Result<T, Error> {
    match scope {
        Scope::Campaign(id) => campaign::with_eligible_vacancy(root, id, assessment, callback),
        Scope::Panta { goal, context } => {
            campaign::with_eligible_panta(root, goal, context, assessment, callback)
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Receipt {
    pub operation: Operation,
    pub state: State,
    binding: Binding,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    Reviewed,
    Saved,
}
impl Receipt {
    pub(crate) fn belongs_to(&self, goal_id: Uuid, campaign_id: Uuid, assessment_id: Uuid) -> bool {
        self.state == State::Saved
            && self.binding.campaign_id == Some(campaign_id)
            && self.binding.panta_context_id.is_none()
            && self.binding.assessment_id == assessment_id
            && self.selection().goal_id == goal_id.to_string()
    }

    pub(crate) fn belongs_to_panta(
        &self,
        goal_id: Uuid,
        context_id: Uuid,
        assessment_id: Uuid,
    ) -> bool {
        self.state == State::Saved
            && self.binding.campaign_id.is_none()
            && self.binding.panta_context_id == Some(context_id)
            && self.binding.assessment_id == assessment_id
            && self.selection().goal_id == goal_id.to_string()
    }

    pub(crate) fn selection(&self) -> &Selection {
        &self.binding.selection
    }
    pub(crate) fn source(&self) -> &EvidenceSource {
        &self.binding.source
    }
    pub(crate) fn members(&self) -> &[Member] {
        &self.binding.members
    }
    pub(crate) fn scope(&self) -> Result<Scope, Error> {
        self.binding.scope()
    }
    pub(crate) fn assessment_id(&self) -> Uuid {
        self.binding.assessment_id
    }
    /// The address of the posting as it was checked for these documents.
    pub(crate) fn posting_address(&self) -> Option<&str> {
        self.binding.eligibility["observationRevision"]["sourceUrl"].as_str()
    }

    /// The saved files of these documents, as a send reads them.
    pub(crate) fn files(&self, root: &Path) -> Result<Vec<VerifiedMember>, VacancyError> {
        let members: Vec<_> = self.members().iter().map(Member::document).collect();
        DocumentStore::new(root).read_verified_members(&members)
    }

    pub(crate) fn allows_channel_context(&self, root: &Path) -> Result<bool, Error> {
        if self.binding.local_preparation.is_some() {
            return Ok(false);
        }
        for file in verified_members(root, self.members())? {
            if crate::campaign_materials::packet_member_blocks_contact(root, &file)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[derive(Default)]
pub(crate) struct Reviews {
    presented: Mutex<VecDeque<(PathBuf, Operation)>>,
}

fn digest(binding: &Binding) -> Result<String, Error> {
    evidence_digest(binding).map_err(|_| Error::StoreUnavailable)
}

fn current_binding(
    root: &Path,
    scope: Scope,
    eligibility: &Eligibility,
    observation: &OfficialObservation,
    selection: &Selection,
    members: &[Member],
    facts: &[crate::profile_facts::ProfileFact],
) -> Result<Binding, Error> {
    read_binding(
        root,
        PacketUse::Local(scope),
        eligibility,
        observation,
        selection,
        members,
        facts,
    )
    .map(|(binding, _)| binding)
}

fn verified_members(root: &Path, members: &[Member]) -> Result<Vec<VerifiedMember>, Error> {
    let references: Vec<_> = members.iter().map(Member::document).collect();
    DocumentStore::new(root)
        .read_verified_members(&references)
        .map_err(|_| Error::ReviewUnavailable)
}

fn read_binding(
    root: &Path,
    packet_use: PacketUse,
    eligibility: &Eligibility,
    observation: &OfficialObservation,
    selection: &Selection,
    members: &[Member],
    facts: &[crate::profile_facts::ProfileFact],
) -> Result<(Binding, Vec<VerifiedMember>), Error> {
    if members.is_empty() || members.len() > 32 {
        return Err(Error::ReviewUnavailable);
    }
    let source = selection_source(root, eligibility, observation, selection)?;
    let verified = verified_members(root, members)?;
    if members.len() != verified.len() {
        return Err(Error::ReviewUnavailable);
    }
    let mut edited_cv = false;
    for pair in members.iter().zip(&verified) {
        edited_cv |= crate::campaign_materials::verify_for_packet(
            root,
            packet_use,
            (eligibility, observation),
            selection,
            pair,
            facts,
        )?;
    }
    let (campaign_id, panta_context_id) = match packet_use.scope() {
        Scope::Campaign(id) => (Some(id), None),
        Scope::Panta { context, .. } => (None, Some(context)),
    };
    let binding = Binding {
        campaign_id,
        panta_context_id,
        assessment_id: eligibility.assessment_id,
        eligibility: serde_json::to_value(eligibility).map_err(|_| Error::StoreUnavailable)?,
        selection: selection.clone(),
        source,
        members: members.to_vec(),
        local_preparation: edited_cv.then_some(LocalPreparation::EditedCv),
    };
    Ok((binding, verified))
}

/// Resolve the adopted selection against the exact currently eligible observation.
pub(crate) fn selection_source(
    root: &Path,
    eligibility: &Eligibility,
    observation: &OfficialObservation,
    selection: &Selection,
) -> Result<EvidenceSource, Error> {
    if selection.goal_id != eligibility.goal_id.to_string()
        || eligibility.vacancy_source_identity != observation.identity
    {
        return Err(Error::ReviewUnavailable);
    }
    let choices = assessment_store::choices(
        root,
        GetInput {
            goal_id: selection.goal_id.clone(),
            vacancy_id: selection.vacancy_id.clone(),
        },
    )
    .map_err(|_| Error::ReviewUnavailable)?;
    let [choice] = choices.as_slice() else {
        return Err(Error::ReviewUnavailable);
    };
    let expected = official_source(observation);
    if choice.selection != *selection || choice.source.official_source.as_ref() != Some(&expected) {
        return Err(Error::ReviewUnavailable);
    }
    Ok(choice.source.clone())
}

fn official_source(observation: &OfficialObservation) -> OfficialVacancySource {
    OfficialVacancySource {
        authority: observation.identity.authority.clone(),
        tenant: observation.identity.tenant.clone(),
        posting_id: observation.identity.posting_id.clone(),
        verification_id: observation.verification_id,
        response_sha256: observation.response_sha256.clone(),
        content_sha256: observation.content_sha256.clone(),
        text_sha256: observation.text_sha256.clone(),
    }
}

pub(crate) fn with_draft_source<T>(
    root: &Path,
    scope: Scope,
    assessment_id: Uuid,
    selection: &Selection,
    publication: &ObservationVersion,
    action: impl FnOnce(&Eligibility, EvidenceSource, &[ProfileFact], i64) -> Result<T, Error>,
) -> Result<T, Error> {
    with_verified_draft_source(
        root,
        scope,
        assessment_id,
        selection,
        Some(publication),
        action,
    )
}

pub(crate) fn with_verified_draft_source<T>(
    root: &Path,
    scope: Scope,
    assessment_id: Uuid,
    selection: &Selection,
    publication: Option<&ObservationVersion>,
    action: impl FnOnce(&Eligibility, EvidenceSource, &[ProfileFact], i64) -> Result<T, Error>,
) -> Result<T, Error> {
    with_guarded_source(
        root,
        scope,
        assessment_id,
        selection,
        publication.map_or(DraftPublication::Current, DraftPublication::Full),
        false,
        |snapshot| {
            action(
                snapshot.eligibility,
                snapshot.source,
                snapshot.facts,
                snapshot.expires_at,
            )
        },
    )
}

pub(crate) struct DraftSourceSnapshot<'a> {
    pub eligibility: &'a Eligibility,
    pub observation: &'a OfficialObservation,
    pub source: EvidenceSource,
    pub facts: &'a [ProfileFact],
    pub expires_at: i64,
}

/// Disclose only from the same held observation that establishes typed
/// eligibility. A missing facts store is eligible only for a zero-fact request
/// and still passes the underlying assessment's certification with that slice.
pub(crate) fn with_disclosure_source<T>(
    root: &Path,
    scope: Scope,
    assessment_id: Uuid,
    selection: &Selection,
    publication: &ObservationVersion,
    allow_absent_facts: bool,
    action: impl FnOnce(DraftSourceSnapshot<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    with_guarded_source(
        root,
        scope,
        assessment_id,
        selection,
        DraftPublication::Full(publication),
        allow_absent_facts,
        action,
    )
}

/// A short public publication projection must be matched against the
/// original observation inside the same existing-only draft read.
#[cfg(target_os = "linux")]
pub(crate) fn with_checked_letter_source<T>(
    root: &Path,
    scope: Scope,
    assessment_id: Uuid,
    selection: &Selection,
    matches_publication: impl Fn(&ObservationVersion) -> bool,
    action: impl FnOnce(DraftSourceSnapshot<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    with_guarded_source(
        root,
        scope,
        assessment_id,
        selection,
        DraftPublication::Projection(&matches_publication),
        false,
        action,
    )
}

enum DraftPublication<'a> {
    Current,
    Full(&'a ObservationVersion),
    #[cfg(target_os = "linux")]
    Projection(&'a dyn Fn(&ObservationVersion) -> bool),
}

impl DraftPublication<'_> {
    fn matches(&self, current: &ObservationVersion) -> bool {
        match self {
            Self::Current => true,
            Self::Full(expected) => current == *expected,
            #[cfg(target_os = "linux")]
            Self::Projection(matches) => matches(current),
        }
    }
}

fn with_guarded_source<T>(
    root: &Path,
    scope: Scope,
    assessment_id: Uuid,
    selection: &Selection,
    publication: DraftPublication<'_>,
    allow_absent_facts: bool,
    action: impl FnOnce(DraftSourceSnapshot<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    campaign::with_draft_evidence(root, scope, assessment_id, |evidence| {
        GoalStore::new(root).with_draft_goal(
            &selection.goal_id,
            |goal| {
                #[cfg(test)]
                crate::campaign_materials::draft_order::tests::pause_at(
                    root,
                    "before-adopted-read",
                );
                VacancyStore::new(root).with_existing_adopted(
                    &selection.goal_id,
                    &selection.vacancy_id,
                    |saved| {
                        let expected = official_source(&evidence.observation);
                        let actual = saved
                            .official_source
                            .as_ref()
                            .ok_or(Error::StoreUnavailable)?;
                        if saved.lead.sources.len() != 1
                            || saved.state == ObservationState::Unavailable
                            || actual.verification_id.get_version_num() != 4
                            || [
                                &actual.response_sha256,
                                &actual.content_sha256,
                                &actual.text_sha256,
                            ]
                            .into_iter()
                            .any(|digest| {
                                digest.len() != 64
                                    || !digest.bytes().all(|byte| {
                                        byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
                                    })
                            })
                        {
                            return Err(Error::StoreUnavailable);
                        }
                        let current = ObservationVersion::from(&evidence.observation);
                        if matches!(publication, DraftPublication::Full(expected)
                            if current.verification_id == expected.verification_id && current != *expected)
                            || (actual.verification_id == expected.verification_id
                            && actual != &expected)
                        {
                            return Err(Error::StoreUnavailable);
                        }
                        let choice =
                            assessment_store::choice(&goal.title, &saved, selection.posting_index)
                                .map_err(|error| {
                                    if error.code == "stale_evidence" {
                                        Error::StaleRevision
                                    } else {
                                        Error::StoreUnavailable
                                    }
                                })?;
                        if !publication.matches(&current)
                            || choice.selection != *selection
                            || evidence
                                .adopted_selection
                                .as_ref()
                                .is_some_and(|receipt| receipt != &choice.selection)
                            || actual != &expected
                        {
                            return Err(Error::StaleRevision);
                        }
                        let use_facts = |facts: &[ProfileFact]| {
                            let eligibility = (evidence.certify)(&evidence.observation, facts)?;
                            if eligibility.goal_id.to_string() != selection.goal_id
                                || eligibility.assessment_id != assessment_id
                                || eligibility.observation_revision != current
                            {
                                return Err(Error::StaleRevision);
                            }
                            #[cfg(test)]
                            crate::campaign_materials::draft_order::tests::pause_at(
                                root,
                                "held-adopted-read",
                            );
                            action(DraftSourceSnapshot {
                                eligibility: &eligibility,
                                observation: &evidence.observation,
                                source: choice.source,
                                facts,
                                expires_at: evidence.expires_at,
                            })
                        };
                        let store = ProfileFactStore::new(root);
                        if allow_absent_facts {
                            store.with_disclosure_facts(use_facts, |_| Error::StoreUnavailable)
                        } else if !matches!(publication, DraftPublication::Current) {
                            store.with_existing_facts(use_facts, |_| Error::StoreUnavailable)
                        } else {
                            store.with_stable_facts(use_facts, |_| Error::StoreUnavailable)
                        }
                    },
                    |_| Error::StoreUnavailable,
                )
            },
            |_| Error::GoalUnavailable,
        )
    })
}

fn with_packet_facts<T>(
    root: &Path,
    members: &[Member],
    action: impl FnOnce(&[crate::profile_facts::ProfileFact]) -> Result<T, Error>,
) -> Result<T, Error> {
    let files = verified_members(root, members)?;
    if files.iter().any(|file| {
        matches!(
            file.origin,
            crate::career_documents::DocumentOrigin::Generated { .. }
        )
    }) {
        crate::profile_fact_store::ProfileFactStore::new(root)
            .with_stable_facts(action, |_| Error::StoreUnavailable)
    } else {
        action(&[])
    }
}

fn with_material_scope<T>(
    root: &Path,
    scope: Scope,
    assessment: Uuid,
    members: &[Member],
    action: impl FnOnce(
        &Eligibility,
        &OfficialObservation,
        &[crate::profile_facts::ProfileFact],
    ) -> Result<T, Error>,
) -> Result<T, Error> {
    with_scope(root, scope, assessment, |eligibility, observation| {
        with_packet_facts(root, members, |facts| {
            action(eligibility, observation, facts)
        })
    })
}

/// Bind the separately approved class's exact materials to this native selection.
pub(crate) fn bind_delegated(
    root: &Path,
    campaign_id: Uuid,
    eligibility: &Eligibility,
    observation: &OfficialObservation,
    selection: &Selection,
    member: &Member,
) -> Result<(EvidenceSource, String, Vec<VerifiedMember>), Error> {
    let members = std::slice::from_ref(member);
    let (binding, files) = with_packet_facts(root, members, |facts| {
        read_binding(
            root,
            PacketUse::Contact(Scope::Campaign(campaign_id)),
            eligibility,
            observation,
            selection,
            members,
            facts,
        )
    })?;
    let packet_digest = digest(&binding)?;
    Ok((binding.source, packet_digest, files))
}

fn store(root: &Path, write: bool) -> Result<Option<BoundDatabase>, Error> {
    let Some(mut bound) = career_document_db::open(root, FILE, write, StoreKind::Packet)
        .map_err(|_| Error::StoreUnavailable)?
    else {
        return Ok(None);
    };
    let tx = bound
        .db
        .transaction_with_behavior(if write {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        })
        .map_err(|_| Error::StoreUnavailable)?;
    let (app, version, count): (i64, i64, i64) = tx.query_row(
        "SELECT application_id,user_version,(SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL) FROM pragma_application_id,pragma_user_version", [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).map_err(|_| Error::StoreUnavailable)?;
    if write && (app, version, count) == (0, 0, 0) {
        tx.execute(SCHEMA, [])
            .map_err(|_| Error::StoreUnavailable)?;
        tx.pragma_update(None, "application_id", APP)
            .map_err(|_| Error::StoreUnavailable)?;
        tx.pragma_update(None, "user_version", 1)
            .map_err(|_| Error::StoreUnavailable)?;
    } else {
        let schema: Option<String> = tx
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE name='packet_selections'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| Error::StoreUnavailable)?;
        if (app, version, count) != (APP, 1, 1) || schema.as_deref() != Some(SCHEMA) {
            return Err(Error::StoreUnavailable);
        }
    }
    career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)
        .map_err(|_| Error::StoreUnavailable)?;
    tx.commit().map_err(|_| Error::StoreUnavailable)?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok(Some(bound))
}

fn lookup(db: &rusqlite::Connection, operation: &Operation) -> Result<Option<Receipt>, Error> {
    let row: Option<(String, String, String, Option<String>)> = db.query_row(
        "SELECT goal,review_digest,state,CASE WHEN length(CAST(record AS BLOB))<=?2 THEN record ELSE NULL END FROM packet_selections WHERE operation=?1",
        params![operation.packet_version_id.to_string(), RECORD_LIMIT as u32], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    ).optional().map_err(|_| Error::StoreUnavailable)?;
    let Some((goal, saved_digest, state, record)) = row else {
        return Ok(None);
    };
    decode_packet(operation, &goal, &saved_digest, &state, record.as_deref()).map(Some)
}

fn decode_packet(
    operation: &Operation,
    goal: &str,
    saved_digest: &str,
    state: &str,
    record: Option<&str>,
) -> Result<Receipt, Error> {
    if saved_digest != operation.review_digest {
        return Err(Error::RequestConflict);
    }
    let binding: Binding = serde_json::from_str(record.ok_or(Error::StoreUnavailable)?)
        .map_err(|_| Error::StoreUnavailable)?;
    let _ = binding.scope()?;
    let state = match state {
        "reviewed" => State::Reviewed,
        "saved" => State::Saved,
        _ => return Err(Error::StoreUnavailable),
    };
    if binding.selection.goal_id != goal || digest(&binding)? != operation.review_digest {
        return Err(Error::StoreUnavailable);
    }
    Ok(Receipt {
        operation: operation.clone(),
        state,
        binding,
    })
}

pub(crate) fn check(root: &Path, operation: &Operation) -> Result<Option<Receipt>, Error> {
    if !operation.valid() {
        return Err(Error::InvalidRequest);
    }
    let Some(bound) = store(root, false)? else {
        return Ok(None);
    };
    let receipt = lookup(&bound.db, operation)?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok(receipt)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GoalPackets {
    pub packets: Vec<Receipt>,
    pub next_before: Option<Uuid>,
}

/// Historical discovery only: neither a reviewed nor a missing row grants a retry.
pub(crate) fn list_goal(
    root: &Path,
    goal_id: Uuid,
    before: Option<Uuid>,
) -> Result<GoalPackets, Error> {
    let valid_id =
        |id: Uuid| id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122;
    if !valid_id(goal_id) || before.is_some_and(|id| !valid_id(id)) {
        return Err(Error::InvalidRequest);
    }
    GoalStore::new(root)
        .get_existing_goal(&goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let Some(mut bound) = store(root, false)? else {
        return if before.is_none() {
            Ok(GoalPackets {
                packets: Vec::new(),
                next_before: None,
            })
        } else {
            Err(Error::ReviewUnavailable)
        };
    };
    let tx = bound
        .db
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(|_| Error::StoreUnavailable)?;
    let boundary: Option<i64> = match before {
        Some(id) => Some(
            tx.query_row(
                "SELECT rowid FROM packet_selections WHERE goal=?1 AND operation=?2",
                params![goal_id.to_string(), id.to_string()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| Error::StoreUnavailable)?
            .ok_or(Error::ReviewUnavailable)?,
        ),
        None => None,
    };
    let rows: Vec<(String, String)> = {
        let mut statement = tx.prepare("SELECT operation,review_digest FROM packet_selections WHERE goal=?1 AND (?2 IS NULL OR rowid<?2) ORDER BY rowid DESC LIMIT 51")
            .map_err(|_| Error::StoreUnavailable)?;
        let rows = statement
            .query_map(params![goal_id.to_string(), boundary], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(|_| Error::StoreUnavailable)?;
        rows.collect::<Result<_, _>>()
            .map_err(|_| Error::StoreUnavailable)?
    };
    let more = rows.len() > 50;
    let mut packets = Vec::new();
    for (id, review_digest) in rows.into_iter().take(50) {
        let packet_version_id = Uuid::parse_str(&id).map_err(|_| Error::StoreUnavailable)?;
        if packet_version_id.to_string() != id {
            return Err(Error::StoreUnavailable);
        }
        let operation = Operation {
            packet_version_id,
            review_digest,
        };
        if !operation.valid() {
            return Err(Error::StoreUnavailable);
        }
        let receipt = lookup(&tx, &operation)?.ok_or(Error::StoreUnavailable)?;
        if receipt.binding.selection.goal_id != goal_id.to_string() {
            return Err(Error::StoreUnavailable);
        }
        packets.push(receipt);
    }
    let next_before = if more {
        packets
            .last()
            .map(|packet| packet.operation.packet_version_id)
    } else {
        None
    };
    career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)
        .map_err(|_| Error::StoreUnavailable)?;
    tx.commit().map_err(|_| Error::StoreUnavailable)?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok(GoalPackets {
        packets,
        next_before,
    })
}

impl Reviews {
    fn remember_presented(&self, root: &Path, operation: &Operation) -> Result<(), Error> {
        let mut presented = self.presented.lock().map_err(|_| Error::StoreUnavailable)?;
        let key = (root.to_owned(), operation.clone());
        if !presented.contains(&key) {
            if presented.len() == 16 {
                presented.pop_front();
            }
            presented.push_back(key);
        }
        Ok(())
    }

    pub(crate) fn review(
        &self,
        root: &Path,
        campaign_id: Uuid,
        assessment_id: Uuid,
        selection: &Selection,
        members: &[Member],
    ) -> Result<Receipt, Error> {
        self.review_scope(
            root,
            Scope::Campaign(campaign_id),
            assessment_id,
            selection,
            members,
        )
    }

    pub(crate) fn review_panta(
        &self,
        root: &Path,
        goal_id: Uuid,
        context_id: Uuid,
        assessment_id: Uuid,
        selection: &Selection,
        members: &[Member],
    ) -> Result<Receipt, Error> {
        self.review_scope(
            root,
            Scope::Panta {
                goal: goal_id,
                context: context_id,
            },
            assessment_id,
            selection,
            members,
        )
    }

    fn review_scope(
        &self,
        root: &Path,
        scope: Scope,
        assessment_id: Uuid,
        selection: &Selection,
        members: &[Member],
    ) -> Result<Receipt, Error> {
        // The check of the job reads the connections and does not repair them.
        provider_connections::end_stopped_saves(root);
        let receipt = with_material_scope(
            root,
            scope,
            assessment_id,
            members,
            |eligibility, observation, facts| {
                let binding = current_binding(
                    root,
                    scope,
                    eligibility,
                    observation,
                    selection,
                    members,
                    facts,
                )?;
                let operation = Operation {
                    packet_version_id: Uuid::new_v4(),
                    review_digest: digest(&binding)?,
                };
                let record =
                    serde_json::to_string(&binding).map_err(|_| Error::StoreUnavailable)?;
                if record.len() > RECORD_LIMIT {
                    return Err(Error::ReviewUnavailable);
                }
                let mut bound = store(root, true)?.ok_or(Error::StoreUnavailable)?;
                let tx = bound
                    .db
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .map_err(|_| Error::StoreUnavailable)?;
                tx.execute(
                    "INSERT INTO packet_selections(operation,goal,review_digest,state,record) VALUES(?,?,?,'reviewed',?)",
                    params![operation.packet_version_id.to_string(), selection.goal_id, operation.review_digest, record],
                ).map_err(|_| Error::StoreUnavailable)?;
                career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)
                    .map_err(|_| Error::StoreUnavailable)?;
                tx.commit().map_err(|_| Error::StoreUnavailable)?;
                bound.recheck().map_err(|_| Error::StoreUnavailable)?;
                Ok(Receipt {
                    operation,
                    state: State::Reviewed,
                    binding,
                })
            },
        )?;
        let latest = check(root, &receipt.operation)?.ok_or(Error::ReviewUnavailable)?;
        if latest.binding != receipt.binding {
            return Err(Error::ReviewUnavailable);
        }
        if latest.state == State::Reviewed {
            self.remember_presented(root, &receipt.operation)?;
        }
        Ok(latest)
    }

    /// Re-present a durable review after restart; this never saves a packet.
    pub(crate) fn present(&self, root: &Path, operation: &Operation) -> Result<Receipt, Error> {
        let receipt = check(root, operation)?.ok_or(Error::ReviewUnavailable)?;
        if receipt.state == State::Saved {
            return Ok(receipt);
        }
        let scope = receipt.binding.scope()?;
        with_material_scope(
            root,
            scope,
            receipt.binding.assessment_id,
            &receipt.binding.members,
            |eligibility, observation, facts| {
                let current = current_binding(
                    root,
                    scope,
                    eligibility,
                    observation,
                    &receipt.binding.selection,
                    &receipt.binding.members,
                    facts,
                )?;
                if current != receipt.binding || digest(&current)? != operation.review_digest {
                    return Err(Error::ReviewUnavailable);
                }
                Ok(())
            },
        )?;
        let latest = check(root, operation)?.ok_or(Error::ReviewUnavailable)?;
        if latest.binding != receipt.binding {
            return Err(Error::ReviewUnavailable);
        }
        if latest.state == State::Reviewed {
            self.remember_presented(root, operation)?;
        }
        Ok(latest)
    }

    pub(crate) fn save(&self, root: &Path, operation: &Operation) -> Result<Receipt, Error> {
        let reviewed = check(root, operation)?.ok_or(Error::ReviewUnavailable)?;
        if reviewed.state == State::Saved {
            return Ok(reviewed);
        }
        if !self
            .presented
            .lock()
            .map_err(|_| Error::StoreUnavailable)?
            .contains(&(root.to_owned(), operation.clone()))
        {
            return Err(Error::ReviewUnavailable);
        }
        let scope = reviewed.binding.scope()?;
        provider_connections::end_stopped_saves(root);
        with_material_scope(
            root,
            scope,
            reviewed.binding.assessment_id,
            &reviewed.binding.members,
            |eligibility, observation, facts| {
                let current = current_binding(
                    root,
                    scope,
                    eligibility,
                    observation,
                    &reviewed.binding.selection,
                    &reviewed.binding.members,
                    facts,
                )?;
                if current != reviewed.binding || digest(&current)? != operation.review_digest {
                    return Err(Error::ReviewUnavailable);
                }
                let mut bound = store(root, true)?.ok_or(Error::StoreUnavailable)?;
                let tx = bound
                    .db
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .map_err(|_| Error::StoreUnavailable)?;
                let found = lookup(&tx, operation)?.ok_or(Error::ReviewUnavailable)?;
                if found.binding != reviewed.binding {
                    return Err(Error::ReviewUnavailable);
                }
                if found.state == State::Reviewed {
                    let changed = tx.execute(
                        "UPDATE packet_selections SET state='saved' WHERE operation=? AND review_digest=? AND state='reviewed'",
                        params![operation.packet_version_id.to_string(), operation.review_digest],
                    ).map_err(|_| Error::StoreUnavailable)?;
                    if changed != 1 {
                        return Err(Error::StoreUnavailable);
                    }
                }
                career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)
                    .map_err(|_| Error::StoreUnavailable)?;
                tx.commit().map_err(|_| Error::StoreUnavailable)?;
                bound.recheck().map_err(|_| Error::StoreUnavailable)?;
                Ok(Receipt {
                    state: State::Saved,
                    ..reviewed.clone()
                })
            },
        )
    }
}

/// Called only by the native claim owner while it holds its own eligibility gate.
pub(crate) fn verify_for_claim(
    root: &Path,
    campaign_id: Uuid,
    operation: &Operation,
    eligibility: &Eligibility,
    observation: &OfficialObservation,
) -> Result<(Receipt, Vec<VerifiedMember>), Error> {
    let receipt = check(root, operation)?.ok_or(Error::ReviewUnavailable)?;
    if receipt.binding.campaign_id != Some(campaign_id)
        || receipt.binding.panta_context_id.is_some()
        || receipt.state != State::Saved
    {
        return Err(Error::ReviewUnavailable);
    }
    verified_claim(
        root,
        Scope::Campaign(campaign_id),
        receipt,
        eligibility,
        observation,
    )
}

/// Same packet and file checks, bound to the reviewed local Panta scope.
pub(crate) fn verify_panta_for_claim(
    root: &Path,
    goal_id: Uuid,
    context_id: Uuid,
    operation: &Operation,
    eligibility: &Eligibility,
    observation: &OfficialObservation,
) -> Result<(Receipt, Vec<VerifiedMember>), Error> {
    let receipt = check(root, operation)?.ok_or(Error::ReviewUnavailable)?;
    if !receipt.belongs_to_panta(goal_id, context_id, eligibility.assessment_id) {
        return Err(Error::ReviewUnavailable);
    }
    verified_claim(
        root,
        Scope::Panta {
            goal: goal_id,
            context: context_id,
        },
        receipt,
        eligibility,
        observation,
    )
}

fn verified_claim(
    root: &Path,
    scope: Scope,
    receipt: Receipt,
    eligibility: &Eligibility,
    observation: &OfficialObservation,
) -> Result<(Receipt, Vec<VerifiedMember>), Error> {
    if receipt.binding.local_preparation.is_some() {
        return Err(Error::ReviewUnavailable);
    }
    let (current, bytes) = with_packet_facts(root, &receipt.binding.members, |facts| {
        read_binding(
            root,
            PacketUse::Contact(scope),
            eligibility,
            observation,
            &receipt.binding.selection,
            &receipt.binding.members,
            facts,
        )
    })?;
    if current != receipt.binding {
        return Err(Error::ReviewUnavailable);
    }
    Ok((receipt, bytes))
}

#[cfg(test)]
pub(crate) fn retain_equal_byte_member_for_approval_fixture(
    root: &Path,
    original: &Receipt,
    replacement: Member,
) -> Receipt {
    let mut binding = original.binding.clone();
    let member = binding
        .members
        .iter_mut()
        .find(|member| member.role == replacement.role)
        .unwrap();
    assert_eq!(member.filename, replacement.filename);
    assert_eq!(member.content_digest, replacement.content_digest);
    assert_ne!(member.file_version_id, replacement.file_version_id);
    *member = replacement;
    let operation = Operation {
        packet_version_id: Uuid::new_v4(),
        review_digest: digest(&binding).unwrap(),
    };
    let database = store(root, true).unwrap().unwrap();
    database.db.execute(
        "INSERT INTO packet_selections(operation,goal,review_digest,state,record) VALUES(?,?,?,'saved',?)",
        params![operation.packet_version_id.to_string(), binding.selection.goal_id,
            operation.review_digest, serde_json::to_string(&binding).unwrap()],
    ).unwrap();
    database.recheck().unwrap();
    Receipt {
        operation,
        state: State::Saved,
        binding,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_edited_cv_scope_is_optional_exact_and_digest_bound() {
        let goal = Uuid::new_v4().to_string();
        let vacancy = "a".repeat(64);
        let ordinary = serde_json::json!({
            "campaignId": Uuid::new_v4(),
            "assessmentId": Uuid::new_v4(),
            "eligibility": {},
            "selection": {"goalId": goal, "vacancyId": vacancy, "postingIndex": 0, "revision": "b".repeat(64)},
            "source": {
                "goalId": goal, "goalTitle": "Synthetic goal", "vacancyId": vacancy,
                "listingId": "synthetic", "listingTitle": "Synthetic posting", "provider": "synthetic",
                "postingIndex": 0, "source": null, "observedAt": "2025-01-01T00:00:00Z",
                "lastCheckedAt": null, "referenceState": "available", "advertisedType": null
            },
            "members": [{
                "role": "cv", "fileVersionId": Uuid::new_v4(), "filename": "CV variant.docx",
                "contentDigest": "c".repeat(64)
            }]
        });
        let plain: Binding = serde_json::from_value(ordinary.clone()).unwrap();
        assert_eq!(serde_json::to_value(&plain).unwrap(), ordinary);

        let mut marked = ordinary.clone();
        marked["localPreparation"] = serde_json::json!("edited_cv");
        let edited: Binding = serde_json::from_value(marked.clone()).unwrap();
        assert_eq!(serde_json::to_value(&edited).unwrap(), marked);
        assert_ne!(digest(&edited).unwrap(), digest(&plain).unwrap());

        let decode = |binding: &Binding| {
            let operation = Operation {
                packet_version_id: Uuid::new_v4(),
                review_digest: digest(binding).unwrap(),
            };
            decode_packet(
                &operation,
                &goal,
                &operation.review_digest,
                "saved",
                Some(&serde_json::to_string(binding).unwrap()),
            )
        };
        assert_eq!(decode(&edited).unwrap().binding, edited);
        for misplaced in ["panta", "letter"] {
            let mut invalid = marked.clone();
            if misplaced == "panta" {
                invalid.as_object_mut().unwrap().remove("campaignId");
                invalid["pantaContextId"] = serde_json::json!(Uuid::new_v4());
            } else {
                invalid["members"][0]["role"] = serde_json::json!("cover_letter");
            }
            if let Ok(binding) = serde_json::from_value::<Binding>(invalid) {
                assert!(decode(&binding).is_err());
            }
        }
        for invalid in [
            Value::Null,
            serde_json::json!("unknown"),
            serde_json::json!(true),
        ] {
            let mut wrong = ordinary.clone();
            wrong["localPreparation"] = invalid;
            assert!(serde_json::from_value::<Binding>(wrong).is_err());
        }
    }

    #[test]
    fn cold_goal_discovery_child() {
        let Some(root) = std::env::var_os("KAREERO_PACKET_TEST_ROOT") else {
            return;
        };
        let goal = Uuid::parse_str(&std::env::var("KAREERO_PACKET_TEST_GOAL").unwrap()).unwrap();
        let saved = Uuid::parse_str(&std::env::var("KAREERO_PACKET_TEST_SAVED").unwrap()).unwrap();
        let reviewed =
            Uuid::parse_str(&std::env::var("KAREERO_PACKET_TEST_REVIEWED").unwrap()).unwrap();
        let root = Path::new(&root);
        let found = list_goal(root, goal, None).unwrap();
        assert!(found.next_before.is_none());
        assert_eq!(found.packets.len(), 2);
        let saved_row = found
            .packets
            .iter()
            .find(|row| row.operation.packet_version_id == saved)
            .unwrap();
        let reviewed_row = found
            .packets
            .iter()
            .find(|row| row.operation.packet_version_id == reviewed)
            .unwrap();
        assert_eq!(saved_row.state, State::Saved);
        assert_eq!(reviewed_row.state, State::Reviewed);
        assert_eq!(saved_row.members()[0].filename, "synthetic.pdf");
        assert_eq!(reviewed_row.members()[0].filename, "synthetic-v2.pdf");
        assert_ne!(
            saved_row.members()[0].content_digest,
            reviewed_row.members()[0].content_digest
        );
        assert_eq!(
            check(root, &saved_row.operation).unwrap(),
            Some(saved_row.clone())
        );
        assert_eq!(
            check(root, &reviewed_row.operation).unwrap(),
            Some(reviewed_row.clone())
        );
        if std::env::var_os("KAREERO_PACKET_TEST_VERIFY").is_some() {
            let campaign_id = saved_row.binding.campaign_id.unwrap();
            let assessment_id = saved_row.binding.assessment_id;
            let (_, bytes) = campaign::with_eligible_vacancy(
                root,
                campaign_id,
                assessment_id,
                |eligibility, observation| {
                    verify_for_claim(
                        root,
                        campaign_id,
                        &saved_row.operation,
                        eligibility,
                        observation,
                    )
                },
            )
            .unwrap();
            assert_eq!(bytes.len(), 1);
            assert_eq!(
                bytes[0].bytes.as_slice(),
                b"%PDF-1.7\nSynthetic original for this vacancy"
            );
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
#[path = "campaign_document_packet/original_history/tests.rs"]
mod original_history_tests;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use original_history_tests::while_enrolled_packet_is_busy;
