//! Read-only activity for saved online search campaigns across the current workspace.
use super::*;
use crate::{
    career_document_db::{check_read_snapshot, open_initialized_read},
    goals::{ErrorCode, GoalSummary},
};
use tauri::{Manager, Runtime};

mod runs;
pub(super) use runs::{check_recorded, valid_record_key};

const PAGE_LIMIT: usize = 20;
const SCAN_LIMIT: usize = 256;
const EVIDENCE_LIMIT: i64 = 4 * 1024 * 1024;
const REQUEST_LIMIT: usize = 1024;
const REPLY_LIMIT: usize = 64 * 1024;
const MAX_REVISION: i64 = 9_007_199_254_740_991;

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Input {
    First {
        version: u8,
    },
    After {
        version: u8,
        #[serde(rename = "campaignId")]
        campaign: Uuid,
    },
    Before {
        version: u8,
        #[serde(rename = "campaignId")]
        campaign: Uuid,
    },
    Select {
        version: u8,
        #[serde(rename = "goalId")]
        goal: Uuid,
        #[serde(rename = "campaignId")]
        campaign: Uuid,
        revision: i64,
    },
    Runs {
        version: u8,
        #[serde(rename = "goalId")]
        goal: Uuid,
        #[serde(rename = "campaignId")]
        campaign: Uuid,
        revision: i64,
        group: runs::Group,
        cursor: Option<runs::Cursor>,
    },
    RunResults {
        version: u8,
        #[serde(rename = "goalId")]
        goal: Uuid,
        #[serde(rename = "campaignId")]
        campaign: Uuid,
        revision: i64,
        #[serde(rename = "operationId")]
        operation: Uuid,
        #[serde(rename = "recordKey")]
        record_key: String,
    },
}

#[derive(Clone, Copy)]
enum Failure {
    Stale,
    Unavailable,
}

type ActivityResult<T> = std::result::Result<T, Failure>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Reply {
    version: u8,
    #[serde(flatten)]
    status: ReplyStatus,
}

