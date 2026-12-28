//! Bounded, read-only keysets and exact saved-result projection for one campaign.
use super::*;

const RUN_LIMIT: usize = 5;
const CANDIDATE_LIMIT: usize = 20;

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Group {
    All,
    Unconfirmed,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Direction {
    Previous,
    Next,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Cursor {
    direction: Direction,
    operation_id: Uuid,
}

impl Cursor {
    pub(super) fn canonical(&self) -> bool {
        canonical_id(self.operation_id)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Run {
    operation_id: Uuid,
    revision: i64,
    due: i64,
    started_at: i64,
    outcome: Outcome,
    candidate_count: Option<usize>,
    record_key: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Candidate {
    title: String,
    domain: String,
}

struct Attempt {
    rowid: i64,
    operation: Uuid,
    revision: i64,
    due: i64,
    started: i64,
    status: String,
}

type Metadata = (i64, String, i64, i64, i64, String);
const METADATA: &str = "rowid,
    CASE WHEN length(CAST(id AS BLOB))=36 THEN id END,revision,due,started,
    CASE WHEN length(CAST(status AS BLOB)) BETWEEN 1 AND 16 THEN status END";
const OPEN: &str = "AND status IN ('claimed','uncertain')";

fn metadata(row: &rusqlite::Row<'_>) -> rusqlite::Result<Metadata> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
    ))
}

impl Attempt {
    fn validate(raw: Metadata, revision: i64, checked_at: i64) -> ActivityResult<Self> {
        let (rowid, id, revision_found, due, started, status) = raw;
        let operation = Uuid::parse_str(&id).map_err(unavailable)?;
        if !canonical_id(operation)
            || operation.to_string() != id
            || !(1..=revision).contains(&revision_found)
            || !valid_seconds(due)
            || !(due..=checked_at).contains(&started)
            || !matches!(
                status.as_str(),
                "claimed" | "uncertain" | "completed" | "unavailable" | "invalid_response"
            )
        {
            return Err(Failure::Unavailable);
        }
        Ok(Self {
            rowid,
            operation,
            revision: revision_found,
            due,
            started,
            status,
        })
    }
}

pub(in crate::campaign) fn valid_record_key(input: &str) -> bool {
    input.len() == 64
        && input
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn exact(
    tx: &Transaction<'_>,
    campaign: Uuid,
    revision: i64,
    group: Group,
    operation: Uuid,
    checked_at: i64,
) -> ActivityResult<Attempt> {
    let scope = if group == Group::Unconfirmed {
        OPEN
    } else {
        ""
    };
    let found = tx
        .query_row(
            &format!("SELECT {METADATA} FROM attempts WHERE id=?1 AND campaign=?2 {scope}"),
            params![operation.to_string(), campaign.to_string()],
            metadata,
        )
        .optional()
        .map_err(unavailable)?
        .ok_or(Failure::Stale)?;
    Attempt::validate(found, revision, checked_at)
}

// Use the caller's candidate transaction, including during child admission.
// The activity key describes the full stored evidence, not the displayed labels.
pub(in crate::campaign) fn check_recorded(
    tx: &Transaction<'_>,
    goal: Uuid,
    scope: advance::Occurrence,
    checked_at: i64,
    key: &str,
) -> Result<()> {
    let campaign = scope.campaign_id;
    let revision = scope.expected_revision;
    let plan = exact_plan(tx, goal, campaign, revision).map_err(|_| Error::StaleRevision)?;
    let id = campaign.to_string();
    check_debits(tx, &id, revision, plan.used).map_err(|_| Error::StoreUnavailable)?;
    let settings = activity_controls(tx, &id, revision).map_err(|_| Error::StoreUnavailable)?;
    if settings.paused
        || settings.revoked
        || !valid_seconds(checked_at)
        || checked_at >= plan.plan.expires_at
    {
        return Err(Error::ReviewUnavailable);
    }
    if unresolved(tx, &id, revision).map_err(|_| Error::StoreUnavailable)? != (false, false) {
        return Err(Error::UncertainAttempt);
    }
    let attempt = exact(
        tx,
        campaign,
        revision,
        Group::All,
        scope.operation_id,
        checked_at,
    )
    .map_err(|_| Error::StaleOccurrence)?;
    if attempt.revision != revision || attempt.status != "completed" {
        return Err(Error::StaleOccurrence);
    }
    let (run, _) = read_run(tx, campaign, attempt).map_err(|_| Error::ReviewUnavailable)?;
    if run.record_key.as_deref() != Some(key) {
        return Err(Error::StaleEvidence);
    }
    if !matches!(run.outcome, Outcome::Completed | Outcome::Partial)
        || !matches!(run.candidate_count, Some(1..=CANDIDATE_LIMIT))
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(())
}

fn candidates(evidence: Evidence, status: &str) -> ActivityResult<Option<Vec<Candidate>>> {
    if status != "completed" {
        if !evidence.leads.is_empty()
            || !evidence.postings.is_empty()
            || evidence.partial.is_some()
            || evidence.model.is_some()
            || evidence.usage.is_some()
            || status != "unavailable" && evidence.rejection.is_some()
            || status != "invalid_response"
                && (evidence.lead_rejection.is_some() || evidence.discovery_diagnostic.is_some())
        {
            return Err(Failure::Unavailable);
        }
        return Ok(None);
    }
    if evidence.rejection.is_some() || evidence.lead_rejection.is_some() {
        return Err(Failure::Unavailable);
    }
    if evidence.prior_response_rejection().is_some() {
        // Earlier unverified responses preserve their recorded outcome only.
        return Ok(None);
    }
    if evidence.model.is_none() || evidence.leads.len() > CANDIDATE_LIMIT {
        return Err(Failure::Unavailable);
    }
    let mut sources = std::collections::BTreeSet::new();
    evidence
        .leads
        .into_iter()
        .map(|lead| {
            if lead.title.trim().is_empty()
                || lead.title.len() > 512
                || lead.title.chars().any(char::is_control)
                || lead.source_url.len() > 2048
                || lead.source_url.trim() != lead.source_url
                || lead.source_url.chars().any(char::is_control)
            {
                return Err(Failure::Unavailable);
            }
            let url = reqwest::Url::parse(&lead.source_url).map_err(unavailable)?;
            let host = url.host_str().ok_or(Failure::Unavailable)?;
            if url.scheme() != "https"
                || !url.username().is_empty()
                || url.password().is_some()
                || url.port().is_some()
                || !domain(host)
                || host == "home.arpa"
                || host.ends_with(".home.arpa")
                || !sources.insert(url.as_str().to_owned())
            {
                return Err(Failure::Unavailable);
            }
            Ok(Candidate {
                title: lead.title,
                domain: host.to_owned(),
            })
        })
        .collect::<ActivityResult<Vec<_>>>()
        .map(Some)
}

fn read_run(
    tx: &Transaction<'_>,
    campaign: Uuid,
    attempt: Attempt,
) -> ActivityResult<(Run, Option<Vec<Candidate>>)> {
    let raw: String = tx
        .query_row(
            "SELECT CASE WHEN length(CAST(evidence AS BLOB)) BETWEEN 1 AND ?3 THEN evidence END
         FROM attempts WHERE campaign=?1 AND rowid=?2",
            params![campaign.to_string(), attempt.rowid, EVIDENCE_LIMIT],
            |r| r.get(0),
        )
        .map_err(unavailable)?;
    let evidence: Evidence = stored(&raw).map_err(unavailable)?;
    let outcome = Outcome::from_evidence(&attempt.status, &evidence).ok_or(Failure::Unavailable)?;
    let candidates = candidates(evidence, &attempt.status)?;
    let record_key = candidates
        .as_ref()
        .map(|_| {
            let evidence_key = format!("{:x}", Sha256::digest(raw.as_bytes()));
            digest(&(
                "campaign-activity-run-v1",
                campaign,
                attempt.operation,
                attempt.revision,
                attempt.due,
                attempt.started,
                &attempt.status,
                evidence_key,
            ))
            .map_err(unavailable)
        })
        .transpose()?;
    Ok((
        Run {
            operation_id: attempt.operation,
            revision: attempt.revision,
            due: attempt.due,
            started_at: attempt.started,
            outcome,
            candidate_count: candidates.as_ref().map(Vec::len),
            record_key,
        },
        candidates,
    ))
}

pub(super) fn list(
    tx: &Transaction<'_>,
    checked_at: i64,
    row: Row,
    group: Group,
    cursor: Option<&Cursor>,
) -> ActivityResult<ReplyStatus> {
    let anchor = cursor
        .map(|cursor| {
            exact(
                tx,
                row.campaign_id,
                row.revision,
                group,
                cursor.operation_id,
                checked_at,
            )
        })
        .transpose()?;
    let reverse = cursor.is_some_and(|cursor| cursor.direction == Direction::Previous);
    let order = if reverse { "ASC" } else { "DESC" };
    let compare = if reverse { ">" } else { "<" };
    let (index, scope, sort, edge) = match group {
        Group::All => (
            "",
            "",
            format!("revision {order},due {order}"),
            format!("AND (revision,due){compare}(?2,?3)"),
        ),
        Group::Unconfirmed => (
            "INDEXED BY open_attempts",
            OPEN,
            format!("rowid {order}"),
            format!("AND rowid{compare}?2"),
        ),
    };
    let anchored_edge = if anchor.is_some() { edge.as_str() } else { "" };
    let sql = format!(
        "SELECT {METADATA} FROM attempts {index} WHERE campaign=?1 {scope} {anchored_edge}
         ORDER BY {sort} LIMIT {limit}",
        limit = RUN_LIMIT + 1,
    );
    let mut statement = tx.prepare(&sql).map_err(unavailable)?;
    let campaign = row.campaign_id.to_string();
    let mut query = match (&anchor, group) {
        (None, _) => statement.query([&campaign]),
        (Some(anchor), Group::All) => {
            statement.query(params![campaign, anchor.revision, anchor.due])
        }
        (Some(anchor), Group::Unconfirmed) => statement.query(params![campaign, anchor.rowid]),
    }
    .map_err(unavailable)?;

    let mut runs = Vec::with_capacity(RUN_LIMIT);
    let mut more = false;
    while let Some(found) = query.next().map_err(unavailable)? {
        let attempt = Attempt::validate(
            metadata(found).map_err(unavailable)?,
            row.revision,
            checked_at,
        )?;
        if runs.len() == RUN_LIMIT {
            more = true;
            break;
        }
        runs.push(read_run(tx, row.campaign_id, attempt)?.0);
    }
    if runs.is_empty() && anchor.is_some() {
        return Err(Failure::Stale);
    }
    if group == Group::Unconfirmed
        && anchor.is_none()
        && runs.is_empty() == (row.unresolved_current || row.unresolved_earlier)
    {
        return Err(Failure::Unavailable);
    }
    if reverse {
        runs.reverse();
    }
    let (has_previous, has_next) = if reverse {
        (more, true)
    } else {
        (anchor.is_some(), more)
    };
    Ok(ReplyStatus::Runs {
        checked_at,
        row: Box::new(row),
        group,
        has_previous,
        has_next,
        runs,
    })
}

pub(super) fn results(
    tx: &Transaction<'_>,
    checked_at: i64,
    row: Row,
    operation: Uuid,
    record_key: &str,
) -> ActivityResult<ReplyStatus> {
    let selected = exact(
        tx,
        row.campaign_id,
        row.revision,
        Group::All,
        operation,
        checked_at,
    )?;
    let (run, candidates) = read_run(tx, row.campaign_id, selected)?;
    if run.record_key.as_deref() != Some(record_key) {
        return Err(Failure::Stale);
    }
    let candidates = candidates.ok_or(Failure::Unavailable)?;
    Ok(ReplyStatus::RunResults {
        checked_at,
        row: Box::new(row),
        run,
        candidates,
    })
}
