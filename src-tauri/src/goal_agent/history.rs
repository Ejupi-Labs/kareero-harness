use super::{
    delivery_reports::{self, Job},
    employer_exclusions::{self, Contact},
    store::{self, Store, sha_hex},
    types::{AgentError, Result, unavailable, uuid},
};
use crate::{
    career_documents::DocumentStore,
    career_history::{HistoryBatch, HistoryMapping, HistoryRow, map_saved_history},
    career_history_drafts::HistoryDraftStore,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use tauri::Manager;
use uuid::Uuid;

const REVIEW_SECONDS: i64 = 20 * 60;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewInput {
    version: u8,
    file_version_id: String,
    content_digest: String,
    mapping: HistoryMapping,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ConfirmInput {
    version: u8,
    operation_id: String,
    preview_token: String,
    file_version_id: String,
    content_digest: String,
    mapping_digest: String,
    mapping: HistoryMapping,
    accepted_row_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CheckInput {
    version: u8,
    operation_id: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DraftAction {
    Review,
    Stage,
    Status,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DraftInput {
    version: u8,
    draft_id: String,
    action: Option<DraftAction>,
    preview_token: Option<String>,
}

fn invalid() -> AgentError {
    AgentError::new("invalid_history_input")
}

fn content_hash(data: &impl Serialize) -> Result<String> {
    let bytes = serde_json::to_vec(data).map_err(|_| invalid())?;
    Ok(sha_hex(&bytes))
}

fn remap(root: &Path, file: &str, digest: &str, mapping: &HistoryMapping) -> Result<HistoryBatch> {
    map_saved_history(&DocumentStore::new(root), file, digest, mapping)
        .map_err(|_| AgentError::new("history_source_unavailable"))
}

fn binding(batch: &HistoryBatch) -> Result<String> {
    content_hash(&(
        "history-review-v1",
        &batch.file_version_id,
        &batch.content_digest,
        &batch.mapping_digest,
    ))
}

pub(crate) fn review(root: &Path, input: ReviewInput, at: i64) -> Result<Value> {
    if input.version != 1 {
        return Err(invalid());
    }
    let batch = remap(
        root,
        &input.file_version_id,
        &input.content_digest,
        &input.mapping,
    )?;
    let (token, expiry) = record_review(root, binding(&batch)?, at)?;
    Ok(json!({"version":1,"status":"review","previewToken":token,"expiresAt":expiry,"batch":batch}))
}

fn record_review(root: &Path, digest: String, at: i64) -> Result<(String, i64)> {
    Store::new(root).write_history(|tx| insert_review(tx, &digest, at))
}

fn insert_review(tx: &Transaction<'_>, digest: &str, at: i64) -> Result<(String, i64)> {
    let token = Uuid::new_v4().to_string();
    let expiry = at.checked_add(REVIEW_SECONDS).ok_or_else(invalid)?;
    tx.execute("DELETE FROM history_reviews WHERE expires<=?1", [at])?;
    tx.execute(
        "INSERT INTO history_reviews VALUES (?1,?2,?3)",
        params![token, digest, expiry],
    )?;
    Ok((token, expiry))
}

fn replay(conn: &Connection, operation: &str, digest: Option<&str>) -> Result<Option<Value>> {
    let found: Option<(String, String)> = conn
        .query_row(
            "SELECT digest,receipt FROM history_requests WHERE operation=?1",
            [operation],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match found {
        Some((saved, _)) if digest.is_some_and(|wanted| wanted != saved) => {
            Err(AgentError::new("request_conflict"))
        }
        Some((_, receipt)) => serde_json::from_str(&receipt)
            .map(Some)
            .map_err(|_| unavailable()),
        None => Ok(None),
    }
}

pub(crate) fn confirm(root: &Path, input: ConfirmInput, at: i64) -> Result<Value> {
    confirm_selection(root, input, at, None)
}

fn draft_binding(draft: &str, batch: &HistoryBatch, selected: &[String]) -> Result<String> {
    content_hash(&("history-draft-review-v1", draft, binding(batch)?, selected))
}

fn confirm_selection(
    root: &Path,
    mut input: ConfirmInput,
    at: i64,
    draft: Option<&str>,
) -> Result<Value> {
    if input.version != 1 || input.accepted_row_ids.is_empty() {
        return Err(invalid());
    }
    uuid(&input.operation_id)?;
    uuid(&input.preview_token)?;
    input.accepted_row_ids.sort_unstable();
    if input
        .accepted_row_ids
        .windows(2)
        .any(|pair| pair[0] == pair[1])
    {
        return Err(invalid());
    }
    let digest = match draft {
        None => content_hash(&("history-confirm-v1", &input))?,
        Some(id) => content_hash(&(
            "history-draft-confirm-v1",
            id,
            &input.file_version_id,
            &input.content_digest,
            &input.mapping_digest,
            &input.accepted_row_ids,
        ))?,
    };
    let store = Store::new(root);
    if let Some(receipt) = store
        .read_history(|conn| replay(conn, &input.operation_id, Some(&digest)))?
        .flatten()
    {
        return Ok(receipt);
    }
    let batch = remap(
        root,
        &input.file_version_id,
        &input.content_digest,
        &input.mapping,
    )?;
    if batch.mapping_digest != input.mapping_digest {
        return Err(AgentError::new("history_review_changed"));
    }
    let approved = match draft {
        Some(id) => draft_binding(id, &batch, &input.accepted_row_ids)?,
        None => binding(&batch)?,
    };
    let rows = batch
        .rows
        .iter()
        .filter(|row| input.accepted_row_ids.binary_search(&row.row_id).is_ok())
        .collect::<Vec<_>>();
    if rows.len() != input.accepted_row_ids.len() {
        return Err(invalid());
    }
    let source = &batch.file_version_id;
    store.write_history(|tx| {
        if let Some(receipt) = replay(tx, &input.operation_id, Some(&digest))? {
            return Ok(receipt);
        }
        let current: Option<String> = tx.query_row(
            "SELECT digest FROM history_reviews WHERE id=?1 AND expires>?2",
            params![input.preview_token, at], |row| row.get(0),
        ).optional()?;
        if current.as_deref() != Some(&approved) {
            return Err(AgentError::new("history_review_changed"));
        }
        let mut identifiable = 0;
        let mut review_required = 0;
        for row in &rows {
            let (state, posting, url) = project_row(row);
            identifiable += usize::from(matches!(state, "reported" | "uncertain") && (posting.is_some() || url.is_some()));
            review_required += usize::from(state == "review_required");
            tx.execute(
                "INSERT OR IGNORE INTO history_rows VALUES (?1,?2,?3,?4,?5)",
                params![source,row.row_id,state,posting,url],
            )?;
            let saved = tx.query_row("SELECT state,posting_key,url_key FROM history_rows WHERE source=?1 AND row_id=?2",
                params![source,row.row_id], |r| Ok((r.get::<_, String>(0)?,r.get::<_, Option<String>>(1)?,r.get::<_, Option<String>>(2)?))
            )?;
            if saved.0 != state
                || saved.1.as_ref().is_some_and(|key| posting.as_ref() != Some(key))
                || saved.2.as_ref().is_some_and(|key| url.as_ref() != Some(key))
            {
                return Err(AgentError::new("history_conflict"));
            }
            if (saved.1.is_none() && posting.is_some()) || (saved.2.is_none() && url.is_some()) {
                tx.execute(
                    "UPDATE history_rows SET posting_key=COALESCE(posting_key,?3),url_key=COALESCE(url_key,?4)
                     WHERE source=?1 AND row_id=?2",
                    params![source,row.row_id,posting,url],
                )?;
            }
        }
        let mut receipt = json!({"version":1,"status":"staged","operationId":input.operation_id,
            "fileVersionId":source,"contentDigest":batch.content_digest,"mappingDigest":batch.mapping_digest,
            "accepted":rows.len(),"contacts":rows.iter().filter(|row| row.record_kind=="contact").count()});
        if let Some(id) = draft {
            receipt["draftId"] = json!(id);
            receipt["identifiableApplications"] = json!(identifiable);
            receipt["reviewRequired"] = json!(review_required);
        }
        let wire = serde_json::to_string(&receipt).map_err(|_| unavailable())?;
        tx.execute("DELETE FROM history_reviews WHERE id=?1", [&input.preview_token])?;
        tx.execute("INSERT INTO history_requests VALUES (?1,?2,?3)", params![input.operation_id,digest,wire])?;
        Ok(receipt)
    })
}

pub(crate) fn check(root: &Path, input: CheckInput) -> Result<Value> {
    if input.version != 1 {
        return Err(invalid());
    }
    uuid(&input.operation_id)?;
    let receipt = Store::new(root)
        .read_history(|conn| replay(conn, &input.operation_id, None))?
        .flatten();
    Ok(receipt.unwrap_or_else(
        || json!({"version":1,"status":"not_observed","operationId":input.operation_id}),
    ))
}

pub(crate) fn manage_draft(
    root: &Path,
    input: DraftInput,
    cli_action: Option<DraftAction>,
    at: i64,
) -> Result<Value> {
    if input.version != 1 {
        return Err(invalid());
    }
    uuid(&input.draft_id)?;
    let action = match (cli_action, input.action) {
        (Some(action), None) | (None, Some(action)) => action,
        _ => return Err(invalid()),
    };
    let preview_token = match (action, input.preview_token) {
        (DraftAction::Stage, Some(token)) => {
            uuid(&token)?;
            Some(token)
        }
        (DraftAction::Review | DraftAction::Status, None) => None,
        _ => return Err(invalid()),
    };
    let id = input.draft_id;
    let prior = Store::new(root)
        .read_history(|db| replay(db, &id, None))?
        .flatten();
    if let Some(receipt) = prior {
        if receipt["draftId"].as_str() != Some(id.as_str()) {
            return Err(AgentError::new("request_conflict"));
        }
        return Ok(receipt);
    }
    let store = HistoryDraftStore::new(root);
    if matches!(action, DraftAction::Status) {
        let state = if store
            .get(&id)
            .map_err(|_| AgentError::new("history_source_unavailable"))?
            .is_some()
        {
            "draft_only"
        } else {
            "not_observed"
        };
        return Ok(json!({"version":1,"status":state,"draftId":id}));
    }
    let draft = store
        .read_for_staging(&id)
        .map_err(|_| AgentError::new("history_source_unavailable"))?
        .ok_or_else(|| AgentError::new("history_source_unavailable"))?;
    if draft.operation_id != id {
        return Err(AgentError::new("history_review_changed"));
    }
    if let Some(token) = preview_token {
        return confirm_selection(
            root,
            ConfirmInput {
                version: 1,
                operation_id: id.clone(),
                preview_token: token,
                file_version_id: draft.file_version_id,
                content_digest: draft.content_digest,
                mapping_digest: draft.mapping_digest,
                mapping: draft.mapping,
                accepted_row_ids: draft.accepted_row_ids,
            },
            at,
            Some(&id),
        );
    }
    let batch = remap(
        root,
        &draft.file_version_id,
        &draft.content_digest,
        &draft.mapping,
    )?;
    if batch.mapping_digest != draft.mapping_digest {
        return Err(AgentError::new("history_review_changed"));
    }
    let mut selected = draft.accepted_row_ids;
    selected.sort_unstable();
    let rows = batch.rows.iter().filter(|row| selected.binary_search(&row.row_id).is_ok())
        .map(|row| json!({"rowId":row.row_id,"recordKind":row.record_kind,"outcome":row.outcome,"stagedState":project_row(row).0,
            "sourceAuthority":row.source_authority,"postingId":row.posting_id,"advertisedUrl":row.advertised_url,
            "destination":row.destination,"channel":row.channel,"date":row.date}))
        .collect::<Vec<_>>();
    if rows.len() != selected.len() || rows.is_empty() {
        return Err(AgentError::new("history_review_changed"));
    }
    let digest = draft_binding(&id, &batch, &selected)?;
    Store::new(root).write_history(|tx| {
        if let Some(receipt) = replay(tx, &id, None)? {
            if receipt["draftId"].as_str() != Some(id.as_str()) {
                return Err(AgentError::new("request_conflict"));
            }
            return Ok(receipt);
        }
        tx.execute("DELETE FROM history_reviews WHERE digest=?1", [&digest])?;
        let (token, expiry) = insert_review(tx, &digest, at)?;
        Ok(json!({"version":1,"status":"review","draftId":id,"previewToken":token,"expiresAt":expiry,
             "fileVersionId":batch.file_version_id,"contentDigest":batch.content_digest,"mappingDigest":batch.mapping_digest,"rows":rows}))
    })
}

#[tauri::command]
pub(crate) async fn manage_history_draft(
    app: tauri::AppHandle,
    input: DraftInput,
) -> Result<Value> {
    let root = app.path().app_local_data_dir().map_err(|_| unavailable())?;
    tauri::async_runtime::spawn_blocking(move || {
        manage_draft(&root, input, None, crate::campaign::now())
    })
    .await
    .map_err(|_| AgentError::new("write_outcome_unknown"))?
}

fn project_row(row: &HistoryRow) -> (&'static str, Option<String>, Option<String>) {
    let declared = row
        .source_authority
        .as_deref()
        .zip(row.posting_id.as_deref())
        .and_then(|(authority, id)| posting_key(authority, id));
    let source_url = row.advertised_url.as_deref();
    let canonical = source_url
        .and_then(provider_connections::greenhouse::publication_identity)
        .and_then(|(tenant, posting)| posting_key(&format!("greenhouse:{tenant}"), &posting));
    let contradictory = canonical
        .as_ref()
        .zip(declared.as_ref())
        .is_some_and(|(left, right)| left != right);
    let posting = canonical.or(declared);
    let url = source_url.and_then(url_key);
    let state = match (row.record_kind, row.outcome) {
        ("contact", _) => "contact",
        ("application", "reported" | "uncertain")
            if !contradictory && (posting.is_some() || url.is_some()) =>
        {
            row.outcome
        }
        _ => "review_required",
    };
    (state, posting, url)
}

pub(super) fn posting_key(authority: &str, id: &str) -> Option<String> {
    if authority.is_empty()
        || id.is_empty()
        || authority.chars().chain(id.chars()).any(char::is_control)
    {
        return None;
    }
    serde_json::to_vec(&(authority, id))
        .ok()
        .map(|value| sha_hex(&value))
}

fn url_key(value: &str) -> Option<String> {
    let url = reqwest::Url::parse(value).ok()?;
    let host = url.domain()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || !host.contains('.')
        || [".local", ".localhost", ".internal", ".invalid", ".onion"]
            .iter()
            .any(|suffix| host.ends_with(suffix))
    {
        return None;
    }
    Some(sha_hex(url.as_str().as_bytes()))
}

pub(super) fn publication_aliases(publication: Option<&str>) -> [Option<String>; 2] {
    let primary = publication.and_then(url_key);
    let alternate = publication
        .and_then(provider_connections::greenhouse::publication_identity)
        .and_then(|(tenant, posting)| {
            ["boards.greenhouse.io", "job-boards.greenhouse.io"]
                .into_iter()
                .filter_map(|host| url_key(&format!("https://{host}/{tenant}/jobs/{posting}")))
                .find(|key| Some(key) != primary.as_ref())
        });
    [primary, alternate]
}

pub(super) fn owned_publication(
    source: &crate::vacancy_assessment::EvidenceSource,
) -> Option<String> {
    if let Some(official) = source
        .official_source
        .as_ref()
        .filter(|source| source.authority == "greenhouse")
    {
        let candidate = format!(
            "https://boards.greenhouse.io/{}/jobs/{}",
            official.tenant, official.posting_id
        );
        let (tenant, posting) = provider_connections::greenhouse::publication_identity(&candidate)?;
        return (tenant == official.tenant && posting == official.posting_id).then_some(candidate);
    }
    source
        .source
        .as_ref()
        .filter(|reference| reference.verified_open_at.is_some())
        .and_then(|reference| reference.source_url.clone())
}

pub(super) fn check_delivery(
    conn: &Connection,
    posting: &str,
    publication: Option<&str>,
) -> Result<()> {
    if conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 1 {
        return Ok(());
    }
    let [url, alias] = publication_aliases(publication);
    let known: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM history_rows WHERE state!='contact' AND (posting_key=?1 OR url_key IN (?2,?3)))",
        params![posting, url, alias],
        |row| row.get(0),
    )?;
    if known {
        return Err(AgentError::new("application_history_requires_review"));
    }
    Ok(())
}

pub(super) enum SubmissionChannel {
    Mail,
    Portal,
}

#[derive(Debug)]
pub(super) struct SubmissionIdentity {
    posting: String,
    url: Option<String>,
}

impl SubmissionIdentity {
    #[cfg(target_os = "linux")]
    pub(super) fn for_original_source(
        source: &crate::vacancy_assessment::EvidenceSource,
    ) -> Result<Self> {
        Ok(Self {
            posting: super::tools::posting_identity(source)?,
            url: owned_publication(source).as_deref().and_then(url_key),
        })
    }

    pub(super) fn matches_pending_mail(
        &self,
        db: &Connection,
        goal: &str,
        attempt: &str,
    ) -> Result<bool> {
        self.matches_mail(db, goal, attempt, false)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn matches_settled_mail(
        &self,
        db: &Connection,
        goal: &str,
        attempt: &str,
    ) -> Result<bool> {
        Ok(self.url.is_some() && self.matches_mail(db, goal, attempt, true)?)
    }

    fn matches_mail(
        &self,
        db: &Connection,
        goal: &str,
        attempt: &str,
        settled: bool,
    ) -> Result<bool> {
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM submission_sources WHERE attempt=?1 AND goal=?2 AND channel='mail' AND settled=?5 AND posting_key=?3 AND url_key IS ?4)",
            params![attempt, goal, self.posting, self.url, settled],
            |row| row.get(0),
        )?)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn unclaimed(&self, db: &Connection, attempt: &str) -> Result<bool> {
        Ok(db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM submission_sources WHERE attempt=?1 OR posting_key=?2 OR url_key=?3)",
            params![attempt, self.posting, self.url],
            |row| row.get(0),
        )?)
    }

    pub(super) fn release_pending_mail(
        &self,
        tx: &Transaction<'_>,
        goal: &str,
        attempt: &str,
    ) -> Result<()> {
        if tx.execute(
            "DELETE FROM submission_sources WHERE attempt=?1 AND goal=?2 AND channel='mail' AND settled=0 AND posting_key=?3 AND url_key IS ?4",
            params![attempt, goal, self.posting, self.url],
        )? != 1 {
            return Err(unavailable());
        }
        Ok(())
    }
}

pub(super) fn check_application(
    root: &Path,
    tx: &Transaction<'_>,
    source: &crate::vacancy_assessment::EvidenceSource,
    contact: Contact<'_>,
) -> Result<(String, Option<String>)> {
    check_other_applications(root, tx, source, contact, None)
}

/// `own` names an attempt whose reservation of this job is not another one.
fn check_other_applications(
    root: &Path,
    tx: &Transaction<'_>,
    source: &crate::vacancy_assessment::EvidenceSource,
    contact: Contact<'_>,
    own: Option<&str>,
) -> Result<(String, Option<String>)> {
    let posting = super::tools::posting_identity(source)?;
    let publication = owned_publication(source);
    let [url, _] = publication_aliases(publication.as_deref());
    store::ensure_history(tx)?;
    // A recorded application is asked first: it is what the person must hear of.
    check_recorded(
        root,
        tx,
        &posting,
        publication.as_deref(),
        own.map(|attempt| (attempt, source.goal_id.as_str())),
    )?;
    // Before any row is written and before anything personal leaves.
    employer_exclusions::check(root, tx, source, contact)?;
    Ok((posting, url))
}

/// Refuse a posting to which an application is recorded, sent or possibly sent,
/// by any way of applying. A filled browser form reserves its job and counts as
/// recorded, and so does one which the person says they may have submitted.
/// `own` names the attempt and the goal of a form which is being submitted: its
/// own unsettled reservation is not another application.
fn check_recorded(
    root: &Path,
    db: &Connection,
    posting: &str,
    publication: Option<&str>,
    own: Option<(&str, &str)>,
) -> Result<()> {
    let [url, alias] = publication_aliases(publication);
    check_delivery(db, posting, publication)?;
    let (attempt, goal) = own.unzip();
    let duplicate: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM submission_sources WHERE (posting_key=?1 OR url_key IN (?2,?3))
            AND NOT (attempt IS ?4 AND goal IS ?5 AND channel='portal' AND settled=0))",
        params![posting, url, alias, attempt, goal], |row| row.get(0),
    )?;
    let sent_form =
        !delivery_reports::sent_forms(db, Some(posting), &[url.clone(), alias.clone()])?.is_empty();
    if duplicate || sent_form {
        return Err(AgentError::new("duplicate_application"));
    }
    if store::prior_delivery_from_sessions(db, posting)? {
        return Err(AgentError::new("duplicate_application"));
    }
    for legacy in crate::application_actions::prior_submission_sources(root).map_err(|code| {
        AgentError::new(if code == "store_unavailable" {
            "store_unavailable"
        } else {
            "history_source_unavailable"
        })
    })? {
        let legacy_url = owned_publication(&legacy).as_deref().and_then(url_key);
        if super::tools::posting_identity(&legacy)? == posting
            || legacy_url
                .as_ref()
                .is_some_and(|key| Some(key) == url.as_ref() || Some(key) == alias.as_ref())
        {
            return Err(AgentError::new("duplicate_application"));
        }
    }
    Ok(())
}

