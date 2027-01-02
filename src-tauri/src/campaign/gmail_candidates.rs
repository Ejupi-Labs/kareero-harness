use super::*;
use crate::vacancy_assessment::{
    matching::{Citation, Eligibility, bounded_number, evaluate},
    official_observation::OfficialObservation,
};
use crate::vacancy_store::VacancyStore;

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
            "SELECT id,revision FROM (SELECT rowid AS position,id,revision,
           CASE WHEN json_valid(plan) THEN plan END AS plan FROM campaigns)
         WHERE json_extract(plan,'$.goalId')=?1
         AND json_type(plan,'$.matching')='object' AND json_extract(plan,'$.expiresAt')>?2
         ORDER BY position DESC LIMIT 20",
        )
        .map_err(database_error)?;
    let rows = statement
        .query_map(params![goal.to_string(), now()], |r| {
            Ok((saved_id(r, 0)?, r.get::<_, i64>(1)?))
        })
        .map_err(database_error)?;
    let mut out = Vec::new();
    for row in rows {
        let (id, revision) = row.map_err(database_error)?;
        let Some(campaign) = id else {
            continue;
        };
        match class(root, goal, campaign, revision) {
            Ok(value) => out.push(value),
            // A damaged plan is not offered and leaves the others.
            Err(Error::ReviewUnavailable | Error::StoreUnavailable) => (),
            Err(error) => return Err(error),
        }
    }
    Ok(out)
}

pub(crate) fn next(root: &Path, approved: &Class, after: i64) -> Result<Option<(i64, Uuid)>> {
    let db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let mut query = db
        .prepare(
            "WITH saved AS (SELECT rowid AS position,id,
                CASE WHEN json_valid(receipt) THEN receipt END AS receipt
                FROM requests WHERE rowid>?1)
            SELECT cursor,assessment FROM (
                SELECT position AS cursor,id AS assessment FROM saved WHERE 1
                  AND json_extract(receipt,'$.kind')='vacancy_assessment'
                  AND json_extract(receipt,'$.assessment.binding.goalId')=?2
                  AND json_extract(receipt,'$.assessment.binding.campaignId')=?3
                  AND json_extract(receipt,'$.assessment.binding.revision')=?4
                  AND json_extract(receipt,'$.assessmentOnlyReviewId') IS NULL
                  AND COALESCE(json_extract(receipt,'$.semanticState'),'')!='uncertain'
                UNION ALL
                SELECT position AS cursor,json_extract(receipt,'$.adoptAssessmentOnly.assessmentId')
                  FROM saved WHERE 1
                  AND json_extract(receipt,'$.kind')='retained_vacancy_adoption'
                  AND json_extract(receipt,'$.adoptAssessmentOnly.goalId')=?2
                  AND json_extract(receipt,'$.adoptAssessmentOnly.campaignId')=?3
            ) ORDER BY cursor",
        )
        .map_err(database_error)?;
    let mut rows = query
        .query(params![
            after,
            approved.goal_id.to_string(),
            approved.campaign_id.to_string(),
            approved.revision
        ])
        .map_err(database_error)?;
    while let Some(row) = rows.next().map_err(database_error)? {
        // A record which names no vacancy qualifies none and does not stand in
        // front of the ones after it.
        if let Some(id) = saved_id(row, 1).map_err(database_error)? {
            return Ok(Some((row.get(0).map_err(database_error)?, id)));
        }
    }
    Ok(None)
}

/// The posting of a vacancy which the saved assessment found eligible for this
/// approval's search, as it was first read. A later check which changed or closed
/// it takes away its eligibility and leaves this.
pub(crate) fn assessed_posting(
    root: &Path,
    approved: &Class,
    assessment_id: Uuid,
) -> Result<Option<OfficialObservation>> {
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let assessment = matching::read_receipt(&tx, approved.campaign_id, assessment_id)?.assessment;
    if assessment.binding.goal_id != approved.goal_id
        || assessment.status != crate::vacancy_assessment::matching::Status::Eligible
    {
        return Ok(None);
    }
    source_check::saved_posting(&tx, &assessment.binding)
}

