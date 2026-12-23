use super::types::*;
use crate::{
    application_packet::{self, FactWording, PacketDraft, PacketVersion, VersionId},
    assessment_store,
    goal_store::GoalStore,
    manual_listings::{ImportError, ListingStore},
    packet_export::{self, VersionDocuments},
    packet_store::PacketStore,
    profile_fact_store::ProfileFactStore,
    profile_facts::ProfileFact,
    vacancies::GetInput,
    vacancy_assessment::{self, Criteria, EvidenceSource},
    vacancy_store::VacancyStore,
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub(super) const MODEL_SEARCH_MATCH_LIMIT: usize = 8;
pub(super) const SAVED_SEARCH_LIMIT: usize = 20;
const MANUAL_VACANCY_PREFIX: &str = "manual:";

pub(super) fn is_manual_vacancy(id: &str) -> bool {
    id.starts_with(MANUAL_VACANCY_PREFIX)
}

pub(super) fn goal(root: &Path, id: &str) -> Result<crate::goals::Goal> {
    uuid(id)?;
    GoalStore::new(root)
        .get_existing_goal(id)
        .map_err(|error| match error.code {
            crate::goals::ErrorCode::GoalNotFound => AgentError::new("goal_not_found"),
            _ => unavailable(),
        })
}

fn scope(goal: &str, vacancy: &str) -> Result<GetInput> {
    if vacancy.is_empty()
        || vacancy.len() > 200
        || !vacancy
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':'))
    {
        return Err(AgentError::new("validation"));
    }
    Ok(GetInput {
        goal_id: goal.into(),
        vacancy_id: vacancy.into(),
    })
}

pub(super) fn vacancy_error(error: crate::vacancies::VacancyError) -> AgentError {
    AgentError::new(match error.code {
        "vacancy_not_found"
        | "packet_not_found"
        | "stale_evidence"
        | "stale_fact"
        | "invalid_selection"
        | "invalid_criteria"
        | "manual_listing_read_only" => error.code,
        _ => "store_unavailable",
    })
}

fn actionable_scope(root: &Path, goal: &str, vacancy: &str) -> Result<GetInput> {
    let input = scope(goal, vacancy)?;
    if let Some(listing_id) = vacancy.strip_prefix(MANUAL_VACANCY_PREFIX) {
        return Err(AgentError::new(
            match ListingStore::new(root).get_for_goal(goal, listing_id) {
                Ok(Some(_)) => "manual_listing_read_only",
                Ok(None) | Err(ImportError::NotFound) => "vacancy_not_found",
                Err(ImportError::InvalidInput) => "validation",
                Err(_) => "store_unavailable",
            },
        ));
    }
    Ok(input)
}

fn facts(root: &Path) -> Result<Vec<ProfileFact>> {
    ProfileFactStore::new(root)
        .list()
        .map_err(|_| unavailable())
}

fn fact_reference(fact: &ProfileFact) -> FactReference {
    FactReference {
        id: fact.id.clone(),
        revision: fact.revision.clone(),
    }
}