/// Why an application to this official posting counts as recorded, if one does:
/// then nobody may be told that nothing was sent to it.
pub(super) fn already_applied(
    root: &Path,
    db: &Connection,
    posting: &crate::vacancy_assessment::official_observation::OfficialObservation,
) -> Result<Option<&'static str>> {
    let identity = &posting.identity;
    let key = posting_key(
        &format!("{}:{}", identity.authority, identity.tenant),
        &identity.posting_id,
    )
    .ok_or_else(|| AgentError::new("invalid_selection"))?;
    let publication = if identity.authority == "greenhouse" {
        format!(
            "https://boards.greenhouse.io/{}/jobs/{}",
            identity.tenant, identity.posting_id
        )
    } else {
        posting.source_url.clone()
    };
    match check_recorded(root, db, &key, Some(&publication), None) {
        Ok(()) => Ok(None),
        Err(error)
            if matches!(
                error.code,
                "duplicate_application" | "application_history_requires_review"
            ) =>
        {
            Ok(Some(error.code))
        }
        Err(error) => Err(error),
    }
}

pub(super) fn claim_application(
    root: &Path,
    tx: &Transaction<'_>,
    source: &crate::vacancy_assessment::EvidenceSource,
    attempt: &str,
    channel: SubmissionChannel,
    contact: Contact<'_>,
) -> Result<SubmissionIdentity> {
    let (posting, url) = check_application(root, tx, source, contact)?;
    let kind = match channel {
        SubmissionChannel::Mail => "mail",
        SubmissionChannel::Portal => "portal",
    };
    if !insert_reservation(tx, &posting, url.as_deref(), attempt, &source.goal_id, kind)? {
        return Err(AgentError::new("duplicate_application"));
    }
    Ok(SubmissionIdentity { posting, url })
}

