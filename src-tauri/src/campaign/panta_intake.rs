//! Local admission of a retained Panta source. No provider I/O occurs here.
use super::{
    local_context,
    panta_source::{self, Anchor, Reference},
    *,
};

const REVIEW: &str = "panta_intake_review";
pub(super) const INTAKE: &str = "panta_source_occurrence";

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Scope {
    Campaign {
        campaign_id: Uuid,
        expected_revision: i64,
    },
    Local {
        context_id: Uuid,
        expected_revision: i64,
    },
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewInput {
    version: u8,
    request_id: Uuid,
    pub(super) goal_id: Uuid,
    pub(super) scope: Scope,
    source: Reference,
    expires_at: i64,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AuthorizeInput {
    version: u8,
    request_id: Uuid,
    pub(super) goal_id: Uuid,
    review_id: Uuid,
    review_digest: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GetInput {
    version: u8,
    pub(super) goal_id: Uuid,
    operation_id: Uuid,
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
    anchor: Anchor,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Occurrence {
    version: u8,
    kind: String,
    status: String,
    source_kind: String,
    pub(super) goal_id: Uuid,
    pub(super) operation_id: Uuid,
    pub(super) scope: Scope,
    pub(super) anchor: Anchor,
    review_id: Uuid,
    review_digest: String,
    authorized_at: i64,
}

pub(super) fn scope(tx: &Transaction<'_>, value: &Scope, goal: Uuid, at: i64) -> Result<()> {
    match value {
        Scope::Campaign {
            campaign_id,
            expected_revision,
        } => {
            ids(1, &[*campaign_id])?;
            let row: Option<(i64, String)> = tx
                .query_row(
                    "SELECT revision,plan FROM campaigns WHERE id=?1",
                    [campaign_id.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(database_error)?;
            let (revision, raw) = row.ok_or(Error::ReviewUnavailable)?;
            let plan: Plan = stored(&raw)?;
            if revision != *expected_revision {
                return Err(Error::StaleRevision);
            }
            if plan.goal_id != goal || plan.expires_at <= at {
                return Err(Error::ReviewUnavailable);
            }
        }
        Scope::Local {
            context_id,
            expected_revision,
        } => {
            ids(1, &[*context_id])?;
            let saved =
                local_context::context(tx, *context_id, goal)?.ok_or(Error::ReviewUnavailable)?;
            if saved.revision != *expected_revision {
                return Err(Error::StaleRevision);
            }
        }
    }
    Ok(())
}
fn valid_expiry(expires: i64, at: i64) -> bool {
    expires > at && expires.checked_sub(at).is_some_and(|d| d <= 31 * 86400)
}
fn unsupported_scope(goal: Uuid) -> Value {
    json!({"version":1,"status":"unsupported_scope","reason":"campaign_scope_not_supported","goalId":goal,
        "message":"Panta sources can currently be assessed with local criteria. No campaign approval was created."})
}
fn review_digest(id: Uuid, input: &ReviewInput, anchor: &Anchor) -> Result<String> {
    digest(&(REVIEW, id, input, anchor))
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
        || saved.input.source != saved.anchor.reference
        || saved.input.goal_id != saved.anchor.reference.goal_id
        || hash != digest(&(REVIEW, &saved.input))?
        || saved.review_digest != review_digest(id, &saved.input, &saved.anchor)?
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(saved)
}

pub(super) fn verify_historical_request(
    tx: &Transaction<'_>,
    id: Uuid,
    kind: &str,
    raw: &str,
) -> Result<bool> {
    match kind {
        REVIEW => read_review(tx, id).map(|_| true),
        INTAKE => {
            let saved: Occurrence = stored(raw)?;
            load(tx, saved.goal_id, id).map(|_| true)
        }
        _ => Ok(false),
    }
}

pub(super) fn review(root: &Path, input: ReviewInput, at: i64) -> Result<Value> {
    ids(input.version, &[input.request_id, input.goal_id])?;
    if input.source.goal_id != input.goal_id {
        return Err(Error::InvalidRequest);
    }
    let hash = digest(&(REVIEW, &input))?;
    let Some(mut db) = open(root, false)? else {
        return if matches!(&input.scope, Scope::Campaign { .. }) {
            Ok(unsupported_scope(input.goal_id))
        } else {
            Err(Error::ReviewUnavailable)
        };
    };
    {
        let tx = db.transaction().map_err(database_error)?;
        if let Some(prior) = replay(&tx, input.request_id, &hash)? {
            return Ok(prior);
        }
    }
    if matches!(&input.scope, Scope::Campaign { .. }) {
        return Ok(unsupported_scope(input.goal_id));
    }
    if !valid_expiry(input.expires_at, at) {
        return Err(Error::InvalidRequest);
    }
    let anchor = panta_source::resolve(root, input.source.clone())?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    let at = now().max(at);
    if !valid_expiry(input.expires_at, at) {
        return Err(Error::ReviewUnavailable);
    }
    scope(&tx, &input.scope, input.goal_id, at)?;
    let receipt = ReviewReceipt {
        version: 1,
        kind: REVIEW.into(),
        status: "review".into(),
        review_id: input.request_id,
        review_digest: review_digest(input.request_id, &input, &anchor)?,
        input: input.clone(),
        anchor,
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
        &[input.request_id, input.goal_id, input.review_id],
    )?;
    if input.review_digest.len() != 64
        || !input
            .review_digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(Error::InvalidRequest);
    }
    let hash = digest(&(INTAKE, &input))?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let initial = {
        let tx = db.transaction().map_err(database_error)?;
        if let Some(prior) = replay(&tx, input.request_id, &hash)? {
            return Ok(prior);
        }
        read_review(&tx, input.review_id)?
    };
    if initial.input.goal_id != input.goal_id || initial.review_digest != input.review_digest {
        return Err(Error::ReviewUnavailable);
    }
    if matches!(&initial.input.scope, Scope::Campaign { .. }) {
        return Err(Error::ReviewUnavailable);
    }
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    if let Some(prior) = replay(&tx, input.request_id, &hash)? {
        return Ok(prior);
    }
    panta_source::with_rejoined(root, &initial.anchor, || {
        let at = now().max(at);
        let saved = read_review(&tx, input.review_id)?;
        if saved.input.goal_id != input.goal_id
            || saved.review_digest != input.review_digest
            || saved.anchor != initial.anchor
            || !valid_expiry(saved.input.expires_at, at)
        {
            return Err(Error::ReviewUnavailable);
        }
        scope(&tx, &saved.input.scope, input.goal_id, at)?;
        let used: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM requests WHERE json_extract(receipt,'$.kind')=?1 AND json_extract(receipt,'$.reviewId')=?2)", params![INTAKE, input.review_id.to_string()], |r| r.get(0)).map_err(database_error)?;
        if used {
            return Err(Error::RequestConflict);
        }
        let receipt = Occurrence {
            version: 1,
            kind: INTAKE.into(),
            status: "unverified".into(),
            source_kind: "panta".into(),
            goal_id: input.goal_id,
            operation_id: input.request_id,
            scope: saved.input.scope,
            anchor: saved.anchor,
            review_id: input.review_id,
            review_digest: input.review_digest.clone(),
            authorized_at: at,
        };
        record(
            tx,
            input.request_id,
            &hash,
            serde_json::to_value(receipt).map_err(|_| Error::StoreUnavailable)?,
        )
    })
}

pub(super) fn get(root: &Path, input: GetInput) -> Result<Value> {
    ids(input.version, &[input.goal_id, input.operation_id])?;
    let Some(mut db) = open(root, false)? else {
        return Err(Error::ReviewUnavailable);
    };
    let tx = db.transaction().map_err(database_error)?;
    let saved = load(&tx, input.goal_id, input.operation_id)?;
    serde_json::to_value(saved).map_err(|_| Error::StoreUnavailable)
}

/// Bind the immutable occurrence to its original review without inventing a
/// discovery attempt. The caller owns the surrounding transaction.
pub(super) fn load(tx: &Transaction<'_>, goal_id: Uuid, operation_id: Uuid) -> Result<Occurrence> {
    let row: Option<(String, String)> = tx
        .query_row(
            "SELECT digest,receipt FROM requests WHERE id=?1",
            [operation_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    let (hash, raw) = row.ok_or(Error::ReviewUnavailable)?;
    let saved: Occurrence = stored(&raw)?;
    let reviewed = read_review(tx, saved.review_id)?;
    let approval = AuthorizeInput {
        version: 1,
        request_id: saved.operation_id,
        goal_id: saved.goal_id,
        review_id: saved.review_id,
        review_digest: saved.review_digest.clone(),
    };
    if saved.version != 1
        || saved.kind != INTAKE
        || saved.status != "unverified"
        || saved.source_kind != "panta"
        || saved.goal_id != goal_id
        || saved.operation_id != operation_id
        || saved.scope != reviewed.input.scope
        || saved.anchor != reviewed.anchor
        || saved.review_digest != reviewed.review_digest
        || !valid_expiry(reviewed.input.expires_at, saved.authorized_at)
        || hash != digest(&(INTAKE, &approval))?
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{goals::CreateGoalInput, pending_source_store, vacancies::Lead};

    fn link_key(parts: &[&str]) -> String {
        let mut hash = Sha256::new();
        for part in parts {
            hash.update((part.len() as u64).to_be_bytes());
            hash.update(part.as_bytes());
        }
        format!("{:x}", hash.finalize())
    }
    async fn call(root: &Path, name: &str, value: &Value) -> Result<Value> {
        // Boxed: a debug build keeps room on the stack for the future of each
        // call of a test, and the longest test makes many.
        Box::pin(execute_with_reader(
            root,
            Command::from_name(name).unwrap(),
            value.to_string().as_bytes(),
            |_| async { panic!("unexpected discovery") },
            |_| async { panic!("unexpected official read") },
        ))
        .await
    }
    fn prepared_letter(
        root: &Path,
        context: Uuid,
        assessment: Uuid,
        selection: &crate::vacancy_assessment::Selection,
    ) -> crate::career_documents::StoredDocument {
        use crate::campaign_materials::{FactChoice, Kind, Request, Reviews};
        use crate::profile_fact_store::ProfileFactStore;
        use crate::profile_facts::{ConfirmationInput, ConfirmationResult, normalize};
        let confirmation = normalize(ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: None,
            expected_revision: None,
            kind: "employment".into(),
            contribution: "Inspected incoming goods.".into(),
            source: "Synthetic work log".into(),
        })
        .unwrap();
        let ConfirmationResult::Committed { current_fact, .. } =
            ProfileFactStore::new(root).confirm(confirmation).unwrap()
        else {
            panic!("expected a confirmed fact")
        };
        let request = Request {
            operation_id: None,
            campaign_id: None,
            panta_context_id: Some(context),
            assessment_id: assessment,
            selection: selection.clone(),
            kind: Kind::Letter,
            language: "en".into(),
            facts: vec![FactChoice {
                id: current_fact.id,
                revision: current_fact.revision,
                wording: current_fact.contribution,
            }],
            narrative: None,
        };
        let materials = Reviews::default();
        let mut wrong_scope = request.clone();
        wrong_scope.campaign_id = Some(context);
        assert!(materials.review(root, wrong_scope.clone()).is_err());
        wrong_scope.panta_context_id = None;
        assert!(materials.review(root, wrong_scope).is_err());
        let review = materials.review(root, request).unwrap();
        let reviewed = materials.present(root, &review.operation).unwrap();
        let saved = materials.save(root, &reviewed.operation).unwrap();
        assert_eq!(saved.filename, "Cover letter.docx");
        assert_eq!(saved.content_digest, reviewed.content_digest);
        saved
    }

    #[test]
    fn retained_intake_is_local_bound_and_recoverable_without_a_search() {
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
            let matching = json!({"criteria":[{"key":"hours","label":"Hours","mode":"required","rule":{"kind":"offer",
                "phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],"accepted":"20 hours",
                "values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}}],"selectedFacts":[],
                "unknownEvidence":"ask","coverage":{"headings":["Requirements"],"obligationMarkers":["required"],"contextSentences":[],"noRequirementsSentences":[]}});
            let context_review_id = Uuid::new_v4();
            let context_review=call(root,"review-local-context",&json!({"version":1,"requestId":context_review_id,"goalId":goal,
                "contextId":context_id,"expectedRevision":0,"expiresAt":now()+600,"matching":matching})).await.unwrap();
            call(root,"authorize-local-context",&json!({"version":1,"requestId":Uuid::new_v4(),"goalId":goal,
                "contextId":context_id,"expectedRevision":0,"reviewId":context_review_id,"reviewDigest":context_review["reviewDigest"]})).await.unwrap();
            let url =
                "https://jobs.lever.co/fixture/3e4be417-5d1b-4797-a7fe-48ef6c20f5aa?ref=synthetic";
            let source_key = link_key(&["posting", "p1", "s1", url]);
            let lead: Lead=serde_json::from_value(json!({"listingId":"synthetic","title":"Synthetic posting","employer":null,
                "locationClass":"unknown","locationText":null,"employmentType":null,"jobUrl":null,"jobOpenKey":null,
                "activeInIndex":null,"matchedLocation":null,"countries":[],"sources":[{"postingId":"p1","sourceId":"s1",
                "sourceName":"Synthetic source","sourceKind":null,"sourceUrl":url,"openKey":source_key.clone(),"linkStatus":"https",
                "availability":"unknown","freshness":null,"observedOpenAt":null,"verifiedOpenAt":null,"lastSeenAt":null,
                "publishedAt":null,"active":null,"sourceEnabled":true}]})).unwrap();
            let pending = pending_source_store::keep(
                root,
                &goal.to_string(),
                "synthetic-read",
                "323e4567-e89b-42d3-a456-426614174000",
                lead,
                vec!["workplace".into()],
                "2026-01-01T00:00:00Z".into(),
            )
            .unwrap();
            let campaign_review_id = Uuid::new_v4();
            let campaign_request = json!({"version":1,"requestId":campaign_review_id,"goalId":goal,
                "scope":{"kind":"campaign","campaignId":Uuid::new_v4(),"expectedRevision":1},
                "source":{"goalId":goal,"pendingId":pending.id,"sourceKey":source_key},"expiresAt":now()+600});
            let unsupported = call(root, "review-panta-intake", &campaign_request)
                .await
                .unwrap();
            assert_eq!(unsupported["status"], "unsupported_scope");
            assert_eq!(unsupported["reason"], "campaign_scope_not_supported");
            assert!(
                unsupported["message"]
                    .as_str()
                    .unwrap()
                    .contains("local criteria")
            );
            let legacy_input: ReviewInput =
                serde_json::from_value(campaign_request.clone()).unwrap();
            let anchor = panta_source::resolve(root, legacy_input.source.clone()).unwrap();
            let legacy_digest = review_digest(campaign_review_id, &legacy_input, &anchor).unwrap();
            let legacy = ReviewReceipt {
                version: 1,
                kind: REVIEW.into(),
                status: "review".into(),
                review_id: campaign_review_id,
                review_digest: legacy_digest.clone(),
                input: legacy_input.clone(),
                anchor: anchor.clone(),
            };
            let mut db = open(root, false).unwrap().unwrap();
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            let count: i64 = tx
                .query_row(
                    "SELECT count(*) FROM requests WHERE id=?1",
                    [campaign_review_id.to_string()],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(count, 0);
            let legacy_value = record(
                tx,
                campaign_review_id,
                &digest(&(REVIEW, &legacy_input)).unwrap(),
                serde_json::to_value(&legacy).unwrap(),
            )
            .unwrap();
            assert_eq!(
                call(root, "review-panta-intake", &campaign_request)
                    .await
                    .unwrap(),
                legacy_value
            );
            let new_campaign_approval = json!({"version":1,"requestId":Uuid::new_v4(),"goalId":goal,
                "reviewId":campaign_review_id,"reviewDigest":legacy_digest});
            assert_eq!(
                call(root, "authorize-panta-intake", &new_campaign_approval).await,
                Err(Error::ReviewUnavailable)
            );
            let historical_id = Uuid::new_v4();
            let historical_approval = AuthorizeInput {
                version: 1,
                request_id: historical_id,
                goal_id: goal,
                review_id: campaign_review_id,
                review_digest: legacy.review_digest.clone(),
            };
            let historical = Occurrence {
                version: 1,
                kind: INTAKE.into(),
                status: "unverified".into(),
                source_kind: "panta".into(),
                goal_id: goal,
                operation_id: historical_id,
                scope: legacy_input.scope.clone(),
                anchor,
                review_id: campaign_review_id,
                review_digest: legacy.review_digest,
                authorized_at: now(),
            };
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            let historical_value = record(
                tx,
                historical_id,
                &digest(&(INTAKE, &historical_approval)).unwrap(),
                serde_json::to_value(historical).unwrap(),
            )
            .unwrap();
            let historical_request = serde_json::to_value(&historical_approval).unwrap();
            assert_eq!(
                call(root, "authorize-panta-intake", &historical_request)
                    .await
                    .unwrap(),
                historical_value
            );
            assert_eq!(
                call(
                    root,
                    "panta-intake",
                    &json!({"version":1,"goalId":goal,"operationId":historical_id})
                )
                .await
                .unwrap(),
                historical_value
            );
            drop(db);
            let review_id = Uuid::new_v4();
            let request = json!({"version":1,"requestId":review_id,"goalId":goal,
                "scope":{"kind":"local","contextId":context_id,"expectedRevision":1},
                "source":{"goalId":goal,"pendingId":pending.id,"sourceKey":source_key},"expiresAt":now()+600});
            let reviewed = call(root, "review-panta-intake", &request).await.unwrap();
            assert_eq!(reviewed["status"], "review");
            let operation = Uuid::new_v4();
            let approve = json!({"version":1,"requestId":operation,"goalId":goal,"reviewId":review_id,"reviewDigest":reviewed["reviewDigest"]});
            let admitted = call(root, "authorize-panta-intake", &approve)
                .await
                .unwrap();
            assert_eq!(admitted["sourceKind"], "panta");
            assert_eq!(admitted["status"], "unverified");
            assert_eq!(admitted["anchor"]["sourceUrl"], url);
            let official_review = call(
                root,
                "review-panta-official",
                &json!({"version":1,"goalId":goal,"operationId":operation}),
            )
            .await
            .unwrap();
            assert_eq!(official_review["sourceUrl"], url);
            assert_eq!(official_review["authority"], "lever");
            let verification = Uuid::new_v4();
            let read = json!({"version":1,"requestId":verification,"goalId":goal,"operationId":operation,"reviewDigest":official_review["reviewDigest"]});
            let mut bad = read.clone();
            bad["reviewDigest"] = json!("0".repeat(64));
            assert!(call(root, "read-panta-official", &bad).await.is_err());
            let calls = std::cell::Cell::new(0);
            let saved = execute_with_reader(
                root,
                Command::ReadPantaOfficial,
                read.to_string().as_bytes(),
                |_| async { panic!("unexpected discovery") },
                |route| {
                    let verify::RouteRequest::OfficialApi(target) = route else {
                        panic!("wrong route")
                    };
                    assert_eq!(target.source_url, url);
                    calls.set(calls.get() + 1);
                    std::future::ready(verify::RouteOutcome::OfficialApi(
                        provider_connections::ats_posting::Outcome::Verified(Box::new(
                            provider_connections::ats_posting::Posting {
                                target,
                                title: "Synthetic position".into(),
                                organization: None,
                                location: Some("Synthetic market".into()),
                                content: "<h2>Requirements</h2><p>Relevant work.</p>".into(),
                                response_sha256: "d".repeat(64),
                                apply_url: None,
                            },
                        )),
                    ))
                },
            )
            .await
            .unwrap();
            assert_eq!(saved["status"], "verified");
            assert_eq!(calls.get(), 1);
            let replayed = call(root, "read-panta-official", &read).await.unwrap();
            assert_eq!(replayed, saved);
            let cold = call(root, "panta-official", &json!({"version":1,"goalId":goal,"operationId":operation,"verificationId":verification})).await.unwrap();
            assert_eq!(cold, saved);
            let evaluation_review_id = Uuid::new_v4();
            let evaluation = call(root, "review-panta-assessment", &json!({"version":1,"requestId":evaluation_review_id,
                "goalId":goal,"operationId":operation,"verificationId":verification,"expiresAt":now()+600})).await.unwrap();
            let assessment_id = Uuid::new_v4();
            let assessment = call(root, "authorize-panta-assessment", &json!({"version":1,"requestId":assessment_id,
                "goalId":goal,"reviewId":evaluation_review_id,"reviewDigest":evaluation["reviewDigest"]})).await.unwrap();
            assert_eq!(assessment["status"], "assessed");
            assert_ne!(assessment["assessment"]["status"], "eligible");
            assert!(
                call(
                    root,
                    "review-panta-adoption",
                    &json!({"version":1,"requestId":Uuid::new_v4(),
                "goalId":goal,"assessmentId":assessment_id,"expiresAt":now()+600})
                )
                .await
                .is_err()
            );
            assert_eq!(
                assessment["assessment"]["binding"]["contextId"],
                context_id.to_string()
            );
            assert!(
                assessment["assessment"]["binding"]
                    .get("campaignId")
                    .is_none()
            );
            assert_eq!(
                call(
                    root,
                    "panta-assessment",
                    &json!({"version":1,"goalId":goal,"assessmentId":assessment_id})
                )
                .await
                .unwrap(),
                assessment
            );
            // A second, unrelated local profile goes through the same admission,
            // read, evaluation and explicit shortlist gate, with no search.
            let context_two = Uuid::new_v4();
            let context_review_two = Uuid::new_v4();
            let matching_two = json!({"criteria":[{"key":"title","label":"Position","mode":"required",
                "rule":{"kind":"metadata","field":"title","accepted":"Synthetic position",
                "values":{"kind":"choice","terms":["Synthetic position"],"alternativeSeparator":null}}}],
                "selectedFacts":[],"unknownEvidence":"ask","coverage":{"headings":["Requirements"],
                "obligationMarkers":["required"],"contextSentences":[],"noRequirementsSentences":["No requirements."]}});
            let context_reviewed_two=call(root,"review-local-context",&json!({"version":1,"requestId":context_review_two,"goalId":goal,
                "contextId":context_two,"expectedRevision":0,"expiresAt":now()+600,"matching":matching_two})).await.unwrap();
            call(root,"authorize-local-context",&json!({"version":1,"requestId":Uuid::new_v4(),"goalId":goal,
                "contextId":context_two,"expectedRevision":0,"reviewId":context_review_two,"reviewDigest":context_reviewed_two["reviewDigest"]})).await.unwrap();
            let review_two = Uuid::new_v4();
            let reviewed_two=call(root,"review-panta-intake",&json!({"version":1,"requestId":review_two,"goalId":goal,
                "scope":{"kind":"local","contextId":context_two,"expectedRevision":1},
                "source":{"goalId":goal,"pendingId":pending.id,"sourceKey":source_key},"expiresAt":now()+600})).await.unwrap();
            let operation_two = Uuid::new_v4();
            call(
                root,
                "authorize-panta-intake",
                &json!({"version":1,"requestId":operation_two,"goalId":goal,
                "reviewId":review_two,"reviewDigest":reviewed_two["reviewDigest"]}),
            )
            .await
            .unwrap();
            let official_two = call(
                root,
                "review-panta-official",
                &json!({"version":1,"goalId":goal,"operationId":operation_two}),
            )
            .await
            .unwrap();
            let verification_two = Uuid::new_v4();
            let read_two = json!({"version":1,"requestId":verification_two,"goalId":goal,"operationId":operation_two,"reviewDigest":official_two["reviewDigest"]});
            let output = execute_with_reader(
                root,
                Command::ReadPantaOfficial,
                read_two.to_string().as_bytes(),
                |_| async { panic!("unexpected discovery") },
                |route| {
                    let verify::RouteRequest::OfficialApi(target) = route else {
                        panic!("wrong route")
                    };
                    std::future::ready(verify::RouteOutcome::OfficialApi(
                        provider_connections::ats_posting::Outcome::Verified(Box::new(
                            provider_connections::ats_posting::Posting {
                                target,
                                title: "Synthetic position".into(),
                                organization: None,
                                location: None,
                                content: "<h2>Requirements</h2><p>No requirements.</p><h2>Apply</h2><p>Please send your CV to <a href='mailto:hiring@example.invalid'>hiring@example.invalid</a>.</p>".into(),
                                response_sha256: "a".repeat(64),
                                apply_url: None,
                            },
                        )),
                    ))
                },
            )
            .await
            .unwrap();
            assert_eq!(output["status"], "verified");
            let eval_two_id = Uuid::new_v4();
            let eval_two=call(root,"review-panta-assessment",&json!({"version":1,"requestId":eval_two_id,"goalId":goal,
                "operationId":operation_two,"verificationId":verification_two,"expiresAt":now()+600})).await.unwrap();
            let decision_two_id = Uuid::new_v4();
            let decision_two = call(
                root,
                "authorize-panta-assessment",
                &json!({"version":1,"requestId":decision_two_id,"goalId":goal,
                "reviewId":eval_two_id,"reviewDigest":eval_two["reviewDigest"]}),
            )
            .await
            .unwrap();
            assert_eq!(decision_two["assessment"]["status"], "eligible");
            let adoption_review_id = Uuid::new_v4();
            let adoption_review = call(
                root,
                "review-panta-adoption",
                &json!({"version":1,"requestId":adoption_review_id,
                "goalId":goal,"assessmentId":decision_two_id,"expiresAt":now()+600}),
            )
            .await
            .unwrap();
            let adoption_id = Uuid::new_v4();
            let adopt = json!({"version":1,"requestId":adoption_id,"goalId":goal,"reviewId":adoption_review_id,"reviewDigest":adoption_review["reviewDigest"]});
            let adopted = call(root, "adopt-panta", &adopt).await.unwrap();
            assert_eq!(adopted["status"], "adopted");
            assert_eq!(call(root, "adopt-panta", &adopt).await.unwrap(), adopted);
            assert_eq!(
                call(
                    root,
                    "panta-adoption-status",
                    &json!({"version":1,"goalId":goal,"adoptionId":adoption_id})
                )
                .await
                .unwrap(),
                adopted
            );
            let second_review_id = Uuid::new_v4();
            let second_review = call(
                root,
                "review-panta-adoption",
                &json!({"version":1,"requestId":second_review_id,"goalId":goal,
                "assessmentId":decision_two_id,"expiresAt":now()+600}),
            )
            .await
            .unwrap();
            assert_eq!(
                call(
                    root,
                    "adopt-panta",
                    &json!({"version":1,"requestId":Uuid::new_v4(),"goalId":goal,
                "reviewId":second_review_id,"reviewDigest":second_review["reviewDigest"]})
                )
                .await,
                Err(Error::RequestConflict)
            );
            let picker = super::super::packet_picker::execute(
                root,
                serde_json::from_value(
                    json!({"version":1,"action":"list","goalId":goal,"before":null}),
                )
                .unwrap(),
                now(),
            )
            .unwrap();
            let candidates = picker["candidates"].as_array().unwrap();
            let candidate = candidates
                .iter()
                .find(|row| row["assessmentId"] == json!(decision_two_id))
                .unwrap();
            assert_eq!(candidate["sourceKind"], "panta_local");
            assert_eq!(candidate["contextId"], json!(context_two));
            assert!(candidate.get("campaignId").is_none());
            let picked=super::super::packet_picker::execute(root,serde_json::from_value(json!({"version":1,"action":"adopt_panta","goalId":goal,
                "contextId":context_two,"assessmentId":decision_two_id,"candidateDigest":candidate["candidateDigest"]})).unwrap(),now()).unwrap();
            assert_eq!(picked["selection"], adopted["selection"]);
            let original = b"%PDF-1.7\nSynthetic original for this vacancy";
            let document =
                crate::career_documents::inspect("synthetic.pdf", original.to_vec()).unwrap();
            let library = crate::career_documents::DocumentStore::new(root);
            let saved_document = library
                .import(
                    &document,
                    &document.metadata().token,
                    &document.metadata().content_digest,
                    "document",
                    None,
                    &Uuid::new_v4().to_string(),
                )
                .unwrap();
            let member = crate::campaign_document_packet::Member {
                role: crate::campaign_document_packet::Role::Cv,
                file_version_id: saved_document.file_version_id,
                filename: saved_document.filename,
                content_digest: saved_document.content_digest,
            };
            let selection = serde_json::from_value(picked["selection"].clone()).unwrap();
            let reviews = crate::campaign_document_packet::Reviews::default();
            assert!(
                reviews
                    .review_panta(
                        root,
                        other,
                        context_two,
                        decision_two_id,
                        &selection,
                        std::slice::from_ref(&member)
                    )
                    .is_err()
            );
            let saved_letter = prepared_letter(root, context_two, decision_two_id, &selection);
            let docx = library
                .read_verified_members(&[crate::career_documents::DocumentMember {
                    file_version_id: saved_letter.file_version_id.clone(),
                    filename: saved_letter.filename.clone(),
                    content_digest: saved_letter.content_digest.clone(),
                }])
                .unwrap()
                .pop()
                .unwrap()
                .bytes;
            let letter_member = crate::campaign_document_packet::Member {
                role: crate::campaign_document_packet::Role::CoverLetter,
                file_version_id: saved_letter.file_version_id.clone(),
                filename: saved_letter.filename,
                content_digest: saved_letter.content_digest,
            };
            let reviewed_packet = reviews
                .review_panta(
                    root,
                    goal,
                    context_two,
                    decision_two_id,
                    &selection,
                    &[member, letter_member],
                )
                .unwrap();
            let packet = reviews.save(root, &reviewed_packet.operation).unwrap();
            assert!(packet.belongs_to_panta(goal, context_two, decision_two_id));
            let (_, bytes) = super::super::with_eligible_panta(
                root,
                goal,
                context_two,
                decision_two_id,
                |eligibility, observation| {
                    crate::campaign_document_packet::verify_panta_for_claim(
                        root,
                        goal,
                        context_two,
                        &packet.operation,
                        eligibility,
                        observation,
                    )
                },
            )
            .unwrap();
            assert_eq!(bytes[0].bytes.as_slice(), original);
            crate::goal_agent::tests::exercise_panta_gmail(
                root,
                &goal.to_string(),
                crate::goal_agent::PantaMailPacket {
                    context_id: context_two,
                    assessment_id: decision_two_id,
                    operation: packet.operation.clone(),
                },
                packet.source(),
                &saved_letter.file_version_id,
                [original.as_slice(), docx.as_slice()],
                false,
            )
            .await;
            assert!(call(root, "panta-official", &json!({"version":1,"goalId":other,"operationId":operation,"verificationId":verification})).await.is_err());
            assert_eq!(
                call(root, "authorize-panta-intake", &approve)
                    .await
                    .unwrap(),
                admitted
            );
            assert!(
                call(
                    root,
                    "panta-intake",
                    &json!({"version":1,"goalId":other,"operationId":operation})
                )
                .await
                .is_err()
            );
            let mut duplicate = approve.clone();
            duplicate["requestId"] = json!(Uuid::new_v4());
            assert_eq!(
                call(root, "authorize-panta-intake", &duplicate).await,
                Err(Error::RequestConflict)
            );
            assert!(pending_source_store::remove(root, &goal.to_string(), &pending.id).unwrap());
            assert_eq!(
                call(root, "authorize-panta-intake", &approve)
                    .await
                    .unwrap(),
                admitted
            );
            assert_eq!(
                call(
                    root,
                    "panta-intake",
                    &json!({"version":1,"goalId":goal,"operationId":operation})
                )
                .await
                .unwrap(),
                admitted
            );
            assert!(
                panta_source::rejoin(
                    root,
                    &serde_json::from_value(admitted["anchor"].clone()).unwrap()
                )
                .is_err()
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
