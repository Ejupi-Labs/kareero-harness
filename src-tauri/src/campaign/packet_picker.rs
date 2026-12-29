use super::*;
use crate::{
    campaign_document_packet::Scope,
    vacancy_assessment::{Selection, matching::ObservationVersion},
};

const PAGE: usize = 20;

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Input {
    List {
        version: u8,
        goal_id: Uuid,
        before: Option<Uuid>,
    },
    Get {
        version: u8,
        goal_id: Uuid,
        campaign_id: Uuid,
        assessment_id: Uuid,
        #[serde(default)]
        draft_source: Option<DraftSourceInput>,
    },
    GetPanta {
        version: u8,
        goal_id: Uuid,
        context_id: Uuid,
        assessment_id: Uuid,
        #[serde(default)]
        draft_source: Option<DraftSourceInput>,
    },
    AdoptPanta {
        version: u8,
        goal_id: Uuid,
        context_id: Uuid,
        assessment_id: Uuid,
        candidate_digest: String,
    },
    ReviewAssessmentAdoption {
        request: matching::retained::adoption::ReviewInput,
    },
    AuthorizeAssessmentAdoption {
        request: matching::retained::adoption::AuthorizeInput,
    },
    Adopt {
        version: u8,
        goal_id: Uuid,
        campaign_id: Uuid,
        assessment_id: Uuid,
        candidate_digest: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DraftSourceInput {
    selection: Selection,
    publication: ObservationVersion,
}

/// The History entry already has an adopted draft. Verify that exact existing
/// selection and full publication under the ordinary guarded draft source.
/// There is deliberately no fallback to adoption or vacancy creation here.
fn current_draft_candidate(
    root: &Path,
    goal: Uuid,
    scope: Scope,
    assessment: Uuid,
    source: DraftSourceInput,
) -> Result<Value> {
    if source.selection.goal_id != goal.to_string() {
        return Err(Error::ReviewUnavailable);
    }
    crate::campaign_document_packet::with_draft_source(
        root,
        scope,
        assessment,
        &source.selection,
        &source.publication,
        |eligibility, _, _, expires_at| {
            if eligibility.goal_id != goal
                || eligibility.assessment_id != assessment
                || eligibility.observation_revision != source.publication
                || expires_at <= now()
            {
                return Err(Error::ReviewUnavailable);
            }
            let publication = &eligibility.observation_revision;
            match scope {
                Scope::Campaign(campaign) => {
                    Ok(json!({"version":1,"status":"candidate","goalId":goal,
                    "campaignId":campaign,"assessmentId":assessment,"title":publication.title,
                    "organization":publication.organization,"officialIdentity":publication.identity,
                    "candidateDigest":matching::candidate_digest(campaign, eligibility)?}))
                }
                Scope::Panta { context, .. } => Ok(
                    json!({"version":1,"status":"candidate","sourceKind":"panta_local",
                    "goalId":goal,"contextId":context,"assessmentId":assessment,"title":publication.title,
                    "organization":publication.organization,"officialIdentity":publication.identity,
                    "candidateDigest":digest(&("panta-packet-candidate-v1", context, eligibility))?,
                    "vacancyId":source.selection.vacancy_id,"selection":source.selection,"eligibility":eligibility}),
                ),
            }
        },
    )
}

fn list(root: &Path, goal: Uuid, before: Option<Uuid>, at: i64) -> Result<Value> {
    GoalStore::new(root)
        .get_existing_goal(&goal.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let rows = |items: Vec<Value>, next: Option<&str>| {
        json!({"version":1,"status":"candidates","goalId":goal,
            "candidates":items,"nextBefore":next})
    };
    let Some(mut db) = open(root, false)? else {
        return if before.is_none() {
            Ok(rows(Vec::new(), None))
        } else {
            Err(Error::InvalidRequest)
        };
    };
    let tx = db.transaction().map_err(database_error)?;
    let goal_text = goal.to_string();
    let before_text = before.map(|id| id.to_string());
    if let Some(cursor) = &before_text {
        let owned: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM requests WHERE id=?1
               AND json_extract(receipt,'$.kind') IN ('vacancy_assessment','panta_local_assessment')
               AND json_extract(receipt,'$.assessment.binding.goalId')=?2)",
                params![cursor, goal_text],
                |row| row.get(0),
            )
            .map_err(database_error)?;
        if !owned {
            return Err(Error::InvalidRequest);
        }
    }
    // Bound the number of receipts revalidated even on a page of stale candidates.
    let refs = tx
        .prepare(
            "SELECT id,json_extract(receipt,'$.kind'),COALESCE(json_extract(receipt,'$.assessment.binding.campaignId'),json_extract(receipt,'$.assessment.binding.contextId'))
         FROM requests WHERE json_extract(receipt,'$.kind') IN ('vacancy_assessment','panta_local_assessment')
           AND json_extract(receipt,'$.assessment.binding.goalId')=?1
           AND (?2 IS NULL OR id<?2) ORDER BY id DESC LIMIT ?3",
        )
        .and_then(|mut query| {
            query
                .query_map(params![goal_text, before_text, (PAGE + 1) as i64], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(database_error)?;
    let mut items = Vec::new();
    for (assessment, kind, campaign) in refs.iter().take(PAGE) {
        let assessment_id = Uuid::parse_str(assessment).map_err(|_| Error::StoreUnavailable)?;
        let campaign_id = Uuid::parse_str(campaign).map_err(|_| Error::StoreUnavailable)?;
        if kind == "panta_local_assessment" {
            let (eligibility, observation, _) = match panta_assessment::eligible_source(
                root,
                &tx,
                goal,
                campaign_id,
                assessment_id,
                at,
            ) {
                Ok(candidate) => candidate,
                Err(
                    Error::StaleRevision | Error::ReviewUnavailable | Error::ConnectionUnavailable,
                ) => continue,
                Err(error) => return Err(error),
            };
            items.push(json!({"sourceKind":"panta_local","contextId":campaign_id,"assessmentId":assessment_id,
                "title":observation.title,"organization":observation.organization,"officialIdentity":observation.identity,
                "candidateDigest":digest(&("panta-packet-candidate-v1",campaign_id,&eligibility))?}));
            continue;
        }
        let (eligibility, observation) =
            match matching::eligible_source(root, &tx, campaign_id, assessment_id, at) {
                Ok(candidate) => candidate,
                Err(
                    Error::StaleRevision | Error::ReviewUnavailable | Error::ConnectionUnavailable,
                ) => continue,
                Err(error) => return Err(error),
            };
        if eligibility.goal_id != goal {
            return Err(Error::StoreUnavailable);
        }
        items.push(
            json!({"campaignId":campaign_id,"assessmentId":assessment_id,
            "title":observation.title,"organization":observation.organization,
            "officialIdentity":observation.identity,
            "candidateDigest":matching::candidate_digest(campaign_id,&eligibility)?}),
        );
    }
    let next = refs.get(PAGE).map(|_| refs[PAGE - 1].0.as_str());
    Ok(rows(items, next))
}

fn panta_candidate(
    root: &Path,
    version: u8,
    goal: Uuid,
    context: Uuid,
    assessment: Uuid,
    expected: Option<&str>,
    at: i64,
) -> Result<Value> {
    ids(version, &[goal, context, assessment])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let (eligibility, source, selection) =
        panta_assessment::current_packet_source(root, &tx, goal, context, assessment, at)?;
    let candidate = digest(&("panta-packet-candidate-v1", context, &eligibility))?;
    if expected.is_some_and(|value| value != candidate) {
        return Err(Error::ReviewUnavailable);
    }
    Ok(
        json!({"version":1,"status":if expected.is_some(){"adopted"}else{"candidate"},
        "sourceKind":"panta_local","goalId":goal,"contextId":context,"assessmentId":assessment,
        "title":source.title,"organization":source.organization,"officialIdentity":source.identity,
        "candidateDigest":candidate,"vacancyId":selection.vacancy_id,"selection":selection,"eligibility":eligibility}),
    )
}

fn get(root: &Path, goal: Uuid, campaign: Uuid, assessment: Uuid, at: i64) -> Result<Value> {
    GoalStore::new(root)
        .get_existing_goal(&goal.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let (status, candidate_digest, source) =
        match matching::eligible_source(root, &tx, campaign, assessment, at) {
            Ok((eligibility, source)) if eligibility.goal_id == goal => (
                "candidate",
                Some(matching::candidate_digest(campaign, &eligibility)?),
                source,
            ),
            Ok(_) => return Err(Error::ReviewUnavailable),
            Err(Error::ReviewUnavailable | Error::StaleRevision | Error::ConnectionUnavailable) => {
                (
                    "adoption_required",
                    None,
                    matching::retained::adoption::reviewable(
                        root, &tx, goal, campaign, assessment, at,
                    )?,
                )
            }
            Err(error) => return Err(error),
        };
    Ok(
        json!({"version":1,"status":status,"goalId":goal,"campaignId":campaign,"assessmentId":assessment,
        "title":source.title,"organization":source.organization,"officialIdentity":source.identity,"candidateDigest":candidate_digest}),
    )
}

pub(super) fn execute(root: &Path, input: Input, at: i64) -> Result<Value> {
    match input {
        Input::GetPanta {
            version,
            goal_id,
            context_id,
            assessment_id,
            draft_source,
        } => {
            if let Some(source) = draft_source {
                ids(version, &[goal_id, context_id, assessment_id])?;
                current_draft_candidate(
                    root,
                    goal_id,
                    Scope::Panta {
                        goal: goal_id,
                        context: context_id,
                    },
                    assessment_id,
                    source,
                )
            } else {
                panta_candidate(root, version, goal_id, context_id, assessment_id, None, at)
            }
        }
        Input::AdoptPanta {
            version,
            goal_id,
            context_id,
            assessment_id,
            candidate_digest,
        } => panta_candidate(
            root,
            version,
            goal_id,
            context_id,
            assessment_id,
            Some(&candidate_digest),
            at,
        ),
        Input::Get {
            version,
            goal_id,
            campaign_id,
            assessment_id,
            draft_source,
        } => {
            ids(version, &[goal_id, campaign_id, assessment_id])?;
            if let Some(source) = draft_source {
                current_draft_candidate(
                    root,
                    goal_id,
                    Scope::Campaign(campaign_id),
                    assessment_id,
                    source,
                )
            } else {
                get(root, goal_id, campaign_id, assessment_id, at)
            }
        }
        Input::ReviewAssessmentAdoption { request } => {
            matching::retained::adoption::review(root, request, at)
        }
        Input::AuthorizeAssessmentAdoption { request } => {
            matching::retained::adoption::authorize(root, request, at)
        }
        Input::List {
            version,
            goal_id,
            before,
        } => {
            ids(version, &[goal_id])?;
            ids(version, before.as_slice())?;
            list(root, goal_id, before, at)
        }
        Input::Adopt {
            version,
            goal_id,
            campaign_id,
            assessment_id,
            candidate_digest,
        } => {
            ids(version, &[goal_id, campaign_id, assessment_id])?;
            if candidate_digest.len() != 64
                || !candidate_digest
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                return Err(Error::InvalidRequest);
            }
            let adopted = matching::adopt_candidate(
                root,
                goal_id,
                campaign_id,
                assessment_id,
                &candidate_digest,
            )?;
            Ok(json!({"version":1,"status":"adopted","goalId":goal_id,
                "campaignId":campaign_id,"assessmentId":assessment_id,"candidateDigest":candidate_digest,
                "vacancyId":adopted.vacancy_id,"eligibility":adopted.eligibility,"selection":adopted.selection}))
        }
    }
}

#[tauri::command]
pub(crate) async fn manage_goal_packet_candidate(
    app: tauri::AppHandle,
    input: Input,
) -> Result<Value> {
    use tauri::Manager;

    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| Error::StoreUnavailable)?;
    tauri::async_runtime::spawn_blocking(move || execute(&root, input, now()))
        .await
        .map_err(|_| Error::StoreUnavailable)?
}