/// Reserve a job for one attempt; false when another attempt holds it.
fn insert_reservation(
    tx: &Transaction<'_>,
    posting: &str,
    url: Option<&str>,
    attempt: &str,
    goal: &str,
    channel: &str,
) -> Result<bool> {
    Ok(tx.execute(
        "INSERT INTO submission_sources VALUES (?1,?2,?3,?4,?5,0) ON CONFLICT DO NOTHING",
        params![posting, url, attempt, goal, channel],
    )? == 1)
}

/// The claim of a browser form which was reserved when it was filled. Every check
/// of a new application applies, and only the reservation of this attempt is
/// its own. A form filled without one gets it here.
pub(super) fn claim_filled_form(
    root: &Path,
    tx: &Transaction<'_>,
    source: &crate::vacancy_assessment::EvidenceSource,
    attempt: &str,
) -> Result<()> {
    check_other_applications(root, tx, source, Contact::FORM, Some(attempt))?;
    reserve_form(tx, Some(source), attempt)?;
    let own: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM submission_sources WHERE attempt=?1 AND goal=?2 AND channel='portal' AND settled=0)",
        params![attempt, source.goal_id],
        |row| row.get(0),
    )?;
    if !own {
        return Err(AgentError::new("duplicate_application"));
    }
    Ok(())
}

