use super::worker_report::{self, Keeper, Passing};
use super::*;
use crate::goal_agent::gmail_mandate;
use crate::goals::ErrorCode;
use crate::profile_fact_store::ProfileFactStore;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Manager;

pub(super) const CONTROL_SCHEMA: &str = "CREATE TABLE campaign_controls(campaign TEXT PRIMARY KEY REFERENCES campaigns(id), plan_revision INTEGER NOT NULL, revision INTEGER NOT NULL CHECK(revision>0), background_enabled INTEGER NOT NULL CHECK(background_enabled IN (0,1)), paused INTEGER NOT NULL CHECK(paused IN (0,1))) STRICT";

pub(super) const REVOCATION_SCHEMA: &str = "CREATE TABLE campaign_revocations(campaign TEXT NOT NULL REFERENCES campaigns(id), plan_revision INTEGER NOT NULL CHECK(plan_revision>0), PRIMARY KEY(campaign,plan_revision)) STRICT";

#[derive(Clone, Copy)]
pub(super) enum Mode {
    Manual,
    Background,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Settings {
    pub(super) control_revision: i64,
    pub(super) background_enabled: bool,
    pub(super) paused: bool,
    pub(super) revoked: bool,
}

pub(super) fn version(db: &Connection) -> Result<i64> {
    db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
        .map_err(database_error)
}

pub(super) fn settings(db: &Connection, campaign: &str, plan_revision: i64) -> Result<Settings> {
    let schema = version(db)?;
    if schema == 1 {
        return Ok(Settings::default());
    }
    let mut current = db.query_row(
        "SELECT revision,background_enabled,paused FROM campaign_controls WHERE campaign=?1 AND plan_revision=?2",
        params![campaign, plan_revision],
        |row| Ok(Settings {
            control_revision:row.get(0)?, background_enabled:row.get(1)?, paused:row.get(2)?, revoked:false,
        }),
    ).optional().map_err(database_error)?.unwrap_or_default();
    if schema == 3 {
        current.revoked = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM campaign_revocations WHERE campaign=?1 AND plan_revision=?2)",
            params![campaign, plan_revision],
            |row| row.get(0),
        ).map_err(database_error)?;
    }
    Ok(current)
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    EnableBackground,
    DisableBackground,
    Pause,
    Resume,
    Revoke,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Control {
    version: u8,
    request_id: Uuid,
    goal_id: Option<Uuid>,
    campaign_id: Uuid,
    expected_revision: i64,
    expected_control_revision: i64,
    action: Action,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ControlReceipt {
    version: u8,
    status: String,
    campaign_id: Uuid,
    revision: i64,
    control: Settings,
}

/// Type and authenticate a historical control request against the previously approved plan.
pub(super) fn prove_historical_control(
    id: Uuid,
    hash: &str,
    raw: &str,
    plans: &std::collections::BTreeMap<(Uuid, i64), Plan>,
) -> Result<bool> {
    let saved: ControlReceipt = stored(raw)?;
    ids(saved.version, &[id, saved.campaign_id])?;
    if saved.status != "control_updated" || saved.revision < 1 || saved.control.control_revision < 1
    {
        return Err(Error::StoreUnavailable);
    }
    let Some(plan) = plans.get(&(saved.campaign_id, saved.revision)) else {
        return Ok(false);
    };
    let state = saved.control;
    let actions = if state.revoked {
        [
            (!state.background_enabled && state.paused).then_some(Action::Revoke),
            None,
        ]
    } else {
        [
            Some(if state.background_enabled {
                Action::EnableBackground
            } else {
                Action::DisableBackground
            }),
            Some(if state.paused {
                Action::Pause
            } else {
                Action::Resume
            }),
        ]
    };
    for action in actions.into_iter().flatten() {
        let input = (
            "control",
            saved.campaign_id,
            saved.revision,
            state.control_revision - 1,
            action,
        );
        if hash == digest(&input)? || hash == digest(&(input, plan.goal_id))? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn change(root: &Path, input: Control, at: i64) -> Result<Value> {
    ids(input.version, &[input.request_id, input.campaign_id])?;
    if input.expected_revision < 1 || input.expected_control_revision < 0 {
        return Err(Error::InvalidRequest);
    }
    ids(input.version, input.goal_id.as_slice())?;
    let binding = (
        "control",
        input.campaign_id,
        input.expected_revision,
        input.expected_control_revision,
        &input.action,
    );
    let hash = match input.goal_id {
        Some(goal) => digest(&(binding, goal))?,
        None => digest(&binding)?,
    };
    let Some(mut db) = open(root, false)? else {
        return Err(Error::ReviewUnavailable);
    };
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(goal) = input.goal_id {
        let owner: Option<String> = tx
            .query_row(
                "SELECT json_extract(plan,'$.goalId') FROM campaigns WHERE id=?1",
                [input.campaign_id.to_string()],
                |row| row.get(0),
            )
            .optional()
            .map_err(database_error)?;
        let owner = owner.ok_or(Error::ReviewUnavailable)?;
        if owner != goal.to_string() {
            return Err(Error::ReviewUnavailable);
        }
    }
    if let Some(receipt) = replay(&tx, input.request_id, &hash)? {
        return Ok(receipt);
    }
    revision(&tx, input.campaign_id, input.expected_revision)?;
    let campaign = input.campaign_id.to_string();
    let mut current = settings(&tx, &campaign, input.expected_revision)?;
    if current.control_revision != input.expected_control_revision {
        return Err(Error::StaleRevision);
    }
    if current.revoked {
        return Err(Error::ReviewUnavailable);
    }
    match input.action {
        Action::EnableBackground => {
            let raw: String = tx
                .query_row(
                    "SELECT plan FROM campaigns WHERE id=?1",
                    [&campaign],
                    |row| row.get(0),
                )
                .map_err(database_error)?;
            let plan: Plan = stored(&raw)?;
            if plan.expires_at <= at {
                return Err(Error::ReviewUnavailable);
            }
            current.background_enabled = true;
        }
        Action::DisableBackground => current.background_enabled = false,
        Action::Pause => current.paused = true,
        Action::Resume => {
            current.paused = false;
            tx.execute(
                "UPDATE attempts SET evidence=json_set(evidence,'$.lossPause','resumed')
                 WHERE campaign=?1 AND revision=?2
                 AND CASE WHEN json_valid(evidence) THEN json_extract(evidence,'$.lossPause') END='paused'",
                params![campaign, input.expected_revision],
            )
            .map_err(database_error)?;
        }
        Action::Revoke => {
            current.background_enabled = false;
            current.paused = true;
            current.revoked = true;
        }
    }
    let schema = keep_controls(&tx)?;
    if current.revoked {
        if schema < 3 {
            tx.execute_batch(REVOCATION_SCHEMA)
                .map_err(database_error)?;
            tx.pragma_update(None, "user_version", 3_i64)
                .map_err(database_error)?;
        }
        tx.execute(
            "INSERT INTO campaign_revocations VALUES(?1,?2)",
            params![campaign, input.expected_revision],
        )
        .map_err(database_error)?;
        tx.execute(
            "DELETE FROM reviews WHERE campaign=?1 AND revision=?2",
            params![campaign, input.expected_revision],
        )
        .map_err(database_error)?;
    }
    save_controls(&tx, &campaign, input.expected_revision, &mut current)?;
    record(
        tx,
        input.request_id,
        &hash,
        json!({"version":1,"status":"control_updated","campaignId":input.campaign_id,
        "revision":input.expected_revision,"control":current}),
    )
}

/// Make room for controls in a ledger which has none yet. Returns its schema
/// from before.
fn keep_controls(db: &Connection) -> Result<i64> {
    let schema = version(db)?;
    if schema == 1 {
        db.execute_batch(CONTROL_SCHEMA).map_err(database_error)?;
        db.pragma_update(None, "user_version", 2_i64)
            .map_err(database_error)?;
    }
    Ok(schema)
}

fn save_controls(
    db: &Connection,
    campaign: &str,
    plan_revision: i64,
    current: &mut Settings,
) -> Result<()> {
    current.control_revision = current
        .control_revision
        .checked_add(1)
        .ok_or(Error::StoreUnavailable)?;
    db.execute(
        "INSERT INTO campaign_controls VALUES(?1,?2,?3,?4,?5) ON CONFLICT(campaign) DO UPDATE SET
         plan_revision=excluded.plan_revision,revision=excluded.revision,background_enabled=excluded.background_enabled,paused=excluded.paused",
        params![campaign, plan_revision, current.control_revision, current.background_enabled, current.paused],
    ).map_err(database_error)?;
    Ok(())
}

/// The same pause as the person's own, on the same plan revision.
pub(super) fn pause(db: &Connection, campaign: &str, plan_revision: i64) -> Result<()> {
    let mut current = settings(db, campaign, plan_revision)?;
    if current.paused || current.revoked {
        return Ok(());
    }
    current.paused = true;
    keep_controls(db)?;
    save_controls(db, campaign, plan_revision, &mut current)
}

/// Whether the pause of a paused plan came from lost replies.
pub(super) fn paused_after_losses(
    db: &Connection,
    campaign: &str,
    plan_revision: i64,
) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM attempts WHERE campaign=?1 AND revision=?2
         AND CASE WHEN json_valid(evidence) THEN json_extract(evidence,'$.lossPause') END='paused')",
        params![campaign, plan_revision],
        |row| row.get(0),
    )
    .map_err(database_error)
}

