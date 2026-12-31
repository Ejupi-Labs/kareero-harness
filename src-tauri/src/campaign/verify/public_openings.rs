//! Passive workspace-owned search and exact preview of verified public openings.
use super::public_opening_request::{Continuation, Preview, Search};
use super::source_check::Found;
use super::{
    Error, Evidence, MAX_PRODUCER_BYTES, PRODUCER_KEY, ProducerRoute, Receipt, Result,
    database_error, digest, employer_opening, greenhouse_approval_matches, stored, stored_producer,
};
#[cfg(test)]
use crate::{
    career_document_db::{check_read_snapshot, open_initialized_read},
    goal_store::GoalStore,
    goals::ErrorCode,
};
use crate::{
    goals::Goal,
    store_file::Witness,
    vacancy_assessment::official_observation::{OfficialIdentity, OfficialObservation, TextSpan},
};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};
#[cfg(test)]
use std::{fs, io::ErrorKind, path::Path};
use uuid::Uuid;

#[path = "public_opening_assessment.rs"]
pub(crate) mod assessment;
#[path = "public_opening_case_fold.rs"]
mod case_fold;
#[path = "public_opening_employer.rs"]
mod employer_search;
use employer_search::{Admission, Discovery};
#[cfg(test)]
use employer_search::{EmployerDecisions, EmployerMatch};
#[cfg(test)]
#[path = "public_opening_employer_search_tests.rs"]
pub(crate) mod employer_search_tests;
#[cfg(test)]
#[path = "public_opening_employer_settlement_tests.rs"]
mod employer_settlement_tests;
#[cfg(target_os = "linux")]
#[path = "public_opening_entry.rs"]
pub(crate) mod entry;
#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
#[path = "public_opening_reviewed_application.rs"]
pub(crate) mod reviewed_application;
#[cfg(all(test, target_os = "linux", feature = "protected-employer-discovery"))]
#[path = "public_opening_reviewed_application_tests.rs"]
mod reviewed_application_tests;

const PAGE_SIZE: usize = 20;
const MAX_QUERY_BYTES: usize = 512;
const MAX_CAMPAIGN_EVIDENCE_BYTES: i64 = 8 * 1024 * 1024;
const MAX_SCAN_BYTES: i64 = 24 * 1024 * 1024;
const MAX_ATTEMPTS: i64 = 256;
const MAX_PUBLICATION_SLOTS: usize = 512;
const MAX_PLAN_BYTES: i64 = 16 * 1024;
const MAX_PUBLIC_AGE_SECONDS: i64 = 86_400;
const ORDER_SCOPE: &str = "greenhouse-public-opening/title-employer-identity-v1";

type OpeningIdentity = (String, String);

