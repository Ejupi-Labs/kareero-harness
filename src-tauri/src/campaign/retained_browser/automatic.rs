//! Reviewed one-citation browser navigation. The paired host owns the effect.
use super::*;

pub(super) const GRANT: &str = "retained_companion_grant";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Review {
    pub version: u8,
    pub reference: Reference,
    pub expires_at: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Authorize {
    pub version: u8,
    pub reference: Reference,
    pub expires_at: i64,
    pub grant_id: Uuid,
    pub review_digest: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Start {
    pub version: u8,
    pub reference: Reference,
    pub grant_id: Uuid,
    pub expected_grant_revision: u32,
    pub read_id: Uuid,
}

#[derive(Clone, Copy, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum GrantState {
    Active,
    Paused,
    Revoked,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Grant {
    version: u8,
    kind: String,
    reference: Reference,
    grant_id: Uuid,
    revision: u32,
    review_digest: String,
    campaign_revision: i64,
    expires_at: i64,
    navigation_budget: u8,
    state: GrantState,
    read_id: Option<Uuid>,
}

fn grant_digest(reference: Reference, target: &Target, expires_at: i64) -> Result<String> {
    digest(&(
        "retained-companion-navigation-grant-v1",
        reference,
        &target.review_digest,
        expires_at,
        1_u8,
    ))
}

fn active_target(
    root: &Path,
    tx: &Transaction<'_>,
    reference: Reference,
    expires_at: i64,
) -> Result<Target> {
    if expires_at <= now() {
        return Err(Error::ReviewUnavailable);
    }
    GoalStore::new(root)
        .get_existing_goal(&reference.goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    let target = target(tx, reference)?;
    if target.cited.len() > 1024
        || target.cited != target.full.as_str()
        || !campaign_running(tx, reference, target.revision)?
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(target)
}

fn campaign_running(tx: &Connection, reference: Reference, revision: i64) -> Result<bool> {
    let control = worker::settings(tx, &reference.campaign_id.to_string(), revision)?;
    Ok(!control.paused && !control.revoked)
}

pub fn review(root: &Path, input: Review) -> Result<Value> {
    input.reference.validate(input.version)?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let target = active_target(root, &tx, input.reference, input.expires_at)?;
    Ok(
        json!({"version":1,"status":"review","operation":"paired_browser_navigation",
        "reference":input.reference,"expiresAt":input.expires_at,"campaignRevision":target.revision,
        "reviewDigest":grant_digest(input.reference,&target,input.expires_at)?,"navigationBudget":1,
        "origin":target.display.origin().ascii_serialization(),"displayUrl":target.display.as_str()}),
    )
}

fn load(tx: &Connection, grant_id: Uuid) -> Result<Option<Grant>> {
    let row: Option<String> = tx
        .query_row(
            "SELECT receipt FROM requests WHERE id=?1",
            [grant_id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(database_error)?;
    row.map(|json| {
        let grant: Grant = serde_json::from_str(&json).map_err(|_| Error::RequestConflict)?;
        if grant.version != 1
            || grant.kind != GRANT
            || grant.grant_id != grant_id
            || grant.navigation_budget != 1
        {
            return Err(Error::RequestConflict);
        }
        Ok(grant)
    })
    .transpose()
}

pub(super) fn historical_grant(
    tx: &Transaction<'_>,
    id: Uuid,
    plans: &std::collections::BTreeMap<(Uuid, i64), Plan>,
) -> Result<Option<(Reference, i64, Option<Uuid>)>> {
    let grant = load(tx, id)?.ok_or(Error::ReviewUnavailable)?;
    let Some(review) = historical_review(tx, grant.reference, grant.campaign_revision, plans)?
    else {
        return Ok(None);
    };
    let hash: String = tx
        .query_row(
            "SELECT digest FROM requests WHERE id=?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .map_err(database_error)?;
    let expected = digest(&(
        "retained-companion-navigation-grant-v1",
        grant.reference,
        &review,
        grant.expires_at,
        1_u8,
    ))?;
    if grant.revision == 0 || grant.review_digest != expected || hash != expected {
        return Err(Error::StoreUnavailable);
    }
    Ok(Some((
        grant.reference,
        grant.campaign_revision,
        grant.read_id,
    )))
}

pub fn authorize(root: &Path, input: Authorize) -> Result<Grant> {
    input.reference.validate(input.version)?;
    ids(input.version, &[input.grant_id])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(grant) = load(&tx, input.grant_id)? {
        return if grant.reference == input.reference
            && grant.expires_at == input.expires_at
            && grant.review_digest == input.review_digest
        {
            Ok(grant)
        } else {
            Err(Error::RequestConflict)
        };
    }
    let target = active_target(root, &tx, input.reference, input.expires_at)?;
    if grant_digest(input.reference, &target, input.expires_at)? != input.review_digest {
        return Err(Error::ReviewUnavailable);
    }
    let grant = Grant {
        version: 1,
        kind: GRANT.into(),
        reference: input.reference,
        grant_id: input.grant_id,
        revision: 1,
        review_digest: input.review_digest,
        campaign_revision: target.revision,
        expires_at: input.expires_at,
        navigation_budget: 1,
        state: GrantState::Active,
        read_id: None,
    };
    tx.execute(
        "INSERT INTO requests VALUES (?1,?2,?3)",
        params![
            grant.grant_id.to_string(),
            grant.review_digest,
            wire(&grant)?
        ],
    )
    .map_err(database_error)?;
    tx.commit().map_err(|_| Error::UncertainAttempt)?;
    Ok(grant)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Status {
    pub version: u8,
    pub reference: Reference,
    pub grant_id: Uuid,
}

pub fn status(root: &Path, input: Status) -> Result<Grant> {
    input.reference.validate(input.version)?;
    ids(input.version, &[input.grant_id])?;
    let db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let grant = load(&db, input.grant_id)?.ok_or(Error::ReviewUnavailable)?;
    if grant.reference != input.reference {
        return Err(Error::ReviewUnavailable);
    }
    Ok(grant)
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlAction {
    Pause,
    Resume,
    Revoke,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Control {
    pub version: u8,
    pub reference: Reference,
    pub grant_id: Uuid,
    pub expected_grant_revision: u32,
    pub action: ControlAction,
}

fn update_grant(tx: &Transaction<'_>, grant: &Grant) -> Result<()> {
    if tx
        .execute(
            "UPDATE requests SET receipt=?3 WHERE id=?1 AND digest=?2",
            params![
                grant.grant_id.to_string(),
                grant.review_digest,
                wire(grant)?
            ],
        )
        .map_err(database_error)?
        != 1
    {
        return Err(Error::RequestConflict);
    }
    Ok(())
}

pub fn control(root: &Path, input: Control) -> Result<Grant> {
    input.reference.validate(input.version)?;
    ids(input.version, &[input.grant_id])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let mut grant = load(&tx, input.grant_id)?.ok_or(Error::ReviewUnavailable)?;
    if grant.reference != input.reference
        || grant.revision != input.expected_grant_revision
        || grant.state == GrantState::Revoked
    {
        return Err(Error::StaleRevision);
    }
    grant.state = match input.action {
        ControlAction::Pause => GrantState::Paused,
        ControlAction::Revoke => GrantState::Revoked,
        ControlAction::Resume => {
            let target = active_target(root, &tx, input.reference, grant.expires_at)?;
            if grant_digest(grant.reference, &target, grant.expires_at)? != grant.review_digest {
                return Err(Error::StaleRevision);
            }
            GrantState::Active
        }
    };
    grant.revision = grant.revision.checked_add(1).ok_or(Error::StaleRevision)?;
    update_grant(&tx, &grant)?;
    if let Some(read_id) = grant.read_id
        && let Some((digest, mut receipt)) = saved(&tx, read_id)?
        && receipt.reference == grant.reference
        && receipt.status == Outcome::Uncertain
        && receipt
            .navigation
            .as_ref()
            .is_some_and(|nav| nav.grant_id == grant.grant_id && !nav.dispatched)
    {
        receipt.status = Outcome::Stale;
        tx.execute(
            "UPDATE requests SET receipt=?3 WHERE id=?1 AND digest=?2",
            params![read_id.to_string(), digest, wire(&receipt)?],
        )
        .map_err(database_error)?;
    }
    tx.commit().map_err(|_| Error::UncertainAttempt)?;
    Ok(grant)
}

pub(super) fn unsettled(tx: &Connection, scope: Reference) -> Result<bool> {
    tx.query_row("SELECT EXISTS(SELECT 1 FROM requests
        WHERE json_extract(receipt,'$.kind') IN (?1,?2)
        AND json_extract(receipt,'$.reference.goalId')=?3 AND json_extract(receipt,'$.reference.campaignId')=?4
        AND json_extract(receipt,'$.reference.operationId')=?5 AND json_extract(receipt,'$.reference.verificationId')=?6
        AND json_extract(receipt,'$.status')='uncertain')",
        params![KIND,AUTO_KIND,scope.goal_id.to_string(),scope.campaign_id.to_string(),scope.operation_id.to_string(),scope.verification_id.to_string()],
        |row| row.get(0)).map_err(database_error)
}

pub fn admit(root: &Path, input: Start) -> Result<Admission> {
    input.reference.validate(input.version)?;
    ids(input.version, &[input.read_id, input.grant_id])?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let operation = digest(&(
        "retained-companion-automatic-read-v1",
        input.reference,
        input.grant_id,
        input.expected_grant_revision,
        input.read_id,
    ))?;
    if let Some((prior, receipt)) = saved(&tx, input.read_id)? {
        return if operation == prior
            && receipt.reference == input.reference
            && receipt.kind == AUTO_KIND
        {
            Ok(Admission::Existing(Box::new(receipt)))
        } else {
            Err(Error::RequestConflict)
        };
    }
    let mut grant = load(&tx, input.grant_id)?.ok_or(Error::ReviewUnavailable)?;
    if grant.reference != input.reference
        || grant.state != GrantState::Active
        || grant.revision != input.expected_grant_revision
        || grant.read_id.is_some()
        || unsettled(&tx, input.reference)?
    {
        return Err(Error::ReviewUnavailable);
    }
    let target = active_target(root, &tx, input.reference, grant.expires_at)?;
    if grant_digest(grant.reference, &target, grant.expires_at)? != grant.review_digest {
        return Err(Error::StaleRevision);
    }
    grant.read_id = Some(input.read_id);
    update_grant(&tx, &grant)?;
    let navigation = Navigation {
        grant_id: input.grant_id,
        grant_revision: grant.revision,
        dispatched: false,
    };
    let mut lease = reserve(
        &tx,
        input.reference,
        input.read_id,
        operation,
        target,
        Some(navigation),
    )?;
    lease.automatic_grant = Some(AutomaticGrant {
        revision: grant.revision,
        expires_at: grant.expires_at,
    });
    tx.commit().map_err(|_| Error::UncertainAttempt)?;
    Ok(Admission::Ready(Box::new(lease)))
}

pub(super) fn current_navigation(
    tx: &Connection,
    receipt: &Receipt,
    navigation: &Navigation,
    at: i64,
) -> Result<bool> {
    if !campaign_running(tx, receipt.reference, receipt.campaign_revision)? {
        return Ok(false);
    }
    Ok(load(tx, navigation.grant_id)?.is_some_and(|grant| {
        grant.reference == receipt.reference
            && grant.campaign_revision == receipt.campaign_revision
            && grant.revision == navigation.grant_revision
            && grant.read_id == Some(receipt.read_id)
            && grant.state == GrantState::Active
            && grant.expires_at > at
    }))
}

/// Call immediately before issuing the only navigation on the authenticated port.
/// The returned address is transient transport data, not a readback value.
pub fn claim_navigation<'a>(root: &Path, lease: &'a Lease) -> Result<&'a str> {
    let mut db = open(root, false)?.ok_or(Error::StoreUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let (digest, mut receipt) = saved(&tx, lease.read_id)?.ok_or(Error::ReviewUnavailable)?;
    let navigation = receipt
        .navigation
        .as_ref()
        .ok_or(Error::ReviewUnavailable)?;
    if digest != lease.operation_digest
        || receipt.reference != lease.reference
        || receipt.status != Outcome::Uncertain
        || navigation.dispatched
        || !current_navigation(&tx, &receipt, navigation, now())?
    {
        return Err(Error::ReviewUnavailable);
    }
    let current = target(&tx, lease.reference)?;
    if current.review_digest != lease.target.review_digest {
        return Err(Error::StaleRevision);
    }
    GoalStore::new(root)
        .get_existing_goal(&lease.reference.goal_id.to_string())
        .map_err(|_| Error::GoalUnavailable)?;
    receipt
        .navigation
        .as_mut()
        .ok_or(Error::ReviewUnavailable)?
        .dispatched = true;
    update_read(&tx, lease, &receipt)?;
    tx.commit().map_err(|_| Error::UncertainAttempt)?;
    Ok(lease.target.cited.as_str())
}