pub(super) fn claim_filter(db: &Connection, mode: Mode) -> Result<String> {
    let schema = version(db)?;
    let control = match (schema, mode) {
        (1, Mode::Manual) => "",
        (1, Mode::Background) => "AND 0",
        (2 | 3, Mode::Manual) => {
            "AND NOT EXISTS(SELECT 1 FROM campaign_controls c WHERE c.campaign=campaigns.id AND c.plan_revision=campaigns.revision AND c.paused=1)"
        }
        (2 | 3, Mode::Background) => {
            "AND EXISTS(SELECT 1 FROM campaign_controls c WHERE c.campaign=campaigns.id AND c.plan_revision=campaigns.revision AND c.background_enabled=1 AND c.paused=0)"
        }
        _ => return Err(Error::StoreUnavailable),
    };
    let revocation = if schema == 3 {
        "AND NOT EXISTS(SELECT 1 FROM campaign_revocations r WHERE r.campaign=campaigns.id AND r.plan_revision=campaigns.revision)"
    } else {
        ""
    };
    Ok(format!("{control} {revocation}"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GoalControls {
    goal_id: Uuid,
    campaign_id: Option<Uuid>,
    after_campaign_id: Option<Uuid>,
}

pub(super) fn list_for_goal(root: &Path, input: GoalControls) -> Result<Value> {
    ids(1, &[input.goal_id])?;
    ids(1, input.campaign_id.as_slice())?;
    ids(1, input.after_campaign_id.as_slice())?;
    if input.campaign_id.is_some() && input.after_campaign_id.is_some() {
        return Err(Error::InvalidRequest);
    }
    let goal_id = input.goal_id.to_string();
    GoalStore::new(root)
        .get_existing_goal(&goal_id)
        .map_err(|_| Error::GoalUnavailable)?;
    let mut campaigns = Vec::new();
    let mut next = None;
    let (report, gone) = worker_report::read_with_end(root);
    let report = report.unwrap_or_default();
    let mut unreadable_plans = 0;
    if let Some(mut db) = open(root, false)? {
        let tx = db.transaction().map_err(database_error)?;
        let mut statement = tx.prepare(
            "SELECT id,revision,EXISTS(SELECT 1 FROM attempts WHERE campaign=campaigns.id AND status IN ('claimed','uncertain'))
             FROM campaigns WHERE CASE WHEN json_valid(plan) THEN json_extract(plan,'$.goalId') END=?1
             AND (?2 IS NULL OR id>?2)
             AND (?3 IS NULL OR id=?3)
             ORDER BY id LIMIT 21",
        ).map_err(database_error)?;
        let after = input.after_campaign_id.map(|campaign| campaign.to_string());
        let rows = statement
            .query_map(
                params![goal_id, after, input.campaign_id.map(|id| id.to_string())],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, bool>(2)?,
                    ))
                },
            )
            .map_err(database_error)?;
        for row in rows {
            let (id, revision, unsettled) = row.map_err(database_error)?;
            if campaigns.len() == 20 {
                next = campaigns
                    .last()
                    .map(|entry: &Value| entry["campaignId"].clone());
                break;
            }
            let control = settings(&tx, &id, revision)?;
            let paused_after_losses =
                control.paused && !control.revoked && paused_after_losses(&tx, &id, revision)?;
            let holds = report
                .holds
                .iter()
                .filter(|hold| {
                    hold.subject.campaign == id
                        && hold.subject.revision == revision
                        && hold.subject.control_revision == control.control_revision
                })
                .map(|hold| {
                    let mut shown = json!({"foundJobs":hold.subject.operation.is_some(),
                        "failures":hold.failures,"at":hold.at,"until":hold.ends()});
                    if hold.answer_unsaved {
                        shown["answerUnsaved"] = json!(true);
                    }
                    shown
                })
                .collect::<Vec<_>>();
            let mut row = json!({"campaignId":id,"revision":revision,"unsettled":unsettled,
                "controlRevision":control.control_revision,"backgroundEnabled":control.background_enabled,
                "paused":control.paused,"revoked":control.revoked,
                "pausedAfterLostReplies":paused_after_losses});
            if !holds.is_empty() {
                row["holds"] = json!(holds);
            }
            campaigns.push(row);
        }
        unreadable_plans = tx
            .query_row(
                "SELECT count(*) FROM campaigns WHERE NOT json_valid(plan)",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map_err(database_error)?;
    }
    let mut reply = json!({"version":1,"campaigns":campaigns,"nextAfterCampaignId":next});
    let unreadable_records = super::gmail_candidates::unreadable_records(root).unwrap_or(0);
    if report.started_at.is_some() || unreadable_plans > 0 || unreadable_records > 0 {
        reply["worker"] = json!({"startedAt":report.started_at,"ended":report.ended,
            "store":report.store,"mail":report.mail,
            "unreadablePlans":unreadable_plans,"unreadableRecords":unreadable_records});
        // Only where nothing else says whether the worker runs.
        if gone && terminal_command().is_some() {
            reply["worker"]["gone"] = json!(true);
        }
    }
    if let Some(command) = terminal_command() {
        reply["workerCommand"] = json!(command);
    }
    Ok(reply)
}

pub(super) fn change_for_goal(root: &Path, input: Control, at: i64) -> Result<Value> {
    if input.goal_id.is_none() {
        return Err(Error::InvalidRequest);
    }
    change(root, input, at)
}

#[tauri::command]
pub(crate) async fn list_goal_campaign_controls(
    app: tauri::AppHandle,
    input: GoalControls,
) -> Result<Value> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| Error::StoreUnavailable)?;
    tauri::async_runtime::spawn_blocking(move || list_for_goal(&root, input))
        .await
        .map_err(|_| Error::StoreUnavailable)?
}