/// The campaign whose newer search took the place of the saved result of a
/// vacancy of this approval.
pub(crate) fn replaced_by(
    root: &Path,
    approved: &Class,
    assessment_id: Uuid,
    at: i64,
) -> Option<Uuid> {
    let read = || -> Result<Option<Uuid>> {
        let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
        let tx = db.transaction().map_err(database_error)?;
        let receipt = matching::read_receipt(&tx, approved.campaign_id, assessment_id)?;
        if !source_check::status_in(&tx, approved.campaign_id, assessment_id, at)?.replaced {
            return Ok(None);
        }
        source_check::replaced_by(&tx, &receipt.assessment.binding)
    };
    read().ok().flatten()
}

/// Whether SQLite's own check finds the searches or the saved jobs damaged. A
/// file which is only busy, or cannot be opened for another reason, is not.
pub(crate) fn damaged(root: &Path) -> bool {
    [FILE, "goal-vacancies.sqlite3"].iter().any(|name| {
        let checked =
            Connection::open_with_flags(root.join(name), OpenFlags::SQLITE_OPEN_READ_ONLY)
                .and_then(|db| {
                    db.query_row("PRAGMA integrity_check(1)", [], |row| {
                        row.get::<_, String>(0)
                    })
                });
        match checked {
            Ok(result) => result != "ok",
            Err(error) => matches!(
                error.sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
            ),
        }
    })
}

