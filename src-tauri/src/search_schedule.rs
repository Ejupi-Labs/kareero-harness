use crate::{
    goal_store::GoalStore,
    goals::validate_id,
    local_search_sources::{self, LocalObservation},
    search_schedule_store::{Result, UNAVAILABLE, connect, db_error},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::path::Path;
use time::OffsetDateTime;
use uuid::Uuid;

pub const SCOPE: &str = "goal_saved_listings";
#[cfg(test)]
#[path = "search_schedule_tests.rs"]
mod tests;
pub fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}
fn goal(dir: &Path, id: &str) -> Result<()> {
    validate_id(id).map_err(|_| "invalid_goal")?;
    GoalStore::new(dir)
        .get_existing_goal(id)
        .map(|_| ())
        .map_err(|_| "goal_unavailable")
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GrantInput {
    pub goal_id: String,
    pub grant_id: String,
    pub scope: String,
    pub terms: String,
    pub interval_minutes: i64,
    pub attempt_cap: i64,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    pub id: String,
    pub goal_id: String,
    pub terms: String,
    pub interval_minutes: i64,
    pub attempt_cap: i64,
    pub used: i64,
    pub status: String,
    pub revision: i64,
    pub next_due: Option<i64>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub id: String,
    pub trigger: String,
    pub status: String,
    pub started: i64,
    pub finished: Option<i64>,
    pub new_count: i64,
    pub terms: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub listing: LocalObservation,
    pub discovered_at: i64,
    pub terms: String,
}
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub goal_id: String,
    pub grant: Option<Grant>,
    pub attempts: Vec<Attempt>,
    pub findings: Vec<Finding>,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Selection {
    pub goal_id: String,
    pub grant_id: String,
    pub revision: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Enable,
    Pause,
    Revoke,
}
fn normalized(mut input: GrantInput) -> Result<GrantInput> {
    validate_id(&input.grant_id).map_err(|_| "invalid_grant")?;
    if input.scope != SCOPE {
        return Err(match input.scope.as_str() {
            "create_account" | "change_credentials" => "separate_authority_required",
            _ => "person_review_required",
        });
    }
    let terms = input.terms.split_whitespace().collect::<Vec<_>>().join(" ");
    if terms.is_empty()
        || terms.len() > 200
        || terms.split_whitespace().count() > 12
        || terms.chars().any(char::is_control)
        || ![1, 15, 60, 1440].contains(&input.interval_minutes)
        || !(1..=100).contains(&input.attempt_cap)
    {
        return Err("invalid_grant");
    }
    input.terms = terms;
    Ok(input)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantReview {
    pub review_id: String,
    pub goal_title: String,
    pub input: GrantInput,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ReviewedGrant {
    pub goal_id: String,
    pub grant_id: String,
    pub review_id: String,
}
#[derive(Default)]
pub struct GrantReviews(std::sync::Mutex<Option<GrantReview>>);
impl GrantReviews {
    pub fn prepare(&self, dir: &Path, input: GrantInput) -> Result<GrantReview> {
        let input = normalized(input)?;
        let goal = GoalStore::new(dir)
            .get_existing_goal(&input.goal_id)
            .map_err(|_| "goal_unavailable")?;
        let review = GrantReview {
            review_id: Uuid::new_v4().to_string(),
            goal_title: goal.title,
            input,
        };
        *self.0.lock().map_err(|_| UNAVAILABLE)? = Some(review.clone());
        Ok(review)
    }
    pub fn take(&self, selection: &ReviewedGrant) -> Result<GrantReview> {
        let mut current = self.0.lock().map_err(|_| UNAVAILABLE)?;
        if current.as_ref().is_some_and(|r| {
            r.review_id == selection.review_id
                && r.input.grant_id == selection.grant_id
                && r.input.goal_id == selection.goal_id
        }) {
            return current.take().ok_or("stale_grant");
        }
        Err("stale_grant")
    }
    pub fn confirm(&self, dir: &Path, selection: &ReviewedGrant, time: i64) -> Result<()> {
        let r = self.take(selection)?;
        let current = GoalStore::new(dir)
            .get_existing_goal(&r.input.goal_id)
            .map_err(|_| "goal_unavailable")?;
        if current.title != r.goal_title {
            return Err("stale_grant");
        }
        grant(dir, r.input, time)
    }
}

fn grant(dir: &Path, input: GrantInput, time: i64) -> Result<()> {
    goal(dir, &input.goal_id)?;
    let input = normalized(input)?;
    let terms = &input.terms;
    let mut db = connect(dir, true)?.ok_or(UNAVAILABLE)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let original: Option<(String, String, i64, i64)> = tx
        .query_row(
            "SELECT goal,terms,interval_s,cap FROM grants WHERE id=?1",
            [&input.grant_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(db_error)?;
    if let Some((id, t, s, c)) = original {
        return if id == input.goal_id
            && &t == terms
            && s == input.interval_minutes * 60
            && c == input.attempt_cap
        {
            Ok(())
        } else {
            Err("stale_grant")
        };
    }
    let existing: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM grants WHERE goal=?1 AND status<>'revoked')",
            [&input.goal_id],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if existing {
        return Err("already_granted");
    }
    tx.execute("INSERT INTO grants(id,goal,terms,interval_s,cap,status,created) VALUES(?1,?2,?3,?4,?5,'granted',?6)",params![input.grant_id,input.goal_id,terms,input.interval_minutes*60,input.attempt_cap,time]).map_err(db_error)?;
    tx.commit().map_err(db_error)
}
fn selected(db: &Connection, s: &Selection) -> Result<Grant> {
    db.query_row("SELECT id,goal,terms,interval_s,cap,used,status,revision,next_due FROM grants WHERE id=?1 AND goal=?2 AND revision=?3",
        params![s.grant_id,s.goal_id,s.revision],grant_row).optional().map_err(db_error)?.ok_or("stale_grant")
}
fn grant_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Grant> {
    Ok(Grant {
        id: r.get(0)?,
        goal_id: r.get(1)?,
        terms: r.get(2)?,
        interval_minutes: r.get::<_, i64>(3)? / 60,
        attempt_cap: r.get(4)?,
        used: r.get(5)?,
        status: r.get(6)?,
        revision: r.get(7)?,
        next_due: r.get(8)?,
    })
}
pub fn change(dir: &Path, selection: Selection, change: Change, time: i64) -> Result<()> {
    goal(dir, &selection.goal_id)?;
    let mut db = connect(dir, false)?.ok_or("stale_grant")?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let g = selected(&tx, &selection)?;
    let (to, next) = match change {
        Change::Enable
            if matches!(g.status.as_str(), "granted" | "paused") && g.used < g.attempt_cap =>
        {
            ("enabled", Some(time + g.interval_minutes * 60))
        }
        Change::Pause if g.status == "enabled" => ("paused", None),
        Change::Revoke if g.status != "revoked" => ("revoked", None),
        _ => return Err("change_unavailable"),
    };
    tx.execute(
        "UPDATE grants SET status=?1,next_due=?2,revision=revision+1 WHERE id=?3",
        params![to, next, g.id],
    )
    .map_err(db_error)?;
    tx.execute(
        "UPDATE attempts SET status='stopped',finished=?1 WHERE grant_id=?2 AND status='reserved'",
        params![time, g.id],
    )
    .map_err(db_error)?;
    tx.commit().map_err(db_error)
}
pub fn view(dir: &Path, goal_id: &str) -> Result<View> {
    goal(dir, goal_id)?;
    let Some(mut db) = connect(dir, false)? else {
        return Ok(View {
            goal_id: goal_id.into(),
            ..View::default()
        });
    };
    let tx = db.transaction().map_err(db_error)?;
    let grant=tx.query_row("SELECT id,goal,terms,interval_s,cap,used,status,revision,next_due FROM grants WHERE goal=?1 ORDER BY rowid DESC LIMIT 1",[goal_id],grant_row).optional().map_err(db_error)?;
    let mut q=tx.prepare("SELECT a.id,a.trigger,a.status,a.started,a.finished,a.new_count,g.terms FROM attempts a JOIN grants g ON a.grant_id=g.id WHERE g.goal=?1 ORDER BY a.started DESC,a.rowid DESC LIMIT 12").map_err(db_error)?;
    let attempts = q
        .query_map([goal_id], |r| {
            Ok(Attempt {
                id: r.get(0)?,
                trigger: r.get(1)?,
                status: r.get(2)?,
                started: r.get(3)?,
                finished: r.get(4)?,
                new_count: r.get(5)?,
                terms: r.get(6)?,
            })
        })
        .map_err(db_error)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db_error)?;
    let mut q=tx.prepare("SELECT f.observation,f.found_at,g.terms FROM findings f JOIN grants g ON f.grant_id=g.id WHERE g.goal=?1 ORDER BY f.found_at DESC,f.rowid DESC LIMIT 50").map_err(db_error)?;
    let mut rows = q.query([goal_id]).map_err(db_error)?;
    let mut findings = Vec::new();
    while let Some(row) = rows.next().map_err(db_error)? {
        let listing = serde_json::from_str(&row.get::<_, String>(0).map_err(db_error)?)
            .map_err(|_| UNAVAILABLE)?;
        findings.push(Finding {
            listing,
            discovered_at: row.get(1).map_err(db_error)?,
            terms: row.get(2).map_err(db_error)?,
        });
    }
    Ok(View {
        goal_id: goal_id.into(),
        grant,
        attempts,
        findings,
    })
}
enum Trigger<'a> {
    Manual(&'a str),
    Scheduled,
}
struct Work {
    id: String,
    grant: Grant,
}
fn reserve(
    dir: &Path,
    selection: &Selection,
    trigger: Trigger<'_>,
    time: i64,
) -> Result<Option<Work>> {
    goal(dir, &selection.goal_id)?;
    let mut db = connect(dir, false)?.ok_or("stale_grant")?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let grant = selected(&tx, selection)?;
    let (slot, source, next) = match trigger {
        Trigger::Manual(key) => {
            validate_id(key).map_err(|_| "invalid_attempt")?;
            (format!("manual:{key}"), "manual", grant.next_due)
        }
        Trigger::Scheduled => {
            let Some(due) = grant.next_due else {
                return Ok(None);
            };
            if grant.status != "enabled" || due > time {
                return Ok(None);
            }
            (
                format!("scheduled:{due}"),
                "scheduled",
                Some(time + grant.interval_minutes * 60),
            )
        }
    };
    let exists: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM attempts WHERE grant_id=?1 AND slot=?2)",
            params![grant.id, slot],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if exists {
        return Ok(None);
    }
    if !matches!(grant.status.as_str(), "enabled" | "granted") || grant.used >= grant.attempt_cap {
        return Err("grant_unavailable");
    }
    let id = Uuid::new_v4().to_string();
    tx.execute("INSERT INTO attempts(id,grant_id,slot,revision,trigger,started,status) VALUES(?1,?2,?3,?4,?5,?6,'reserved')",params![id,grant.id,slot,grant.revision,source,time]).map_err(db_error)?;
    tx.execute(
        "UPDATE grants SET used=used+1,next_due=?1 WHERE id=?2",
        params![next, grant.id],
    )
    .map_err(db_error)?;
    tx.commit().map_err(db_error)?;
    Ok(Some(Work { id, grant }))
}
fn finish(dir: &Path, work: &Work, result: Result<Vec<LocalObservation>>, time: i64) -> Result<()> {
    let mut db = connect(dir, false)?.ok_or(UNAVAILABLE)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let allowed:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM attempts a JOIN grants g ON g.id=a.grant_id WHERE a.id=?1 AND a.status='reserved' AND g.id=?2 AND g.revision=a.revision AND g.status IN ('enabled','granted'))",params![work.id,work.grant.id],|r|r.get(0)).map_err(db_error)?;
    if !allowed {
        return Ok(());
    }
    let mut count = 0;
    let status = match result {
        Err(_) => "source_unavailable",
        Ok(items) => {
            for item in items {
                let observation = serde_json::to_string(&item).map_err(|_| UNAVAILABLE)?;
                count += tx.execute(
                    "INSERT INTO findings(goal,grant_id,item_key,revision,observation,attempt_id,found_at)
                     VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(goal,item_key,revision) DO NOTHING",
                    params![work.grant.goal_id, work.grant.id, item.key, item.revision, observation, work.id, time],
                ).map_err(db_error)?;
            }
            "completed"
        }
    };
    tx.execute(
        "UPDATE attempts SET status=?1,finished=?2,new_count=?3 WHERE id=?4",
        params![status, time, count as i64, work.id],
    )
    .map_err(db_error)?;
    tx.commit().map_err(db_error)
}
fn execute(dir: &Path, selection: &Selection, trigger: Trigger<'_>, time: i64) -> Result<()> {
    if let Some(work) = reserve(dir, selection, trigger, time)? {
        let result = local_search_sources::matching(dir, &work.grant.goal_id, &work.grant.terms);
        finish(dir, &work, result, now().max(time))?;
    }
    Ok(())
}
pub fn manual(dir: &Path, selection: Selection, intent: &str) -> Result<()> {
    execute(dir, &selection, Trigger::Manual(intent), now())
}
pub fn tick(dir: &Path, time: i64) -> Result<Vec<String>> {
    let Some(db) = connect(dir, false)? else {
        return Ok(vec![]);
    };
    let mut q=db.prepare("SELECT goal,id,revision FROM grants WHERE status='enabled' AND next_due<=?1 AND used<cap ORDER BY next_due,id").map_err(db_error)?;
    let due = q
        .query_map([time], |r| {
            Ok(Selection {
                goal_id: r.get(0)?,
                grant_id: r.get(1)?,
                revision: r.get(2)?,
            })
        })
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)?;
    drop(q);
    drop(db);
    let mut updated = Vec::new();
    for selection in due {
        if execute(dir, &selection, Trigger::Scheduled, time).is_ok() {
            updated.push(selection.goal_id);
        }
    }
    Ok(updated)
}