#[tauri::command]
pub(crate) async fn update_goal_campaign_control(
    app: tauri::AppHandle,
    input: Control,
) -> Result<Value> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| Error::StoreUnavailable)?;
    tauri::async_runtime::spawn_blocking(move || change_for_goal(&root, input, now()))
        .await
        .map_err(|_| Error::WriteOutcomeUnknown)?
}

/// The command which runs the installed worker where no release starts it by itself.
pub(crate) const fn terminal_command() -> Option<&'static str> {
    if cfg!(target_os = "linux") {
        Some(r#"echo '{"version":1,"pollSeconds":30}' | ~/.local/bin/kareero-cli campaign worker"#)
    } else if cfg!(target_os = "macos") {
        Some(
            r#"echo '{"version":1,"pollSeconds":30}' | /Applications/Kareero.app/Contents/MacOS/kareero-cli campaign worker"#,
        )
    } else {
        None
    }
}

#[cfg(windows)]
pub(super) fn manage_launcher(
    command: campaign_launcher::Command,
) -> std::result::Result<Value, &'static str> {
    use campaign_launcher::Error as LauncherError;

    let local = dirs::data_local_dir().ok_or("installation_unavailable")?;
    let identifier = env!("KAREERO_DESKTOP_IDENTIFIER");
    let root = local.join(identifier);
    let scheduler = campaign_launcher::windows::WindowsScheduler::new(identifier);
    let installed = || {
        let program =
            std::env::current_exe().map_err(|_| LauncherError::InstallationUnavailable)?;
        kareero_setup::installed_worker(&program, &local)
            .map_err(|_| LauncherError::InstallationUnavailable)
    };
    let reply = campaign_launcher::execute(&root, &scheduler, command, installed, |worker| {
        kareero_setup::worker_still_active(worker, &local)
    })
    .map_err(|error| match error {
        LauncherError::InvalidRequest => "invalid_request",
        LauncherError::InstallationUnavailable => "installation_unavailable",
        LauncherError::StaleReview => "stale_review",
        LauncherError::StaleRevision => "stale_revision",
        LauncherError::ForeignRegistration => "foreign_registration",
        LauncherError::SchedulerUnavailable => "scheduler_unavailable",
        LauncherError::StoreUnavailable => "store_unavailable",
        LauncherError::Busy => "busy",
    })?;
    serde_json::to_value(reply).map_err(|_| "store_unavailable")
}