/// The identifier which a saved value holds, if it holds one.
fn saved_id(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Option<Uuid>> {
    Ok(row
        .get_ref(column)?
        .as_str()
        .ok()
        .and_then(|id| Uuid::parse_str(id).ok()))
}

/// Whether one of a vacancy's own records cannot be read while the campaigns, goals
/// and profile facts all read: its saved assessment, the saved search result under
/// it or, after a store failed, its saved job or the records of its adoption. A
/// store which cannot be read is no fault of the vacancy and is an error, so that
/// `false` says that the vacancy may be passed by.
pub(crate) fn unreadable(
    root: &Path,
    approved: &Class,
    assessment_id: Uuid,
    store_failed: bool,
) -> Result<bool> {
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    GoalStore::new(root)
        .get_existing_goal(&approved.goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    matching::selected_snapshot(root)?;
    let receipt = match matching::read_receipt(&tx, approved.campaign_id, assessment_id) {
        Ok(receipt) => Some(receipt),
        Err(Error::ReviewUnavailable) => None,
        Err(error) => return Err(error),
    };
    let adopted = receipt.as_ref().is_some_and(|receipt| !receipt.is_direct());
    // The transaction already holds its reading, so what fails here is the record.
    let damaged = receipt.is_none_or(|receipt| {
        let binding = &receipt.assessment.binding;
        verify::historical_attempt(
            &tx,
            binding.campaign_id,
            binding.operation_id,
            binding.revision,
        )
        .is_err()
            || match verify::load_for_matching(&tx, binding) {
                // The posting no longer agrees with what was saved about it.
                Err(Error::StoreUnavailable) => true,
                Ok(Some(observation)) if store_failed => VacancyStore::new(root)
                    .official_record_unreadable(&approved.goal_id.to_string(), &observation),
                _ => false,
            }
            || store_failed && matching::retained::adoption::records_unreadable(&tx, &receipt)
    });
    if damaged {
        // Some of these readings go through every saved row. A damaged part which
        // belongs to another vacancy fails them too, and then this one is not at fault.
        read_every_record(&tx)?;
    }
    check_pages(&tx)?;
    // An adopted result, and any after a failed store, is answered from the file
    // of saved jobs too. A damaged index there makes a saved job look absent.
    if (adopted || store_failed)
        && let Some(db) = VacancyStore::new(root)
            .connection(false)
            .map_err(|_| Error::StoreUnavailable)?
    {
        check_pages(&db)?;
    }
    Ok(damaged)
}

/// Read every saved run and request, so that a damaged part of either is an error.
pub(super) fn read_every_record(db: &Connection) -> Result<()> {
    db.query_row(
        "SELECT (SELECT count(json_valid(evidence)) FROM attempts)
            + (SELECT count(json_valid(receipt)) FROM requests)",
        [],
        |row| row.get::<_, i64>(0),
    )
    .map(drop)
    .map_err(database_error)
}

/// The store's own check of its pages. A damaged index can make a saved record look
/// absent, without any error.
pub(super) fn check_pages(db: &Connection) -> Result<()> {
    let sound = db
        .query_row("PRAGMA integrity_check(1)", [], |row| {
            row.get::<_, String>(0)
        })
        .map_err(database_error)?;
    if sound == "ok" {
        Ok(())
    } else {
        Err(Error::StoreUnavailable)
    }
}

/// How many saved records of the searches are not JSON, or are assessments which
/// name no vacancy, so that no vacancy comes from them.
pub(crate) fn unreadable_records(root: &Path) -> Result<i64> {
    let Some(db) = open(root, false)? else {
        return Ok(0);
    };
    let mut count: i64 = db
        .query_row(
            "SELECT count(*) FROM requests WHERE NOT json_valid(receipt)",
            [],
            |row| row.get(0),
        )
        .map_err(database_error)?;
    let mut query = db
        .prepare(
            "SELECT CASE json_extract(receipt,'$.kind') WHEN 'vacancy_assessment' THEN id
                ELSE json_extract(receipt,'$.adoptAssessmentOnly.assessmentId') END
            FROM (SELECT id,CASE WHEN json_valid(receipt) THEN receipt END AS receipt
                FROM requests)
            WHERE json_extract(receipt,'$.kind')='vacancy_assessment'
              OR json_extract(receipt,'$.kind')='retained_vacancy_adoption'
              AND json_type(receipt,'$.adoptAssessmentOnly')='object'",
        )
        .map_err(database_error)?;
    let mut rows = query.query([]).map_err(database_error)?;
    while let Some(row) = rows.next().map_err(database_error)? {
        if saved_id(row, 0).map_err(database_error)?.is_none() {
            count += 1;
        }
    }
    Ok(count)
}

/// Why the worker leaves every approval of a campaign revision waiting.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CampaignHold {
    BackgroundOff,
    CampaignPaused,
    CampaignRevoked,
    CampaignExpired,
    CampaignChanged,
}

pub(crate) fn hold(root: &Path, approved: &Class, at: i64) -> Result<Option<CampaignHold>> {
    let db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let control = worker::settings(&db, &approved.campaign_id.to_string(), approved.revision)?;
    if control.revoked {
        return Ok(Some(CampaignHold::CampaignRevoked));
    }
    if approved.expires_at <= at {
        return Ok(Some(CampaignHold::CampaignExpired));
    }
    let latest = match class(
        root,
        approved.goal_id,
        approved.campaign_id,
        approved.revision,
    ) {
        Ok(latest) => latest,
        Err(Error::ReviewUnavailable) => return Ok(Some(CampaignHold::CampaignChanged)),
        Err(error) => return Err(error),
    };
    Ok(if &latest != approved {
        Some(CampaignHold::CampaignChanged)
    } else if control.paused {
        Some(CampaignHold::CampaignPaused)
    } else if !control.background_enabled {
        Some(CampaignHold::BackgroundOff)
    } else {
        None
    })
}

pub(crate) fn current(root: &Path, approved: &Class, at: i64) -> Result<()> {
    match hold(root, approved, at)? {
        None => Ok(()),
        Some(_) => Err(Error::ReviewUnavailable),
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ObservedInstruction {
    pub campaign_id: Uuid,
    pub assessment_id: Uuid,
    pub verification_id: Uuid,
    pub posting_id: String,
    pub title: String,
    pub tenant: String,
    pub mailbox: String,
    pub proof_digest: String,
    pub heading: String,
    pub excerpt: String,
}

pub(crate) struct InstructionPolicy<'a> {
    pub tenant: &'a str,
    pub mailbox: &'a str,
    pub observed: Option<&'a ObservedInstruction>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EvidencePolicy {
    Legacy,
    Reviewed,
    Future,
}

pub(crate) fn check(
    root: &Path,
    approved: &Class,
    assessment_id: Uuid,
    policy: InstructionPolicy<'_>,
    authorized_at: i64,
    at: i64,
) -> Result<(Eligibility, OfficialObservation)> {
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let (eligible, source, instruction) = qualified(
        root,
        &tx,
        approved,
        assessment_id,
        at,
        if policy.observed.is_some() {
            EvidencePolicy::Reviewed
        } else {
            EvidencePolicy::Legacy
        },
    )?;
    if source.observed_at < authorized_at
        || instruction.tenant != policy.tenant
        || instruction.mailbox != policy.mailbox
    {
        return Err(Error::ReviewUnavailable);
    }
    let approved_wording = match policy.observed {
        Some(example) => {
            example.tenant == instruction.tenant
                && example.mailbox == instruction.mailbox
                && example.campaign_id == instruction.campaign_id
                && example.excerpt == instruction.excerpt
                && example.heading == instruction.heading
        }
        None => {
            instruction.heading == APPLICATION_HEADING
                && instruction
                    .excerpt
                    .strip_suffix('.')
                    .unwrap_or(&instruction.excerpt)
                    == format!("To apply, email your CV to {}", policy.mailbox)
        }
    };
    if !approved_wording {
        return Err(Error::ReviewUnavailable);
    }
    Ok((eligible, source))
}

pub(crate) fn check_future_employer(
    root: &Path,
    approved: &Class,
    assessment_id: Uuid,
    domains: &[String],
    authorized_at: i64,
    at: i64,
) -> Result<(Eligibility, OfficialObservation)> {
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let (eligible, source, instruction) = qualified(
        root,
        &tx,
        approved,
        assessment_id,
        at,
        EvidencePolicy::Future,
    )?;
    let (_, domain) = instruction
        .mailbox
        .rsplit_once('@')
        .ok_or(Error::ReviewUnavailable)?;
    if source.observed_at <= authorized_at
        || source.transport.is_some()
        || !provider_connections::greenhouse::publication_identity(&source.source_url).is_some_and(
            |(tenant, posting)| {
                tenant == source.identity.tenant && posting == source.identity.posting_id
            },
        )
        || !domains.is_empty() && !domains.iter().any(|allowed| allowed == domain)
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok((eligible, source))
}

pub(crate) fn example(
    root: &Path,
    approved: &Class,
    id: Uuid,
    at: i64,
) -> Result<ObservedInstruction> {
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    Ok(qualified(root, &tx, approved, id, at, EvidencePolicy::Reviewed)?.2)
}

pub(crate) fn examples(
    root: &Path,
    goal: Uuid,
    classes: &[Class],
    at: i64,
) -> Result<Vec<ObservedInstruction>> {
    let Some(mut db) = open(root, false)? else {
        return Ok(Vec::new());
    };
    let tx = db.transaction().map_err(database_error)?;
    let mut stmt = tx
        .prepare(
            "SELECT id,json_extract(receipt,'$.assessment.binding.campaignId')
          FROM (SELECT rowid AS position,id,
            CASE WHEN json_valid(receipt) THEN receipt END AS receipt FROM requests)
          WHERE json_extract(receipt,'$.kind')='vacancy_assessment'
            AND json_extract(receipt,'$.assessment.binding.goalId')=?1
            AND json_extract(receipt,'$.assessment.status')='eligible'
          ORDER BY position DESC LIMIT 64",
        )
        .map_err(database_error)?;
    let rows = stmt
        .query_map([goal.to_string()], |r| {
            Ok((saved_id(r, 0)?, saved_id(r, 1)?))
        })
        .map_err(database_error)?;
    let mut out = Vec::new();
    for row in rows {
        let (id, campaign) = row.map_err(database_error)?;
        let (Some(id), Some(campaign)) = (id, campaign) else {
            continue;
        };
        let Some(class) = classes.iter().find(|class| class.campaign_id == campaign) else {
            continue;
        };
        // An example is only offered. A vacancy which cannot be read offers none.
        if let Ok((_, _, example)) = qualified(root, &tx, class, id, at, EvidencePolicy::Reviewed) {
            out.push(example);
        }
    }
    Ok(out)
}

fn qualified(
    root: &Path,
    tx: &Transaction<'_>,
    approved: &Class,
    assessment_id: Uuid,
    at: i64,
    policy: EvidencePolicy,
) -> Result<(Eligibility, OfficialObservation, ObservedInstruction)> {
    let (eligible, source) =
        matching::eligible_source_to_send(root, tx, approved.campaign_id, assessment_id, at)?;
    if eligible.goal_id != approved.goal_id
        || eligible.interpretation_id.is_some()
        || eligible.selected_facts != approved.matching.selected_facts
        || source.identity.authority != "greenhouse"
        || !source.text_complete
        || source.observed_at > at
    {
        return Err(Error::ReviewUnavailable);
    }
    let recorded = matching::read_receipt(tx, approved.campaign_id, assessment_id)?.assessment;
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
    let proof = source
        .application_email
        .as_ref()
        .ok_or(Error::ReviewUnavailable)?;
    let line = match policy {
        EvidencePolicy::Legacy => proof.cv_only_line(true),
        EvidencePolicy::Reviewed => proof.cv_only_line(false),
        EvidencePolicy::Future => proof.active_cv_only_line(),
    }
    .ok_or(Error::ReviewUnavailable)?;
    if policy == EvidencePolicy::Legacy && line != "To apply, email your CV to [contact omitted]" {
        return Err(Error::ReviewUnavailable);
    }
    let heading = covered_heading(&source, &approved.matching, &cites, &line, policy)
        .ok_or(Error::ReviewUnavailable)?;
    let example = ObservedInstruction {
        campaign_id: approved.campaign_id,
        assessment_id,
        verification_id: source.verification_id,
        title: source.title.clone(),
        posting_id: source.identity.posting_id.clone(),
        tenant: source.identity.tenant.clone(),
        mailbox: proof.mailbox.clone(),
        proof_digest: source
            .application_email_digest()
            .ok_or(Error::ReviewUnavailable)?,
        excerpt: proof.excerpt.clone(),
        heading: heading.to_owned(),
    };
    Ok((eligible, source, example))
}

// A matching rule may classify source prose as context. A request to an applicant still
// needs its own review, even if the same sentence was allowed as matching context.
fn other_application_request(line: &str) -> bool {
    let line = line.to_lowercase();
    line.contains('?')
        || [
            "cover letter",
            "salary expectation",
            "salary requirement",
            "application form",
            "lettera di presentazione",
            "lettera motivazionale",
            "aspettative salariali",
            "lettre de motivation",
            "prétentions salariales",
            "motivationsschreiben",
            "gehaltsvorstellung",
        ]
        .iter()
        .any(|term| line.contains(term))
        || line.split(|c: char| !c.is_alphabetic()).any(|word| {
            matches!(
                word,
                "attach"
                    | "enclose"
                    | "submit"
                    | "send"
                    | "upload"
                    | "answer"
                    | "allega"
                    | "allegare"
                    | "invia"
                    | "inviare"
                    | "carica"
                    | "rispondi"
                    | "rispondere"
                    | "joignez"
                    | "joindre"
                    | "envoyez"
                    | "envoyer"
                    | "répondez"
                    | "répondre"
                    | "senden"
                    | "schicken"
                    | "beifügen"
                    | "beantworten"
                    | "hochladen"
            )
        })
}

fn occupational_field(line: &str) -> bool {
    let Some((label, value)) = line.split_once(": ") else {
        return false;
    };
    match label.to_ascii_lowercase().as_str() {
        "weekly hours" | "hours per week" => {
            bounded_number(value, "hours", &[" to ", "–", "-"], 168)
        }
        "ore settimanali" => bounded_number(value, "ore", &[" a ", "–", "-"], 168),
        "heures par semaine" => bounded_number(value, "heures", &[" à ", "–", "-"], 168),
        "wochenstunden" => bounded_number(value, "Stunden", &[" bis ", "–", "-"], 168),
        "workload"
        | "employment percentage"
        | "percentuale di lavoro"
        | "taux d’activité"
        | "taux d'activité"
        | "pensum" => workload(value),
        "employment type" => ["full-time", "part-time"]
            .iter()
            .any(|kind| kind.eq_ignore_ascii_case(value)),
        "tipo di contratto" => ["tempo pieno", "tempo parziale"]
            .iter()
            .any(|kind| kind.eq_ignore_ascii_case(value)),
        "type de contrat" => ["temps plein", "temps partiel"]
            .iter()
            .any(|kind| kind.eq_ignore_ascii_case(value)),
        "beschäftigungsart" => ["vollzeit", "teilzeit"]
            .iter()
            .any(|kind| kind.eq_ignore_ascii_case(value)),
        _ => false,
    }
}

fn workload(value: &str) -> bool {
    let Some(amount) = value.strip_suffix('%') else {
        return false;
    };
    let amount = amount.strip_suffix(' ').unwrap_or(amount);
    bounded_number(
        &format!("{amount} %"),
        "%",
        &[" to ", " a ", " à ", " bis ", "–", "-"],
        100,
    )
}

fn covered_heading<'a>(
    source: &'a OfficialObservation,
    matching: &MatchingPlan,
    cites: &[crate::vacancy_assessment::official_observation::TextSpan],
    instruction_line: &str,
    policy: EvidencePolicy,
) -> Option<&'a str> {
    let mut offset = 0;
    let mut in_application = false;
    let mut application_heading = None;
    let mut saw_instruction = false;
    for full in source.text.split_inclusive('\n') {
        let line = full.trim_end_matches('\n');
        let start = offset;
        offset += full.len();
        if source.heading_spans.iter().any(|span| span.start == start) {
            let application_section = [
                APPLICATION_HEADING,
                "Application instructions",
                "Apply by email",
                "Come candidarsi",
                "Candidatura",
                "Modalità di candidatura",
                "Your application",
                "Application",
                "Comment postuler",
                "Candidature",
                "Postuler",
                "Bewerbung",
                "So bewerben Sie sich",
                "Ihre Bewerbung",
            ]
            .iter()
            .any(|name| name.eq_ignore_ascii_case(line));
            if application_section {
                if application_heading.is_some()
                    || matching.coverage.headings.iter().any(|h| h == line)
                {
                    return None;
                }
                application_heading = Some(line);
                in_application = true;
            } else if matching
                .coverage
                .headings
                .iter()
                .any(|heading| heading == line)
            {
                if policy == EvidencePolicy::Future
                    && ![
                        "Requirements",
                        "Qualifications",
                        "Schedule",
                        "Work schedule",
                        "Requisiti",
                        "Orario",
                        "Qualifications requises",
                        "Horaires",
                        "Anforderungen",
                        "Arbeitszeit",
                    ]
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(line))
                {
                    return None;
                }
                in_application = false;
            } else {
                return None;
            }
        } else if in_application {
            if saw_instruction || line != instruction_line {
                return None;
            }
            saw_instruction = true;
        } else {
            let no_requirements = matching
                .coverage
                .no_requirements_sentences
                .iter()
                .any(|text| text == line);
            let context = match policy {
                EvidencePolicy::Future => {
                    no_requirements
                        && [
                            "None",
                            "No requirements",
                            "Nessun requisito",
                            "Aucun prérequis",
                            "Keine Voraussetzungen",
                        ]
                        .iter()
                        .any(|text| text.eq_ignore_ascii_case(line))
                }
                _ => {
                    no_requirements
                        || matching
                            .coverage
                            .context_sentences
                            .iter()
                            .any(|text| text == line)
                }
            };
            let cited = cites
                .iter()
                .any(|span| span.start == start && span.end == start + line.len());
            let professional =
                cited && (policy != EvidencePolicy::Future || occupational_field(line));
            if other_application_request(line) || !(context || professional) {
                return None;
            }
        }
    }
    application_heading.filter(|_| saw_instruction)
}