#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum ReplyStatus {
    Page {
        checked_at: i64,
        has_previous: bool,
        has_next: bool,
        rows: Vec<Row>,
    },
    Selection {
        checked_at: i64,
        row: Box<Row>,
    },
    Runs {
        checked_at: i64,
        row: Box<Row>,
        group: runs::Group,
        has_previous: bool,
        has_next: bool,
        runs: Vec<runs::Run>,
    },
    RunResults {
        checked_at: i64,
        row: Box<Row>,
        run: runs::Run,
        candidates: Vec<runs::Candidate>,
    },
    Stale,
    Unavailable,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    goal: GoalSummary,
    campaign_id: Uuid,
    revision: i64,
    query: String,
    interval_minutes: u16,
    next_due: i64,
    expires_at: i64,
    used: u8,
    max_runs: u8,
    background_enabled: bool,
    paused: bool,
    revoked: bool,
    unresolved_current: bool,
    unresolved_earlier: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    paused_after_lost_replies: bool,
    last: Last,
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum Last {
    None,
    Unavailable,
    Attempt {
        revision: i64,
        started_at: i64,
        outcome: Outcome,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Completed,
    Partial,
    Rejected,
    Unavailable,
    NotSent,
    InvalidResponse,
    Uncertain,
}

impl Outcome {
    fn from_evidence(status: &str, evidence: &Evidence) -> Option<Self> {
        Some(match evidence.outcome(status) {
            "completed" => Self::Completed,
            "partial" => Self::Partial,
            "rejected" => Self::Rejected,
            "unavailable" => Self::Unavailable,
            "not_sent" => Self::NotSent,
            "invalid_response" => Self::InvalidResponse,
            "uncertain" => Self::Uncertain,
            _ => return None,
        })
    }
}

fn unavailable<T>(_: T) -> Failure {
    Failure::Unavailable
}

pub(super) fn valid_revision(value: i64) -> bool {
    (1..=MAX_REVISION).contains(&value)
}

fn valid_seconds(value: i64) -> bool {
    (0..=253_402_300_799).contains(&value)
}

pub(super) fn canonical_id(value: Uuid) -> bool {
    value.get_version_num() == 4 && value.get_variant() == uuid::Variant::RFC4122
}

fn bounded(value: &impl Serialize, size: usize) -> bool {
    serde_json::to_writer(vec![0; size].as_mut_slice(), value).is_ok()
}

fn parse(window: &str, envelope: &Value) -> Option<Input> {
    let object = envelope.as_object()?;
    if window != "main" || object.len() != 1 || !bounded(envelope, REQUEST_LIMIT) {
        return None;
    }
    let raw = object.get("input")?;
    let input: Input = serde_json::from_value(raw.clone()).ok()?;
    if serde_json::to_value(&input).ok()?.ne(raw) {
        return None;
    }
    let valid = match &input {
        Input::First { version } => *version == 1,
        Input::After { version, campaign } | Input::Before { version, campaign } => {
            *version == 1 && canonical_id(*campaign)
        }
        Input::Select {
            version,
            goal,
            campaign,
            revision,
        }
        | Input::Runs {
            version,
            goal,
            campaign,
            revision,
            ..
        }
        | Input::RunResults {
            version,
            goal,
            campaign,
            revision,
            ..
        } => {
            *version == 1
                && canonical_id(*goal)
                && canonical_id(*campaign)
                && valid_revision(*revision)
                && match &input {
                    Input::Runs { cursor, .. } => {
                        cursor.as_ref().is_none_or(runs::Cursor::canonical)
                    }
                    Input::RunResults {
                        operation,
                        record_key,
                        ..
                    } => canonical_id(*operation) && runs::valid_record_key(record_key),
                    _ => true,
                }
        }
    };
    valid.then_some(input)
}

fn campaign_absent(root: &Path) -> ActivityResult<bool> {
    use std::io::ErrorKind;
    if !directory_exists(root).map_err(unavailable)? {
        return Ok(true);
    }
    let path = root.join(FILE);
    match fs::symlink_metadata(&path) {
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(_) => return Err(Failure::Unavailable),
    }
    for suffix in ["-wal", "-shm", "-journal"] {
        if !matches!(
            fs::symlink_metadata(root.join(format!("{FILE}{suffix}"))),
            Err(error) if error.kind() == ErrorKind::NotFound
        ) {
            return Err(Failure::Unavailable);
        }
    }
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
        _ => Err(Failure::Unavailable),
    }
}

struct PlanRow {
    id: Uuid,
    revision: i64,
    plan: Plan,
    next_due: i64,
    used: u8,
}

fn plan_row(row: &rusqlite::Row<'_>) -> ActivityResult<PlanRow> {
    let key: String = row.get(0).map_err(unavailable)?;
    let id = Uuid::parse_str(&key).map_err(unavailable)?;
    let revision = row.get(1).map_err(unavailable)?;
    let raw: String = row.get(2).map_err(unavailable)?;
    let plan: Plan = stored(&raw).map_err(unavailable)?;
    let next_due = row.get(3).map_err(unavailable)?;
    let used = row.get(4).map_err(unavailable)?;
    if !canonical_id(id)
        || id.to_string() != key
        || !valid_revision(revision)
        || !valid_seconds(next_due)
        || !valid_seconds(plan.expires_at)
        || used > plan.max_runs
        || ![plan.goal_id, plan.connection_id, plan.connection_generation]
            .into_iter()
            .all(canonical_id)
    {
        return Err(Failure::Unavailable);
    }
    let (_, _, _, normalized) = super::plan(Review {
        version: 1,
        request_id: id,
        campaign_id: id,
        expected_revision: revision - 1,
        goal_id: plan.goal_id,
        connection_id: plan.connection_id,
        connection_generation: plan.connection_generation,
        query: plan.query.clone(),
        allowed_domains: plan.allowed_domains.clone(),
        max_candidates: plan.max_candidates,
        interval_minutes: plan.interval_minutes,
        max_runs: plan.max_runs,
        expires_at: plan.expires_at,
        matching: plan.matching.clone(),
        search_budget: plan.search_budget,
        source_policy: plan.source_policy,
    })
    .map_err(unavailable)?;
    if normalized != plan {
        return Err(Failure::Unavailable);
    }
    Ok(PlanRow {
        id,
        revision,
        plan,
        next_due,
        used,
    })
}