#[tauri::command]
pub(crate) async fn manage_installed_campaign_worker(
    input: Value,
) -> std::result::Result<Value, &'static str> {
    #[cfg(windows)]
    {
        let command = serde_json::from_value(input).map_err(|_| "invalid_request")?;
        tauri::async_runtime::spawn_blocking(move || manage_launcher(command))
            .await
            .map_err(|_| "store_unavailable")?
    }
    #[cfg(not(windows))]
    {
        let _ = input;
        Err("platform_unsupported")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Start {
    version: u8,
    poll_seconds: u8,
}

pub(super) async fn serve<F>(
    root: &Path,
    input: Start,
    discover: impl Fn(Discovery) -> F,
) -> Result<Value>
where
    F: Future<Output = DiscoveryResult>,
{
    ids(input.version, &[])?;
    if !(2..=60).contains(&input.poll_seconds) {
        return Err(Error::InvalidRequest);
    }
    serve_until(
        root,
        Duration::from_secs(u64::from(input.poll_seconds)),
        tokio::signal::ctrl_c(),
        discover,
    )
    .await
}

pub(super) async fn serve_until<F>(
    root: &Path,
    cadence: Duration,
    stop: impl Future<Output = io::Result<()>>,
    discover: impl Fn(Discovery) -> F,
) -> Result<Value>
where
    F: Future<Output = DiscoveryResult>,
{
    serve_until_with(
        root,
        cadence,
        stop,
        discover,
        super::verify::dispatch,
        || gmail_mandate::poll_ready(root, |claim| Some(claim())),
    )
    .await
}

pub(super) async fn serve_until_with<F, R, M>(
    root: &Path,
    cadence: Duration,
    stop: impl Future<Output = io::Result<()>>,
    discover: impl Fn(Discovery) -> F,
    reader: impl Fn(verify::RouteRequest) -> R,
    poll_mail: impl Fn() -> M,
) -> Result<Value>
where
    F: Future<Output = DiscoveryResult>,
    R: Future<Output = verify::RouteOutcome>,
    M: Future<Output = std::result::Result<Value, crate::goal_agent::AgentError>>,
{
    let pace = Pace {
        cadence,
        minute: Duration::from_secs(60),
    };
    work(
        root,
        &Always,
        pace,
        stop,
        &Steps {
            clock: now,
            check_binding: binding,
            discover,
            reader,
            mail: poll_mail,
        },
    )
    .await?;
    Ok(json!({"version":1,"status":"worker_stopped"}))
}

/// Why the device does not admit a step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
// Only the installed Windows worker refuses a step, and the tests which stand in for it.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(super) enum Refused {
    /// This worker may no longer run.
    Stopped,
    Busy,
    /// The device files cannot be read.
    Unreadable,
}