/// Keep the job of a browser form reserved, without asking whether it may be
/// applied for: the form may already have been sent. A job which another
/// attempt holds stays with that one. Returns the job of the form, which its
/// reservation names, or its saved documents when it has none.
pub(super) fn reserve_form(
    tx: &Transaction<'_>,
    source: Option<&crate::vacancy_assessment::EvidenceSource>,
    attempt: &str,
) -> Result<Job> {
    store::ensure_history(tx)?;
    let reserved = tx
        .query_row(
            "SELECT posting_key,url_key FROM submission_sources WHERE attempt=?1",
            [attempt],
            |row| {
                Ok(Job {
                    posting: row.get(0)?,
                    url: row.get(1)?,
                })
            },
        )
        .optional()?;
    if let Some(job) = reserved {
        return Ok(job);
    }
    let source = source.ok_or_else(unavailable)?;
    let job = Job {
        posting: super::tools::posting_identity(source)?,
        url: owned_publication(source).as_deref().and_then(url_key),
    };
    insert_reservation(
        tx,
        &job.posting,
        job.url.as_deref(),
        attempt,
        &source.goal_id,
        "portal",
    )?;
    Ok(job)
}

/// The person did not submit this filled form, and Kareero did not either.
pub(super) fn release_form(tx: &Transaction<'_>, attempt: &str) -> Result<()> {
    store::ensure_history(tx)?;
    tx.execute(
        "DELETE FROM submission_sources WHERE attempt=?1 AND channel='portal' AND settled=0",
        [attempt],
    )?;
    Ok(())
}