pub(super) fn search(root: &Path, goal: &str, terms: &str) -> Result<Vec<Vacancy>> {
    let query = text(terms, 150, true, false)?.to_lowercase();
    let mut retained: Vec<(i128, Vacancy)> = Vec::with_capacity(SAVED_SEARCH_LIMIT);
    let mut consider = |vacancy: Vacancy| -> std::result::Result<(), ImportError> {
        let title = vacancy.title.to_lowercase();
        let employer = vacancy.employer.as_deref().map(str::to_lowercase);
        if !query.split_whitespace().all(|term| {
            title.contains(term) || employer.as_deref().is_some_and(|name| name.contains(term))
        }) {
            return Ok(());
        }
        let instant = OffsetDateTime::parse(&vacancy.observed_at, &Rfc3339)
            .map_err(|_| ImportError::Unavailable)?
            .unix_timestamp_nanos();
        let position = retained.partition_point(|(time, saved)| {
            *time > instant || (*time == instant && saved.id < vacancy.id)
        });
        if position < SAVED_SEARCH_LIMIT {
            if retained.len() == SAVED_SEARCH_LIMIT {
                retained.pop();
            }
            retained.insert(position, (instant, vacancy));
        }
        Ok(())
    };

    for saved in VacancyStore::new(root).list(goal).map_err(vacancy_error)? {
        consider(Vacancy {
            id: saved.vacancy_id,
            title: saved.lead.title,
            employer: saved.lead.employer,
            provider: saved.provider,
            observed_at: saved.observed_at,
        })
        .map_err(|_| unavailable())?;
    }
    for saved in listing_inbox::Inbox::new(root)
        .for_goal(goal)
        .map_err(|_| unavailable())?
    {
        consider(Vacancy {
            id: format!(
                "browser:{}:{}:{}",
                saved.commit_receipt_id, saved.operation_id, saved.payload_sha256
            ),
            title: saved.payload.title,
            employer: saved.payload.employer,
            provider: "Browser".into(),
            observed_at: saved.payload.observed_at,
        })
        .map_err(|_| unavailable())?;
    }
    ListingStore::new(root)
        .visit_goal_listings(goal, |saved| {
            consider(Vacancy {
                id: format!("{MANUAL_VACANCY_PREFIX}{}", saved.listing_id),
                title: saved.title,
                employer: saved.employer,
                provider: "Manual".into(),
                observed_at: saved.entered_at,
            })
        })
        .map_err(|_| unavailable())?;
    Ok(retained.into_iter().map(|(_, vacancy)| vacancy).collect())
}

pub(super) fn record(root: &Path, session: &mut Session, vacancy: &str) -> Result<()> {
    let input = actionable_scope(root, &session.goal_id, vacancy)?;
    let choices = assessment_store::choices(root, input).map_err(vacancy_error)?;
    let source = &choices
        .first()
        .ok_or(AgentError::new("vacancy_not_found"))?
        .source;
    select(root, session, source)
}

fn select(root: &Path, session: &mut Session, source: &EvidenceSource) -> Result<()> {
    application_packet::require_delivery_evidence(source).map_err(vacancy_error)?;
    let vacancy = source.vacancy_id.as_str();
    let employer = if let Some(item) = &source.browser_observation {
        item.payload.employer.clone()
    } else {
        VacancyStore::new(root)
            .get(&session.goal_id, vacancy)
            .map_err(vacancy_error)?
            .and_then(|v| v.lead.employer)
    };
    let evidence = Vacancy {
        id: vacancy.into(),
        title: source.listing_title.clone(),
        employer,
        provider: source.provider.clone(),
        observed_at: source.observed_at.clone(),
    };
    if session.context.selected_vacancy_id.as_deref() != Some(vacancy) {
        session.context.selected_vacancy_id = Some(vacancy.into());
        session.assessment = None;
        session.packet = None;
    }
    session.context.selected_vacancy = Some(evidence);
    Ok(())
}

pub(super) fn assess(
    root: &Path,
    session: &mut Session,
    vacancy: &str,
    criteria: Option<&Criteria>,
) -> Result<()> {
    let choices =
        assessment_store::choices(root, actionable_scope(root, &session.goal_id, vacancy)?)
            .map_err(vacancy_error)?;
    for choice in &choices {
        application_packet::require_delivery_evidence(&choice.source).map_err(vacancy_error)?;
    }
    let history = assessment_store::history(root, scope(&session.goal_id, vacancy)?)
        .map_err(vacancy_error)?;
    let previous = history.into_iter().find(|saved| {
        choices
            .iter()
            .any(|choice| choice.selection == saved.request.draft.selection)
    });
    let source = match choices.as_slice() {
        [choice] => Some(choice),
        _ => previous.as_ref().and_then(|saved| {
            choices
                .iter()
                .find(|choice| choice.selection == saved.request.draft.selection)
        }),
    };
    let mut assessment = Assessment {
        vacancy_id: vacancy.into(),
        source_revision: source.map(|choice| choice.selection.revision.clone()),
        needs_review: true,
        findings: Vec::new(),
    };
    if let (Some(criteria), Some(choice)) = (criteria, source) {
        assessment.findings =
            vacancy_assessment::compare(&choice.source, criteria).map_err(vacancy_error)?;
    } else if let Some(previous) = previous {
        assessment.needs_review = false;
        assessment.findings = previous.preview.findings;
    }
    select(
        root,
        session,
        &choices
            .first()
            .ok_or(AgentError::new("vacancy_not_found"))?
            .source,
    )?;
    session.assessment = Some(assessment);
    Ok(())
}