/// What admits each step of a turn. The terminal worker is always admitted.
pub(super) trait Gate {
    fn admit<T>(&self, step: impl FnOnce() -> T) -> std::result::Result<T, Refused>;
    /// What a worker holds while it runs, where nothing else says whether it does.
    fn running_lock(&self, _root: &Path) -> Option<fs::File> {
        None
    }
    /// Note how a claimed search ended, on a device which keeps such a note.
    fn searched(&self, _at: i64, _receipt: &Result<Value>) {}
}

struct Always;

impl Gate for Always {
    fn admit<T>(&self, step: impl FnOnce() -> T) -> std::result::Result<T, Refused> {
        Ok(step())
    }

    fn running_lock(&self, root: &Path) -> Option<fs::File> {
        worker_report::running_lock(root)
    }
}

/// How often the worker looks for work, and how long a minute of waiting is.
#[derive(Clone, Copy)]
pub(super) struct Pace {
    pub cadence: Duration,
    pub minute: Duration,
}

/// What a turn works with.
pub(super) struct Steps<C, B, D, R, M> {
    pub clock: C,
    pub check_binding: B,
    pub discover: D,
    pub reader: R,
    pub mail: M,
}

/// Turns in a row which may fail to read a shared store before the worker ends.
const UNREADABLE_TURNS: usize = 8;
/// The minutes waited after each such turn. The last one repeats.
const UNREADABLE_WAITS: [u32; 4] = [1, 2, 4, 5];

