use super::*;
use crate::vacancy_assessment::{
    matching::{Citation, Eligibility, evaluate},
    official_observation::OfficialObservation,
};

const APPLICATION_HEADING: &str = "How to apply";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Class {
    pub goal_id: Uuid,
    pub campaign_id: Uuid,
    pub revision: i64,
    pub query: String,
    pub expires_at: i64,
    pub matching: MatchingPlan,
}

pub(crate) fn class(root: &Path, goal: Uuid, campaign: Uuid, revision: i64) -> Result<Class> {
    let db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let row: Option<(i64, String)> = db
        .query_row(
            "SELECT revision,plan FROM campaigns WHERE id=?1",
            [campaign.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    let (active, plan) = row.ok_or(Error::ReviewUnavailable)?;
    let plan: Plan = stored(&plan)?;
    if active != revision || plan.goal_id != goal {
        return Err(Error::ReviewUnavailable);
    }
    if worker::settings(&db, &campaign.to_string(), revision)?.revoked {
        return Err(Error::ReviewUnavailable);
    }
    GoalStore::new(root)
        .get_existing_goal(&goal.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let matching = plan
        .matching
        .filter(MatchingPlan::validate)
        .ok_or(Error::ReviewUnavailable)?;
    if matching.coverage.headings.is_empty()
        || matching
            .coverage
            .headings
            .iter()
            .any(|name| name == APPLICATION_HEADING)
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(Class {
        goal_id: goal,
        campaign_id: campaign,
        revision,
        query: plan.query,
        expires_at: plan.expires_at,
        matching,
    })
}

pub(crate) fn options(root: &Path, goal: Uuid) -> Result<Vec<Class>> {
    let Some(db) = open(root, false)? else {
        return Ok(Vec::new());
    };
    let mut statement = db
        .prepare(
            "SELECT id,revision FROM campaigns WHERE json_extract(plan,'$.goalId')=?1
         AND json_type(plan,'$.matching')='object' AND json_extract(plan,'$.expiresAt')>?2
         ORDER BY rowid DESC LIMIT 20",
        )
        .map_err(database_error)?;
    let rows = statement
        .query_map(params![goal.to_string(), now()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })
        .map_err(database_error)?;
    let mut out = Vec::new();
    for row in rows {
        let (id, revision) = row.map_err(database_error)?;
        let campaign = Uuid::parse_str(&id).map_err(|_| Error::StoreUnavailable)?;
        match class(root, goal, campaign, revision) {
            Ok(value) => out.push(value),
            Err(Error::ReviewUnavailable) => (),
            Err(error) => return Err(error),
        }
    }
    Ok(out)
}

pub(crate) fn next(root: &Path, approved: &Class, after: i64) -> Result<Option<(i64, Uuid)>> {
    let db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let row: Option<(i64, String)> = db
        .query_row(
            "SELECT cursor,assessment FROM (
                SELECT rowid AS cursor,id AS assessment FROM requests WHERE rowid>?1
                  AND json_extract(receipt,'$.kind')='vacancy_assessment'
                  AND json_extract(receipt,'$.assessment.binding.goalId')=?2
                  AND json_extract(receipt,'$.assessment.binding.campaignId')=?3
                  AND json_extract(receipt,'$.assessment.binding.revision')=?4
                  AND json_extract(receipt,'$.assessmentOnlyReviewId') IS NULL
                  AND COALESCE(json_extract(receipt,'$.semanticState'),'')!='uncertain'
                UNION ALL
                SELECT rowid AS cursor,json_extract(receipt,'$.adoptAssessmentOnly.assessmentId')
                  FROM requests WHERE rowid>?1
                  AND json_extract(receipt,'$.kind')='retained_vacancy_adoption'
                  AND json_extract(receipt,'$.adoptAssessmentOnly.goalId')=?2
                  AND json_extract(receipt,'$.adoptAssessmentOnly.campaignId')=?3
            ) ORDER BY cursor LIMIT 1",
            params![
                after,
                approved.goal_id.to_string(),
                approved.campaign_id.to_string(),
                approved.revision
            ],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    row.map(|(cursor, id)| {
        Ok((
            cursor,
            Uuid::parse_str(&id).map_err(|_| Error::StoreUnavailable)?,
        ))
    })
    .transpose()
}

pub(crate) fn current(root: &Path, approved: &Class, at: i64) -> Result<()> {
    let db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let control = worker::settings(&db, &approved.campaign_id.to_string(), approved.revision)?;
    if control.paused
        || control.revoked
        || !control.background_enabled
        || approved.expires_at <= at
        || &class(
            root,
            approved.goal_id,
            approved.campaign_id,
            approved.revision,
        )? != approved
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(())
}

/// Check the retained class and all visible application text before adopting.
pub(crate) fn check(
    root: &Path,
    approved: &Class,
    assessment_id: Uuid,
    tenant: &str,
    mailbox: &str,
    authorized_at: i64,
    at: i64,
) -> Result<(Eligibility, OfficialObservation)> {
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let (eligible, source) =
        matching::eligible_source(root, &tx, approved.campaign_id, assessment_id, at)?;
    if eligible.goal_id != approved.goal_id
        || eligible.interpretation_id.is_some()
        || eligible.selected_facts != approved.matching.selected_facts
        || source.identity.authority != "greenhouse"
        || source.identity.tenant != tenant
        || !source.text_complete
        || source.observed_at < authorized_at
        || source.observed_at > at
    {
        return Err(Error::ReviewUnavailable);
    }
    let proof = source
        .application_email
        .as_ref()
        .filter(|proof| proof.mailbox == mailbox)
        .ok_or(Error::ReviewUnavailable)?;
    let expected = format!("To apply, email your CV to {mailbox}");
    if proof.excerpt.strip_suffix('.').unwrap_or(&proof.excerpt) != expected
        || source.application_email_digest().is_none()
    {
        return Err(Error::ReviewUnavailable);
    }
    let recorded = matching::read_receipt(&tx, approved.campaign_id, assessment_id)?.assessment;
    if recorded.binding.revision != approved.revision || recorded.plan != approved.matching {
        return Err(Error::ReviewUnavailable);
    }
    let evaluated = evaluate(
        assessment_id,
        recorded.binding,
        &approved.matching,
        Some(&source),
        &matching::selected_snapshot(root)?,
        &[],
    )
    .map_err(|_| Error::ReviewUnavailable)?;
    if evaluated.status != crate::vacancy_assessment::matching::Status::Eligible {
        return Err(Error::ReviewUnavailable);
    }
    let cites = evaluated
        .findings
        .iter()
        .flat_map(|finding| &finding.citations)
        .filter_map(|cite| {
            if let Citation::SourceText { span, .. } = cite {
                Some(*span)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    if !covered_text(&source, &approved.matching, &cites) {
        return Err(Error::ReviewUnavailable);
    }
    Ok((eligible, source))
}

fn covered_text(
    source: &OfficialObservation,
    matching: &MatchingPlan,
    cites: &[crate::vacancy_assessment::official_observation::TextSpan],
) -> bool {
    let mut offset = 0;
    let mut in_application = false;
    let mut saw_heading = false;
    let mut saw_instruction = false;
    for full in source.text.split_inclusive('\n') {
        let line = full.trim_end_matches('\n');
        let start = offset;
        offset += full.len();
        if source.heading_spans.iter().any(|span| span.start == start) {
            if line == APPLICATION_HEADING && !saw_heading {
                saw_heading = true;
                in_application = true;
            } else if matching
                .coverage
                .headings
                .iter()
                .any(|heading| heading == line)
            {
                in_application = false;
            } else {
                return false;
            }
        } else if in_application {
            if saw_instruction || line != "To apply, email your CV to [contact omitted]" {
                return false;
            }
            saw_instruction = true;
        } else if !matching
            .coverage
            .context_sentences
            .iter()
            .chain(&matching.coverage.no_requirements_sentences)
            .any(|text| text == line)
            && !cites
                .iter()
                .any(|span| span.start == start && span.end == start + line.len())
        {
            return false;
        }
    }
    saw_heading && saw_instruction
}
