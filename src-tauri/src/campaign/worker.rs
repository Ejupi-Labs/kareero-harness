use super::*;

pub(super) const CONTROL_SCHEMA: &str = "CREATE TABLE campaign_controls(campaign TEXT PRIMARY KEY REFERENCES campaigns(id), plan_revision INTEGER NOT NULL, revision INTEGER NOT NULL CHECK(revision>0), background_enabled INTEGER NOT NULL CHECK(background_enabled IN (0,1)), paused INTEGER NOT NULL CHECK(paused IN (0,1))) STRICT";

pub(super) const REVOCATION_SCHEMA: &str = "CREATE TABLE campaign_revocations(campaign TEXT NOT NULL REFERENCES campaigns(id), plan_revision INTEGER NOT NULL CHECK(plan_revision>0), PRIMARY KEY(campaign,plan_revision)) STRICT";

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Settings {
    control_revision: i64,
    background_enabled: bool,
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

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Action {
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
        Action::Pause => current.paused = true,
        Action::Resume => current.paused = false,
        Action::Revoke => {
            current.background_enabled = false;
            current.paused = true;
            current.revoked = true;
        }
    }
    let schema = version(&tx)?;
    if schema == 1 {
        tx.execute_batch(CONTROL_SCHEMA).map_err(database_error)?;
        tx.pragma_update(None, "user_version", 2_i64)
            .map_err(database_error)?;
    }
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
    current.control_revision = current
        .control_revision
        .checked_add(1)
        .ok_or(Error::StoreUnavailable)?;
    tx.execute(
        "INSERT INTO campaign_controls VALUES(?1,?2,?3,?4,?5) ON CONFLICT(campaign) DO UPDATE SET
         plan_revision=excluded.plan_revision,revision=excluded.revision,background_enabled=excluded.background_enabled,paused=excluded.paused",
        params![campaign, input.expected_revision, current.control_revision, current.background_enabled, current.paused],
    ).map_err(database_error)?;
    record(
        tx,
        input.request_id,
        &hash,
        json!({"version":1,"status":"control_updated","campaignId":input.campaign_id,
        "revision":input.expected_revision,"control":current}),
    )
}

pub(super) fn claim_filter(db: &Connection) -> Result<String> {
    let schema = version(db)?;
    let control = match schema {
        1 => "",
        2 | 3 => {
            "AND NOT EXISTS(SELECT 1 FROM campaign_controls c WHERE c.campaign=campaigns.id AND c.plan_revision=campaigns.revision AND c.paused=1)"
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