/// The one loop of a worker. It returns when the worker is asked to stop or may no
/// longer run, and with an error when it had to end. The reason is saved either way.
pub(super) async fn work<G, C, B, D, F, R, FR, M, FM>(
    root: &Path,
    gate: &G,
    pace: Pace,
    stop: impl Future<Output = io::Result<()>>,
    steps: &Steps<C, B, D, R, M>,
) -> Result<()>
where
    G: Gate,
    C: Fn() -> i64,
    B: Fn(&Path, &Plan) -> Result<()>,
    D: Fn(Discovery) -> F,
    F: Future<Output = DiscoveryResult>,
    R: Fn(verify::RouteRequest) -> FR,
    FR: Future<Output = verify::RouteOutcome>,
    M: Fn() -> FM,
    FM: Future<Output = std::result::Result<Value, crate::goal_agent::AgentError>>,
{
    tokio::pin!(stop);
    // Held until the worker ends, and released by the system however it ends.
    let running = gate.running_lock(root);
    let mut keeper = Keeper::start(root, (steps.clock)());
    keeper.keeps_lock(running.is_some());
    let mut unreadable = 0_usize;
    let ended = |keeper: &mut Keeper, asked: io::Result<()>| {
        let reason = if asked.is_ok() {
            "stopped"
        } else {
            "stop_listener"
        };
        keeper.ended(reason, (steps.clock)());
        asked.map_err(|_| Error::StoreUnavailable)
    };
    loop {
        let mut remaining = match unreadable {
            0 => pace.cadence,
            turns => pace.minute * UNREADABLE_WAITS[(turns - 1).min(UNREADABLE_WAITS.len() - 1)],
        };
        // A long wait goes by in ordinary intervals, each of which looks at the gate.
        loop {
            let slice = remaining.min(pace.cadence);
            tokio::select! {
                biased;
                asked = &mut stop => return ended(&mut keeper, asked),
                _ = tokio::time::sleep(slice) => {}
            }
            remaining = remaining.saturating_sub(slice);
            if matches!(gate.admit(|| ()), Err(Refused::Stopped)) {
                keeper.ended("gate_closed", (steps.clock)());
                return Ok(());
            }
            if remaining.is_zero() {
                break;
            }
        }
        match turn(root, gate, &mut keeper, steps).await {
            Turn::Busy => continue,
            Turn::Stopped => {
                keeper.ended("gate_closed", (steps.clock)());
                return Ok(());
            }
            Turn::Unreadable(store) => {
                unreadable += 1;
                keeper.store(Some(store), (steps.clock)());
                if unreadable >= UNREADABLE_TURNS {
                    keeper.ended(store, (steps.clock)());
                    return Err(Error::StoreUnavailable);
                }
                continue;
            }
            Turn::Done => {
                unreadable = 0;
                keeper.store(None, (steps.clock)());
            }
        }
        // The mail turn holds what fails of it and returns no error to this loop.
        tokio::select! {
            biased;
            asked = &mut stop => return ended(&mut keeper, asked),
            turn = (steps.mail)() => {
                let waiting = match &turn {
                    Ok(turn) if turn["status"] == "waiting" => turn["reason"].as_str(),
                    Ok(_) => None,
                    Err(error) => Some(error.code),
                };
                keeper.mail(waiting, (steps.clock)());
            }
        }
    }
}

/// How the steps of a turn before its mail ended.
pub(super) enum Turn {
    Done,
    /// Another process holds the device lock.
    Busy,
    Stopped,
    /// This shared store cannot be read, so no record is at fault.
    Unreadable(&'static str),
}

impl From<Refused> for Turn {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::Stopped => Self::Stopped,
            Refused::Busy => Self::Busy,
            Refused::Unreadable => Self::Unreadable("device_files"),
        }
    }
}

/// The stores without which no record can be judged. One which does not exist yet
/// is readable; opening one which exists ends a save which a stopped process left.
fn shared_stores(root: &Path) -> std::result::Result<(), &'static str> {
    let searches = || -> Result<()> {
        if let Some(db) = open(root, false)? {
            db.query_row("SELECT count(*) FROM campaigns", [], |row| {
                row.get::<_, i64>(0)
            })
            .map_err(database_error)?;
        }
        Ok(())
    };
    searches().map_err(|_| "searches")?;
    let goals = GoalStore::new(root);
    let goals_read = if fs::symlink_metadata(root.join("goals.sqlite3")).is_ok() {
        goals.connection().is_ok()
    } else {
        matches!(goals.get_existing_goal(&Uuid::new_v4().to_string()),
            Err(error) if error.code == ErrorCode::GoalNotFound)
    };
    if !goals_read {
        return Err("goals");
    }
    ProfileFactStore::new(root)
        .list()
        .map(drop)
        .map_err(|_| "profile_facts")
}

/// Whether every saved record and page of the searches can be read.
fn searches_read_whole(root: &Path) -> Result<()> {
    if let Some(mut db) = open(root, false)? {
        let tx = db.transaction().map_err(database_error)?;
        super::gmail_candidates::read_every_record(&tx)?;
        super::gmail_candidates::check_pages(&tx)?;
    }
    Ok(())
}

/// Whether a write to the searches is committed. It writes back the version
/// which is there, so that nothing saved changes.
fn searches_save(root: &Path) -> Result<()> {
    if let Some(mut db) = open(root, false)? {
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database_error)?;
        let version: i64 = tx
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(database_error)?;
        tx.pragma_update(None, "user_version", version)
            .map_err(database_error)?;
        tx.commit().map_err(database_error)?;
    }
    Ok(())
}

/// Asked after an error. Only when this succeeds is a record at fault.
fn stores_sound(root: &Path) -> std::result::Result<(), &'static str> {
    shared_stores(root)?;
    searches_read_whole(root).map_err(|_| "searches")?;
    searches_save(root).map_err(|_| "searches_save")
}