struct Page {
    plans: Vec<PlanRow>,
    has_previous: bool,
    has_next: bool,
}

const COLUMNS: &str = "SELECT
    CASE WHEN length(CAST(id AS BLOB))=36 THEN id END,revision,
    CASE WHEN length(CAST(plan AS BLOB)) BETWEEN 1 AND 32768 THEN plan END,next_due,used
    FROM campaigns";

fn page(tx: &Transaction<'_>, request: &Input) -> ActivityResult<Page> {
    let (anchor, reverse) = match *request {
        Input::First { .. } => (None, false),
        Input::After { campaign, .. } => (Some(campaign.to_string()), false),
        Input::Before { campaign, .. } => (Some(campaign.to_string()), true),
        Input::Select { .. } | Input::Runs { .. } | Input::RunResults { .. } => {
            return Err(Failure::Unavailable);
        }
    };
    if let Some(key) = &anchor {
        let exists = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM campaigns WHERE id=?1)",
                [key],
                |r| r.get::<_, bool>(0),
            )
            .map_err(unavailable)?;
        if !exists {
            return Err(Failure::Stale);
        }
    }
    let clause = match (&anchor, reverse) {
        (None, _) => "ORDER BY id",
        (Some(_), true) => "WHERE id<?1 ORDER BY id DESC",
        (Some(_), false) => "WHERE id>?1 ORDER BY id",
    };
    let mut statement = tx
        .prepare(&format!("{COLUMNS} {clause} LIMIT 21"))
        .map_err(unavailable)?;
    let mut result = statement
        .query(rusqlite::params_from_iter(anchor.as_ref()))
        .map_err(unavailable)?;
    let mut plans = Vec::with_capacity(PAGE_LIMIT);
    let mut extra = false;
    while let Some(record) = result.next().map_err(unavailable)? {
        let plan = plan_row(record)?;
        if plans.len() == PAGE_LIMIT {
            extra = true;
            break;
        }
        plans.push(plan);
    }
    if anchor.is_some() && plans.is_empty() {
        return Err(Failure::Stale);
    }
    if reverse {
        plans.reverse();
    }
    let (has_previous, has_next) = if reverse {
        (extra, true)
    } else {
        (anchor.is_some(), extra)
    };
    Ok(Page {
        plans,
        has_previous,
        has_next,
    })
}

fn exact_plan(
    tx: &Transaction<'_>,
    goal: Uuid,
    campaign: Uuid,
    revision: i64,
) -> ActivityResult<PlanRow> {
    let mut statement = tx
        .prepare(&format!("{COLUMNS} WHERE id=?1"))
        .map_err(unavailable)?;
    let mut rows = statement
        .query([campaign.to_string()])
        .map_err(unavailable)?;
    let plan = plan_row(rows.next().map_err(unavailable)?.ok_or(Failure::Stale)?)?;
    if plan.plan.goal_id != goal || plan.revision != revision || plan.id != campaign {
        return Err(Failure::Stale);
    }
    Ok(plan)
}

fn activity_controls(
    tx: &Transaction<'_>,
    campaign: &str,
    revision: i64,
) -> ActivityResult<worker::Settings> {
    let schema = worker::version(tx).map_err(unavailable)?;
    if schema >= 2 {
        let control: Option<(i64, i64, i64, i64)> = tx.query_row(
            "SELECT plan_revision,revision,background_enabled,paused FROM campaign_controls WHERE campaign=?1",
            [campaign], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).optional().map_err(unavailable)?;
        if control.is_some_and(|(plan, number, background, paused)| {
            !(1..=revision).contains(&plan)
                || !valid_revision(number)
                || !(0..=1).contains(&background)
                || !(0..=1).contains(&paused)
        }) {
            return Err(Failure::Unavailable);
        }
    }
    if schema == 3 && tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM campaign_revocations WHERE campaign=?1 AND plan_revision>?2)",
        params![campaign, revision], |r| r.get::<_, bool>(0),
    ).map_err(unavailable)? {
        return Err(Failure::Unavailable);
    }
    let settings = worker::settings(tx, campaign, revision).map_err(unavailable)?;
    if settings.revoked
        && (settings.background_enabled || !settings.paused || settings.control_revision == 0)
    {
        return Err(Failure::Unavailable);
    }
    Ok(settings)
}