pub(super) fn settle_mail(tx: &Transaction<'_>, attempt: &str, sent: bool) -> Result<()> {
    if tx.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? >= 2 {
        let sql = if sent {
            "UPDATE submission_sources SET settled=1 WHERE attempt=?1 AND channel='mail'"
        } else {
            "DELETE FROM submission_sources WHERE attempt=?1 AND channel='mail' AND settled=0"
        };
        tx.execute(sql, [attempt])?;
    }
    Ok(())
}

pub(crate) fn claim_portal(
    root: &Path,
    source: &crate::vacancy_assessment::EvidenceSource,
    attempt: &str,
) -> Result<()> {
    uuid(attempt)?;
    Store::new(root)
        .write_history(|tx| {
            claim_application(
                root,
                tx,
                source,
                attempt,
                SubmissionChannel::Portal,
                Contact::FORM,
            )
        })
        .map(|_| ())
}

/// Serialize the local no-effect witness with competing submission claims.
/// The callback only reads or changes the exact local portal action.
pub(crate) fn release_portal_if<T>(
    root: &Path,
    attempt: &str,
    prove: impl FnOnce() -> std::result::Result<(T, bool), &'static str>,
) -> Result<T> {
    uuid(attempt)?;
    Store::new(root).write_history(|tx| {
        let (value, no_effect) = prove().map_err(AgentError::new)?;
        if no_effect {
            tx.execute(
                "DELETE FROM submission_sources WHERE attempt=?1 AND channel='portal' AND settled=0",
                [attempt],
            )?;
        }
        Ok(value)
    })
}

pub(crate) fn confirm_portal(root: &Path, attempt: &str) -> Result<()> {
    uuid(attempt)?;
    let store = Store::new(root);
    let known =
        store.read_history(|conn| {
            conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM submission_sources WHERE attempt=?1 AND channel='portal')",
            [attempt], |row| row.get::<_, bool>(0),
        ).map_err(Into::into)
        })?;
    if known != Some(true) {
        return Ok(());
    }
    store.write_history(|tx| mark_portal_confirmed(tx, attempt).map(|_| ()))
}