/// Hold what failed and release what succeeded. When something failed and a store is
/// not sound, no record is at fault and nothing is held.
fn settle(
    root: &Path,
    keeper: &mut Keeper,
    failed: Vec<worker_report::Subject>,
    succeeded: Vec<worker_report::Subject>,
    at: i64,
) -> std::result::Result<(), Turn> {
    if !failed.is_empty() {
        stores_sound(root).map_err(Turn::Unreadable)?;
    }
    for subject in &failed {
        keeper.fail(subject, at);
    }
    for subject in &succeeded {
        keeper.succeed(subject);
    }
    Ok(())
}

/// One step for found jobs and, when there was none or it failed, one due search.
/// Each is admitted by the gate, and what is held or damaged is passed over.
pub(super) async fn turn<G, C, B, D, F, R, FR, M>(
    root: &Path,
    gate: &G,
    keeper: &mut Keeper,
    steps: &Steps<C, B, D, R, M>,
) -> Turn
where
    G: Gate,
    C: Fn() -> i64,
    B: Fn(&Path, &Plan) -> Result<()>,
    D: Fn(Discovery) -> F,
    F: Future<Output = DiscoveryResult>,
    R: Fn(verify::RouteRequest) -> FR,
    FR: Future<Output = verify::RouteOutcome>,
{
    match gate.admit(|| shared_stores(root)) {
        Ok(Ok(())) => (),
        Ok(Err(store)) => return Turn::Unreadable(store),
        Err(refused) => return refused.into(),
    }
    match found_jobs(root, gate, keeper, steps).await {
        Ok(true) => return Turn::Done,
        Ok(false) => (),
        Err(turn) => return turn,
    }
    match due_search(root, gate, keeper, steps).await {
        Ok(()) => Turn::Done,
        Err(turn) => turn,
    }
}

/// Whether one step for found jobs was made.
async fn found_jobs<G, C, B, D, R, FR, M>(
    root: &Path,
    gate: &G,
    keeper: &mut Keeper,
    steps: &Steps<C, B, D, R, M>,
) -> std::result::Result<bool, Turn>
where
    G: Gate,
    C: Fn() -> i64,
    R: Fn(verify::RouteRequest) -> FR,
    FR: Future<Output = verify::RouteOutcome>,
{
    let at = (steps.clock)();
    let report = keeper.report.clone();
    let mut passing = Passing::new(&report, at);
    let step = gate.admit(|| super::advance::background_step_passing(root, at, &mut passing))?;
    let Passing {
        failed, succeeded, ..
    } = passing;
    settle(root, keeper, failed, succeeded, at)?;
    let (step, subject) = match step {
        Ok(Some(step)) => step,
        Ok(None) => return Ok(false),
        Err(_) => {
            stores_sound(root).map_err(Turn::Unreadable)?;
            return Ok(false);
        }
    };
    let ran = super::advance::run_background(root, step, &steps.clock, &steps.reader).await;
    let done = ran.is_ok();
    let (failed, succeeded) = if done {
        (Vec::new(), vec![subject])
    } else {
        (vec![subject], Vec::new())
    };
    settle(root, keeper, failed, succeeded, (steps.clock)())?;
    Ok(done)
}

async fn due_search<G, C, B, D, F, R, M>(
    root: &Path,
    gate: &G,
    keeper: &mut Keeper,
    steps: &Steps<C, B, D, R, M>,
) -> std::result::Result<(), Turn>
where
    G: Gate,
    C: Fn() -> i64,
    B: Fn(&Path, &Plan) -> Result<()>,
    D: Fn(Discovery) -> F,
    F: Future<Output = DiscoveryResult>,
{
    let at = (steps.clock)();
    // Each plan whose claim failed as a whole, so that none is tried twice.
    let mut refused = Vec::new();
    let (mut failed, (claim, subject)) = loop {
        let report = keeper.report.clone();
        let mut passing = Passing::new(&report, at);
        let claim = gate.admit(|| claim_passing(root, at, &mut passing))?;
        match claim {
            Ok(Some(claim)) => break (passing.failed, claim),
            nothing => {
                settle(root, keeper, passing.failed, Vec::new(), at)?;
                if nothing.is_err() {
                    stores_sound(root).map_err(Turn::Unreadable)?;
                    // Beside sound stores the fault is the chosen plan's. It is
                    // held, and the next due plan is claimed.
                    if let Some(subject) = passing.claimed
                        && !refused.contains(&subject)
                    {
                        keeper.fail(&subject, at);
                        refused.push(subject);
                        continue;
                    }
                }
                return Ok(());
            }
        }
    };
    // The claim is saved, so its search is made before anything can end the turn.
    let reached = AtomicBool::new(false);
    let receipt = settle_due(root, claim, &steps.clock, &steps.check_binding, |work| {
        let search = (steps.discover)(work);
        let reached = &reached;
        async move {
            let result = search.await;
            let sent_nothing = matches!(
                result,
                DiscoveryResult::NotDispatched | DiscoveryResult::NotConnected
            );
            reached.store(!sent_nothing, Ordering::Relaxed);
            result
        }
    })
    .await;
    let at = (steps.clock)();
    gate.searched(at, &receipt);
    let mut succeeded = Vec::new();
    let unsaved = receipt.is_err() && reached.load(Ordering::Relaxed);
    if unsaved {
        // What happened to the search, which stays true beside a store which fails.
        keeper.answer_unsaved(&subject, at);
    } else if receipt.is_ok() {
        succeeded.push(subject);
    } else {
        failed.push(subject);
    }
    settle(root, keeper, failed, succeeded, at)?;
    if unsaved {
        stores_sound(root).map_err(Turn::Unreadable)?;
    }
    Ok(())
}