fn unresolved(tx: &Transaction<'_>, campaign: &str, revision: i64) -> ActivityResult<(bool, bool)> {
    let (current, earlier, invalid) = tx.query_row(
        "SELECT
           EXISTS(SELECT 1 FROM attempts INDEXED BY open_attempts
                  WHERE campaign=?1 AND status IN ('claimed','uncertain') AND revision=?2),
           EXISTS(SELECT 1 FROM attempts INDEXED BY open_attempts
                  WHERE campaign=?1 AND status IN ('claimed','uncertain') AND revision BETWEEN 1 AND ?2-1),
           EXISTS(SELECT 1 FROM attempts INDEXED BY open_attempts
                  WHERE campaign=?1 AND status IN ('claimed','uncertain') AND revision NOT BETWEEN 1 AND ?2)",
        params![campaign, revision], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, bool>(2)?)),
    ).map_err(unavailable)?;
    if invalid {
        return Err(Failure::Unavailable);
    }
    Ok((current, earlier))
}

fn last_attempt(
    tx: &Transaction<'_>,
    campaign: &str,
    plan_revision: i64,
    checked_at: i64,
    (current, earlier): (bool, bool),
) -> ActivityResult<Last> {
    // The existing unique index on campaign, revision and due bounds the walk.
    // Latest by start time is only known when this metadata walk is complete.
    let mut statement = tx
        .prepare(
            "SELECT rowid,revision,started,
                CASE WHEN length(CAST(status AS BLOB)) BETWEEN 1 AND 16 THEN status END
         FROM attempts WHERE campaign=?1 ORDER BY revision,due LIMIT ?2",
        )
        .map_err(unavailable)?;
    let mut rows = statement
        .query(params![campaign, (SCAN_LIMIT + 1) as i64])
        .map_err(unavailable)?;
    let mut latest = None;
    let mut unknown = false;
    let mut seen = 0;
    while let Some(row) = rows.next().map_err(unavailable)? {
        if seen == SCAN_LIMIT {
            return Ok(Last::Unavailable);
        }
        seen += 1;
        let rowid: i64 = row.get(0).map_err(unavailable)?;
        let revision: i64 = row.get(1).map_err(unavailable)?;
        let started: i64 = row.get(2).map_err(unavailable)?;
        let status: String = row.get(3).map_err(unavailable)?;
        if !matches!(
            status.as_str(),
            "claimed" | "uncertain" | "completed" | "unavailable" | "invalid_response"
        ) {
            return Err(Failure::Unavailable);
        }
        if !(1..=plan_revision).contains(&revision) || !(0..=checked_at).contains(&started) {
            unknown = true;
        }
        if latest
            .as_ref()
            .is_none_or(|(time, id, _, _)| (started, rowid) > (*time, *id))
        {
            latest = Some((started, rowid, revision, status));
        }
    }
    if unknown {
        return Ok(Last::Unavailable);
    }
    let Some((started_at, rowid, revision, status)) = latest else {
        return if current || earlier {
            Err(Failure::Unavailable)
        } else {
            Ok(Last::None)
        };
    };
    if matches!(status.as_str(), "claimed" | "uncertain")
        && (revision == plan_revision && !current || revision < plan_revision && !earlier)
    {
        return Err(Failure::Unavailable);
    }
    let raw: Option<String> = tx
        .query_row(
            "SELECT CASE WHEN length(CAST(evidence AS BLOB)) BETWEEN 1 AND ?3 THEN evidence END
         FROM attempts WHERE campaign=?1 AND rowid=?2",
            params![campaign, rowid, EVIDENCE_LIMIT],
            |r| r.get(0),
        )
        .map_err(unavailable)?;
    let Some(evidence) = raw.as_deref().and_then(|raw| stored::<Evidence>(raw).ok()) else {
        return Ok(Last::Unavailable);
    };
    let Some(outcome) = Outcome::from_evidence(&status, &evidence) else {
        return Ok(Last::Unavailable);
    };
    Ok(Last::Attempt {
        revision,
        started_at,
        outcome,
    })
}