pub(super) fn prepare(root: &Path, session: &mut Session, vacancy: &str) -> Result<()> {
    let choices =
        assessment_store::choices(root, actionable_scope(root, &session.goal_id, vacancy)?)
            .map_err(vacancy_error)?;
    for choice in &choices {
        application_packet::require_delivery_evidence(&choice.source).map_err(vacancy_error)?;
    }
    let source = &choices
        .first()
        .ok_or(AgentError::new("vacancy_not_found"))?
        .source;
    if source.official_source.is_some() {
        return Err(AgentError::new("campaign_packet_required"));
    }
    select(root, session, source)?;
    if session
        .packet
        .as_ref()
        .is_some_and(|packet| packet.vacancy_id == vacancy && packet.operation_id.is_some())
    {
        return Ok(());
    }
    let facts = facts(root)?;
    let available: Vec<_> = facts.iter().take(32).collect();
    let selected = match choices.as_slice() {
        [choice] => Some(choice),
        _ => session
            .assessment
            .as_ref()
            .filter(|a| a.vacancy_id == vacancy)
            .and_then(|a| {
                choices.iter().find(|choice| {
                    Some(choice.selection.revision.as_str()) == a.source_revision.as_deref()
                })
            }),
    };
    let history = PacketStore::new(root)
        .history(&session.goal_id, vacancy)
        .map_err(vacancy_error)?;
    let draft = selected.map(|choice| PacketDraft {
        selection: choice.selection.clone(),
        base_version: history.first().map_or(0, |item| item.version),
        name: String::new(),
        contact: String::new(),
        narrative: String::new(),
        narrative_approved: false,
        facts: available
            .iter()
            .map(|fact| FactWording {
                id: fact.id.clone(),
                revision: fact.revision.clone(),
                cv: fact.contribution.clone(),
                letter: fact.contribution.clone(),
                wording_approved: false,
            })
            .collect(),
    });
    session.packet = Some(Packet {
        vacancy_id: vacancy.into(),
        operation_id: None,
        version: None,
        facts: available.into_iter().map(fact_reference).collect(),
        draft,
    });
    Ok(())
}

pub(super) fn documents(
    root: &Path,
    goal: &str,
    vacancy: &str,
    operation: &str,
) -> Result<VersionDocuments> {
    let input = actionable_scope(root, goal, vacancy)?;
    uuid(operation)?;
    let id = VersionId {
        goal_id: goal.into(),
        vacancy_id: vacancy.into(),
        operation_id: operation.into(),
    };
    latest_packet(root, &id)?;
    let packet = application_packet::require_delivery_packet(root, &id).map_err(vacancy_error)?;
    let docs = packet_export::version_documents(root, &id).map_err(vacancy_error)?;
    application_packet::validate_delivery_packet_identity(&id, &docs.version)
        .map_err(vacancy_error)?;
    if docs.version != packet {
        return Err(AgentError::new("stale_packet"));
    }
    check_current_source(root, input, &docs.version)?;
    check_confirmed_facts(&facts(root)?, &docs.version)?;
    Ok(docs)
}

fn latest_packet(root: &Path, id: &VersionId) -> Result<()> {
    let latest = PacketStore::new(root)
        .history(&id.goal_id, &id.vacancy_id)
        .map_err(vacancy_error)?;
    if latest
        .first()
        .is_none_or(|version| version.operation_id != id.operation_id)
    {
        return Err(AgentError::new("stale_packet"));
    }
    Ok(())
}

fn check_current_source(root: &Path, input: GetInput, packet: &PacketVersion) -> Result<()> {
    let reviewed = &packet.reviewed;
    if reviewed.source.official_source.is_some() {
        return Err(AgentError::new("campaign_packet_required"));
    }
    if !assessment_store::choices(root, input)
        .map_err(vacancy_error)?
        .into_iter()
        .any(|choice| {
            choice.source == reviewed.source && choice.selection == reviewed.draft.selection
        })
    {
        return Err(AgentError::new("stale_evidence"));
    }
    Ok(())
}

