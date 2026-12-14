//! Reviewed local evaluation criteria, independent of model search campaigns.
use super::*;
use crate::profile_fact_store::ProfileFactStore;

const REVIEW: &str = "local_evaluation_review";
const CONTEXT: &str = "local_evaluation_context";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewInput {
    version: u8,
    request_id: Uuid,
    pub(super) goal_id: Uuid,
    context_id: Uuid,
    expected_revision: i64,
    expires_at: i64,
    matching: MatchingPlan,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AuthorizeInput {
    version: u8,
    request_id: Uuid,
    pub(super) goal_id: Uuid,
    context_id: Uuid,
    expected_revision: i64,
    review_id: Uuid,
    review_digest: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GetInput {
    version: u8,
    pub(super) goal_id: Uuid,
    context_id: Uuid,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReviewReceipt {
    version: u8,
    kind: String,
    status: String,
    review_id: Uuid,
    review_digest: String,
    input: ReviewInput,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Context {
    version: u8,
    kind: String,
    status: String,
    pub(super) goal_id: Uuid,
    pub(super) context_id: Uuid,
    pub(super) revision: i64,
    pub(super) matching: MatchingPlan,
    authorization_id: Uuid,
    authorized_at: i64,
    review_id: Uuid,
    review_digest: String,
}

fn validate_goal(root: &Path, goal: Uuid) -> Result<()> {
    GoalStore::new(root)
        .get_existing_goal(&goal.to_string())
        .map(|_| ())
        .map_err(|_| Error::GoalUnavailable)
}
fn validate_facts(root: &Path, matching: &MatchingPlan) -> Result<()> {
    let facts = ProfileFactStore::new(root)
        .list()
        .map_err(|_| Error::StoreUnavailable)?;
    if matching.selected_facts.iter().all(|selected| {
        facts
            .iter()
            .any(|fact| fact.id == selected.id && fact.revision == selected.revision)
    }) {
        Ok(())
    } else {
        Err(Error::ReviewUnavailable)
    }
}
pub(super) fn context(
    tx: &Transaction<'_>,
    context_id: Uuid,
    goal: Uuid,
) -> Result<Option<Context>> {
    let raw: Option<(String, String, String)> = tx.query_row(
        "SELECT id,digest,receipt FROM requests WHERE json_extract(receipt,'$.kind')=?1 AND json_extract(receipt,'$.contextId')=?2 ORDER BY CAST(json_extract(receipt,'$.revision') AS INTEGER) DESC LIMIT 1",
        params![CONTEXT, context_id.to_string()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).optional().map_err(database_error)?;
    let Some((id, recorded_hash, raw)) = raw else {
        return Ok(None);
    };
    let saved: Context = stored(&raw)?;
    verify_context(tx, &id, &recorded_hash, &saved, context_id, goal)?;
    Ok(Some(saved))
}

// The historical reader verifies a specific row even after a later context revision.
pub(super) fn verify_historical_request(
    tx: &Transaction<'_>,
    id: Uuid,
    hash: &str,
    kind: &str,
    raw: &str,
) -> Result<bool> {
    match kind {
        REVIEW => read_review(tx, id).map(|_| true),
        CONTEXT => {
            let saved: Context = stored(raw)?;
            verify_context(
                tx,
                &id.to_string(),
                hash,
                &saved,
                saved.context_id,
                saved.goal_id,
            )?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn verify_context(
    tx: &Transaction<'_>,
    id: &str,
    recorded_hash: &str,
    saved: &Context,
    context_id: Uuid,
    goal: Uuid,
) -> Result<()> {
    if saved.version != 1
        || saved.kind != CONTEXT
        || saved.status != "authorized"
        || saved.context_id != context_id
        || saved.goal_id != goal
        || saved.revision < 1
        || id != saved.authorization_id.to_string()
        || !saved.matching.validate()
    {
        return Err(Error::ReviewUnavailable);
    }
    let reviewed = read_review(tx, saved.review_id)?;
    let approval = AuthorizeInput {
        version: 1,
        request_id: saved.authorization_id,
        goal_id: goal,
        context_id,
        expected_revision: saved.revision - 1,
        review_id: saved.review_id,
        review_digest: saved.review_digest.clone(),
    };
    if recorded_hash != digest(&(CONTEXT, &approval))?
        || reviewed.input.goal_id != goal
        || reviewed.input.context_id != context_id
        || reviewed.input.expected_revision != saved.revision - 1
        || reviewed.input.matching != saved.matching
        || reviewed.review_digest != saved.review_digest
        || !valid_expiry(reviewed.input.expires_at, saved.authorized_at)
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(())
}
fn revision(tx: &Transaction<'_>, context_id: Uuid, goal: Uuid, expected: i64) -> Result<()> {
    if expected < 0 {
        return Err(Error::InvalidRequest);
    }
    if context(tx, context_id, goal)?.map_or(0, |row| row.revision) == expected {
        Ok(())
    } else {
        Err(Error::StaleRevision)
    }
}
fn review_digest(id: Uuid, input: &ReviewInput) -> Result<String> {
    digest(&(REVIEW, id, input))
}
fn valid_expiry(expires: i64, at: i64) -> bool {
    expires > at && expires.checked_sub(at).is_some_and(|d| d <= 31 * 86400)
}
fn read_review(tx: &Transaction<'_>, id: Uuid) -> Result<ReviewReceipt> {
    let row: Option<(String, String)> = tx
        .query_row(
            "SELECT digest,receipt FROM requests WHERE id=?1",
            [id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    let (hash, raw) = row.ok_or(Error::ReviewUnavailable)?;
    let saved: ReviewReceipt = stored(&raw)?;
    if saved.version != 1
        || saved.kind != REVIEW
        || saved.status != "review"
        || saved.review_id != id
        || saved.input.request_id != id
        || !saved.input.matching.validate()
        || hash != digest(&(REVIEW, &saved.input))?
        || saved.review_digest != review_digest(id, &saved.input)?
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(saved)
}

pub(super) fn review(root: &Path, input: ReviewInput, at: i64) -> Result<Value> {
    ids(
        input.version,
        &[input.request_id, input.goal_id, input.context_id],
    )?;
    if !input.matching.validate() {
        return Err(Error::InvalidRequest);
    }
    validate_goal(root, input.goal_id)?;
    let hash = digest(&(REVIEW, &input))?;
    let mut db = open(root, true)?.ok_or(Error::StoreUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    let at = now().max(at);
    if !valid_expiry(input.expires_at, at) {
        return Err(Error::InvalidRequest);
    }
    validate_facts(root, &input.matching)?;
    revision(
        &tx,
        input.context_id,
        input.goal_id,
        input.expected_revision,
    )?;
    if !valid_expiry(input.expires_at, now().max(at)) {
        return Err(Error::ReviewUnavailable);
    }
    let receipt = ReviewReceipt {
        version: 1,
        kind: REVIEW.into(),
        status: "review".into(),
        review_id: input.request_id,
        review_digest: review_digest(input.request_id, &input)?,
        input: input.clone(),
    };
    record(
        tx,
        input.request_id,
        &hash,
        serde_json::to_value(receipt).map_err(|_| Error::StoreUnavailable)?,
    )
}

pub(super) fn authorize(root: &Path, input: AuthorizeInput, at: i64) -> Result<Value> {
    ids(
        input.version,
        &[
            input.request_id,
            input.goal_id,
            input.context_id,
            input.review_id,
        ],
    )?;
    if input.review_digest.len() != 64
        || !input
            .review_digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(Error::InvalidRequest);
    }
    validate_goal(root, input.goal_id)?;
    let hash = digest(&(CONTEXT, &input))?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    let at = now().max(at);
    let saved = read_review(&tx, input.review_id)?;
    if saved.kind != REVIEW
        || saved.status != "review"
        || saved.version != 1
        || saved.review_id != input.review_id
        || saved.review_digest != input.review_digest
        || saved.review_digest != review_digest(saved.review_id, &saved.input)?
        || saved.input.goal_id != input.goal_id
        || saved.input.context_id != input.context_id
        || saved.input.expected_revision != input.expected_revision
        || !valid_expiry(saved.input.expires_at, at)
    {
        return Err(Error::ReviewUnavailable);
    }
    revision(
        &tx,
        input.context_id,
        input.goal_id,
        input.expected_revision,
    )?;
    let used: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM requests WHERE json_extract(receipt,'$.kind')=?1 AND json_extract(receipt,'$.reviewId')=?2)", params![CONTEXT, input.review_id.to_string()], |r| r.get(0)).map_err(database_error)?;
    if used {
        return Err(Error::RequestConflict);
    }
    validate_facts(root, &saved.input.matching)?;
    let at = now().max(at);
    if !valid_expiry(saved.input.expires_at, at) {
        return Err(Error::ReviewUnavailable);
    }
    let receipt = Context {
        version: 1,
        kind: CONTEXT.into(),
        status: "authorized".into(),
        goal_id: input.goal_id,
        context_id: input.context_id,
        revision: input
            .expected_revision
            .checked_add(1)
            .ok_or(Error::InvalidRequest)?,
        matching: saved.input.matching,
        authorization_id: input.request_id,
        authorized_at: at,
        review_id: input.review_id,
        review_digest: input.review_digest,
    };
    record(
        tx,
        input.request_id,
        &hash,
        serde_json::to_value(receipt).map_err(|_| Error::StoreUnavailable)?,
    )
}

pub(super) fn get(root: &Path, input: GetInput) -> Result<Value> {
    ids(input.version, &[input.goal_id, input.context_id])?;
    validate_goal(root, input.goal_id)?;
    let Some(mut db) = open(root, false)? else {
        return Ok(json!({"version":1,"status":"absent"}));
    };
    let tx = db.transaction().map_err(database_error)?;
    let result = context(&tx, input.context_id, input.goal_id)?;
    match result {
        Some(value) => serde_json::to_value(value).map_err(|_| Error::StoreUnavailable),
        None => Ok(json!({"version":1,"status":"absent"})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goals::CreateGoalInput;

    fn matching(label: &str, hours: &str) -> Value {
        json!({"criteria":[{"key":"hours","label":label,"mode":"required","rule":{"kind":"offer",
            "phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],"accepted":hours,
            "values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}}],
            "selectedFacts":[],"unknownEvidence":"ask","coverage":{"headings":["Requirements"],
            "obligationMarkers":["required"],"contextSentences":[],"noRequirementsSentences":[]}})
    }
    async fn call(root: &Path, name: &str, input: &Value) -> Result<Value> {
        let command = Command::from_name(name).unwrap();
        execute(root, command, input.to_string().as_bytes(), |_| async {
            panic!("unexpected model search")
        })
        .await
    }

    #[test]
    fn local_criteria_are_reviewed_goal_bound_and_never_schedule_discovery() {
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let goal = Uuid::new_v4();
            let other = Uuid::new_v4();
            let context_id = Uuid::new_v4();
            for id in [goal, other] {
                GoalStore::new(root)
                    .create_goal(CreateGoalInput {
                        id: id.to_string(),
                        title: "Synthetic goal".into(),
                        aim: None,
                    })
                    .unwrap();
            }
            let request_id = Uuid::new_v4();
            let review = json!({"version":1,"requestId":request_id,"goalId":goal,"contextId":context_id,
                "expectedRevision":0,"expiresAt":now()+600,"matching":matching("Weekly hours", "20 hours")});
            let first = call(root, "review-local-context", &review).await.unwrap();
            assert_eq!(first["status"], "review");
            assert_eq!(
                call(root, "review-local-context", &review).await.unwrap(),
                first
            );
            let authorize_id = Uuid::new_v4();
            let approve = json!({"version":1,"requestId":authorize_id,"goalId":goal,"contextId":context_id,
                "expectedRevision":0,"reviewId":request_id,"reviewDigest":first["reviewDigest"]});
            let saved = call(root, "authorize-local-context", &approve)
                .await
                .unwrap();
            assert_eq!(saved["revision"], 1);
            assert_eq!(saved["matching"], review["matching"]);
            assert_eq!(
                call(root, "authorize-local-context", &approve)
                    .await
                    .unwrap(),
                saved
            );
            assert_eq!(
                call(
                    root,
                    "local-context",
                    &json!({"version":1,"goalId":goal,"contextId":context_id})
                )
                .await
                .unwrap(),
                saved
            );
            assert!(
                call(
                    root,
                    "local-context",
                    &json!({"version":1,"goalId":other,"contextId":context_id})
                )
                .await
                .is_err()
            );
            let mut changed = approve.clone();
            changed["reviewDigest"] = json!("0".repeat(64));
            assert_eq!(
                call(root, "authorize-local-context", &changed).await,
                Err(Error::RequestConflict)
            );
            let mut duplicate = approve;
            duplicate["requestId"] = json!(Uuid::new_v4());
            assert!(
                call(root, "authorize-local-context", &duplicate)
                    .await
                    .is_err()
            );
            let revision_id = Uuid::new_v4();
            let revised = json!({"version":1,"requestId":revision_id,"goalId":goal,"contextId":context_id,
                "expectedRevision":1,"expiresAt":now()+600,"matching":matching("Weekly hours", "30 hours")});
            let reviewed = call(root, "review-local-context", &revised).await.unwrap();
            let accepted = call(
                root,
                "authorize-local-context",
                &json!({"version":1,"requestId":Uuid::new_v4(),
                "goalId":goal,"contextId":context_id,"expectedRevision":1,"reviewId":revision_id,
                "reviewDigest":reviewed["reviewDigest"]}),
            )
            .await
            .unwrap();
            assert_eq!(accepted["revision"], 2);
            assert_eq!(
                call(
                    root,
                    "local-context",
                    &json!({"version":1,"goalId":goal,"contextId":context_id})
                )
                .await
                .unwrap(),
                accepted
            );
            let second_goal = Uuid::new_v4();
            GoalStore::new(root)
                .create_goal(CreateGoalInput {
                    id: second_goal.to_string(),
                    title: "Other synthetic goal".into(),
                    aim: None,
                })
                .unwrap();
            let second = json!({"version":1,"requestId":Uuid::new_v4(),"goalId":second_goal,"contextId":Uuid::new_v4(),
                "expectedRevision":0,"expiresAt":now()+600,"matching":matching("Weekly hours", "40 hours")});
            assert_eq!(
                call(root, "review-local-context", &second).await.unwrap()["status"],
                "review"
            );
            assert_eq!(
                call(root, "run-due", &json!({"version":1})).await.unwrap()["status"],
                "idle"
            );
            let db = open(root, false).unwrap().unwrap();
            assert_eq!(
                db.query_row("SELECT count(*) FROM campaigns", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                0
            );
            assert_eq!(
                db.query_row("SELECT count(*) FROM attempts", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                0
            );
        });
    }
}