fn check_debits(
    tx: &Transaction<'_>,
    campaign: &str,
    revision: i64,
    used: u8,
) -> ActivityResult<()> {
    // Every current attempt debits this revision in the same writer transaction,
    // and one which sent nothing gives the run back with its result.
    // The existing unique index bounds this check even when older history overflows.
    let recorded: i64 = tx
        .query_row(
            "SELECT count(*) FROM (
            SELECT 1 FROM attempts WHERE campaign=?1 AND revision=?2
            AND CASE WHEN json_valid(evidence) THEN json_extract(evidence,'$.notSentSinceDue') END IS NULL
            LIMIT ?3
         )",
            params![campaign, revision, i64::from(used) + 1],
            |r| r.get(0),
        )
        .map_err(unavailable)?;
    if recorded != i64::from(used) {
        return Err(Failure::Unavailable);
    }
    Ok(())
}

fn project_row(
    tx: &Transaction<'_>,
    raw: PlanRow,
    goal: GoalSummary,
    checked_at: i64,
) -> ActivityResult<Row> {
    let PlanRow {
        id,
        revision,
        plan,
        next_due,
        used,
    } = raw;
    let campaign = id.to_string();
    let controls = activity_controls(tx, &campaign, revision)?;
    check_debits(tx, &campaign, revision, used)?;
    let (unresolved_current, unresolved_earlier) = unresolved(tx, &campaign, revision)?;
    let paused_after_lost_replies = controls.paused
        && !controls.revoked
        && worker::paused_after_losses(tx, &campaign, revision).map_err(unavailable)?;
    let last = last_attempt(
        tx,
        &campaign,
        revision,
        checked_at,
        (unresolved_current, unresolved_earlier),
    )?;
    Ok(Row {
        goal,
        campaign_id: id,
        revision,
        query: plan.query,
        interval_minutes: plan.interval_minutes,
        next_due,
        expires_at: plan.expires_at,
        used,
        max_runs: plan.max_runs,
        background_enabled: controls.background_enabled,
        paused: controls.paused,
        revoked: controls.revoked,
        unresolved_current,
        unresolved_earlier,
        paused_after_lost_replies,
        last,
    })
}