/// Native ownership of one live page sequence. This value never comes from IPC.
#[derive(Clone, Copy, Serialize)]
pub(crate) struct PageOwner {
    pub(crate) child: Uuid,
    pub(crate) parent_generation: Uuid,
    pub(crate) applicant: Uuid,
    pub(crate) enrollment_generation: Uuid,
    pub(crate) selection_generation: Uuid,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PublicOpening {
    reference: String,
    verification_id: Uuid,
    identity: OfficialIdentity,
    title: String,
    employer: Option<String>,
    observed_at: i64,
    source_url: String,
    api_url: String,
    response_sha256: String,
    content_sha256: String,
    text_sha256: String,
    origin_goal_label: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchPage {
    openings: Vec<PublicOpening>,
    next: Option<Continuation>,
    unavailable_sources: BTreeSet<SourceHold>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SourceHold {
    NewerVerified,
    Expired,
    RefreshInconclusive,
    ProvenanceUnavailable,
    EmployerUnconfirmed,
    PostingChanged,
    PostingClosed,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum PublicOpeningPreview {
    Available {
        opening: PublicOpening,
        observation: Box<OfficialObservation>,
    },
    Held {
        reason: SourceHold,
        #[serde(skip_serializing_if = "Option::is_none")]
        citation: Option<PublicCitation>,
    },
}

/// The exact public facts retained at the original date, without origin-goal details.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PublicCitation {
    verification_id: Uuid,
    identity: OfficialIdentity,
    source_url: String,
    api_url: String,
    observed_at: i64,
    response_sha256: String,
    content_sha256: String,
    text_sha256: String,
    text: String,
    heading_spans: Vec<TextSpan>,
}

impl From<OfficialObservation> for PublicCitation {
    fn from(observation: OfficialObservation) -> Self {
        Self {
            verification_id: observation.verification_id,
            identity: observation.identity,
            source_url: observation.source_url,
            api_url: observation.api_url,
            observed_at: observation.observed_at,
            response_sha256: observation.response_sha256,
            content_sha256: observation.content_sha256,
            text_sha256: observation.text_sha256,
            text: observation.text,
            heading_spans: observation.heading_spans,
        }
    }
}

#[derive(Clone, Eq, PartialEq, Serialize)]
struct Origin {
    goal_id: Uuid,
    campaign_id: Uuid,
    operation_id: Uuid,
    revision: i64,
    position: usize,
    producer_digest: String,
}

struct Positive {
    origin: Origin,
    current_campaign: bool,
    observation: OfficialObservation,
    employer_page: Option<employer_opening::CheckedReversePage>,
    /// What a later check of the person found against this read.
    withdrawn: Option<Found>,
}

#[derive(Default)]
struct Publications {
    verified: Vec<Positive>,
    // Reservation position cannot order a pending or failed observation.
    incomplete: bool,
}

struct Listing {
    representative: bool,
    opening: PublicOpening,
    proof: Origin,
    observation: OfficialObservation,
}

struct Snapshot {
    discovery_binding: Option<String>,
    root: Witness,
    destination: Goal,
    listings: Vec<Listing>,
    held: BTreeMap<String, HeldPublication>,
    unattributed: BTreeSet<SourceHold>,
}

struct HeldPublication {
    observation: OfficialObservation,
    reason: SourceHold,
}

fn positive_age(now: i64, observed: i64) -> bool {
    now.checked_sub(observed)
        .is_some_and(|age| (0..MAX_PUBLIC_AGE_SECONDS).contains(&age))
}

fn proof_key(value: &impl Serialize) -> Result<String> {
    static PROCESS_KEY: OnceLock<Uuid> = OnceLock::new();
    digest(&(PROCESS_KEY.get_or_init(Uuid::new_v4), value))
}

fn valid_key(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Only the real primary desktop view can speak for this local person. Both
/// person-operated entry points share this caller; no Agent model tool receives it.
#[cfg(test)]
pub(crate) fn require_person_window(label: &str) -> Result<()> {
    if label != "main" {
        return Err(Error::ReviewUnavailable);
    }
    Ok(())
}

#[cfg(test)]
fn goal_error(error: crate::goals::GoalError) -> Error {
    match error.code {
        ErrorCode::GoalNotFound | ErrorCode::Validation => Error::ReviewUnavailable,
        _ => Error::StoreUnavailable,
    }
}

fn identity_of(value: &Value) -> Option<OpeningIdentity> {
    provider_connections::greenhouse::publication_identity(value.as_str()?)
}

fn verified_receipt(
    evidence: &Evidence,
    candidate: &Value,
    campaign: Uuid,
    operation: Uuid,
    producer: &super::PublicationProducer,
) -> Result<Option<Receipt>> {
    let receipt: Receipt =
        serde_json::from_value(candidate.clone()).map_err(|_| Error::StoreUnavailable)?;
    if evidence.prior_response_rejection().is_some()
        || !evidence
            .leads
            .iter()
            .any(|lead| lead.source_url == receipt.source_url)
        || !producer.matches_receipt(campaign, operation, &receipt, ProducerRoute::Greenhouse)?
        || !greenhouse_approval_matches(&receipt.source_url, &receipt.approval)?
        || receipt.read_greenhouse_observation().is_none()
    {
        return Ok(None);
    }
    Ok(Some(receipt))
}

struct ReadBudget {
    payload_bytes: i64,
    slots: usize,
}

impl ReadBudget {
    fn add_bytes(&mut self, length: i64, maximum: i64) -> Result<()> {
        if !(0..=maximum).contains(&length) || length > MAX_SCAN_BYTES - self.payload_bytes {
            return Err(Error::StoreUnavailable);
        }
        self.payload_bytes += length;
        Ok(())
    }

    fn add_slots(&mut self, slots: usize) -> Result<()> {
        if slots > MAX_PUBLICATION_SLOTS - self.slots {
            return Err(Error::StoreUnavailable);
        }
        self.slots += slots;
        Ok(())
    }
}

struct AttemptKey {
    operation: Uuid,
    campaign: Uuid,
    revision: i64,
    completed: bool,
}

fn attempt_keys(tx: &Connection, budget: &mut ReadBudget) -> Result<Vec<AttemptKey>> {
    // Pass one reads only bounded scalars through the existing primary key.
    let mut statement = tx
        .prepare(
            "SELECT CASE WHEN octet_length(id)=36 THEN id END,
                CASE WHEN octet_length(campaign)=36 THEN campaign END,
                revision, status='completed', octet_length(evidence)
         FROM attempts ORDER BY id LIMIT ?1",
        )
        .map_err(database_error)?;
    let mut rows = statement
        .query([MAX_ATTEMPTS + 1])
        .map_err(database_error)?;
    let mut keys = Vec::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        if keys.len() as i64 == MAX_ATTEMPTS {
            return Err(Error::StoreUnavailable);
        }
        budget.add_bytes(
            row.get(4).map_err(database_error)?,
            MAX_CAMPAIGN_EVIDENCE_BYTES,
        )?;
        let uuid = |index: usize| {
            Uuid::parse_str(&row.get::<_, String>(index).map_err(database_error)?)
                .map_err(|_| Error::StoreUnavailable)
        };
        keys.push(AttemptKey {
            operation: uuid(0)?,
            campaign: uuid(1)?,
            revision: row.get(2).map_err(database_error)?,
            completed: row.get(3).map_err(database_error)?,
        });
    }
    Ok(keys)
}

fn producer_keys(tx: &Connection, budget: &mut ReadBudget) -> Result<Vec<(String, Uuid, usize)>> {
    let prefix = format!("{PRODUCER_KEY}:");
    let end = format!("{PRODUCER_KEY};");
    let mut statement = tx.prepare(
        "SELECT CASE WHEN octet_length(id)<=128 THEN id END, octet_length(digest), octet_length(receipt)
         FROM requests WHERE id>=?1 AND id<?2 ORDER BY id LIMIT ?3",
    ).map_err(database_error)?;
    let mut rows = statement
        .query(params![prefix, end, MAX_PUBLICATION_SLOTS as i64 + 1])
        .map_err(database_error)?;
    let mut keys = Vec::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        if keys.len() == MAX_PUBLICATION_SLOTS {
            return Err(Error::StoreUnavailable);
        }
        budget.add_bytes(row.get(1).map_err(database_error)?, 64)?;
        budget.add_bytes(row.get(2).map_err(database_error)?, MAX_PRODUCER_BYTES)?;
        let id: String = row.get(0).map_err(database_error)?;
        let (operation, position) = id
            .strip_prefix(&prefix)
            .and_then(|key| key.split_once(':'))
            .ok_or(Error::StoreUnavailable)?;
        let operation = Uuid::parse_str(operation).map_err(|_| Error::StoreUnavailable)?;
        let position = position
            .parse::<usize>()
            .map_err(|_| Error::StoreUnavailable)?;
        if position >= MAX_PUBLICATION_SLOTS || id != super::producer_key(operation, position) {
            return Err(Error::StoreUnavailable);
        }
        keys.push((id, operation, position));
    }
    Ok(keys)
}

fn campaign_revisions(
    tx: &Connection,
    attempts: &[AttemptKey],
    budget: &mut ReadBudget,
) -> Result<BTreeMap<Uuid, i64>> {
    use rusqlite::OptionalExtension;
    let mut plans = BTreeMap::new();
    let mut statement = tx
        .prepare("SELECT revision, octet_length(plan) FROM campaigns WHERE id=?1")
        .map_err(database_error)?;
    for id in attempts
        .iter()
        .map(|attempt| attempt.campaign)
        .collect::<BTreeSet<_>>()
    {
        let Some((revision, length)) = statement
            .query_row([id.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()
            .map_err(database_error)?
        else {
            continue;
        };
        budget.add_bytes(length, MAX_PLAN_BYTES)?;
        plans.insert(id, revision);
    }
    Ok(plans)
}

struct ProducerRow {
    raw: String,
    digest: String,
    source_identity: Option<OpeningIdentity>,
}

fn publication_groups(tx: &Connection) -> Result<BTreeMap<OpeningIdentity, Publications>> {
    let mut budget = ReadBudget {
        payload_bytes: 0,
        slots: 0,
    };
    let attempts = attempt_keys(tx, &mut budget)?;
    let attempt_campaigns: BTreeMap<_, _> = attempts
        .iter()
        .map(|attempt| (attempt.operation, attempt.campaign))
        .collect();
    let keys = producer_keys(tx, &mut budget)?;
    let campaigns = campaign_revisions(tx, &attempts, &mut budget)?;

    // Only the admitted keys can materialize payloads in this same read snapshot.
    let mut goal_bindings = BTreeMap::new();
    let mut plan = tx
        .prepare("SELECT plan FROM campaigns WHERE id=?1")
        .map_err(database_error)?;
    for (id, revision) in campaigns.iter() {
        let raw: String = plan
            .query_row([id.to_string()], |row| row.get(0))
            .map_err(database_error)?;
        let projected: Value = stored(&raw)?;
        let goal_id = projected["goalId"]
            .as_str()
            .and_then(|value| Uuid::parse_str(value).ok());
        goal_bindings.insert(*id, (*revision, goal_id));
    }
    let mut producers = BTreeMap::new();
    let mut load = tx
        .prepare("SELECT digest, receipt FROM requests WHERE id=?1")
        .map_err(database_error)?;
    for (id, operation, position) in keys {
        let (digest, raw): (String, String) = load
            .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(database_error)?;
        let value: Value = stored(&raw)?;
        producers.insert(
            (operation, position),
            ProducerRow {
                raw,
                digest,
                source_identity: identity_of(&value["sourceUrl"]),
            },
        );
    }
    let mut evidence = tx
        .prepare("SELECT evidence FROM attempts WHERE id=?1")
        .map_err(database_error)?;
    let mut groups = BTreeMap::new();
    for attempt in attempts {
        let raw: String = evidence
            .query_row([attempt.operation.to_string()], |row| row.get(0))
            .map_err(database_error)?;
        let mut stored_evidence: Value = stored(&raw)?;
        let postings = match stored_evidence
            .as_object_mut()
            .ok_or(Error::StoreUnavailable)?
            .remove("postings")
        {
            Some(Value::Array(rows)) => rows,
            None => Vec::new(),
            _ => return Err(Error::StoreUnavailable),
        };
        budget.add_slots(postings.len())?;
        let mut receipt_ids = BTreeSet::new();
        for candidate in &postings {
            let id = candidate["id"].as_str().ok_or(Error::StoreUnavailable)?;
            if !receipt_ids.insert(id) {
                return Err(Error::StoreUnavailable);
            }
        }
        let evidence: Evidence =
            serde_json::from_value(stored_evidence).map_err(|_| Error::StoreUnavailable)?;
        let binding = goal_bindings.get(&attempt.campaign).copied();
        for (position, candidate) in postings.iter().enumerate() {
            let producer = producers.remove(&(attempt.operation, position));
            add_publication(
                &mut groups,
                &attempt,
                binding,
                &evidence,
                position,
                candidate,
                producer,
            )?;
        }
    }
    // A surviving key without an attributable receipt is unresolved. A known public
    // target holds only that opening. Unknown provenance holds the whole snapshot.
    for ((operation, _), row) in producers {
        let campaign = attempt_campaigns
            .get(&operation)
            .ok_or(Error::StoreUnavailable)?;
        let producer =
            stored_producer(&row.raw, Some(&row.digest)).ok_or(Error::StoreUnavailable)?;
        if !producer.belongs_to(*campaign, operation, producer.verification_id)? {
            return Err(Error::StoreUnavailable);
        }
        if producer.route == ProducerRoute::Greenhouse {
            let identity =
                provider_connections::greenhouse::publication_identity(&producer.source_url)
                    .ok_or(Error::StoreUnavailable)?;
            groups.entry(identity).or_default().incomplete = true;
        }
    }
    Ok(groups)
}

fn add_publication(
    groups: &mut BTreeMap<OpeningIdentity, Publications>,
    attempt: &AttemptKey,
    binding: Option<(i64, Option<Uuid>)>,
    evidence: &Evidence,
    position: usize,
    candidate: &Value,
    producer_row: Option<ProducerRow>,
) -> Result<()> {
    let producer = match producer_row
        .as_ref()
        .and_then(|row| stored_producer(&row.raw, Some(&row.digest)))
    {
        Some(value)
            if value.belongs_to(attempt.campaign, attempt.operation, value.verification_id)? =>
        {
            Some(value)
        }
        _ => None,
    };
    if producer.as_ref().is_some_and(|producer| {
        producer.route != ProducerRoute::Greenhouse
            && candidate["id"]
                .as_str()
                .and_then(|id| Uuid::parse_str(id).ok())
                == Some(producer.verification_id)
    }) {
        return Ok(());
    }
    let receipt_source = identity_of(&candidate["sourceUrl"]);
    let receipt_mirror = identity_of(&candidate["observation"]["sourceUrl"]);
    let retained_source = producer_row
        .as_ref()
        .and_then(|row| row.source_identity.clone());
    let Some(identity) = retained_source
        .as_ref()
        .or(receipt_source.as_ref())
        .or(receipt_mirror.as_ref())
    else {
        return if producer_row.is_some() {
            Err(Error::StoreUnavailable)
        } else {
            Ok(())
        };
    };
    if [
        retained_source.as_ref(),
        receipt_source.as_ref(),
        receipt_mirror.as_ref(),
    ]
    .into_iter()
    .flatten()
    .any(|associated| associated != identity)
    {
        for associated in [retained_source, receipt_source, receipt_mirror]
            .into_iter()
            .flatten()
        {
            groups.entry(associated).or_default().incomplete = true;
        }
        return Ok(());
    }
    let group = groups.entry(identity.clone()).or_default();
    let (Some((current_revision, Some(goal_id))), Some(producer), Some(producer_row)) =
        (binding, producer, producer_row.as_ref())
    else {
        group.incomplete = true;
        return Ok(());
    };
    if !attempt.completed
        || retained_source.as_ref() != Some(identity)
        || receipt_source.as_ref() != Some(identity)
        || receipt_mirror.as_ref() != Some(identity)
    {
        group.incomplete = true;
        return Ok(());
    }
    let Ok(Some(receipt)) = verified_receipt(
        evidence,
        candidate,
        attempt.campaign,
        attempt.operation,
        &producer,
    ) else {
        group.incomplete = true;
        return Ok(());
    };
    let current_campaign = attempt.revision == current_revision;
    let withdrawn = receipt.withdrawn();
    let employer_page = if current_campaign {
        employer_opening::checked(
            employer_opening::ProducerSlot {
                campaign: attempt.campaign,
                operation: attempt.operation,
                revision: attempt.revision,
                position,
            },
            &producer,
            &receipt,
        )
    } else {
        None
    };
    let Some(observation) = receipt.observation else {
        group.incomplete = true;
        return Ok(());
    };
    if observation.identity.authority != "greenhouse"
        || observation.identity.tenant != identity.0
        || observation.identity.posting_id != identity.1
    {
        group.incomplete = true;
        return Ok(());
    }
    group.verified.push(Positive {
        origin: Origin {
            goal_id,
            campaign_id: attempt.campaign,
            operation_id: attempt.operation,
            revision: attempt.revision,
            position,
            producer_digest: producer_row.digest.clone(),
        },
        current_campaign,
        observation,
        employer_page,
        withdrawn,
    });
    Ok(())
}

fn latest_eligible(group: &Publications, now: i64) -> std::result::Result<&Positive, SourceHold> {
    let Publications {
        verified,
        incomplete,
    } = group;
    let latest_at = verified
        .iter()
        .map(|candidate| candidate.observation.observed_at)
        .max()
        .ok_or(SourceHold::ProvenanceUnavailable)?;
    let mut latest = verified
        .iter()
        .filter(|candidate| candidate.observation.observed_at == latest_at);
    let first = latest.next().ok_or(SourceHold::ProvenanceUnavailable)?;
    if *incomplete
        || latest_at > now
        || latest.any(|other| {
            other.observation.response_sha256 != first.observation.response_sha256
                || other
                    .observation
                    .conflicts_for_same_response(&first.observation)
        })
        || verified.iter().any(|other| {
            other
                .observation
                .conflicts_for_same_response(&first.observation)
        })
    {
        return Err(SourceHold::RefreshInconclusive);
    }
    // The newest read decides: a posting read again after a check is current.
    if let Some(found) = verified
        .iter()
        .filter(|candidate| candidate.observation.observed_at == latest_at)
        .find_map(|candidate| candidate.withdrawn)
    {
        return Err(match found {
            Found::Closed => SourceHold::PostingClosed,
            _ => SourceHold::PostingChanged,
        });
    }
    let selected = verified
        .iter()
        .filter(|candidate| {
            candidate.current_campaign && candidate.observation.observed_at == latest_at
        })
        .min_by_key(|candidate| candidate.observation.verification_id)
        .ok_or(SourceHold::RefreshInconclusive)?;
    if !positive_age(now, latest_at) {
        return Err(SourceHold::Expired);
    }
    Ok(selected)
}

#[cfg(test)]
fn snapshot(
    root: &Path,
    goal_id: Uuid,
    now: i64,
    permitted_label: Option<&Goal>,
) -> Result<Option<Snapshot>> {
    snapshot_for_search(root, goal_id, now, permitted_label, None)
}

#[cfg(test)]
fn snapshot_for_search(
    root: &Path,
    goal_id: Uuid,
    now: i64,
    permitted_label: Option<&Goal>,
    discovery: Option<Discovery<'_>>,
) -> Result<Option<Snapshot>> {
    super::super::ids(1, &[goal_id])?;
    let goals = GoalStore::new(root);
    let leaf = super::super::FILE;
    // Legitimate initialized goals can have no Campaign store yet. Do not initialize one.
    if fs::symlink_metadata(root.join(leaf)).is_err_and(|error| error.kind() == ErrorKind::NotFound)
    {
        goals.with_draft_goal(&goal_id.to_string(), |_| Ok(()), goal_error)?;
        for suffix in ["-wal", "-shm", "-journal"] {
            if !fs::symlink_metadata(root.join(format!("{leaf}{suffix}")))
                .is_err_and(|error| error.kind() == ErrorKind::NotFound)
            {
                return Err(Error::StoreUnavailable);
            }
        }
        return Ok(None);
    }
    let (mut connection, witness) =
        open_initialized_read(root, leaf).map_err(|_| Error::StoreUnavailable)?;
    let tx = connection.transaction().map_err(database_error)?;
    super::super::validate_campaign_store(&tx)?;
    let bound_root = witness.witness().map_err(|_| Error::StoreUnavailable)?;
    goals.with_draft_goal(
        &goal_id.to_string(),
        |destination| {
            let result = project_snapshot(
                &tx,
                bound_root,
                destination,
                now,
                permitted_label,
                discovery,
            )?;
            check_read_snapshot(&witness, root, leaf).map_err(|_| Error::StoreUnavailable)?;
            Ok(Some(result))
        },
        goal_error,
    )
}

fn project_snapshot(
    db: &Connection,
    bound_root: Witness,
    destination: Goal,
    now: i64,
    permitted_label: Option<&Goal>,
    discovery: Option<Discovery<'_>>,
) -> Result<Snapshot> {
    project_groups(
        &publication_groups(db)?,
        bound_root,
        destination,
        now,
        permitted_label,
        discovery,
    )
}

// Fresh personal admission keeps these already read publications alive through
// the last custody check. Re-evaluating the clock must not reopen the pager.
fn project_groups(
    groups: &BTreeMap<OpeningIdentity, Publications>,
    bound_root: Witness,
    destination: Goal,
    now: i64,
    permitted_label: Option<&Goal>,
    discovery: Option<Discovery<'_>>,
) -> Result<Snapshot> {
    let protection = discovery
        .map(|held| held.qualify(&destination, groups, now))
        .transpose()?;
    let mut listings = Vec::new();
    let mut held = BTreeMap::new();
    let mut unattributed = BTreeSet::new();
    for (identity, group) in groups {
        let admission = protection
            .as_ref()
            .map(|protected| {
                protected
                    .outcomes
                    .get(identity)
                    .copied()
                    .ok_or(Error::ReviewUnavailable)
            })
            .transpose()?;
        if matches!(admission, Some(Admission::Matched(employer)) if employer.excluded) {
            continue;
        }
        let current = latest_eligible(group, now);
        if group.verified.is_empty() {
            unattributed.insert(SourceHold::ProvenanceUnavailable);
        }
        for Positive {
            origin,
            current_campaign,
            observation,
            ..
        } in group.verified.iter()
        {
            let original = opening_reference(bound_root, &destination.id, origin, observation)?;
            let reference = match &protection {
                Some(held) => proof_key(&("protected-preview-v1", original, &held.binding))?,
                None => original,
            };
            let reason = match current {
                Ok(representative)
                    if observation.observed_at < representative.observation.observed_at =>
                {
                    Some(SourceHold::NewerVerified)
                }
                Ok(_) if !current_campaign => Some(SourceHold::RefreshInconclusive),
                Ok(_) if matches!(admission, Some(Admission::Unconfirmed)) => {
                    Some(SourceHold::EmployerUnconfirmed)
                }
                Ok(_) => None,
                Err(reason) => Some(reason),
            };
            if let Some(reason) = reason {
                held.insert(
                    reference,
                    HeldPublication {
                        observation: observation.clone(),
                        reason,
                    },
                );
                continue;
            }
            // Only a goal already held for this viewer can contribute its private label.
            let label = permitted_label
                .filter(|goal| goal.id == origin.goal_id.to_string())
                .map(|goal| goal.title.clone());
            listings.push(Listing {
                representative: current.is_ok_and(|candidate| candidate.origin == *origin),
                opening: PublicOpening {
                    reference,
                    verification_id: observation.verification_id,
                    identity: observation.identity.clone(),
                    title: observation.title.clone(),
                    employer: observation.organization.clone(),
                    observed_at: observation.observed_at,
                    source_url: observation.source_url.clone(),
                    api_url: observation.api_url.clone(),
                    response_sha256: observation.response_sha256.clone(),
                    content_sha256: observation.content_sha256.clone(),
                    text_sha256: observation.text_sha256.clone(),
                    origin_goal_label: label,
                },
                observation: observation.clone(),
                proof: origin.clone(),
            });
        }
    }
    listings.sort_by_cached_key(|row| {
        (
            case_fold::fold(&row.opening.title),
            case_fold::fold(row.opening.employer.as_deref().unwrap_or_default()),
            row.opening.identity.authority.clone(),
            row.opening.identity.tenant.clone(),
            row.opening.identity.posting_id.clone(),
            row.observation.verification_id,
        )
    });
    Ok(Snapshot {
        discovery_binding: protection.map(|held| held.binding),
        root: bound_root,
        destination,
        listings,
        held,
        unattributed,
    })
}

fn opening_reference(
    root: Witness,
    destination: &str,
    origin: &Origin,
    observation: &OfficialObservation,
) -> Result<String> {
    proof_key(&(
        ORDER_SCOPE,
        "local-person",
        root,
        destination,
        origin,
        observation,
    ))
}

#[cfg(any(test, target_os = "linux"))]
fn assessment_observation(
    tx: &Connection,
    root: Witness,
    destination: &str,
    reference: &str,
    now: i64,
) -> Result<OfficialObservation> {
    for group in publication_groups(tx)?.into_values() {
        let Ok(current) = latest_eligible(&group, now) else {
            continue;
        };
        for candidate in &group.verified {
            if candidate.current_campaign
                && candidate.observation.observed_at == current.observation.observed_at
                && opening_reference(root, destination, &candidate.origin, &candidate.observation)?
                    == reference
            {
                return Ok(candidate.observation.clone());
            }
        }
    }
    Err(Error::StaleEvidence)
}

fn matches_terms(terms: &str, title: &str, employer: Option<&str>) -> bool {
    terms.is_empty()
        || case_fold::fold(title).contains(terms)
        || case_fold::fold(employer.unwrap_or_default()).contains(terms)
}

#[cfg(test)]
pub(crate) fn search(
    root: &Path,
    goal: Uuid,
    input: Search,
    now: i64,
    owner: Option<PageOwner>,
    permitted_label: Option<&Goal>,
) -> Result<SearchPage> {
    page_from_snapshot(snapshot(root, goal, now, permitted_label)?, input, owner)
}

fn page_from_snapshot(
    snapshot: Option<Snapshot>,
    input: Search,
    owner: Option<PageOwner>,
) -> Result<SearchPage> {
    if input.terms.len() > MAX_QUERY_BYTES || input.terms.chars().any(char::is_control) {
        return Err(Error::InvalidRequest);
    }
    let terms = case_fold::fold(&input.terms.split_whitespace().collect::<Vec<_>>().join(" "));
    let Some(snapshot) = snapshot else {
        if input.continuation.is_some() {
            return Err(Error::StaleRevision);
        }
        return Ok(SearchPage {
            openings: Vec::new(),
            next: None,
            unavailable_sources: BTreeSet::new(),
        });
    };
    let entries: Vec<_> = snapshot
        .listings
        .iter()
        .filter(|row| {
            row.representative
                && matches_terms(&terms, &row.opening.title, row.opening.employer.as_deref())
        })
        .collect();
    let mut unavailable_sources: BTreeSet<_> = snapshot
        .held
        .values()
        .filter(|row| {
            row.reason != SourceHold::NewerVerified
                && matches_terms(
                    &terms,
                    &row.observation.title,
                    row.observation.organization.as_deref(),
                )
        })
        .map(|row| row.reason)
        .collect();
    // A verified publication without a readable title cannot be ruled out by the query.
    // Preserve the aggregate hold without synthesizing a match or revealing an identity.
    unavailable_sources.extend(snapshot.unattributed);
    let generation = digest(
        &entries
            .iter()
            .map(|row| (&row.opening, &row.proof))
            .collect::<Vec<_>>(),
    )?;
    let generation = match &snapshot.discovery_binding {
        Some(binding) => digest(&("protected-cursor-v1", generation, binding))?,
        None => generation,
    };
    let seal = |offset| {
        proof_key(&(
            ORDER_SCOPE,
            "local-person",
            owner,
            snapshot.root,
            &snapshot.destination,
            &terms,
            &generation,
            &unavailable_sources,
            offset,
        ))
    };
    let offset = if let Some(cursor) = input.continuation {
        if cursor.offset == 0
            || !cursor.offset.is_multiple_of(PAGE_SIZE)
            || cursor.offset >= entries.len()
            || !valid_key(&cursor.seal)
            || cursor.seal != seal(cursor.offset)?
        {
            return Err(Error::StaleRevision);
        }
        cursor.offset
    } else {
        0
    };
    let page_end = offset.saturating_add(PAGE_SIZE).min(entries.len());
    let openings = entries[offset..page_end]
        .iter()
        .map(|row| row.opening.clone())
        .collect();
    let next = if page_end < entries.len() {
        Some(Continuation {
            offset: page_end,
            seal: seal(page_end)?,
        })
    } else {
        None
    };
    Ok(SearchPage {
        openings,
        next,
        unavailable_sources,
    })
}

#[cfg(test)]
pub(crate) fn preview_with_label(
    root: &Path,
    goal: Uuid,
    input: Preview,
    now: i64,
    permitted_label: Option<&Goal>,
) -> Result<PublicOpeningPreview> {
    preview_from_snapshot(snapshot(root, goal, now, permitted_label)?, input)
}

fn preview_from_snapshot(
    snapshot: Option<Snapshot>,
    input: Preview,
) -> Result<PublicOpeningPreview> {
    if !valid_key(&input.reference) {
        return Err(Error::InvalidRequest);
    }
    let Some(mut snapshot) = snapshot else {
        return Ok(PublicOpeningPreview::Held {
            reason: SourceHold::ProvenanceUnavailable,
            citation: None,
        });
    };
    if let Some(row) = snapshot
        .listings
        .into_iter()
        .find(|row| row.opening.reference == input.reference)
    {
        return Ok(PublicOpeningPreview::Available {
            opening: row.opening,
            observation: Box::new(row.observation),
        });
    }
    Ok(match snapshot.held.remove(&input.reference) {
        Some(retained) => PublicOpeningPreview::Held {
            reason: retained.reason,
            citation: Some(retained.observation.into()),
        },
        None => PublicOpeningPreview::Held {
            reason: SourceHold::ProvenanceUnavailable,
            citation: None,
        },
    })
}

#[cfg(test)]
fn preview(root: &Path, goal: Uuid, input: Preview, now: i64) -> Result<PublicOpeningPreview> {
    preview_with_label(root, goal, input, now, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::source_check::Found;
    use crate::campaign::{
        EnvelopeState, GoalCampaignSearch, Lead, Plan, ProviderStatus, ResponseDiagnostic, open,
        wire,
    };
    use crate::goals::CreateGoalInput;
    use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};
    use std::{collections::BTreeMap, future::ready};

    pub(super) fn goal(root: &Path, title: &str) -> Uuid {
        let id = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(CreateGoalInput {
                id: id.to_string(),
                title: title.into(),
                aim: None,
            })
            .unwrap();
        id
    }

    async fn verified(root: &Path, origin: Uuid, posting: u32, at: i64, changes: bool) -> Uuid {
        let content = if changes {
            "<h2>Requirements</h2><p>Newly verified hardware work.</p>"
        } else {
            "<h2>Requirements</h2><p>Confirmed firmware work.</p>"
        };
        verified_with_content(root, origin, posting, at, changes, content).await
    }

    async fn verified_with_content(
        root: &Path,
        origin: Uuid,
        posting: u32,
        at: i64,
        changes: bool,
        content: &str,
    ) -> Uuid {
        let input = unverified_public_attempt(root, origin, "kareero-fixture", posting, at);
        let operation = input.operation_id;
        verify_public_fixture(root, input, at, changes, content)
            .await
            .unwrap();
        operation
    }

    pub(super) fn unverified_public_attempt(
        root: &Path,
        origin: Uuid,
        tenant: &str,
        posting: u32,
        at: i64,
    ) -> super::super::Input {
        let source = format!("https://boards.greenhouse.io/{tenant}/jobs/{posting}");
        let campaign = Uuid::new_v4();
        let operation = Uuid::new_v4();
        let plan = Plan {
            goal_id: origin,
            connection_id: Uuid::new_v4(),
            connection_generation: Uuid::new_v4(),
            query: "fixture".into(),
            allowed_domains: Vec::new(),
            max_candidates: 1,
            interval_minutes: 15,
            max_runs: 1,
            expires_at: at + 100,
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
        let evidence = Evidence {
            leads: vec![Lead {
                source_url: source.clone(),
                title: "Discovery display".into(),
            }],
            discovery_diagnostic: Some(ResponseDiagnostic {
                provider_status: ProviderStatus::Completed,
                envelope_state: Some(EnvelopeState::Consistent),
                ..ResponseDiagnostic::default()
            }),
            ..Evidence::default()
        };
        db.execute(
            "INSERT INTO attempts VALUES(?1,?2,1,10,10,'completed',?3)",
            params![
                operation.to_string(),
                campaign.to_string(),
                wire(&evidence).unwrap()
            ],
        )
        .unwrap();
        super::super::Input {
            version: 1,
            campaign_id: campaign,
            operation_id: operation,
            source_url: source,
            allowed_hosts: vec!["boards.greenhouse.io".into(), super::super::API_HOST.into()],
            source_reader: None,
        }
    }

    pub(super) async fn verify_public_fixture(
        root: &Path,
        input: super::super::Input,
        at: i64,
        changes: bool,
        content: &str,
    ) -> Result<Value> {
        use super::super::{RouteOutcome, RouteRequest};
        let source = input.source_url.clone();
        let (tenant, posting) =
            provider_connections::greenhouse::publication_identity(&source).unwrap();
        let reply = super::super::execute(
            root,
            input,
            || at,
            |request| {
                assert!(matches!(request, RouteRequest::Greenhouse(_)));
                ready(RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(
                    PostingObservation {
                        source_url: source,
                        api_url: format!(
                            "https://boards-api.greenhouse.io/v1/boards/{tenant}/jobs/{posting}"
                        ),
                        tenant,
                        posting_id: posting,
                        title: "Straße Firmware Σ".into(),
                        company_name: Some("Embedded Systems".into()),
                        location: None,
                        content: content.into(),
                        response_sha256: if changes {
                            "b".repeat(64)
                        } else {
                            "a".repeat(64)
                        },
                        contact_hints: Vec::new(),
                        reported_posting_url: None,
                    },
                ))))
            },
        )
        .await?;
        assert_eq!(reply["status"], "verified");
        Ok(reply)
    }

    fn local_search(
        root: &Path,
        destination: Uuid,
        terms: &str,
        continuation: Option<Continuation>,
        now: i64,
    ) -> Result<SearchPage> {
        let input: GoalCampaignSearch = serde_json::from_value(serde_json::json!({
            "action": "previously_verified_openings", "goalId": destination,
            "request": {"terms": terms, "continuation": continuation},
        }))
        .unwrap();
        let GoalCampaignSearch::PreviouslyVerifiedOpenings {
            _goal_id: goal_id,
            _request: request,
        } = input
        else {
            unreachable!()
        };
        search(root, goal_id, request, now, None, None)
    }

    fn native_files(root: &Path) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(root)
            .unwrap()
            .map(|file| {
                let file = file.unwrap();
                (
                    file.file_name().to_string_lossy().to_string(),
                    fs::read(file.path()).unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn exact_public_openings_page_stays_scoped_and_preview_is_passive() {
        tauri::async_runtime::block_on(async {
            let workspace = tempfile::tempdir().unwrap();
            let root = workspace.path();
            let origin = goal(root, "Software engineering");
            let direct = goal(root, "Electrical engineering");
            let agent_entry = goal(root, "Embedded systems engineering");
            let mut first_verified = None;
            for posting in (4201..=4221).rev() {
                let operation = verified(root, origin, posting, 1_000, false).await;
                if posting == 4201 {
                    first_verified = Some(operation);
                }
            }
            let baseline = native_files(root);
            let direct_page = local_search(root, direct, "STRASSE", None, 2_000).unwrap();
            assert_eq!(direct_page.openings.len(), 20);
            let next = direct_page.next.clone().unwrap();
            let last = local_search(root, direct, "  Straße  ", Some(next.clone()), 2_000).unwrap();
            assert_eq!(last.openings.len(), 1);
            assert!(last.next.is_none());
            assert_eq!(direct_page.openings[19].identity.posting_id, "4220");
            assert_eq!(last.openings[0].identity.posting_id, "4221");
            assert!(last.openings[0].origin_goal_label.is_none());

            let agent_page = local_search(root, agent_entry, "Straße", None, 2_000).unwrap();
            let agent_last =
                local_search(root, agent_entry, "STRASSE", agent_page.next.clone(), 2_000).unwrap();
            assert_eq!(agent_page.openings.len(), 20);
            assert_eq!(agent_last.openings[0].identity, last.openings[0].identity);
            assert_ne!(agent_last.openings[0].reference, last.openings[0].reference);
            assert!(matches!(
                local_search(root, agent_entry, "Straße", Some(next.clone()), 2_000),
                Err(Error::StaleRevision)
            ));
            assert!(matches!(
                local_search(root, direct, "firmware", Some(next.clone()), 2_000),
                Err(Error::StaleRevision)
            ));
            assert!(matches!(
                local_search(root, direct, "Straße", Some(next.clone()), 87_400),
                Err(Error::StaleRevision)
            ));

            let reference = &last.openings[0].reference;
            let input: GoalCampaignSearch = serde_json::from_value(serde_json::json!({
                "action": "preview_previously_verified_opening", "goalId": direct,
                "request": {"reference": reference},
            }))
            .unwrap();
            let GoalCampaignSearch::PreviewPreviouslyVerifiedOpening {
                _goal_id: goal_id,
                _request: request,
            } = input
            else {
                unreachable!()
            };
            let PublicOpeningPreview::Available { observation, .. } =
                preview(root, goal_id, request, 2_000).unwrap()
            else {
                panic!("expected the exact current source");
            };
            assert_eq!(observation.text, "Requirements\nConfirmed firmware work.");
            let selected = &last.openings[0];
            assert_eq!(observation.identity, selected.identity);
            assert_eq!(observation.verification_id, selected.verification_id);
            assert_eq!(observation.observed_at, selected.observed_at);
            assert_eq!(observation.source_url, selected.source_url);
            assert_eq!(observation.api_url, selected.api_url);
            assert_eq!(observation.response_sha256, selected.response_sha256);
            assert_eq!(observation.content_sha256, selected.content_sha256);
            assert_eq!(observation.text_sha256, selected.text_sha256);
            assert!(matches!(
                preview(
                    root,
                    agent_entry,
                    Preview {
                        reference: reference.clone()
                    },
                    2_000
                ),
                Ok(PublicOpeningPreview::Held {
                    reason: SourceHold::ProvenanceUnavailable,
                    citation: None
                })
            ));
            assert!(matches!(
                preview(
                    root,
                    direct,
                    Preview {
                        reference: reference.clone()
                    },
                    87_400
                ),
                Ok(PublicOpeningPreview::Held {
                    reason: SourceHold::Expired,
                    citation: Some(_)
                })
            ));
            let expired = local_search(root, direct, "strasse", None, 87_400).unwrap();
            assert!(expired.openings.is_empty());
            assert_eq!(
                expired.unavailable_sources,
                BTreeSet::from([SourceHold::Expired])
            );
            assert_eq!(native_files(root), baseline);

            let foreign = tempfile::tempdir().unwrap();
            for (file, bytes) in &baseline {
                let path = foreign.path().join(file);
                fs::write(&path, bytes).unwrap();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
                }
            }
            assert!(matches!(
                local_search(foreign.path(), direct, "STRASSE", Some(next.clone()), 2_000),
                Err(Error::StaleRevision)
            ));
            assert!(matches!(
                preview(
                    foreign.path(),
                    direct,
                    Preview {
                        reference: reference.clone()
                    },
                    2_000
                ),
                Ok(PublicOpeningPreview::Held {
                    reason: SourceHold::ProvenanceUnavailable,
                    citation: None
                })
            ));

            let older_first = direct_page.openings[0].reference.clone();
            verified(root, origin, 4201, 2_010, true).await;
            assert!(matches!(
                local_search(root, direct, "STRASSE", Some(next), 2_020),
                Err(Error::StaleRevision)
            ));
            assert!(matches!(
                preview(
                    root,
                    direct,
                    Preview {
                        reference: older_first
                    },
                    2_020
                ),
                Ok(PublicOpeningPreview::Held {
                    reason: SourceHold::NewerVerified,
                    citation: Some(_)
                })
            ));
            let newest = local_search(root, direct, "strasse", None, 2_020).unwrap();
            let PublicOpeningPreview::Available { observation, .. } = preview(
                root,
                direct,
                Preview {
                    reference: newest.openings[0].reference.clone(),
                },
                2_020,
            )
            .unwrap() else {
                panic!("expected the superseding exact source")
            };
            assert_eq!(observation.identity.posting_id, "4201");
            assert_eq!(
                observation.text,
                "Requirements\nNewly verified hardware work."
            );

            let legacy_key = super::super::producer_key(first_verified.unwrap(), 0);
            let connection = open(root, false).unwrap().unwrap();
            connection
                .execute("DELETE FROM requests WHERE id=?1", [legacy_key])
                .unwrap();
            drop(connection);
            let checked = local_search(root, direct, "strasse", None, 2_020).unwrap();
            assert_eq!(
                checked.unavailable_sources,
                BTreeSet::from([SourceHold::RefreshInconclusive])
            );
            assert!(
                !checked
                    .openings
                    .iter()
                    .any(|opening| opening.identity.posting_id == "4201")
            );
        });
    }

    #[test]
    fn only_a_current_origin_label_is_visible_and_a_reopened_goal_starts_a_new_page_sequence() {
        tauri::async_runtime::block_on(async {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let origin = goal(root, "Software engineering");
            let destination = goal(root, "Electrical engineering");
            let goals = GoalStore::new(root);
            let visible = goals.get_existing_goal(&origin.to_string()).unwrap();
            let different = goals.get_existing_goal(&destination.to_string()).unwrap();
            for posting in 4201..=4221 {
                verified(root, origin, posting, 1_000, false).await;
            }
            let original = PageOwner {
                child: Uuid::new_v4(),
                parent_generation: Uuid::new_v4(),
                applicant: Uuid::new_v4(),
                enrollment_generation: Uuid::new_v4(),
                selection_generation: Uuid::new_v4(),
            };
            let baseline = native_files(root);
            let read = |owner, continuation, label: Option<&Goal>| {
                search(
                    root,
                    destination,
                    Search {
                        terms: "strasse".into(),
                        continuation,
                    },
                    2_000,
                    Some(owner),
                    label,
                )
            };
            let visible_page = read(original, None, Some(&visible)).unwrap();
            assert!(
                visible_page
                    .openings
                    .iter()
                    .all(|row| row.origin_goal_label.as_deref() == Some("Software engineering"))
            );
            let hidden = read(original, None, Some(&different)).unwrap();
            assert!(
                hidden
                    .openings
                    .iter()
                    .all(|row| row.origin_goal_label.is_none())
            );
            assert_eq!(
                hidden.openings[0].reference,
                visible_page.openings[0].reference
            );
            let reference = &visible_page.openings[0].reference;
            for (label, expected) in [
                (Some(&visible), Some("Software engineering")),
                (Some(&different), None),
                (None, None),
            ] {
                let PublicOpeningPreview::Available { opening, .. } = preview_with_label(
                    root,
                    destination,
                    Preview {
                        reference: reference.clone(),
                    },
                    2_000,
                    label,
                )
                .unwrap() else {
                    panic!("expected the exact public citation");
                };
                assert_eq!(opening.origin_goal_label.as_deref(), expected);
            }
            let cursor = visible_page.next.unwrap();
            assert_eq!(
                read(original, Some(cursor.clone()), Some(&visible))
                    .unwrap()
                    .openings
                    .len(),
                1
            );
            for changed in [
                PageOwner {
                    child: Uuid::new_v4(),
                    ..original
                },
                PageOwner {
                    parent_generation: Uuid::new_v4(),
                    ..original
                },
                PageOwner {
                    applicant: Uuid::new_v4(),
                    ..original
                },
                PageOwner {
                    enrollment_generation: Uuid::new_v4(),
                    ..original
                },
                PageOwner {
                    selection_generation: Uuid::new_v4(),
                    ..original
                },
            ] {
                assert!(matches!(
                    read(changed, Some(cursor.clone()), Some(&visible)),
                    Err(Error::StaleRevision)
                ));
            }
            assert!(matches!(
                read(original, Some(cursor), None),
                Err(Error::StaleRevision)
            ));
            assert_eq!(native_files(root), baseline);
        });
    }

    #[test]
    fn a_later_check_keeps_an_unchanged_opening_and_names_why_another_is_withheld() {
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let origin = goal(root, "Origin goal");
            let destination = goal(root, "Destination goal");
            verified(root, origin, 4301, 1_000, false).await;
            let page = local_search(root, destination, "", None, 1_100).unwrap();
            let identity = page.openings[0].identity.clone();
            let previewed = |reference: &str, at| {
                preview(
                    root,
                    destination,
                    Preview {
                        reference: reference.to_owned(),
                    },
                    at,
                )
                .unwrap()
            };
            let reference = page.openings[0].reference.clone();
            let check =
                |found| crate::campaign::source_check::save_answer(root, &identity, 1_200, found);

            check(Found::Unchanged);
            let after = local_search(root, destination, "", None, 1_300).unwrap();
            assert_eq!(after.openings.len(), 1);
            assert!(after.unavailable_sources.is_empty());
            assert!(matches!(
                previewed(&reference, 1_300),
                PublicOpeningPreview::Available { .. }
            ));

            for (found, held) in [
                (Found::Changed, SourceHold::PostingChanged),
                (Found::Closed, SourceHold::PostingClosed),
            ] {
                check(found);
                let after = local_search(root, destination, "", None, 1_300).unwrap();
                assert!(after.openings.is_empty());
                assert_eq!(after.unavailable_sources, BTreeSet::from([held]));
                assert!(matches!(
                    previewed(&reference, 1_300),
                    PublicOpeningPreview::Held { reason, citation: Some(_) } if reason == held
                ));
            }

            // A read made after the check is current again.
            verified(root, origin, 4301, 1_400, false).await;
            let after = local_search(root, destination, "", None, 1_500).unwrap();
            assert_eq!(after.openings.len(), 1);
            assert!(after.unavailable_sources.is_empty());
        });
    }

    #[test]
    fn unresolved_alias_slot_blocks_verified_opening_in_the_same_attempt() {
        tauri::async_runtime::block_on(async {
            let workspace = tempfile::tempdir().unwrap();
            let root = workspace.path();
            let origin = goal(root, "Origin");
            let destination = goal(root, "Destination");
            let operation = verified(root, origin, 4201, 1_000, false).await;
            assert_eq!(
                local_search(root, destination, "strasse", None, 2_000)
                    .unwrap()
                    .openings
                    .len(),
                1
            );
            let mut connection = open(root, false).unwrap().unwrap();
            let tx = connection.transaction().unwrap();
            let (campaign, mut evidence): (String, Value) = tx
                .query_row(
                    "SELECT campaign,evidence FROM attempts WHERE id=?1",
                    [operation.to_string()],
                    |row| {
                        Ok((
                            row.get(0)?,
                            serde_json::from_str(&row.get::<_, String>(1)?).unwrap(),
                        ))
                    },
                )
                .unwrap();
            let campaign = Uuid::parse_str(&campaign).unwrap();
            let positive_key = super::super::producer_key(operation, 0);
            tx.execute(
                "UPDATE requests SET id=?1 WHERE id=?2",
                params![super::super::producer_key(operation, 1), positive_key],
            )
            .unwrap();
            let alias = "https://job-boards.greenhouse.io/kareero-fixture/jobs/4201";
            let pending = Uuid::new_v4();
            let approval =
                digest(&(alias, ["job-boards.greenhouse.io", super::super::API_HOST])).unwrap();
            super::super::PublicationProducer::new(
                campaign,
                operation,
                pending,
                alias,
                &approval,
                ProducerRoute::Greenhouse,
            )
            .unwrap()
            .record(&tx, operation, 0)
            .unwrap();
            evidence["postings"].as_array_mut().unwrap().insert(
                0,
                serde_json::json!({
                    "id": pending, "sourceUrl": alias, "approval": approval, "state": "pending",
                }),
            );
            tx.execute(
                "UPDATE attempts SET evidence=?1 WHERE id=?2",
                params![wire(&evidence).unwrap(), operation.to_string()],
            )
            .unwrap();
            tx.commit().unwrap();
            drop(connection);
            let before = native_files(root);
            let result = local_search(root, destination, "strasse", None, 2_000).unwrap();
            assert!(result.openings.is_empty());
            assert_eq!(
                result.unavailable_sources,
                BTreeSet::from([SourceHold::RefreshInconclusive])
            );
            assert_eq!(native_files(root), before);
        });
    }

    #[test]
    fn same_time_equivalence_keeps_exact_citations_and_requires_strictly_later_currentness() {
        tauri::async_runtime::block_on(async {
            let workspace = tempfile::tempdir().unwrap();
            let root = workspace.path();
            let origin = goal(root, "Other goal label");
            let destination = goal(root, "Current goal");
            verified(root, origin, 4201, 1_000, false).await;
            verified(root, origin, 4201, 1_000, false).await;
            let snapshot = snapshot(root, destination, 2_000, None).unwrap().unwrap();
            assert_eq!(snapshot.listings.len(), 2);
            assert_eq!(
                snapshot
                    .listings
                    .iter()
                    .filter(|row| row.representative)
                    .count(),
                1
            );
            let earlier: Vec<_> = snapshot
                .listings
                .iter()
                .map(|row| {
                    (
                        row.opening.reference.clone(),
                        row.observation.verification_id,
                    )
                })
                .collect();
            assert_eq!(
                local_search(root, destination, "strasse", None, 2_000)
                    .unwrap()
                    .openings
                    .len(),
                1
            );
            for (reference, id) in &earlier {
                let PublicOpeningPreview::Available { observation, .. } = preview(
                    root,
                    destination,
                    Preview {
                        reference: reference.clone(),
                    },
                    2_000,
                )
                .unwrap() else {
                    panic!("a stable representative must not supersede equivalent evidence");
                };
                assert_eq!(&observation.verification_id, id);
            }
            verified(root, origin, 4201, 1_000, true).await;
            let held = local_search(root, destination, "strasse", None, 2_000).unwrap();
            assert!(held.openings.is_empty());
            assert_eq!(
                held.unavailable_sources,
                BTreeSet::from([SourceHold::RefreshInconclusive])
            );
            let (reference, id) = &earlier[0];
            let preview_original = |at| {
                preview(
                    root,
                    destination,
                    Preview {
                        reference: reference.clone(),
                    },
                    at,
                )
                .unwrap()
            };
            let PublicOpeningPreview::Held {
                reason: SourceHold::RefreshInconclusive,
                citation: Some(citation),
            } = preview_original(2_000)
            else {
                panic!("an authorized held source keeps its own citation");
            };
            assert_eq!(&citation.verification_id, id);
            assert_eq!(citation.observed_at, 1_000);
            assert_eq!(citation.text, "Requirements\nConfirmed firmware work.");
            assert_eq!(citation.identity.posting_id, "4201");
            assert!(
                !serde_json::to_string(&citation)
                    .unwrap()
                    .contains("Other goal label")
            );
            verified(root, origin, 4201, 1_001, true).await;
            assert!(
                matches!(preview_original(2_000), PublicOpeningPreview::Held {
                reason: SourceHold::NewerVerified, citation: Some(citation),
            } if citation.verification_id == *id && citation.observed_at == 1_000)
            );

            let db = rusqlite::Connection::open(root.join("goals.sqlite3")).unwrap();
            db.execute("DELETE FROM goals WHERE id=?1", [origin.to_string()])
                .unwrap();
            drop(db);
            let before = native_files(root);
            let page = local_search(root, destination, "strasse", None, 2_000).unwrap();
            assert_eq!(page.openings.len(), 1);
            assert!(page.openings[0].origin_goal_label.is_none());
            assert!(matches!(
                preview(
                    root,
                    destination,
                    Preview {
                        reference: "0".repeat(64)
                    },
                    2_000
                ),
                Ok(PublicOpeningPreview::Held {
                    reason: SourceHold::ProvenanceUnavailable,
                    citation: None
                })
            ));
            assert_eq!(native_files(root), before);
        });
    }

    #[test]
    fn orphan_publication_holds_its_opening_and_unattributable_producer_holds_the_scan() {
        tauri::async_runtime::block_on(async {
            let workspace = tempfile::tempdir().unwrap();
            let root = workspace.path();
            let origin = goal(root, "Origin");
            let destination = goal(root, "Destination");
            verified(root, origin, 4201, 1_000, false).await;
            verified(root, origin, 4202, 1_000, false).await;
            let mut connection = open(root, false).unwrap().unwrap();
            let tx = connection.transaction().unwrap();
            let operation = Uuid::new_v4();
            let campaign: String = tx
                .query_row("SELECT campaign FROM attempts LIMIT 1", [], |row| {
                    row.get(0)
                })
                .unwrap();
            tx.execute(
                "INSERT INTO attempts VALUES(?1,?2,1,11,11,'completed',?3)",
                params![
                    operation.to_string(),
                    campaign,
                    wire(&Evidence::default()).unwrap()
                ],
            )
            .unwrap();
            let campaign = Uuid::parse_str(&campaign).unwrap();
            let source = "https://boards.greenhouse.io/kareero-fixture/jobs/4201";
            let approval =
                digest(&(source, ["boards.greenhouse.io", super::super::API_HOST])).unwrap();
            super::super::PublicationProducer::new(
                campaign,
                operation,
                Uuid::new_v4(),
                source,
                &approval,
                ProducerRoute::Greenhouse,
            )
            .unwrap()
            .record(&tx, operation, 0)
            .unwrap();
            tx.commit().unwrap();
            let before = native_files(root);
            let page = local_search(root, destination, "strasse", None, 2_000).unwrap();
            assert_eq!(page.openings.len(), 1);
            assert_eq!(page.openings[0].identity.posting_id, "4202");
            assert_eq!(
                page.unavailable_sources,
                BTreeSet::from([SourceHold::RefreshInconclusive])
            );
            assert_eq!(native_files(root), before);

            let tx = connection.transaction().unwrap();
            let key = super::super::producer_key(operation, 0);
            let stored: String = tx
                .query_row("SELECT receipt FROM requests WHERE id=?1", [&key], |row| {
                    row.get(0)
                })
                .unwrap();
            let substituted = stored.replace("/jobs/4201", "/jobs/4202");
            assert_ne!(stored, substituted);
            tx.execute(
                "UPDATE requests SET receipt=?1 WHERE id=?2",
                params![substituted, key],
            )
            .unwrap();
            tx.execute("DELETE FROM attempts WHERE id=?1", [operation.to_string()])
                .unwrap();
            tx.commit().unwrap();
            drop(connection);
            let before = native_files(root);
            assert!(matches!(
                local_search(root, destination, "strasse", None, 2_000),
                Err(Error::StoreUnavailable)
            ));
            assert_eq!(native_files(root), before);
        });
    }

    #[test]
    fn filtered_search_keeps_unattributed_proof_without_inventing_a_match() {
        tauri::async_runtime::block_on(async {
            let workspace = tempfile::tempdir().unwrap();
            let root = workspace.path();
            let origin = goal(root, "Origin");
            let direct = goal(root, "Direct");
            let person_agent = goal(root, "Agent view");
            let orphan = verified(root, origin, 4201, 1_000, false).await;
            let db = open(root, false).unwrap().unwrap();
            db.execute(
                "UPDATE attempts SET evidence=?1 WHERE id=?2",
                params![wire(&Evidence::default()).unwrap(), orphan.to_string()],
            )
            .unwrap();
            drop(db);
            let before = native_files(root);
            for destination in [direct, person_agent] {
                let page = local_search(root, destination, "strasse", None, 2_000).unwrap();
                assert!(page.openings.is_empty() && page.next.is_none());
                assert_eq!(
                    page.unavailable_sources,
                    BTreeSet::from([SourceHold::ProvenanceUnavailable])
                );
            }
            assert_eq!(native_files(root), before);
            verified(root, origin, 4202, 1_000, false).await;
            let before = native_files(root);
            for destination in [direct, person_agent] {
                let page = local_search(root, destination, "Straße", None, 2_000).unwrap();
                assert_eq!(
                    page.openings
                        .iter()
                        .map(|opening| opening.identity.posting_id.as_str())
                        .collect::<Vec<_>>(),
                    ["4202"]
                );
                assert_eq!(
                    page.unavailable_sources,
                    BTreeSet::from([SourceHold::ProvenanceUnavailable])
                );
                let unrelated =
                    local_search(root, destination, "other title", None, 2_000).unwrap();
                assert!(unrelated.openings.is_empty() && unrelated.next.is_none());
                assert_eq!(
                    unrelated.unavailable_sources,
                    BTreeSet::from([SourceHold::ProvenanceUnavailable])
                );
            }
            assert!(matches!(
                local_search(root, Uuid::new_v4(), "Straße", None, 2_000),
                Err(Error::ReviewUnavailable)
            ));
            assert_eq!(native_files(root), before);
        });
    }

    #[test]
    fn retained_public_reads_bound_indexed_metadata_before_decoding_any_payload() {
        tauri::async_runtime::block_on(async {
            let workspace = tempfile::tempdir().unwrap();
            let root = workspace.path();
            let origin = goal(root, "Origin");
            let destination = goal(root, "Destination");
            let operation = verified(root, origin, 4201, 1_000, false).await;
            let mut connection = open(root, false).unwrap().unwrap();
            let tx = connection.transaction().unwrap();
            let payload: String = tx
                .query_row(
                    "SELECT evidence FROM attempts WHERE id=?1",
                    [operation.to_string()],
                    |row| row.get(0),
                )
                .unwrap();
            let mut raw = payload.clone();
            raw.extend(std::iter::repeat_n(
                ' ',
                MAX_CAMPAIGN_EVIDENCE_BYTES as usize - raw.len(),
            ));
            tx.execute(
                "UPDATE attempts SET evidence=?1 WHERE id=?2",
                params![raw, operation.to_string()],
            )
            .unwrap();
            tx.commit().unwrap();
            let boundary = native_files(root);
            assert_eq!(
                local_search(root, destination, "strasse", None, 2_000)
                    .unwrap()
                    .openings
                    .len(),
                1
            );
            assert_eq!(native_files(root), boundary);
            connection
                .execute(
                    "UPDATE attempts SET evidence=evidence || ' ' WHERE id=?1",
                    [operation.to_string()],
                )
                .unwrap();
            let rejected = native_files(root);
            assert!(matches!(
                local_search(root, destination, "strasse", None, 2_000),
                Err(Error::StoreUnavailable)
            ));
            assert_eq!(native_files(root), rejected);
            connection
                .execute(
                    "UPDATE attempts SET evidence=?1 WHERE id=?2",
                    params![payload, operation.to_string()],
                )
                .unwrap();

            let tx = connection.transaction().unwrap();
            let campaign: String = tx
                .query_row(
                    "SELECT campaign FROM attempts WHERE id=?1",
                    [operation.to_string()],
                    |row| row.get(0),
                )
                .unwrap();
            for number in 1..MAX_ATTEMPTS {
                tx.execute(
                    "INSERT INTO attempts VALUES(?1,?2,1,?3,10,'completed',?4)",
                    params![
                        Uuid::new_v4().to_string(),
                        campaign,
                        number + 10,
                        wire(&Evidence::default()).unwrap()
                    ],
                )
                .unwrap();
            }
            tx.commit().unwrap();
            let boundary = native_files(root);
            assert_eq!(
                local_search(root, destination, "strasse", None, 2_000)
                    .unwrap()
                    .openings
                    .len(),
                1
            );
            assert_eq!(native_files(root), boundary);
            connection
                .execute(
                    "INSERT INTO attempts VALUES(?1,?2,1,?3,10,'completed','unparsed')",
                    params![Uuid::new_v4().to_string(), campaign, i64::MAX],
                )
                .unwrap();
            let rejected = native_files(root);
            assert!(matches!(
                local_search(root, destination, "strasse", None, 2_000),
                Err(Error::StoreUnavailable)
            ));
            assert_eq!(native_files(root), rejected);

            let mut budget = ReadBudget {
                payload_bytes: 0,
                slots: 0,
            };
            assert!(budget.add_bytes(MAX_SCAN_BYTES, MAX_SCAN_BYTES).is_ok());
            assert!(budget.add_bytes(1, MAX_PRODUCER_BYTES).is_err());
            assert!(budget.add_slots(MAX_PUBLICATION_SLOTS).is_ok());
            assert!(budget.add_slots(1).is_err());
            assert!(require_person_window("main").is_ok());
            assert!(matches!(
                require_person_window("agent"),
                Err(Error::ReviewUnavailable)
            ));
        });
    }

    #[test]
    fn passive_opening_search_never_initializes_missing_stores_and_bounds_age() {
        let root = tempfile::tempdir().unwrap();
        assert!(local_search(root.path(), Uuid::new_v4(), "anything", None, 1_000).is_err());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
        let destination = goal(root.path(), "Software engineering");
        let before = native_files(root.path());
        assert!(
            local_search(root.path(), destination, "anything", None, 1_000)
                .unwrap()
                .openings
                .is_empty()
        );
        assert!(matches!(
            local_search(root.path(), Uuid::new_v4(), "anything", None, 1_000),
            Err(Error::ReviewUnavailable)
        ));
        assert_eq!(native_files(root.path()), before);
        assert!(positive_age(1_000, 1_000));
        assert!(positive_age(87_399, 1_000));
        assert!(!positive_age(87_400, 1_000));
        assert!(!positive_age(999, 1_000));
        assert!(!positive_age(i64::MAX, i64::MIN));
        assert_eq!(case_fold::fold("Straße Σςσ Ꭰꭰ"), "strasse σσσ ᎠᎠ");
    }

    fn assessment_context(root: &Path, goal_id: Uuid, selected_facts: serde_json::Value) -> Uuid {
        let context = Uuid::new_v4();
        let approval = review_assessment_context(root, goal_id, context, 0, selected_facts);
        crate::campaign::local_context::authorize(root, approval, crate::campaign::now()).unwrap();
        context
    }

    fn review_assessment_context(
        root: &Path,
        goal_id: Uuid,
        context: Uuid,
        prior_revision: i64,
        selected_facts: serde_json::Value,
    ) -> crate::campaign::local_context::AuthorizeInput {
        let review_id = Uuid::new_v4();
        let at = crate::campaign::now();
        let reviewed = crate::campaign::local_context::review(root, serde_json::from_value(serde_json::json!({
            "version":1,"requestId":review_id,"goalId":goal_id,"contextId":context,
            "expectedRevision":prior_revision,"expiresAt":at+600,
            "matching":{
                "criteria":[{
                    "key":"experience","label":"Operations experience","mode":"required",
                    "rule":{"kind":"employer","clauses":[{"force":"required","phrase":{
                        "kind":"capture","prefix":"We require at least ","suffix":" of operations experience."
                    }}],"factPhrases":[{"kind":"exact","text":"Confirmed operations experience: 1 year","value":"1 years"}],
                    "factExhaustive":true,"values":{"kind":"number","unit":"years","rangeSeparator":null}}
                }],
                "selectedFacts": selected_facts, "unknownEvidence":"ask",
                "coverage":{"headings":["Requirements"],"obligationMarkers":["require","must"],
                    "contextSentences":[],"noRequirementsSentences":[]}
            }
        })).unwrap(), at).unwrap();
        serde_json::from_value(serde_json::json!({
            "version":1,"requestId":Uuid::new_v4(),"goalId":goal_id,"contextId":context,
            "expectedRevision":prior_revision,"reviewId":review_id,"reviewDigest":reviewed["reviewDigest"]
        })).unwrap()
    }

    fn person() -> assessment::PersonAuthority {
        assessment::PersonAuthority::for_window("main").unwrap()
    }

    fn assess_input(
        root: &Path,
        goal: Uuid,
        context: Uuid,
        reference: &str,
        completeness: serde_json::Value,
        at: i64,
    ) -> assessment::AssessInput {
        let input = serde_json::from_value(serde_json::json!({
            "version":1,"operationId":Uuid::new_v4(),"contextId":context,
            "contextRevision":1,"reference":reference,"completeness":completeness,
        }))
        .unwrap();
        let proof =
            serde_json::to_value(assessment::review(root, goal, person(), input, at).unwrap())
                .unwrap();
        serde_json::from_value(serde_json::json!({
            "review":proof["review"], "reviewDigest":proof["reviewDigest"],
        }))
        .unwrap()
    }

    fn confirmed_year(root: &Path) -> serde_json::Value {
        use crate::{profile_fact_store::ProfileFactStore, profile_facts::*};
        let confirmation = ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: None,
            expected_revision: None,
            kind: "employment".into(),
            contribution: "Confirmed operations experience: 1 year".into(),
            source: "Synthetic approved fact".into(),
        };
        let ConfirmationResult::Committed { current_fact, .. } =
            ProfileFactStore::new(root).confirm(confirmation).unwrap()
        else {
            panic!("expected an exact confirmed fact");
        };
        serde_json::json!([{"id":current_fact.id,"revision":current_fact.revision}])
    }

    fn other_campaign_records(root: &Path) -> (Vec<String>, Vec<String>, Vec<String>) {
        let database = open(root, false).unwrap().unwrap();
        let all = |sql: &str| {
            database
                .prepare(sql)
                .unwrap()
                .query_map([], |row| row.get::<_, String>(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
        };
        (
            all("SELECT json_array(id,revision,plan,next_due,used) FROM campaigns ORDER BY id"),
            all("SELECT json_array(id,campaign,revision,due,started,status,evidence) FROM attempts ORDER BY id"),
            all("SELECT json_array(id,digest,receipt) FROM requests WHERE json_extract(receipt,'$.decision.kind')
                 IS NOT 'public_opening_assessment' ORDER BY id"),
        )
    }

    #[test]
    fn exact_public_assessment_requires_person_confirmed_complete_experience_and_only_adds_a_decision()
     {
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let at = crate::campaign::now();
            let origin = goal(root, "Original private goal");
            let second = goal(root, "Destination operations");
            let facts = confirmed_year(root);
            let enrolled = assessment_context(root, second, facts.clone());
            let empty = assessment_context(root, second, serde_json::json!([]));
            verified_with_content(
                root,
                origin,
                4201,
                at,
                false,
                "<h2>Requirements</h2><p>We require at least 3 years of operations experience.</p>",
            )
            .await;
            let source = local_search(root, second, "", None, at)
                .unwrap()
                .openings
                .remove(0);
            let before = native_files(root);
            let original_records = other_campaign_records(root);
            let confirmed = assess_input(
                root,
                second,
                enrolled,
                &source.reference,
                serde_json::json!([{"criterion":"experience","selectedFacts":facts}]),
                at,
            );
            let incomplete = assess_input(
                root,
                second,
                enrolled,
                &source.reference,
                serde_json::json!([]),
                at,
            );
            let missing = assess_input(
                root,
                second,
                empty,
                &source.reference,
                serde_json::json!([]),
                at,
            );
            assert!(assessment::PersonAuthority::for_window("browser").is_err());
            assert!(
                assessment::check(root, origin, person(), &confirmed)
                    .unwrap()
                    .is_none()
            );
            assert!(
                assessment::check(root, second, person(), &confirmed)
                    .unwrap()
                    .is_none()
            );
            assert_eq!(native_files(root), before);

            for (request, complete) in [(confirmed, true), (incomplete, false), (missing, false)] {
                let receipt = assessment::assess(root, second, person(), request, || at).unwrap();
                let result = serde_json::to_value(receipt).unwrap();
                let decision = &result["decision"];
                let reason = decision["assessment"]["findings"][0]["reason"]
                    .as_str()
                    .unwrap();
                assert_eq!(reason == "gap", complete, "{decision}");
                if !complete {
                    assert!(
                        matches!(reason, "missing_evidence" | "unsupported_evidence"),
                        "{decision}"
                    );
                }
                assert_eq!(decision["goalId"], second.to_string());
                assert_eq!(decision["actor"], "person");
                assert!(
                    !serde_json::to_string(decision)
                        .unwrap()
                        .contains("Original private goal")
                );
            }
            assert_eq!(other_campaign_records(root), original_records);
            let mut unchanged = native_files(root);
            unchanged.remove(crate::campaign::FILE);
            assert_eq!(
                unchanged,
                before
                    .into_iter()
                    .filter(|(name, _)| name != crate::campaign::FILE)
                    .collect()
            );
        });
    }

    #[test]
    fn historical_public_assessment_replays_exactly_and_fresh_stale_proof_withholds() {
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let at = crate::campaign::now();
            let origin = goal(root, "Original");
            let destination = goal(root, "Destination");
            let foreign = goal(root, "Foreign");
            verified(root, origin, 4201, at, false).await;
            let context = assessment_context(root, destination, serde_json::json!([]));
            let source = local_search(root, destination, "", None, at)
                .unwrap()
                .openings
                .remove(0);
            let accepted = assess_input(
                root,
                destination,
                context,
                &source.reference,
                serde_json::json!([]),
                at,
            );
            let stale = assess_input(
                root,
                destination,
                context,
                &source.reference,
                serde_json::json!([]),
                at,
            );
            let expiring = assess_input(
                root,
                destination,
                context,
                &source.reference,
                serde_json::json!([]),
                at,
            );
            let original_receipt = serde_json::to_value(
                assessment::assess(root, destination, person(), accepted.clone(), || at).unwrap(),
            )
            .unwrap();
            let before_expiry = native_files(root);
            let gate = std::cell::Cell::new(at);
            assert!(matches!(
                assessment::assess(root, destination, person(), expiring, || {
                    let sampled = gate.get();
                    gate.set(at + MAX_PUBLIC_AGE_SECONDS);
                    sampled
                }),
                Err(Error::StaleEvidence)
            ));
            assert_eq!(native_files(root), before_expiry);

            verified(root, origin, 4201, at + 1, true).await;
            let expected = native_files(root);
            assert!(
                assessment::check(root, foreign, person(), &accepted)
                    .unwrap()
                    .is_none()
            );
            let copied = tempfile::tempdir().unwrap();
            for name in expected.keys() {
                fs::copy(root.join(name), copied.path().join(name)).unwrap();
            }
            assert!(
                assessment::check(copied.path(), destination, person(), &accepted)
                    .unwrap()
                    .is_none()
            );
            assert!(
                assessment::assess(root, foreign, person(), accepted.clone(), || at + 1).is_err()
            );
            let observed = assessment::check(root, destination, person(), &accepted)
                .unwrap()
                .unwrap();
            assert_eq!(serde_json::to_value(observed).unwrap(), original_receipt);
            let replayed =
                assessment::assess(root, destination, person(), accepted.clone(), || at + 1)
                    .unwrap();
            assert_eq!(serde_json::to_value(replayed).unwrap(), original_receipt);
            let mut crossed = serde_json::to_value(accepted).unwrap();
            crossed["review"]["contextRevision"] = 2.into();
            let crossed = serde_json::from_value(crossed).unwrap();
            assert!(matches!(
                assessment::check(root, destination, person(), &crossed),
                Err(Error::RequestConflict)
            ));
            assert!(matches!(
                assessment::assess(root, destination, person(), stale, || at + 1),
                Err(Error::StaleEvidence)
            ));
            assert_eq!(native_files(root), expected);
        });
    }

    #[test]
    fn cold_goal_history_pages_and_checks_only_originals_of_the_native_applicant() {
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let at = crate::campaign::now();
            let origin = goal(root, "Original private goal");
            let destination = goal(root, "New goal");
            let different_goal = goal(root, "Same workspace");
            let context = assessment_context(root, destination, serde_json::json!([]));
            verified(root, origin, 4201, at, false).await;
            let source = local_search(root, destination, "", None, at)
                .unwrap()
                .openings
                .remove(0);
            let owner = PageOwner {
                child: Uuid::new_v4(),
                parent_generation: Uuid::new_v4(),
                applicant: Uuid::new_v4(),
                enrollment_generation: Uuid::new_v4(),
                selection_generation: Uuid::new_v4(),
            };
            let person = assessment::PersonAuthority::for_applicant(owner.applicant);
            let other = assessment::PersonAuthority::for_applicant(Uuid::new_v4());
            let mut committed = BTreeMap::new();
            for _ in 0..21 {
                let operation = Uuid::new_v4();
                let input = serde_json::from_value(serde_json::json!({"version":1,"operationId":operation,
                    "contextId":context,"contextRevision":1,"reference":source.reference,"completeness":[]})).unwrap();
                let reviewed = serde_json::to_value(
                    assessment::review(root, destination, person, input, at).unwrap(),
                )
                .unwrap();
                let request =
                    serde_json::from_value(serde_json::json!({"review":reviewed["review"],
                    "reviewDigest":reviewed["reviewDigest"]}))
                    .unwrap();
                let original =
                    assessment::assess(root, destination, person, request, || at).unwrap();
                committed.insert(
                    operation.to_string(),
                    serde_json::to_value(original).unwrap(),
                );
            }
            // Existing receipts written before a stable applicant was bound are held.
            let unbound = assess_input(
                root,
                destination,
                context,
                &source.reference,
                serde_json::json!([]),
                at,
            );
            assessment::assess(root, destination, self::person(), unbound.clone(), || at).unwrap();
            verified(root, origin, 4201, at + 1, true).await;
            let bytes = native_files(root);
            let (db, file) = open_initialized_read(root, crate::campaign::FILE).unwrap();
            let workspace = file.witness().unwrap();
            let read = |destination, actor, current, cursor: Option<&assessment::HistoryCursor>| {
                assessment::history_page(
                    Some((&db, workspace)),
                    destination,
                    actor,
                    current,
                    cursor,
                )
                .map(|page| serde_json::to_value(page).unwrap())
            };
            let first = read(destination, person, owner, None).unwrap();
            let cursor = serde_json::from_value(first["next"].clone()).unwrap();
            assert!(
                read(
                    destination,
                    person,
                    PageOwner {
                        child: Uuid::new_v4(),
                        ..owner
                    },
                    Some(&cursor)
                )
                .is_err()
            );
            assert!(read(destination, other, owner, Some(&cursor)).is_err());
            assert!(read(different_goal, person, owner, Some(&cursor)).is_err());
            let last = read(destination, person, owner, Some(&cursor)).unwrap();
            assert_eq!(first["rows"].as_array().unwrap().len(), 20);
            assert_eq!(last["rows"].as_array().unwrap().len(), 1);
            assert!(last["next"].is_null());
            assert!(
                read(destination, other, owner, None).unwrap()["rows"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
            assert!(
                read(different_goal, person, owner, None).unwrap()["rows"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
            assert!(
                assessment::read_exact(&db, workspace, person, destination, &unbound)
                    .unwrap()
                    .is_none()
            );
            for row in first["rows"]
                .as_array()
                .unwrap()
                .iter()
                .chain(last["rows"].as_array().unwrap())
            {
                let operation = row["request"]["review"]["operationId"].as_str().unwrap();
                let request = serde_json::from_value(row["request"].clone()).unwrap();
                assert!(
                    assessment::read_exact(&db, workspace, other, destination, &request)
                        .unwrap()
                        .is_none()
                );
                let recovered =
                    assessment::read_exact(&db, workspace, person, destination, &request)
                        .unwrap()
                        .unwrap();
                let wire = serde_json::to_value(recovered).unwrap();
                assert_eq!(
                    row["source"]["text"],
                    wire["decision"]["observation"]["text"]
                );
                assert_eq!(row["source"]["observedAt"], at);
                assert_eq!(Some(wire), committed.remove(operation));
            }
            assert!(committed.is_empty());
            assert_eq!(bytes, native_files(root));
        });
    }

    #[test]
    fn public_assessment_check_recovers_a_real_commit_when_the_original_process_loses_reply() {
        tauri::async_runtime::block_on(async {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path().join("app");
            let destination = goal(&root, "Destination");
            let origin = goal(&root, "Original");
            let at = crate::campaign::now();
            let context = assessment_context(&root, destination, serde_json::json!([]));
            verified(&root, origin, 4201, at, false).await;
            let intent = directory.path().join("original-intent.json");
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "campaign::verify::public_openings::tests::public_assessment_commit_without_acknowledgement_helper"])
                .env("KAREERO_PUBLIC_ASSESSMENT_FIXTURE_ROOT", &root)
                .env("KAREERO_PUBLIC_ASSESSMENT_FIXTURE_GOAL", destination.to_string())
                .env("KAREERO_PUBLIC_ASSESSMENT_FIXTURE_CONTEXT", context.to_string())
                .env("KAREERO_PUBLIC_ASSESSMENT_FIXTURE_INTENT", &intent)
                .output().unwrap();
            assert_eq!(child.status.code(), Some(19), "{child:?}");
            let request: assessment::AssessInput =
                serde_json::from_slice(&fs::read(intent).unwrap()).unwrap();
            let database = open(&root, false).unwrap().unwrap();
            let count = || {
                database.query_row(
               "SELECT count(*) FROM requests WHERE json_extract(receipt,'$.decision.kind')='public_opening_assessment'",
               [], |row| row.get::<_, i64>(0),
            ).unwrap()
            };
            assert_eq!(count(), 1);
            let unchanged = native_files(&root);
            let verified = assessment::check(&root, destination, person(), &request)
                .unwrap()
                .unwrap();
            let repeated =
                assessment::assess(&root, destination, person(), request, crate::campaign::now)
                    .unwrap();
            assert_eq!(wire(&verified).unwrap(), wire(&repeated).unwrap());
            assert_eq!(native_files(&root), unchanged);
            assert_eq!(count(), 1);
        });
    }

    #[test]
    fn public_assessment_commit_without_acknowledgement_helper() {
        let Some(root) = std::env::var_os("KAREERO_PUBLIC_ASSESSMENT_FIXTURE_ROOT") else {
            return;
        };
        let root = std::path::PathBuf::from(root);
        let destination =
            Uuid::parse_str(&std::env::var("KAREERO_PUBLIC_ASSESSMENT_FIXTURE_GOAL").unwrap())
                .unwrap();
        let context =
            Uuid::parse_str(&std::env::var("KAREERO_PUBLIC_ASSESSMENT_FIXTURE_CONTEXT").unwrap())
                .unwrap();
        let intent = std::env::var_os("KAREERO_PUBLIC_ASSESSMENT_FIXTURE_INTENT").unwrap();
        let at = crate::campaign::now();
        let source = local_search(&root, destination, "", None, at)
            .unwrap()
            .openings
            .remove(0);
        let input = assess_input(
            &root,
            destination,
            context,
            &source.reference,
            serde_json::json!([]),
            at,
        );
        fs::write(intent, serde_json::to_vec(&input).unwrap()).unwrap();
        assessment::assess(&root, destination, person(), input, crate::campaign::now).unwrap();
        std::process::exit(19);
    }

    #[derive(Debug)]
    enum AssessmentContender {
        NewPublication(serde_json::Value),
        NewContext(serde_json::Value),
        RevisedFact(serde_json::Value),
        LostGoal(Uuid),
    }

    impl AssessmentContender {
        fn try_write(&self, root: &Path, at: i64) -> bool {
            match self {
                Self::NewPublication(serialized) => {
                    let input = serde_json::from_value(serialized.clone()).unwrap();
                    let result = tauri::async_runtime::block_on(verify_public_fixture(
                        root,
                        input,
                        at + 1,
                        true,
                        "<h2>Requirements</h2><p>Newly verified hardware work.</p>",
                    ));
                    assert!(result.is_ok() || matches!(result, Err(Error::StoreUnavailable)));
                    result.is_ok()
                }
                Self::NewContext(serialized) => {
                    let input = serde_json::from_value(serialized.clone()).unwrap();
                    let result = crate::campaign::local_context::authorize(root, input, at);
                    assert!(result.is_ok() || matches!(result, Err(Error::StoreUnavailable)));
                    result.is_ok()
                }
                Self::RevisedFact(fact) => {
                    use crate::{profile_fact_store::ProfileFactStore, profile_facts::*};
                    let result = ProfileFactStore::new(root).confirm(ConfirmationInput {
                        request_id: Uuid::new_v4().to_string(),
                        fact_id: Some(fact["id"].as_str().unwrap().into()),
                        expected_revision: Some(fact["revision"].as_str().unwrap().into()),
                        kind: "employment".into(),
                        contribution: "Confirmed operations experience: 2 years".into(),
                        source: "Synthetic approved fact".into(),
                    });
                    match result {
                        Ok(ConfirmationResult::Committed { .. }) => true,
                        Err(error)
                            if matches!(
                                error.code,
                                ProfileErrorCode::StoreUnavailable
                                    | ProfileErrorCode::SaveNotWritten
                                    | ProfileErrorCode::SaveOutcomeUnknown
                            ) =>
                        {
                            false
                        }
                        other => panic!("unexpected competing fact result: {other:?}"),
                    }
                }
                Self::LostGoal(goal_id) => {
                    // There is no ordinary goal deletion command. This fixture withdraws
                    // the owning row in its actual store to exercise read authority.
                    let db = rusqlite::Connection::open(root.join("goals.sqlite3")).unwrap();
                    db.busy_timeout(std::time::Duration::ZERO).unwrap();
                    let result = db.execute("DELETE FROM goals WHERE id=?", [goal_id.to_string()]);
                    match result {
                        Ok(1) => true,
                        Err(rusqlite::Error::SqliteFailure(error, _))
                            if matches!(
                                error.code,
                                rusqlite::ErrorCode::DatabaseBusy
                                    | rusqlite::ErrorCode::DatabaseLocked
                            ) =>
                        {
                            false
                        }
                        other => panic!("unexpected competing goal result: {other:?}"),
                    }
                }
            }
        }
    }

    fn frozen_assessment_count(root: &Path) -> i64 {
        open(root, false).unwrap().unwrap().query_row(
            "SELECT count(*) FROM requests WHERE json_extract(receipt,'$.decision.kind')='public_opening_assessment'",
            [], |row| row.get(0),
        ).unwrap()
    }

    #[test]
    fn losing_the_original_entry_at_final_assessment_admission_rolls_back_the_candidate_receipt() {
        tauri::async_runtime::block_on(async {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let origin = goal(root, "Software engineering");
            let destination = goal(root, "Electrical engineering");
            let at = crate::campaign::now();
            let context = assessment_context(root, destination, serde_json::json!([]));
            verified(root, origin, 4201, at, false).await;
            let source = local_search(root, destination, "strasse", None, at)
                .unwrap()
                .openings
                .remove(0);
            let request = assess_input(
                root,
                destination,
                context,
                &source.reference,
                serde_json::json!([]),
                at,
            );
            let checked = std::cell::Cell::new(false);
            let before = native_files(root);
            let outcome = assessment::assess_under_entry(
                root,
                destination,
                person(),
                request.clone(),
                || at,
                || {
                    checked.set(true);
                    Err(Error::ReviewUnavailable)
                },
            );
            assert!(checked.get());
            assert!(matches!(outcome, Err(Error::ReviewUnavailable)));
            assert!(
                assessment::check(root, destination, person(), &request)
                    .unwrap()
                    .is_none()
            );
            assert_eq!(native_files(root), before);
            assert_eq!(frozen_assessment_count(root), 0);
        });
    }

    #[test]
    fn actual_competing_source_context_fact_and_goal_changes_order_against_assessment_commit() {
        for kind in 0..4 {
            for assessment_wins in [false, true] {
                let profile = tempfile::tempdir().unwrap();
                let root = profile.path();
                let at = crate::campaign::now();
                let origin = goal(root, "Original assessment binding");
                let destination = goal(root, "Destination assessment binding");
                let facts = confirmed_year(root);
                let current = assessment_context(root, destination, facts.clone());
                tauri::async_runtime::block_on(verified(root, origin, 4201, at, false));
                let contender = match kind {
                    0 => {
                        let input = unverified_public_attempt(
                            root,
                            origin,
                            "kareero-fixture",
                            4201,
                            at + 1,
                        );
                        AssessmentContender::NewPublication(serde_json::json!({
                            "version":input.version, "campaignId":input.campaign_id,
                            "operationId":input.operation_id, "sourceUrl":input.source_url,
                            "allowedHosts":input.allowed_hosts,
                        }))
                    }
                    1 => AssessmentContender::NewContext(
                        serde_json::to_value(review_assessment_context(
                            root,
                            destination,
                            current,
                            1,
                            facts.clone(),
                        ))
                        .unwrap(),
                    ),
                    2 => AssessmentContender::RevisedFact(facts[0].clone()),
                    _ => AssessmentContender::LostGoal(destination),
                };
                let source = local_search(root, destination, "", None, at)
                    .unwrap()
                    .openings
                    .remove(0);
                let request = assess_input(
                    root,
                    destination,
                    current,
                    &source.reference,
                    serde_json::json!([]),
                    at,
                );
                let sample = std::cell::Cell::new(0);
                let result = assessment::assess_with_before_claim(
                    root,
                    destination,
                    person(),
                    request.clone(),
                    || {
                        let call = sample.get() + 1;
                        sample.set(call);
                        if assessment_wins && call == 2 {
                            assert!(
                                !contender.try_write(root, at),
                                "claimed assessment yielded to {contender:?}"
                            );
                        }
                        at
                    },
                    || {
                        if !assessment_wins {
                            assert!(
                                contender.try_write(root, at),
                                "first contender did not commit: {contender:?}"
                            );
                        }
                    },
                    || Ok(()),
                );
                if assessment_wins {
                    let committed = result.unwrap();
                    assert_eq!(sample.get(), 2);
                    assert_eq!(frozen_assessment_count(root), 1);
                    if let AssessmentContender::RevisedFact(fact) = &contender {
                        // The failed commit can report unknown. Verify the original fact
                        // before issuing a new competing request after assessment releases it.
                        let retained = crate::profile_fact_store::ProfileFactStore::new(root)
                            .get(fact["id"].as_str().unwrap())
                            .unwrap()
                            .unwrap();
                        assert_eq!(retained.revision, fact["revision"].as_str().unwrap());
                    }
                    assert!(
                        contender.try_write(root, at),
                        "later write could not proceed: {contender:?}"
                    );
                    let before_check = native_files(root);
                    let historical = assessment::check(root, destination, person(), &request);
                    if matches!(contender, AssessmentContender::LostGoal(_)) {
                        assert!(matches!(historical, Err(Error::ReviewUnavailable)));
                    } else {
                        assert_eq!(
                            wire(&historical.unwrap().unwrap()).unwrap(),
                            wire(&committed).unwrap()
                        );
                    }
                    assert_eq!(native_files(root), before_check);
                    assert_eq!(frozen_assessment_count(root), 1);
                } else {
                    assert!(matches!(
                        result,
                        Err(Error::StaleEvidence | Error::StaleRevision | Error::ReviewUnavailable)
                    ));
                    assert_eq!(frozen_assessment_count(root), 0);
                }
            }
        }
    }

    #[test]
    fn returned_publication_content_keeps_each_original_receipt_and_source_date() {
        tauri::async_runtime::block_on(async {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let at = crate::campaign::now();
            let origin = goal(root, "Original publication history");
            let destination = goal(root, "Destination publication history");
            let context = assessment_context(root, destination, serde_json::json!([]));
            verified(root, origin, 4201, at, false).await;
            let source = local_search(root, destination, "", None, at)
                .unwrap()
                .openings
                .remove(0);
            let accepted = assess_input(
                root,
                destination,
                context,
                &source.reference,
                serde_json::json!([]),
                at,
            );
            let stale = assess_input(
                root,
                destination,
                context,
                &source.reference,
                serde_json::json!([]),
                at,
            );
            let first = serde_json::to_value(
                assessment::assess(root, destination, person(), accepted.clone(), || at).unwrap(),
            )
            .unwrap();
            verified(root, origin, 4201, at + 1, true).await;
            let intermediate = assessment::check(root, destination, person(), &accepted)
                .unwrap()
                .unwrap();
            assert_eq!(serde_json::to_value(intermediate).unwrap(), first);
            verified(root, origin, 4201, at + 2, false).await;
            assert!(matches!(
                assessment::assess(root, destination, person(), stale, || at + 2),
                Err(Error::StaleEvidence)
            ));
            let returned = local_search(root, destination, "", None, at + 2)
                .unwrap()
                .openings
                .remove(0);
            assert_ne!(returned.reference, source.reference);
            let fresh = assess_input(
                root,
                destination,
                context,
                &returned.reference,
                serde_json::json!([]),
                at + 2,
            );
            let second = serde_json::to_value(
                assessment::assess(root, destination, person(), fresh, || at + 2).unwrap(),
            )
            .unwrap();
            let first_source = &first["decision"]["observation"];
            let second_source = &second["decision"]["observation"];
            assert_eq!(
                first_source["responseSha256"],
                second_source["responseSha256"]
            );
            assert_eq!(first_source["textSha256"], second_source["textSha256"]);
            assert_eq!(first_source["observedAt"], at);
            assert_eq!(second_source["observedAt"], at + 2);
            assert_ne!(
                first_source["verificationId"],
                second_source["verificationId"]
            );
            let exact = assessment::check(root, destination, person(), &accepted)
                .unwrap()
                .unwrap();
            assert_eq!(serde_json::to_value(exact).unwrap(), first);
            assert_eq!(frozen_assessment_count(root), 2);
        });
    }
}
