use crate::{
    assessment_store::{self, PostingChoice},
    goals::validate_id,
    packet_store::PacketStore,
    profile_fact_store::ProfileFactStore,
    profile_facts::ProfileFact,
    vacancies::{GetInput, VacancyError, stamp},
    vacancy_assessment::{EvidenceSource, Selection},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashSet, VecDeque},
    path::Path,
    sync::Mutex,
};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FactWording {
    pub id: String,
    pub revision: String,
    pub cv: String,
    pub letter: String,
    pub wording_approved: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PacketDraft {
    pub selection: Selection,
    pub base_version: u32,
    pub name: String,
    pub contact: String,
    pub narrative: String,
    pub narrative_approved: bool,
    pub facts: Vec<FactWording>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PacketOperation {
    pub goal_id: String,
    pub vacancy_id: String,
    pub operation_id: String,
    pub digest: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VersionId {
    pub goal_id: String,
    pub vacancy_id: String,
    pub operation_id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ParagraphStyle {
    Title,
    Heading,
    Body,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Paragraph {
    pub style: ParagraphStyle,
    pub text: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Documents {
    pub cv: Vec<Paragraph>,
    pub letter: Vec<Paragraph>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewedPacket {
    pub draft: PacketDraft,
    pub source: EvidenceSource,
    pub facts: Vec<ProfileFact>,
    pub reviewed_at: String,
    pub documents: Documents,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PacketVersion {
    pub operation: PacketOperation,
    pub version: u32,
    pub saved_at: String,
    pub reviewed: ReviewedPacket,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClosePacketSave {
    Closed { operation: PacketOperation },
    Saved { version: Box<PacketVersion> },
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionSummary {
    pub version: u32,
    pub saved_at: String,
    pub operation_id: String,
}
#[derive(Serialize)]
pub struct PacketContext {
    pub postings: Vec<PostingChoice>,
    pub facts: Vec<ProfileFact>,
    pub history: Vec<VersionSummary>,
}
#[derive(Debug, Serialize)]
pub struct PacketPreview {
    pub questions: Vec<String>,
    pub reviewed: ReviewedPacket,
    pub operation: Option<PacketOperation>,
}
#[derive(Default)]
pub struct PacketReviews(Mutex<VecDeque<(PacketOperation, ReviewedPacket)>>);

fn error(code: &'static str) -> VacancyError {
    VacancyError::new(code)
}
fn scope(goal: &str, vacancy: &str) -> GetInput {
    GetInput {
        goal_id: goal.into(),
        vacancy_id: vacancy.into(),
    }
}
pub fn context(dir: &Path, input: GetInput) -> Result<PacketContext, VacancyError> {
    let postings = assessment_store::choices(dir, scope(&input.goal_id, &input.vacancy_id))?;
    let history = PacketStore::new(dir).history(&input.goal_id, &input.vacancy_id)?;
    let facts = ProfileFactStore::new(dir)
        .list()
        .map_err(|_| VacancyError::store())?;
    Ok(PacketContext {
        postings,
        facts,
        history,
    })
}
fn current_source(dir: &Path, s: &Selection) -> Result<EvidenceSource, VacancyError> {
    let source = assessment_store::choices(dir, scope(&s.goal_id, &s.vacancy_id))?
        .into_iter()
        .find(|p| p.selection == *s)
        .map(|p| p.source)
        .ok_or(error("stale_evidence"))?;
    if source.official_source.is_some() {
        return Err(error("campaign_packet_required"));
    }
    Ok(source)
}
fn confirmed_facts(dir: &Path, draft: &PacketDraft) -> Result<Vec<ProfileFact>, VacancyError> {
    if draft.facts.len() > 32 {
        return Err(error("invalid_packet"));
    }
    let profile = ProfileFactStore::new(dir)
        .list()
        .map_err(|_| VacancyError::store())?;
    let mut ids = HashSet::new();
    draft
        .facts
        .iter()
        .map(|pick| {
            if !ids.insert(&pick.id) {
                return Err(error("invalid_packet"));
            }
            profile
                .iter()
                .find(|f| f.id == pick.id && f.revision == pick.revision)
                .cloned()
                .ok_or(error("stale_fact"))
        })
        .collect()
}
fn valid_text(value: &str, limit: usize, lines: bool) -> bool {
    value.chars().count() <= limit
        && value.chars().all(|c| {
            let cp = c as u32;
            (c == '\n' && lines || !c.is_control())
                && cp & 0xFFFF != 0xFFFE
                && cp & 0xFFFF != 0xFFFF
        })
}
fn paragraph(list: &mut Vec<Paragraph>, style: ParagraphStyle, text: &str) {
    for line in text.lines().map(str::trim).filter(|v| !v.is_empty()) {
        list.push(Paragraph {
            style: style.clone(),
            text: line.into(),
        });
    }
}
fn review_text(
    d: &PacketDraft,
    source: &EvidenceSource,
    facts: &[ProfileFact],
) -> Result<(Documents, Vec<String>), VacancyError> {
    use ParagraphStyle::*;
    if !valid_text(&source.listing_title, 2000, false)
        || !valid_text(&d.name, 150, false)
        || !valid_text(&d.contact, 600, true)
        || !valid_text(&d.narrative, 2400, true)
    {
        return Err(error("invalid_packet"));
    }
    let mut cv = Vec::new();
    let mut letter = Vec::new();
    let mut questions = Vec::new();
    let name = d.name.trim();
    paragraph(
        &mut cv,
        Title,
        if name.is_empty() {
            "Curriculum vitae"
        } else {
            name
        },
    );
    paragraph(&mut cv, Body, &d.contact);
    paragraph(&mut cv, Heading, &source.listing_title);
    paragraph(
        &mut letter,
        Title,
        &format!("Application for {}", source.listing_title),
    );
    paragraph(&mut letter, Body, "Dear hiring team,");
    if d.narrative.trim().is_empty() {
        questions.push(format!("What draws you to {}?", source.listing_title));
    } else if !d.narrative_approved {
        questions.push("Does this motivation express what you want the employer to read?".into());
    } else {
        paragraph(&mut letter, Body, &d.narrative);
    }
    let mut cv_count = 0;
    let mut letter_count = 0;
    for (pick, fact) in d.facts.iter().zip(facts) {
        if !valid_text(&pick.cv, 2000, true) || !valid_text(&pick.letter, 2000, true) {
            return Err(error("invalid_packet"));
        }
        let cv_text = pick.cv.trim();
        let letter_text = pick.letter.trim();
        if cv_text.is_empty() && letter_text.is_empty() {
            questions.push("Where should this selected contribution appear?".into());
            continue;
        }
        if [cv_text, letter_text]
            .into_iter()
            .any(|v| !v.is_empty() && v != fact.contribution.trim())
            && !pick.wording_approved
        {
            questions.push(format!(
                "Does the revised wording accurately reflect the confirmed {} with source “{}”?",
                fact.kind, fact.source
            ));
            continue;
        }
        if !cv_text.is_empty() {
            paragraph(
                &mut cv,
                Heading,
                if fact.kind == "employment" {
                    "Employment"
                } else {
                    "Project"
                },
            );
            paragraph(&mut cv, Body, cv_text);
            cv_count += 1;
        }
        if !letter_text.is_empty() {
            paragraph(&mut letter, Body, letter_text);
            letter_count += 1;
        }
    }
    if cv_count == 0 {
        questions.push(
            "Which confirmed project or job supports the experience you want in your CV?".into(),
        );
    }
    if letter_count == 0 {
        questions
            .push("Which confirmed contribution would you like to mention in your letter?".into());
    }
    paragraph(
        &mut letter,
        Body,
        "Thank you for considering my application.",
    );
    if !name.is_empty() {
        paragraph(&mut letter, Body, name);
    }
    paragraph(&mut letter, Body, &d.contact);
    Ok((Documents { cv, letter }, questions))
}
/// A saved packet keeps the contributions approved at review time. A later
/// profile change must neither rewrite those words nor invalidate the original.
pub(crate) fn validate_manual_review(reviewed: &ReviewedPacket) -> Result<(), VacancyError> {
    let source = &reviewed.source;
    let draft = &reviewed.draft;
    let selection = &draft.selection;
    crate::vacancy_assessment::validate_manual_source(source)?;
    if source.manual_observation.is_none()
        || selection.goal_id != source.goal_id
        || selection.vacancy_id != source.vacancy_id
        || selection.posting_index.is_some()
        || selection.revision != assessment_store::evidence_revision(source)?
        || crate::vacancies::source_time(Some(&reviewed.reviewed_at)).as_deref()
            != Some(reviewed.reviewed_at.as_str())
        || draft.facts.len() > 32
        || draft.facts.len() != reviewed.facts.len()
    {
        return Err(VacancyError::store());
    }
    let mut ids = HashSet::new();
    for (pick, fact) in draft.facts.iter().zip(&reviewed.facts) {
        if pick.id != fact.id
            || pick.revision != fact.revision
            || !ids.insert(&fact.id)
            || crate::profile_fact_store::validate_stored_fact(fact).is_err()
        {
            return Err(VacancyError::store());
        }
    }
    let (documents, questions) =
        review_text(draft, source, &reviewed.facts).map_err(|_| VacancyError::store())?;
    if !questions.is_empty() || documents != reviewed.documents {
        return Err(VacancyError::store());
    }
    Ok(())
}

pub fn evidence_digest<T: Serialize>(v: &T) -> Result<String, VacancyError> {
    let bytes = serde_json::to_vec(v).map_err(|_| VacancyError::store())?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}
impl PacketReviews {
    pub fn preview(&self, dir: &Path, draft: PacketDraft) -> Result<PacketPreview, VacancyError> {
        let source = current_source(dir, &draft.selection)?;
        let facts = confirmed_facts(dir, &draft)?;
        let (documents, questions) = review_text(&draft, &source, &facts)?;
        let reviewed = ReviewedPacket {
            draft,
            source,
            facts,
            documents,
            reviewed_at: stamp(OffsetDateTime::now_utc())?,
        };
        let operation = if questions.is_empty() {
            let op = PacketOperation {
                goal_id: reviewed.source.goal_id.clone(),
                vacancy_id: reviewed.source.vacancy_id.clone(),
                operation_id: Uuid::new_v4().to_string(),
                digest: evidence_digest(&reviewed)?,
            };
            let mut queue = self.0.lock().map_err(|_| VacancyError::store())?;
            if queue.len() == 16 {
                queue.pop_front();
            }
            queue.push_back((op.clone(), reviewed.clone()));
            Some(op)
        } else {
            None
        };
        Ok(PacketPreview {
            questions,
            reviewed,
            operation,
        })
    }
    pub fn save(&self, dir: &Path, op: PacketOperation) -> Result<PacketVersion, VacancyError> {
        self.save_checked(dir, op, || {})
    }
    pub(crate) fn save_checked(
        &self,
        dir: &Path,
        op: PacketOperation,
        after_check: impl FnOnce(),
    ) -> Result<PacketVersion, VacancyError> {
        let id = version_of(&op);
        if let Some(done) = same_operation(PacketStore::new(dir).replay(&id)?, &op)? {
            return Ok(done);
        }
        let reviewed = self
            .0
            .lock()
            .map_err(|_| VacancyError::store())?
            .iter()
            .find(|(pending, _)| pending == &op)
            .map(|(_, r)| r.clone())
            .ok_or(error("packet_review_expired"))?;
        if current_source(dir, &reviewed.draft.selection)? != reviewed.source {
            return Err(error("stale_evidence"));
        }
        if confirmed_facts(dir, &reviewed.draft)? != reviewed.facts {
            return Err(error("stale_fact"));
        }
        // A later profile/source commit cannot alter the frozen review used for this version.
        after_check();
        PacketStore::new(dir).save(op, reviewed)
    }
}
pub(crate) fn require_delivery_vacancy(vacancy: &str) -> Result<(), VacancyError> {
    if vacancy.starts_with("manual:") {
        return Err(error("manual_listing_read_only"));
    }
    Ok(())
}

pub(crate) fn require_delivery_evidence(source: &EvidenceSource) -> Result<(), VacancyError> {
    if crate::vacancy_assessment::is_manual_source(source) {
        return Err(error("manual_listing_read_only"));
    }
    Ok(())
}

pub(crate) fn validate_delivery_packet_identity(
    id: &VersionId,
    packet: &PacketVersion,
) -> Result<(), VacancyError> {
    let source = &packet.reviewed.source;
    let selection = &packet.reviewed.draft.selection;
    require_delivery_vacancy(&id.vacancy_id)?;
    require_delivery_vacancy(&packet.operation.vacancy_id)?;
    require_delivery_vacancy(&selection.vacancy_id)?;
    require_delivery_evidence(source)?;
    if packet.operation.goal_id != id.goal_id
        || packet.operation.vacancy_id != id.vacancy_id
        || packet.operation.operation_id != id.operation_id
        || source.goal_id != id.goal_id
        || source.vacancy_id != id.vacancy_id
        || selection.goal_id != id.goal_id
        || selection.vacancy_id != id.vacancy_id
        || selection.posting_index != source.posting_index
        || packet.reviewed.draft.base_version.checked_add(1) != Some(packet.version)
        || selection.revision != assessment_store::evidence_revision(source)?
        || packet.operation.digest != evidence_digest(&packet.reviewed)?
    {
        return Err(error("stale_evidence"));
    }
    Ok(())
}

// Recovery can validate the original stored packet even after the underlying source changes.
pub(crate) fn delivery_packet_record(
    dir: &Path,
    id: &VersionId,
) -> Result<Option<PacketVersion>, VacancyError> {
    require_delivery_vacancy(&id.vacancy_id)?;
    validate_id(&id.operation_id).map_err(|_| error("invalid_packet"))?;
    let packet = PacketStore::new(dir).get(id)?;
    if let Some(packet) = &packet {
        validate_delivery_packet_identity(id, packet)?;
    }
    Ok(packet)
}

pub(crate) fn require_delivery_packet(
    dir: &Path,
    id: &VersionId,
) -> Result<PacketVersion, VacancyError> {
    delivery_packet_record(dir, id)?.ok_or(error("packet_not_found"))
}

pub(crate) fn validate_delivery_source(
    dir: &Path,
    packet: &PacketVersion,
) -> Result<(), VacancyError> {
    let id = VersionId {
        goal_id: packet.operation.goal_id.clone(),
        vacancy_id: packet.operation.vacancy_id.clone(),
        operation_id: packet.operation.operation_id.clone(),
    };
    validate_delivery_packet_identity(&id, packet)?;
    if current_source(dir, &packet.reviewed.draft.selection)? != packet.reviewed.source {
        return Err(error("stale_evidence"));
    }
    Ok(())
}

pub fn get(dir: &Path, id: &VersionId) -> Result<Option<PacketVersion>, VacancyError> {
    validate_id(&id.operation_id).map_err(|_| error("invalid_packet"))?;
    assessment_store::choices(dir, scope(&id.goal_id, &id.vacancy_id))?;
    PacketStore::new(dir).get(id)
}
pub fn check(dir: &Path, op: &PacketOperation) -> Result<Option<PacketVersion>, VacancyError> {
    same_operation(get(dir, &version_of(op))?, op)
}

fn version_of(op: &PacketOperation) -> VersionId {
    VersionId {
        goal_id: op.goal_id.clone(),
        vacancy_id: op.vacancy_id.clone(),
        operation_id: op.operation_id.clone(),
    }
}

fn same_operation(
    prior: Option<PacketVersion>,
    op: &PacketOperation,
) -> Result<Option<PacketVersion>, VacancyError> {
    if prior.as_ref().is_some_and(|p| p.operation != *op) {
        return Err(error("packet_conflict"));
    }
    Ok(prior)
}

pub(crate) fn validate_closure_identity(op: &PacketOperation) -> Result<(), VacancyError> {
    let listing = op
        .vacancy_id
        .strip_prefix("manual:")
        .ok_or(error("invalid_packet"))?;
    for id in [op.goal_id.as_str(), listing, op.operation_id.as_str()] {
        validate_id(id).map_err(|_| error("invalid_packet"))?;
    }
    if op.digest.len() != 64
        || !op
            .digest
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(error("invalid_packet"));
    }
    Ok(())
}

pub(crate) fn validate_closure_scope(dir: &Path, op: &PacketOperation) -> Result<(), VacancyError> {
    validate_closure_identity(op)?;
    let choices = assessment_store::choices(dir, scope(&op.goal_id, &op.vacancy_id))?;
    let [choice] = choices.as_slice() else {
        return Err(error("invalid_packet"));
    };
    crate::vacancy_assessment::validate_manual_source(&choice.source)?;
    if choice.source.manual_observation.is_none()
        || choice.source.goal_id != op.goal_id
        || choice.source.vacancy_id != op.vacancy_id
    {
        return Err(error("invalid_packet"));
    }
    Ok(())
}

/// Stop only this scoped save, or recover its original committed version.
pub fn close_unfinished_save(
    dir: &Path,
    op: PacketOperation,
) -> Result<ClosePacketSave, VacancyError> {
    // Refuse malformed and unlinked scopes before opening either writable database.
    validate_closure_scope(dir, &op)?;
    PacketStore::new(dir).close_unfinished(op)
}

#[cfg(test)]
mod entered_history;