fn read_existing(
    root: &Path,
    input: Input,
    clock: impl FnOnce() -> i64,
    before_final: impl FnOnce(),
) -> ActivityResult<Reply> {
    let (mut db, campaign) = open_initialized_read(root, FILE).map_err(unavailable)?;
    let tx = db.transaction().map_err(unavailable)?;
    validate_campaign_store(&tx).map_err(unavailable)?;
    let selected = match &input {
        Input::Select {
            goal,
            campaign,
            revision,
            ..
        }
        | Input::Runs {
            goal,
            campaign,
            revision,
            ..
        }
        | Input::RunResults {
            goal,
            campaign,
            revision,
            ..
        } => Some((*goal, *campaign, *revision)),
        _ => None,
    };
    let Page {
        plans,
        has_previous,
        has_next,
    } = match selected {
        Some((goal, campaign, revision)) => Page {
            plans: vec![exact_plan(&tx, goal, campaign, revision)?],
            has_previous: false,
            has_next: false,
        },
        None => page(&tx, &input)?,
    };
    // The first query has now fixed the SQLite snapshot. A worker that committed
    // before that query must not look newer than a clock taken before opening.
    let checked_at = check_time(clock)?;
    let check_campaign = || check_read_snapshot(&campaign, root, FILE).map_err(unavailable);
    check_campaign()?;
    let reply = if plans.is_empty() {
        before_final();
        Reply {
            version: 1,
            status: ReplyStatus::Page {
                checked_at,
                has_previous,
                has_next,
                rows: Vec::new(),
            },
        }
    } else {
        let ids = plans
            .iter()
            .map(|plan| plan.plan.goal_id.to_string())
            .collect::<Vec<_>>();
        GoalStore::new(root).with_activity_goal_summaries(
            &ids,
            |goals| {
                let rows = plans
                    .into_iter()
                    .zip(goals)
                    .map(|(plan, goal)| project_row(&tx, plan, goal, checked_at))
                    .collect::<ActivityResult<Vec<_>>>()?;
                let status = if selected.is_some() {
                    let [row]: [Row; 1] = rows.try_into().map_err(unavailable)?;
                    match &input {
                        Input::Select { .. } => ReplyStatus::Selection {
                            checked_at,
                            row: Box::new(row),
                        },
                        Input::Runs { group, cursor, .. } => {
                            runs::list(&tx, checked_at, row, *group, cursor.as_ref())?
                        }
                        Input::RunResults {
                            operation,
                            record_key,
                            ..
                        } => runs::results(&tx, checked_at, row, *operation, record_key)?,
                        _ => return Err(Failure::Unavailable),
                    }
                } else {
                    ReplyStatus::Page {
                        checked_at,
                        has_previous,
                        has_next,
                        rows,
                    }
                };
                let reply = Reply { version: 1, status };
                if !bounded(&reply, REPLY_LIMIT) {
                    return Err(Failure::Unavailable);
                }
                before_final();
                check_campaign()?;
                Ok(reply)
            },
            |error| {
                if selected.is_some() && error.code == ErrorCode::GoalNotFound {
                    Failure::Stale
                } else {
                    Failure::Unavailable
                }
            },
        )?
    };
    check_campaign()?;
    tx.commit().map_err(unavailable)?;
    check_campaign()?;
    Ok(reply)
}

fn check_time(clock: impl FnOnce() -> i64) -> ActivityResult<i64> {
    let checked_at = clock();
    valid_seconds(checked_at)
        .then_some(checked_at)
        .ok_or(Failure::Unavailable)
}

fn read_activity(
    root: &Path,
    input: Input,
    clock: impl FnOnce() -> i64,
    before_final: impl FnOnce(),
) -> Reply {
    let result = campaign_absent(root).and_then(|absent| {
        if !absent {
            return read_existing(root, input, clock, before_final);
        }
        if !matches!(input, Input::First { .. }) {
            return Err(Failure::Stale);
        }
        let checked_at = check_time(clock)?;
        before_final();
        if !campaign_absent(root)? {
            return Err(Failure::Unavailable);
        }
        Ok(Reply {
            version: 1,
            status: ReplyStatus::Page {
                checked_at,
                has_previous: false,
                has_next: false,
                rows: Vec::new(),
            },
        })
    });
    result.unwrap_or_else(|failure| Reply {
        version: 1,
        status: match failure {
            Failure::Stale => ReplyStatus::Stale,
            Failure::Unavailable => ReplyStatus::Unavailable,
        },
    })
}

fn unavailable_reply() -> Reply {
    Reply {
        version: 1,
        status: ReplyStatus::Unavailable,
    }
}

#[tauri::command]
pub(crate) async fn read_campaign_activity<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    request: tauri::ipc::Request<'_>,
) -> Result<Reply> {
    let tauri::ipc::InvokeBody::Json(envelope) = request.body() else {
        return Ok(unavailable_reply());
    };
    let Some(input) = parse(window.label(), envelope) else {
        return Ok(unavailable_reply());
    };
    let Ok(root) = window.path().app_local_data_dir() else {
        return Ok(unavailable_reply());
    };
    Ok(
        tauri::async_runtime::spawn_blocking(move || read_activity(&root, input, now, || {}))
            .await
            .unwrap_or_else(|_| unavailable_reply()),
    )
}

#[cfg(test)]
pub(super) fn read_fixture(
    root: &Path,
    window: &str,
    envelope: &Value,
    checked_at: i64,
    before_final: impl FnOnce(),
) -> Reply {
    parse(window, envelope).map_or_else(unavailable_reply, |input| {
        read_activity(root, input, || checked_at, before_final)
    })
}