pub(super) fn mark_portal_confirmed(tx: &Transaction<'_>, attempt: &str) -> Result<bool> {
    Ok(tx.execute(
        "UPDATE submission_sources SET settled=1 WHERE attempt=?1 AND channel='portal' AND settled=0",
        [attempt],
    )? == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{career_documents::inspect_history_document, career_history::inspect_history};

    fn synthetic_source() -> crate::vacancy_assessment::EvidenceSource {
        crate::vacancy_assessment::EvidenceSource {
            goal_id: Uuid::new_v4().to_string(),
            goal_title: "Fixture goal".into(),
            vacancy_id: "fixture-vacancy".into(),
            listing_id: "fixture-post".into(),
            listing_title: "Fixture role".into(),
            provider: "fixture-source".into(),
            posting_index: None,
            source: None,
            observed_at: "2026-01-01T00:00:00Z".into(),
            last_checked_at: None,
            reference_state: "observed".into(),
            advertised_type: None,
            browser_observation: None,
            official_source: None,
            manual_observation: None,
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_settled_mail_reservation_matches_only_its_exact_original() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE submission_sources (posting_key TEXT, url_key TEXT, attempt TEXT, goal TEXT, channel TEXT, settled INTEGER)").unwrap();
        let original = SubmissionIdentity {
            posting: "original-posting".into(),
            url: Some("original-url".into()),
        };
        assert!(
            !original
                .matches_settled_mail(&db, "goal", "attempt")
                .unwrap()
        );
        for (posting, url, attempt, goal, channel, settled, wanted) in [
            (
                "original-posting",
                "original-url",
                "attempt",
                "goal",
                "mail",
                0,
                false,
            ),
            (
                "original-posting",
                "original-url",
                "attempt",
                "goal",
                "mail",
                1,
                true,
            ),
            (
                "other-posting",
                "original-url",
                "attempt",
                "goal",
                "mail",
                1,
                false,
            ),
            (
                "original-posting",
                "other-url",
                "attempt",
                "goal",
                "mail",
                1,
                false,
            ),
            (
                "original-posting",
                "original-url",
                "other-attempt",
                "goal",
                "mail",
                1,
                false,
            ),
            (
                "original-posting",
                "original-url",
                "attempt",
                "other-goal",
                "mail",
                1,
                false,
            ),
            (
                "original-posting",
                "original-url",
                "attempt",
                "goal",
                "portal",
                1,
                false,
            ),
        ] {
            db.execute("DELETE FROM submission_sources", []).unwrap();
            db.execute(
                "INSERT INTO submission_sources VALUES (?1,?2,?3,?4,?5,?6)",
                params![posting, url, attempt, goal, channel, settled],
            )
            .unwrap();
            assert_eq!(
                original
                    .matches_settled_mail(&db, "goal", "attempt")
                    .unwrap(),
                wanted
            );
            assert_eq!(
                original
                    .matches_pending_mail(&db, "goal", "attempt")
                    .unwrap(),
                settled == 0
            );
        }
    }

    const FIXTURE_URL: &str = "https://jobs.example.com/fixture-post";

    type ClaimRow = (String, Option<String>, String, String, String, i64);

    fn expected_claim(
        source: &crate::vacancy_assessment::EvidenceSource,
        attempt: &str,
        channel: &str,
        destination: Option<&str>,
    ) -> ClaimRow {
        (
            posting_key("fixture-source", "fixture-post").unwrap(),
            destination.map(|url| sha_hex(url.as_bytes())),
            attempt.into(),
            source.goal_id.clone(),
            channel.into(),
            0,
        )
    }

    fn claim_rows_without_delivery(conn: &Connection) -> Result<Vec<ClaimRow>> {
        let effects: i64 = conn.query_row(
            "SELECT (SELECT count(*) FROM delivery_claims) +
                    (SELECT count(*) FROM sessions) +
                    (SELECT count(*) FROM requests) +
                    (SELECT count(*) FROM history_reviews) +
                    (SELECT count(*) FROM history_requests) +
                    (SELECT count(*) FROM history_rows)",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(effects, 0);
        let mut statement = conn.prepare(
            "SELECT posting_key, url_key, attempt, goal, channel, settled FROM submission_sources",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn assert_claims_and_no_delivery(store: &Store<'_>, expected: &[ClaimRow]) {
        let rows = store
            .read_history(claim_rows_without_delivery)
            .unwrap()
            .unwrap();
        assert_eq!(rows, expected);
    }

    fn mail_claim(
        root: &Path,
        source: &crate::vacancy_assessment::EvidenceSource,
        attempt: &str,
    ) -> Result<()> {
        Store::new(root).write_history(|tx| {
            claim_application(
                root,
                tx,
                source,
                attempt,
                SubmissionChannel::Mail,
                Contact::FORM,
            )
            .map(|_| ())
        })
    }

    fn profile_entries(root: &Path) -> Vec<std::ffi::OsString> {
        let mut entries: Vec<_> = std::fs::read_dir(root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        entries.sort();
        entries
    }

    fn assert_journal_gone(journal: &Path) {
        assert_eq!(
            std::fs::symlink_metadata(journal).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
    }

    #[test]
    fn simultaneous_mail_and_portal_claims_admit_at_most_one_goal() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = Store::new(root);
        store.write_history(|_| Ok(())).unwrap();
        let original_entries = profile_entries(root);
        assert_claims_and_no_delivery(&store, &[]);
        let mail_source = synthetic_source();
        let portal_source = synthetic_source();
        let mail = Uuid::new_v4().to_string();
        let portal = Uuid::new_v4().to_string();
        assert_ne!(mail_source.goal_id, portal_source.goal_id);
        assert_ne!(mail, portal);
        let ready = std::sync::Barrier::new(2);
        let (mail_result, portal_result) = std::thread::scope(|threads| {
            let mail_thread = threads.spawn(|| {
                ready.wait();
                mail_claim(root, &mail_source, &mail)
            });
            ready.wait();
            let portal_result = claim_portal(root, &portal_source, &portal);
            (mail_thread.join().unwrap(), portal_result)
        });
        let winner = match (mail_result, portal_result) {
            (Ok(()), Err(error)) => {
                assert!(matches!(
                    error.code,
                    "duplicate_application" | "store_unavailable"
                ));
                let winner = [expected_claim(&mail_source, &mail, "mail", None)];
                assert_claims_and_no_delivery(&store, &winner);
                assert_eq!(
                    claim_portal(root, &portal_source, &portal)
                        .unwrap_err()
                        .code,
                    "duplicate_application"
                );
                winner
            }
            (Err(error), Ok(())) => {
                assert!(matches!(
                    error.code,
                    "duplicate_application" | "store_unavailable"
                ));
                let winner = [expected_claim(&portal_source, &portal, "portal", None)];
                assert_claims_and_no_delivery(&store, &winner);
                assert_eq!(
                    mail_claim(root, &mail_source, &mail).unwrap_err().code,
                    "duplicate_application"
                );
                winner
            }
            results => panic!("expected one claim and one refusal: {results:?}"),
        };
        assert_claims_and_no_delivery(&store, &winner);
        assert!(
            crate::application_actions::prior_submission_sources(root)
                .unwrap()
                .is_empty()
        );
        assert_eq!(profile_entries(root), original_entries);
    }

    fn hold_mail_claim(rollback: bool) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = Store::new(root);
        store.write_history(|_| Ok(())).unwrap();
        let original_entries = profile_entries(root);
        assert_claims_and_no_delivery(&store, &[]);
        let journal = root.join("goal-agent.sqlite3-journal");
        assert_journal_gone(&journal);
        let mut mail_source = synthetic_source();
        mail_source.source = Some(crate::vacancies::Source {
            posting_id: Some("fixture-post".into()),
            source_id: None,
            source_name: None,
            source_kind: None,
            source_url: Some(FIXTURE_URL.into()),
            open_key: None,
            link_status: "verified".into(),
            availability: "observed".into(),
            freshness: None,
            observed_open_at: None,
            verified_open_at: Some(mail_source.observed_at.clone()),
            last_seen_at: None,
            published_at: None,
            active: None,
            source_enabled: None,
        });
        let mut portal_source = mail_source.clone();
        portal_source.goal_id = Uuid::new_v4().to_string();
        let mail = Uuid::new_v4().to_string();
        let portal = Uuid::new_v4().to_string();
        assert_ne!(mail_source.goal_id, portal_source.goal_id);
        assert_ne!(mail, portal);
        let winner = [expected_claim(
            &mail_source,
            &mail,
            "mail",
            Some(FIXTURE_URL),
        )];
        let write = |tx: &Transaction<'_>| {
            claim_application(
                root,
                tx,
                &mail_source,
                &mail,
                SubmissionChannel::Mail,
                Contact::FORM,
            )?;
            let journal_metadata = std::fs::symlink_metadata(&journal).unwrap();
            assert!(journal_metadata.is_file() && journal_metadata.len() > 0);
            assert_eq!(claim_rows_without_delivery(tx).unwrap(), winner);
            std::thread::scope(|threads| {
                let refused = threads.spawn(|| claim_portal(root, &portal_source, &portal));
                assert_eq!(
                    refused.join().unwrap().unwrap_err(),
                    AgentError::new("store_unavailable")
                );
            });
            assert!(std::fs::symlink_metadata(&journal).unwrap().is_file());
            assert_eq!(claim_rows_without_delivery(tx).unwrap(), winner);
            Ok(())
        };
        if rollback {
            let outcome = store.write_history_with_materials_commit(
                None,
                |tx, _| write(tx),
                |tx, _| {
                    tx.rollback()?;
                    Err(AgentError::new("fixture_rollback_completed"))
                },
            );
            assert_eq!(outcome.unwrap_err().code, "fixture_rollback_completed");
            assert_journal_gone(&journal);
            assert_claims_and_no_delivery(&store, &[]);
            claim_portal(root, &portal_source, &portal).unwrap();
            let winner = [expected_claim(
                &portal_source,
                &portal,
                "portal",
                Some(FIXTURE_URL),
            )];
            assert_claims_and_no_delivery(&store, &winner);
            assert_eq!(
                mail_claim(root, &mail_source, &mail).unwrap_err().code,
                "duplicate_application"
            );
            assert_claims_and_no_delivery(&store, &winner);
        } else {
            store.write_history(write).unwrap();
            assert_journal_gone(&journal);
            assert_claims_and_no_delivery(&store, &winner);
            assert_eq!(
                claim_portal(root, &portal_source, &portal)
                    .unwrap_err()
                    .code,
                "duplicate_application"
            );
            assert_claims_and_no_delivery(&store, &winner);
        }
        assert_journal_gone(&journal);
        assert!(
            crate::application_actions::prior_submission_sources(root)
                .unwrap()
                .is_empty()
        );
        assert_eq!(profile_entries(root), original_entries);
    }

    #[test]
    fn overlapping_portal_claim_is_unavailable_until_mail_commit() {
        hold_mail_claim(false);
    }

    #[test]
    fn overlapping_portal_claim_can_be_admitted_after_mail_rollback() {
        hold_mail_claim(true);
    }

    #[test]
    fn a_claim_fences_other_goals_and_channels_until_a_proven_pre_dispatch_refusal() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = Store::new(root);
        let source = synthetic_source();
        let mut other = source.clone();
        other.goal_id = Uuid::new_v4().to_string();
        let mail = Uuid::new_v4().to_string();
        let portal = Uuid::new_v4().to_string();
        store
            .write_history(|tx| {
                claim_application(
                    root,
                    tx,
                    &source,
                    &mail,
                    SubmissionChannel::Mail,
                    Contact::FORM,
                )
            })
            .unwrap();
        assert_eq!(
            claim_portal(root, &other, &portal).unwrap_err().code,
            "duplicate_application"
        );
        store
            .write_history(|tx| settle_mail(tx, &mail, false))
            .unwrap();
        claim_portal(root, &other, &portal).unwrap();
        confirm_portal(root, &portal).unwrap();
        assert_eq!(
            store
                .write_history(|tx| claim_application(
                    root,
                    tx,
                    &source,
                    &mail,
                    SubmissionChannel::Mail,
                    Contact::FORM
                ))
                .unwrap_err()
                .code,
            "duplicate_application"
        );
    }

    fn stage_synthetic_history(root: &Path, contact_only: bool) -> Value {
        use crate::career_history_drafts::HistoryDraftInput;

        let documents = DocumentStore::new(root);
        let mut rows = vec![
            json!({"url":"https://boards.greenhouse.io/tenant-a/jobs/42", "kind":"contact", "status":"reported"}),
        ];
        if !contact_only {
            rows.push(json!({"url":"https://boards.greenhouse.io/tenant-a/jobs/42", "kind":"application", "status":"uncertain"}));
            rows.push(json!({"url":"https://boards.greenhouse.io/tenant-a/jobs/43", "kind":"other", "status":"reported"}));
        }
        let input =
            inspect_history(json!({"version":1,"rows":rows}).to_string().into_bytes()).unwrap();
        let original = inspect_history_document("fixture.json", &input).unwrap();
        let metadata = original.metadata();
        let saved = documents
            .import(
                &original,
                &metadata.token,
                &metadata.content_digest,
                "history",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let mapping: HistoryMapping = serde_json::from_value(json!({
            "advertisedUrl":"url","outcome":"status","reportedValues":["reported"],"uncertainValues":["uncertain"],
            "recordKind":"kind","applicationValues":["application"],"contactValues":["contact"]
        })).unwrap();
        let batch = remap(
            root,
            &saved.file_version_id,
            &metadata.content_digest,
            &mapping,
        )
        .unwrap();
        let id = Uuid::new_v4().to_string();
        let drafts = HistoryDraftStore::new(root);
        drafts
            .save(HistoryDraftInput {
                operation_id: id.clone(),
                file_version_id: saved.file_version_id,
                content_digest: metadata.content_digest.clone(),
                mapping_digest: batch.mapping_digest,
                mapping,
                accepted_row_ids: batch.rows.iter().map(|row| row.row_id.clone()).collect(),
            })
            .unwrap();
        let input = |action, preview_token| DraftInput {
            version: 1,
            draft_id: id.clone(),
            action: Some(action),
            preview_token,
        };
        assert_eq!(
            manage_draft(root, input(DraftAction::Status, None), None, 10).unwrap()["status"],
            "draft_only"
        );
        let previous = manage_draft(root, input(DraftAction::Review, None), None, 10).unwrap();
        let latest = manage_draft(root, input(DraftAction::Review, None), None, 11).unwrap();
        assert_eq!(
            latest["rows"][0]["advertisedUrl"],
            "https://boards.greenhouse.io/tenant-a/jobs/42"
        );
        let prior_token = previous["previewToken"].as_str().unwrap().to_string();
        assert_eq!(
            manage_draft(root, input(DraftAction::Stage, Some(prior_token)), None, 12)
                .unwrap_err()
                .code,
            "history_review_changed"
        );
        let token = latest["previewToken"].as_str().unwrap().to_string();
        let receipt = manage_draft(
            root,
            input(DraftAction::Stage, Some(token.clone())),
            None,
            12,
        )
        .unwrap();
        assert_eq!(receipt["operationId"], id);
        assert_eq!(receipt["contacts"], 1);
        assert_eq!(
            receipt["identifiableApplications"],
            if contact_only { 0 } else { 1 }
        );
        assert_eq!(receipt["reviewRequired"], if contact_only { 0 } else { 1 });
        assert_eq!(
            manage_draft(root, input(DraftAction::Status, None), None, 13).unwrap(),
            receipt
        );
        assert_eq!(
            manage_draft(root, input(DraftAction::Stage, Some(token)), None, 13).unwrap(),
            receipt
        );
        receipt
    }

    #[test]
    fn saved_draft_rotates_the_review_and_holds_only_matching_publications() {
        for contact_only in [false, true] {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            stage_synthetic_history(root, contact_only);

            let source = |tenant: &str, posting: &str| crate::vacancy_assessment::EvidenceSource {
                goal_id: Uuid::new_v4().to_string(),
                goal_title: "Synthetic".into(),
                vacancy_id: Uuid::new_v4().to_string(),
                listing_id: posting.into(),
                listing_title: "Synthetic posting".into(),
                provider: "official_campaign".into(),
                posting_index: None,
                source: None,
                observed_at: "2026-01-01T00:00:00Z".into(),
                last_checked_at: None,
                reference_state: "observed".into(),
                advertised_type: None,
                browser_observation: None,
                official_source: Some(crate::vacancies::OfficialVacancySource {
                    authority: "greenhouse".into(),
                    tenant: tenant.into(),
                    posting_id: posting.into(),
                    verification_id: Uuid::new_v4(),
                    response_sha256: "a".repeat(64),
                    content_sha256: "b".repeat(64),
                    text_sha256: "c".repeat(64),
                }),
                manual_observation: None,
            };
            if contact_only {
                claim_portal(root, &source("tenant-a", "42"), &Uuid::new_v4().to_string()).unwrap();
            } else {
                let a = source("tenant-a", "42");
                let b = source("tenant-a", "42");
                assert_eq!(
                    claim_portal(root, &a, &Uuid::new_v4().to_string())
                        .unwrap_err()
                        .code,
                    "application_history_requires_review"
                );
                assert_eq!(
                    Store::new(root)
                        .write_history(|tx| claim_application(
                            root,
                            tx,
                            &b,
                            &Uuid::new_v4().to_string(),
                            SubmissionChannel::Mail,
                            Contact::FORM
                        ))
                        .unwrap_err()
                        .code,
                    "application_history_requires_review"
                );
                assert_eq!(
                    claim_portal(root, &source("tenant-a", "43"), &Uuid::new_v4().to_string())
                        .unwrap_err()
                        .code,
                    "application_history_requires_review"
                );
                claim_portal(root, &source("tenant-b", "42"), &Uuid::new_v4().to_string()).unwrap();
            }
        }
    }

    #[test]
    fn staged_history_is_read_by_a_new_process_after_the_writer_exits() {
        let exe = std::env::current_exe().unwrap();
        for contact_only in [false, true] {
            let profile = tempfile::tempdir().unwrap();
            for step in ["write", "read"] {
                let result = std::process::Command::new(&exe)
                    .args([
                        "--exact",
                        "goal_agent::history::tests::history_process_step",
                    ])
                    .env("KAREERO_HISTORY_PROCESS_ROOT", profile.path())
                    .env("KAREERO_HISTORY_PROCESS_STEP", step)
                    .env(
                        "KAREERO_HISTORY_PROCESS_CONTACT_ONLY",
                        if contact_only { "yes" } else { "no" },
                    )
                    .output()
                    .unwrap();
                assert!(
                    result.status.success(),
                    "history process {step}: {}",
                    String::from_utf8_lossy(&result.stdout)
                );
                assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
            }
        }
    }

    #[test]
    fn history_process_step() {
        let Some(root) = std::env::var_os("KAREERO_HISTORY_PROCESS_ROOT") else {
            return;
        };
        let root = Path::new(&root);
        let contact_only = std::env::var("KAREERO_HISTORY_PROCESS_CONTACT_ONLY").unwrap() == "yes";
        let marker = root.join("synthetic-history-receipt.json");
        match std::env::var("KAREERO_HISTORY_PROCESS_STEP")
            .unwrap()
            .as_str()
        {
            "write" => {
                let staged = stage_synthetic_history(root, contact_only);
                std::fs::write(marker, serde_json::to_vec(&staged).unwrap()).unwrap();
            }
            "read" => {
                let expected: Value =
                    serde_json::from_slice(&std::fs::read(marker).unwrap()).unwrap();
                let database = root.join("goal-agent.sqlite3");
                let before = sha_hex(&std::fs::read(&database).unwrap());
                let input = DraftInput {
                    version: 1,
                    draft_id: expected["draftId"].as_str().unwrap().into(),
                    action: Some(DraftAction::Status),
                    preview_token: None,
                };
                let cold = manage_draft(root, input, None, 14).unwrap();
                assert_eq!(cold, expected);
                assert_eq!(cold["contacts"], 1);
                assert_eq!(cold["accepted"], if contact_only { 1 } else { 3 });
                assert_eq!(
                    cold["identifiableApplications"],
                    if contact_only { 0 } else { 1 }
                );
                assert_eq!(cold["reviewRequired"], if contact_only { 0 } else { 1 });
                Store::new(root)
                    .read_history(|db| {
                        let check = |tenant: &str, posting: &str| {
                            let identity =
                                posting_key(&format!("greenhouse:{tenant}"), posting).unwrap();
                            let publication =
                                format!("https://job-boards.greenhouse.io/{tenant}/jobs/{posting}");
                            check_delivery(db, &identity, Some(&publication))
                        };
                        if contact_only {
                            check("tenant-a", "42").unwrap();
                        } else {
                            for posting in ["42", "43"] {
                                assert_eq!(
                                    check("tenant-a", posting).unwrap_err().code,
                                    "application_history_requires_review"
                                );
                            }
                        }
                        check("tenant-b", "42").unwrap();
                        let claims: i64 =
                            db.query_row("SELECT count(*) FROM submission_sources", [], |row| {
                                row.get(0)
                            })?;
                        assert_eq!(claims, 0);
                        Ok(())
                    })
                    .unwrap()
                    .unwrap();
                assert_eq!(before, sha_hex(&std::fs::read(database).unwrap()));
            }
            _ => panic!("invalid synthetic history process step"),
        }
    }

    #[test]
    fn reviewed_history_reopens_and_blocks_only_the_proven_application() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let documents = DocumentStore::new(root);
        let source = inspect_history(br#"{"version":1,"rows":[{"portal":"fixture","posting":"application","state":"sent","kind":"apply"},{"portal":"fixture","posting":"contact","state":"sent","kind":"message"}]}"#.to_vec()).unwrap();
        let doc = inspect_history_document("fixture.json", &source).unwrap();
        let meta = doc.metadata();
        let saved = documents
            .import(
                &doc,
                &meta.token,
                &meta.content_digest,
                "history",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let mapping: HistoryMapping = serde_json::from_value(json!({
            "sourceAuthority":"portal","postingId":"posting","outcome":"state","reportedValues":["sent"],"uncertainValues":[],
            "recordKind":"kind","applicationValues":["apply"],"contactValues":["message"],
        })).unwrap();
        let reviewed = review(
            root,
            ReviewInput {
                version: 1,
                file_version_id: saved.file_version_id.clone(),
                content_digest: meta.content_digest.clone(),
                mapping: mapping.clone(),
            },
            10,
        )
        .unwrap();
        let batch = &reviewed["batch"];
        let operation = Uuid::new_v4().to_string();
        let input = |ids: Vec<String>| ConfirmInput {
            version: 1,
            operation_id: operation.clone(),
            preview_token: reviewed["previewToken"].as_str().unwrap().into(),
            file_version_id: saved.file_version_id.clone(),
            content_digest: meta.content_digest.clone(),
            mapping_digest: batch["mappingDigest"].as_str().unwrap().into(),
            mapping: mapping.clone(),
            accepted_row_ids: ids,
        };
        let ids = batch["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value["rowId"].as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        let receipt = confirm(root, input(ids.clone()), 11).unwrap();
        assert_eq!(receipt["status"], "staged");
        assert_eq!(receipt["accepted"], 2);
        assert_eq!(receipt["contacts"], 1);
        assert_eq!(
            check(
                root,
                CheckInput {
                    version: 1,
                    operation_id: operation.clone()
                }
            )
            .unwrap(),
            receipt
        );
        assert_eq!(confirm(root, input(ids.clone()), 12).unwrap(), receipt);
        assert_eq!(
            confirm(root, input(vec![ids[0].clone()]), 12)
                .unwrap_err()
                .code,
            "request_conflict"
        );
        Store::new(root)
            .write_history(|tx| {
                let application = posting_key("fixture", "application").unwrap();
                let contact = posting_key("fixture", "contact").unwrap();
                assert_eq!(
                    check_delivery(tx, &application, None).unwrap_err().code,
                    "application_history_requires_review"
                );
                assert!(check_delivery(tx, &contact, None).is_ok());
                Ok(())
            })
            .unwrap();
    }
}