/// The device gate of the installed Windows worker.
#[cfg(windows)]
struct Installed<'a, C> {
    managed: &'a campaign_launcher::ManagedWorker,
    is_current: C,
}

#[cfg(windows)]
impl<C: Fn(&kareero_setup::InstalledWorker) -> bool> Gate for Installed<'_, C> {
    fn admit<T>(&self, step: impl FnOnce() -> T) -> std::result::Result<T, Refused> {
        match self.managed.with_admission(
            |worker| (self.is_current)(worker),
            || Ok::<_, std::convert::Infallible>(step()),
        ) {
            Ok(Some(Ok(value))) => Ok(value),
            Ok(None) => Err(Refused::Stopped),
            Err(campaign_launcher::Error::Busy) => Err(Refused::Busy),
            _ => Err(Refused::Unreadable),
        }
    }

    fn searched(&self, at: i64, receipt: &Result<Value>) {
        use campaign_launcher::{Execution, Outcome};

        let outcome = match receipt
            .as_ref()
            .ok()
            .and_then(|receipt| receipt["status"].as_str())
        {
            Some("completed") => Outcome::Completed,
            Some("partial") => Outcome::Partial,
            Some("unavailable" | "not_sent") => Outcome::Unavailable,
            Some("rejected") => Outcome::Rejected,
            Some("invalid_response") => Outcome::InvalidResponse,
            _ => Outcome::Uncertain,
        };
        // A note for display. The claim is already saved.
        let _ = self.managed.record_execution(Execution { at, outcome });
    }
}

#[cfg(windows)]
pub(super) async fn serve_installed<F>(
    root: &Path,
    managed: campaign_launcher::ManagedWorker,
    is_current: impl Fn(&kareero_setup::InstalledWorker) -> bool,
    discover: impl Fn(Discovery) -> F,
) -> Result<()>
where
    F: Future<Output = DiscoveryResult>,
{
    let pace = Pace {
        cadence: Duration::from_secs(u64::from(managed.poll_seconds())),
        minute: Duration::from_secs(60),
    };
    {
        let gate = Installed {
            managed: &managed,
            is_current,
        };
        let steps = Steps {
            clock: now,
            check_binding: binding,
            discover,
            reader: verify::dispatch,
            mail: || gmail_mandate::poll_ready(root, |claim| gate.admit(claim).ok()),
        };
        work(root, &gate, pace, std::future::pending(), &steps).await?;
    }
    // A note for display, which the lease does not depend on.
    let _ = managed.drained(now());
    Ok(())
}

/// One turn of the installed worker without its mail, as the Windows test asks for it.
#[cfg(all(test, windows))]
pub(super) async fn poll_installed<F>(
    root: &Path,
    managed: &campaign_launcher::ManagedWorker,
    is_current: impl Fn(&kareero_setup::InstalledWorker) -> bool,
    clock: impl Fn() -> i64,
    check_binding: impl Fn(&Path, &Plan) -> Result<()>,
    discover: impl Fn(Discovery) -> F,
) -> Result<bool>
where
    F: Future<Output = DiscoveryResult>,
{
    let gate = Installed {
        managed,
        is_current,
    };
    let steps = Steps {
        clock,
        check_binding,
        discover,
        reader: verify::dispatch,
        mail: (),
    };
    match turn(root, &gate, &mut Keeper::load(root), &steps).await {
        Turn::Stopped => Ok(false),
        Turn::Unreadable(_) => Err(Error::StoreUnavailable),
        Turn::Done | Turn::Busy => Ok(true),
    }
}