fn check_confirmed_facts(confirmed: &[ProfileFact], packet: &PacketVersion) -> Result<()> {
    let reviewed = &packet.reviewed;
    if reviewed.facts.is_empty() || reviewed.facts.iter().any(|fact| !confirmed.contains(fact)) {
        return Err(AgentError::new("stale_fact"));
    }
    Ok(())
}

pub(super) fn recheck_documents(root: &Path, packet: &PacketVersion) -> Result<()> {
    let id = VersionId {
        goal_id: packet.operation.goal_id.clone(),
        vacancy_id: packet.operation.vacancy_id.clone(),
        operation_id: packet.operation.operation_id.clone(),
    };
    application_packet::validate_delivery_packet_identity(&id, packet).map_err(vacancy_error)?;
    // Keep confirmed revisions stable through the final current-record and history checks.
    ProfileFactStore::new(root).with_stable_facts(
        |confirmed| {
            let input = actionable_scope(root, &id.goal_id, &id.vacancy_id)?;
            check_current_source(root, input, packet)?;
            check_confirmed_facts(confirmed, packet)?;
            if application_packet::delivery_packet_record(root, &id)
                .map_err(vacancy_error)?
                .as_ref()
                != Some(packet)
            {
                return Err(AgentError::new("stale_packet"));
            }
            latest_packet(root, &id)
        },
        |_| unavailable(),
    )
}

pub(super) fn use_packet(
    root: &Path,
    session: &mut Session,
    vacancy: &str,
    operation: &str,
) -> Result<()> {
    let docs = documents(root, &session.goal_id, vacancy, operation)?;
    select(root, session, &docs.version.reviewed.source)?;
    session.packet = Some(Packet {
        vacancy_id: vacancy.into(),
        operation_id: Some(operation.into()),
        version: Some(docs.version.version),
        facts: docs
            .version
            .reviewed
            .facts
            .iter()
            .map(fact_reference)
            .collect(),
        draft: None,
    });
    Ok(())
}

pub(super) fn posting_identity(source: &EvidenceSource) -> Result<String> {
    application_packet::require_delivery_evidence(source).map_err(vacancy_error)?;
    if let Some(official) = &source.official_source {
        let authority = format!("{}:{}", official.authority, official.tenant);
        return super::history::posting_key(&authority, &official.posting_id)
            .ok_or_else(|| AgentError::new("invalid_selection"));
    }
    let authority = source
        .browser_observation
        .as_ref()
        .map(|item| item.payload.source.origin.as_str())
        .unwrap_or(&source.provider);
    super::history::posting_key(authority, &source.listing_id)
        .ok_or_else(|| AgentError::new("invalid_selection"))
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Proposal {
    SearchSavedVacancies { terms: String },
    AssessVacancy { vacancy_id: String },
    PrepareMaterials { vacancy_id: String },
}

pub(super) fn run_proposal(
    root: &Path,
    session: &mut Session,
    proposal: Proposal,
) -> Result<serde_json::Value> {
    let result = match proposal {
        Proposal::SearchSavedVacancies { terms } => {
            let vacancies = search(root, &session.goal_id, &terms)?;
            session.vacancies = vacancies;
            serde_json::json!({"kind":"search_saved_vacancies","vacancies":session.vacancies.iter().take(MODEL_SEARCH_MATCH_LIMIT).collect::<Vec<_>>()})
        }
        Proposal::AssessVacancy { vacancy_id } => {
            assess(root, session, &vacancy_id, None)?;
            serde_json::json!({"kind":"assess_vacancy","assessment":session.assessment})
        }
        Proposal::PrepareMaterials { vacancy_id } => {
            prepare(root, session, &vacancy_id)?;
            let packet = session.packet.as_ref().ok_or_else(unavailable)?;
            serde_json::json!({"kind":"prepare_materials","vacancyId":packet.vacancy_id,"confirmedFactCount":packet.facts.len(),"reviewRequired":true})
        }
    };
    Ok(result)
}
