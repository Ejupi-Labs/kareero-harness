//! One reviewed public API read, originating at an exact historical HTML receipt.

use super::*;
use crate::campaign::retained_browser::Reference;
use provider_connections::ats_posting::{self, Outcome, Target};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::campaign) struct SourceRead {
    pub(in crate::campaign) reference: Reference,
    pub(super) authority: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) apply_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::campaign) struct ReviewInput {
    version: u8,
    reference: Reference,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::campaign) struct ReadInput {
    version: u8,
    reference: Reference,
    review_digest: String,
}

struct Review {
    target: Target,
    html_state: State,
    digest: String,
}

fn resolve(saved: &Evidence, reference: Reference, revision: i64) -> Result<Review> {
    let mut parents = saved
        .postings
        .iter()
        .filter(|row| row.id == reference.verification_id);
    let parent = parents.next().ok_or(Error::ReviewUnavailable)?;
    if parents.next().is_some()
        || parent.official_api.is_some()
        || !matches!(parent.state, State::NeedsReview | State::RequiresCompanion)
        || !saved
            .leads
            .iter()
            .any(|lead| lead.source_url == parent.source_url)
    {
        return Err(Error::ReviewUnavailable);
    }
    let (target, digest) =
        producer_binding(reference, revision, &parent.source_url, &parent.approval)?;
    Ok(Review {
        target,
        digest,
        html_state: parent.state,
    })
}

fn producer_binding(
    reference: Reference,
    revision: i64,
    source: &str,
    approval: &str,
) -> Result<(Target, String)> {
    let target = ats_posting::target(source).ok_or(Error::ReviewUnavailable)?;
    let cited = reqwest::Url::parse(source).map_err(|_| Error::StoreUnavailable)?;
    let host = cited.host_str().ok_or(Error::StoreUnavailable)?;
    if approval != digest(&("job_posting", source, host))? {
        return Err(Error::ReviewUnavailable);
    }
    let digest = digest(&(
        "retained-official-api-v1",
        reference,
        revision,
        approval,
        source,
        &target.api_url,
        &target.authority,
        &target.tenant,
        &target.posting_id,
    ))?;
    Ok((target, digest))
}

/// Resolve the API producer from the native attempt and its retained HTML parent.
/// Malformed mutable output in any child does not affect that identification.
pub(super) fn producer_source<'a>(
    evidence: &'a Value,
    attempt: Reference,
    revision: i64,
    approval: &str,
) -> Option<(&'a str, Reference)> {
    let parents = evidence["postings"].as_array()?;
    let leads = evidence["leads"].as_array()?;
    let mut matches = parents.iter().filter_map(|parent| {
        if !parent["officialApi"].is_null()
            || !matches!(
                parent["state"].as_str(),
                Some("needs_review" | "requires_companion")
            )
        {
            return None;
        }
        let source = parent["sourceUrl"].as_str()?;
        if !leads.iter().any(|lead| lead["sourceUrl"] == source) {
            return None;
        }
        let id = parent["id"].as_str()?;
        if parents.iter().filter(|row| row["id"] == id).take(2).count() != 1 {
            return None;
        }
        let verification_id = Uuid::parse_str(id).ok()?;
        let reference = Reference {
            verification_id,
            ..attempt
        };
        let (_, expected) =
            producer_binding(reference, revision, source, parent["approval"].as_str()?).ok()?;
        (expected == approval).then_some((source, reference))
    });
    let parent = matches.next()?;
    matches.next().is_none().then_some(parent)
}

fn prior(saved: &Evidence, reference: Reference) -> Result<Option<&Receipt>> {
    let mut rows = saved.postings.iter().filter(|row| {
        row.official_api
            .as_ref()
            .is_some_and(|api| api.reference.verification_id == reference.verification_id)
    });
    let row = rows.next();
    if rows.next().is_some() {
        return Err(Error::StoreUnavailable);
    }
    Ok(row)
}

fn current_review(root: &Path, input: &ReviewInput) -> Result<(i64, Evidence, Review)> {
    let reference = input.reference;
    reference.validate(input.version)?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let tx = db.transaction().map_err(database_error)?;
    let (revision, current, evidence) =
        posting_evidence(&tx, &reference.posting(), Some(reference.goal_id))?;
    if current != revision {
        return Err(Error::StaleRevision);
    }
    if evidence.prior_response_rejection().is_some() {
        return Err(Error::ReviewUnavailable);
    }
    let review = resolve(&evidence, reference, revision)?;
    Ok((revision, evidence, review))
}

pub(in crate::campaign) fn open_retained_source_with(
    root: &Path,
    input: ReviewInput,
    open_url: impl FnOnce(&str) -> std::io::Result<()>,
) -> Result<Value> {
    let (_, _, review) = current_review(root, &input)?;
    if review.html_state != State::RequiresCompanion {
        return Err(Error::ReviewUnavailable);
    }
    open_url(&review.target.source_url).map_err(|_| Error::OpenUnavailable)?;
    Ok(json!({"version":1,"status":"open_requested","reference":input.reference}))
}

pub(in crate::campaign) fn review(root: &Path, input: ReviewInput) -> Result<Value> {
    let reference = input.reference;
    let (revision, evidence, review) = current_review(root, &input)?;
    let source_url =
        reqwest::Url::parse(&review.target.source_url).map_err(|_| Error::StoreUnavailable)?;
    let api_url =
        reqwest::Url::parse(&review.target.api_url).map_err(|_| Error::StoreUnavailable)?;
    let existing = prior(&evidence, reference)?;
    if let Some(row) = existing {
        validate_saved(
            row,
            &evidence,
            reference.campaign_id,
            reference.operation_id,
            revision,
            Some(reference.goal_id),
        )?;
    }
    Ok(json!({
        "version":1,"status":"review","reference":reference,"revision":revision,
        "reviewDigest":review.digest,"sourceUrl":review.target.source_url,"apiUrl":review.target.api_url,
        "sourceHost":source_url.host_str(),"apiHost":api_url.host_str(),"authority":review.target.authority,
        "tenant":review.target.tenant,"postingId":review.target.posting_id,
        "existingVerificationId":existing.map(|row|row.id),
    }))
}

pub(super) fn validate_saved(
    row: &Receipt,
    saved: &Evidence,
    campaign_id: Uuid,
    operation_id: Uuid,
    revision: i64,
    goal: Option<Uuid>,
) -> Result<()> {
    let api = row.official_api.as_ref().ok_or(Error::StoreUnavailable)?;
    let reference = api.reference;
    if reference.campaign_id != campaign_id
        || reference.operation_id != operation_id
        || goal.is_some_and(|goal| reference.goal_id != goal)
        || row.id == reference.verification_id
    {
        return Err(Error::ReviewUnavailable);
    }
    let review = resolve(saved, reference, revision)?;
    if row.approval != review.digest
        || row.source_url != review.target.source_url
        || api.authority != review.target.authority
    {
        return Err(Error::StoreUnavailable);
    }
    if row.state == State::Verified {
        let post = row.posting.as_ref().ok_or(Error::StoreUnavailable)?;
        let obs = row.observation.as_ref().ok_or(Error::StoreUnavailable)?;
        if obs.identity.tenant != review.target.tenant
            || obs.identity.posting_id != review.target.posting_id
            || obs.api_url != review.target.api_url
            || !post.agrees_with(obs, row, &api.authority)
        {
            return Err(Error::StoreUnavailable);
        }
    } else if row.posting.is_some() || row.observation.is_some() || api.apply_url.is_some() {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

fn view_read(row: &Receipt, reference: Reference) -> Value {
    let mut view = row.detail();
    view["version"] = json!(1);
    view["campaignId"] = json!(reference.campaign_id);
    view["operationId"] = json!(reference.operation_id);
    view
}

pub(in crate::campaign) async fn read_official<F>(
    root: &Path,
    input: ReadInput,
    clock: impl Fn() -> i64,
    reader: impl FnOnce(RouteRequest) -> F,
) -> Result<Value>
where
    F: Future<Output = RouteOutcome>,
{
    read_guarded(root, input, clock, reader, None).await
}

pub(in crate::campaign) async fn read_guarded<F>(
    root: &Path,
    input: ReadInput,
    clock: impl Fn() -> i64,
    reader: impl FnOnce(RouteRequest) -> F,
    permit: Option<&crate::campaign::advance::Permit>,
) -> Result<Value>
where
    F: Future<Output = RouteOutcome>,
{
    let reference = input.reference;
    reference.validate(input.version)?;
    let mut db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let (target, id, revision) = {
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database_error)?;
        if let Some(permit) = permit {
            permit.check(&tx, clock())?;
        }
        let (revision, current, mut evidence) = posting_evidence(&tx, &reference.posting(), None)?;
        let review = resolve(&evidence, reference, revision)?;
        if input.review_digest != review.digest {
            return Err(Error::ReviewUnavailable);
        }
        if let Some(existing) = prior(&evidence, reference)? {
            validate_saved(
                existing,
                &evidence,
                reference.campaign_id,
                reference.operation_id,
                revision,
                Some(reference.goal_id),
            )?;
            return Ok(view_read(existing, reference));
        }
        if current != revision {
            return Err(Error::StaleRevision);
        }
        let current_goal: String = tx
            .query_row(
                "SELECT json_extract(plan,'$.goalId') FROM campaigns WHERE id=?1",
                [reference.campaign_id.to_string()],
                |row| row.get(0),
            )
            .map_err(database_error)?;
        if current_goal != reference.goal_id.to_string()
            || evidence.prior_response_rejection().is_some()
        {
            return Err(Error::ReviewUnavailable);
        }
        let id = Uuid::new_v4();
        PublicationProducer::new(
            reference.campaign_id,
            reference.operation_id,
            id,
            &review.target.source_url,
            &review.digest,
            ProducerRoute::OfficialApi,
        )?
        .record(&tx, reference.operation_id, evidence.postings.len())?;
        evidence.postings.push(Receipt {
            id,
            approval: review.digest,
            source_url: review.target.source_url.clone(),
            state: State::Pending,
            posting: None,
            observation: None,
            generic_posting: None,
            generic_channels: None,
            official_api: Some(SourceRead {
                reference,
                authority: review.target.authority.clone(),
                apply_url: None,
            }),
            later_check: None,
        });
        update(tx, reference.campaign_id, reference.operation_id, &evidence)?;
        (review.target, id, revision)
    };

    let RouteOutcome::OfficialApi(outcome) = reader(RouteRequest::OfficialApi(target)).await else {
        return Err(Error::StoreUnavailable);
    };
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let (observed_revision, _, mut evidence) = posting_evidence(&tx, &reference.posting(), None)?;
    if observed_revision != revision {
        return Err(Error::StoreUnavailable);
    }
    let review = resolve(&evidence, reference, revision)?;
    let row = evidence
        .postings
        .iter_mut()
        .find(|row| row.id == id && row.state == State::Pending)
        .ok_or(Error::StoreUnavailable)?;
    let api = row.official_api.as_mut().ok_or(Error::StoreUnavailable)?;
    if api.reference != reference
        || row.approval != review.digest
        || api.authority != review.target.authority
        || row.source_url != review.target.source_url
    {
        return Err(Error::StoreUnavailable);
    }
    row.state = match outcome {
        Outcome::Verified(source) => {
            if source.target != review.target {
                State::InvalidResponse
            } else if let Some(obs) = OfficialObservation::from_ats(id, clock(), &source)
                .filter(OfficialObservation::validate)
            {
                row.posting = Some(Posting {
                    api_url: obs.api_url.clone(),
                    tenant: obs.identity.tenant.clone(),
                    posting_id: obs.identity.posting_id.clone(),
                    title: obs.title.clone(),
                    company_name: obs.organization.clone(),
                    location: obs.location.clone(),
                    response_sha256: obs.response_sha256.clone(),
                    content_sha256: obs.content_sha256.clone(),
                    observed_at: obs.observed_at,
                });
                row.observation = Some(obs);
                api.apply_url = source.apply_url;
                State::Verified
            } else {
                State::InvalidResponse
            }
        }
        Outcome::Unavailable => State::Unavailable,
        Outcome::InvalidResponse => State::InvalidResponse,
        Outcome::Refused => State::Refused,
    };
    let view = view_read(row, reference);
    update(tx, reference.campaign_id, reference.operation_id, &evidence)?;
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::Command as CampaignCommand;
    use provider_connections::discovery_diagnostics::{
        EnvelopeState, ProviderStatus, ResponseDiagnostic,
    };
    use std::{
        cell::Cell,
        future::{Ready, ready},
        process::Command as Process,
    };

    const SOURCE: &str =
        "https://jobs.lever.co/fixture/3e4be417-5d1b-4797-a7fe-48ef6c20f5aa?utm_source=example";
    const COLD_ROOT: &str = "KAREERO_TEST_OFFICIAL_API_COLD_ROOT";

    async fn call<F>(
        root: &Path,
        command: &str,
        body: Value,
        reader: impl FnOnce(RouteRequest) -> F,
    ) -> Result<Value>
    where
        F: Future<Output = RouteOutcome>,
    {
        crate::campaign::execute_with_reader(
            root,
            CampaignCommand::from_name(command).unwrap(),
            body.to_string().as_bytes(),
            |_| -> Ready<DiscoveryResult> { panic!("source read must not run discovery") },
            reader,
        )
        .await
    }

    fn offline(_: RouteRequest) -> Ready<RouteOutcome> {
        panic!("cached or unapproved read entered the network");
    }

    async fn seed(root: &Path, source: &str) -> Reference {
        seed_with_html(root, source, ReadOutcome::NeedsReview).await
    }

    async fn seed_with_html(root: &Path, source: &str, outcome: ReadOutcome) -> Reference {
        let source_url = reqwest::Url::parse(source).unwrap();
        let source_host = source_url.host_str().unwrap();
        let campaign_id = Uuid::new_v4();
        let operation_id = Uuid::new_v4();
        let goal_id = Uuid::new_v4();
        let plan = Plan {
            goal_id,
            connection_id: Uuid::new_v4(),
            connection_generation: Uuid::new_v4(),
            query: "synthetic warehouse".into(),
            allowed_domains: vec![source_host.into()],
            max_candidates: 1,
            interval_minutes: 15,
            max_runs: 1,
            expires_at: 20,
            matching: None,
            source_policy: None,
            search_budget: None,
        };
        let db = open(root, true).unwrap().unwrap();
        db.execute(
            "INSERT INTO campaigns VALUES(?1,1,?2,10,1)",
            params![campaign_id.to_string(), wire(&plan).unwrap()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO attempts VALUES(?1,?2,1,10,10,'completed',?3)",
            params![
                operation_id.to_string(),
                campaign_id.to_string(),
                wire(&Evidence {
                    leads: vec![Lead {
                        source_url: source.into(),
                        title: "Synthetic warehouse".into()
                    }],
                    discovery_diagnostic: Some(ResponseDiagnostic {
                        provider_status: ProviderStatus::Completed,
                        envelope_state: Some(EnvelopeState::Consistent),
                        ..ResponseDiagnostic::default()
                    }),
                    ..Evidence::default()
                })
                .unwrap()
            ],
        )
        .unwrap();
        drop(db);
        let html = call(
            root,
            "verify-lead",
            json!({"version":1,"campaignId":campaign_id,"operationId":operation_id,
            "sourceUrl":source,"sourceReader":"job_posting","allowedHosts":[source_host]}),
            |_| ready(RouteOutcome::JobPosting(outcome)),
        )
        .await
        .unwrap();
        Reference {
            goal_id,
            campaign_id,
            operation_id,
            verification_id: serde_json::from_value(html["verificationId"].clone()).unwrap(),
        }
    }

    fn review_body(reference: Reference) -> Value {
        json!({"version":1,"reference":reference})
    }

    fn read_body(reference: Reference, review: &Value) -> Value {
        json!({"version":1,"reference":reference,"reviewDigest":review["reviewDigest"]})
    }

    fn posting_body(reference: Reference, id: &Value) -> Value {
        json!({"version":1,"campaignId":reference.campaign_id,"operationId":reference.operation_id,"verificationId":id})
    }

    fn response(target: Target) -> ats_posting::Posting {
        let url = target.source_url.split('?').next().unwrap();
        let apply_url = Some(format!("{url}/apply"));
        ats_posting::Posting {
            target,
            title: "Synthetic warehouse inspector".into(),
            organization: None,
            location: Some("Synthetic market".into()),
            content: "<h2>Requirements</h2><p>Inspect stock.</p>".into(),
            response_sha256: "d".repeat(64),
            apply_url,
        }
    }

    async fn publish_fixture_api(root: &Path) -> (Reference, Uuid) {
        let reference = seed(root, SOURCE).await;
        let review = call(
            root,
            "review-official-source",
            review_body(reference),
            offline,
        )
        .await
        .unwrap();
        let saved = read_official(
            root,
            ReadInput {
                version: 1,
                reference,
                review_digest: review["reviewDigest"].as_str().unwrap().into(),
            },
            || 11,
            |route| {
                let RouteRequest::OfficialApi(target) = route else {
                    unreachable!()
                };
                ready(RouteOutcome::OfficialApi(Outcome::Verified(Box::new(
                    response(target),
                ))))
            },
        )
        .await
        .unwrap();
        assert_eq!(saved["status"], "verified");
        let child = serde_json::from_value(saved["verificationId"].clone()).unwrap();
        assert_ne!(reference.verification_id, child);
        (reference, child)
    }

    #[test]
    fn selected_api_child_requires_its_own_admission_stamp_and_keeps_legacy_parent_evidence() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        tauri::async_runtime::block_on(async {
            let (original, verification_id) = publish_fixture_api(root).await;
            let (other, _) = publish_fixture_api(root).await;
            let binding = AssessmentBinding {
                campaign_id: original.campaign_id,
                revision: 1,
                goal_id: original.goal_id,
                operation_id: original.operation_id,
                verification_id,
            };
            let mut db = open(root, false).unwrap().unwrap();
            let selected_key = producer_key(original.operation_id, 1);
            let other_key = producer_key(other.operation_id, 1);
            let current = {
                let tx = db.transaction().unwrap();
                load_for_draft(&tx, &binding).unwrap().unwrap()
            };
            assert_eq!(current.verification_id, verification_id);
            assert_eq!(db.execute(
                "UPDATE requests SET (digest,receipt)=(SELECT digest,receipt FROM requests WHERE id=?2) WHERE id=?1",
                params![selected_key,other_key],
            ).unwrap(), 1);
            {
                let tx = db.transaction().unwrap();
                assert!(matches!(
                    load_for_draft(&tx, &binding),
                    Err(Error::StoreUnavailable)
                ));
            }
            assert_eq!(
                db.execute("DELETE FROM requests WHERE id=?1", [&selected_key])
                    .unwrap(),
                1
            );
            let tx = db.transaction().unwrap();
            assert_eq!(
                wire(&load_for_draft(&tx, &binding).unwrap().unwrap()).unwrap(),
                wire(&current).unwrap()
            );
        });
    }

    #[test]
    fn verified_legacy_api_child_cannot_disappear_into_its_unfinished_html_parent() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        tauri::async_runtime::block_on(async {
            let (original, verification_id) = publish_fixture_api(root).await;
            let (other, child) = publish_fixture_api(root).await;
            let mut db = open(root, false).unwrap().unwrap();
            let binding = AssessmentBinding {
                campaign_id: original.campaign_id,
                revision: 1,
                goal_id: original.goal_id,
                operation_id: original.operation_id,
                verification_id,
            };
            assert_eq!(
                db.execute(
                    "DELETE FROM requests WHERE id=?1",
                    [producer_key(other.operation_id, 1)]
                )
                .unwrap(),
                1
            );
            {
                let tx = db.transaction().unwrap();
                assert!(load_for_draft(&tx, &binding).unwrap().is_some());
            }
            assert_eq!(db.execute(
                "UPDATE attempts SET evidence=json_remove(json_set(evidence,'$.postings[1].approval',
                 json_extract(evidence,'$.postings[0].approval')), '$.postings[1].officialApi',
                 '$.postings[1].posting','$.postings[1].observation')
                 WHERE id=?1 AND json_extract(evidence,'$.postings[1].id')=?2",
                params![other.operation_id.to_string(),child.to_string()],
            ).unwrap(),1);
            let tx = db.transaction().unwrap();
            assert!(matches!(
                load_for_draft(&tx, &binding),
                Err(Error::StoreUnavailable)
            ));
            drop(tx);
            assert_eq!(db.execute(
                "UPDATE attempts SET evidence=json_set(evidence,'$.postings[1].state','needs_review')
                 WHERE id=?1 AND json_extract(evidence,'$.postings[1].id')=?2",
                params![other.operation_id.to_string(),child.to_string()],
            ).unwrap(),1);
            let tx = db.transaction().unwrap();
            assert!(
                matches!(load_for_draft(&tx, &binding), Err(Error::StoreUnavailable)),
                "two purported unstamped ordinary admissions for one source cannot both be genuine"
            );
        });
    }

    #[test]
    fn retained_competing_api_producer_survives_missing_or_malformed_result_slot() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        tauri::async_runtime::block_on(async {
            let (selected, verification_id) = publish_fixture_api(root).await;
            let (competing, _) = publish_fixture_api(root).await;
            let binding = AssessmentBinding {
                campaign_id: selected.campaign_id,
                revision: 1,
                goal_id: selected.goal_id,
                operation_id: selected.operation_id,
                verification_id,
            };
            let mut db = open(root, false).unwrap().unwrap();
            let evidence: String = db
                .query_row(
                    "SELECT evidence FROM attempts WHERE id=?1",
                    [competing.operation_id.to_string()],
                    |row| row.get(0),
                )
                .unwrap();
            let key = producer_key(competing.operation_id, 1);
            let read_producer = |db: &Connection| {
                db.query_row("SELECT receipt FROM requests WHERE id=?1", [&key], |row| {
                    row.get::<_, String>(0)
                })
                .unwrap()
            };
            let retained = read_producer(&db);
            for slot in [
                Some(json!(null)),
                Some(json!("not a receipt")),
                Some(json!({})),
                None,
            ] {
                let mut changed: Value = stored(&evidence).unwrap();
                let rows = changed["postings"].as_array_mut().unwrap();
                if let Some(slot) = slot {
                    rows[1] = slot;
                } else {
                    rows.pop();
                }
                db.execute(
                    "UPDATE attempts SET evidence=?1 WHERE id=?2",
                    params![changed.to_string(), competing.operation_id.to_string()],
                )
                .unwrap();
                let tx = db.transaction().unwrap();
                assert!(matches!(
                    load_for_draft(&tx, &binding),
                    Err(Error::StoreUnavailable)
                ));
                drop(tx);
                assert_eq!(read_producer(&db), retained);
            }
        });
    }

    #[test]
    fn official_api_draft_refuses_duplicate_html_parents_in_both_orders() {
        for competing in [false, true] {
            for conflicting_first in [false, true] {
                let directory = tempfile::tempdir().unwrap();
                let root = directory.path();
                tauri::async_runtime::block_on(async {
                    let (selected, verification_id) = publish_fixture_api(root).await;
                    let target = if competing {
                        publish_fixture_api(root).await.0
                    } else {
                        selected
                    };
                    let binding = AssessmentBinding {
                        campaign_id: selected.campaign_id,
                        revision: 1,
                        goal_id: selected.goal_id,
                        operation_id: selected.operation_id,
                        verification_id,
                    };
                    let mut db = open(root, false).unwrap().unwrap();
                    let evidence: String = db
                        .query_row(
                            "SELECT evidence FROM attempts WHERE id=?1",
                            [target.operation_id.to_string()],
                            |row| row.get(0),
                        )
                        .unwrap();
                    let mut evidence: Value = stored(&evidence).unwrap();
                    let rows = evidence["postings"].as_array_mut().unwrap();
                    let mut conflict = rows[0].clone();
                    conflict["state"] = json!("refused");
                    if conflicting_first {
                        rows.insert(0, conflict);
                    } else {
                        rows.push(conflict);
                    }
                    // Legacy attempts have no separate producer stamps. The exact
                    // parent UUID is still exclusive even for their valid API child.
                    db.execute(
                        "DELETE FROM requests WHERE id IN (?1,?2)",
                        params![
                            producer_key(target.operation_id, 0),
                            producer_key(target.operation_id, 1),
                        ],
                    )
                    .unwrap();
                    db.execute(
                        "UPDATE attempts SET evidence=?1 WHERE id=?2",
                        params![evidence.to_string(), target.operation_id.to_string()],
                    )
                    .unwrap();
                    let tx = db.transaction().unwrap();
                    assert!(load_for_draft(&tx, &binding).is_err());
                });
            }
        }
    }

    #[test]
    fn ordinary_campaign_receipts_keep_a_compatible_pending_and_completed_projection() {
        let directory = tempfile::tempdir().unwrap();
        let external = std::env::var_os("KAREERO_CAMPAIGN_RECEIPT_COMPATIBILITY_ROOT");
        let root = external
            .as_deref()
            .map(Path::new)
            .unwrap_or(directory.path());
        assert!(std::fs::read_dir(root).unwrap().next().is_none());
        tauri::async_runtime::block_on(async {
            let reference = seed(root, SOURCE).await;
            let source = call(
                root,
                "posting",
                posting_body(reference, &json!(reference.verification_id)),
                offline,
            )
            .await
            .unwrap();
            let review = call(
                root,
                "review-official-source",
                review_body(reference),
                offline,
            )
            .await
            .unwrap();
            let request = read_body(reference, &review);
            let snapshots = |phase: &str, result: &Value| {
                let folder = root.join(phase);
                std::fs::create_dir(&folder).unwrap();
                std::fs::copy(root.join(FILE), folder.join(FILE)).unwrap();
                std::fs::write(
                    folder.join("reopen.json"),
                    json!({"request":request,"reference":reference,"saved":result,"source":source})
                        .to_string(),
                )
                .unwrap();
            };
            let completed = read_official(
                root,
                ReadInput {
                    version: 1,
                    reference,
                    review_digest: review["reviewDigest"].as_str().unwrap().into(),
                },
                || 11,
                |route| async {
                    let RouteRequest::OfficialApi(target) = route else {
                        unreachable!()
                    };
                    let pending = call(root, "read-official-source", request.clone(), offline)
                        .await
                        .unwrap();
                    assert_eq!(pending["status"], "pending");
                    snapshots("pending", &pending);
                    RouteOutcome::OfficialApi(Outcome::Verified(Box::new(response(target))))
                },
            )
            .await
            .unwrap();
            assert_eq!(completed["status"], "verified");
            snapshots("completed", &completed);
            let db = open(root, false).unwrap().unwrap();
            assert_eq!(
                db.execute(
                    "DELETE FROM requests WHERE id LIKE 'campaign-publication-producer:%'",
                    []
                )
                .unwrap(),
                2
            );
            drop(db);
            snapshots("legacy", &completed);
            assert!(!root.join("campaign-reviewed-materials.sqlite3").exists());
        });
    }

    #[test]
    fn a_retained_html_parent_approval_cannot_exclude_its_official_api_child_from_draft_protection()
    {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        tauri::async_runtime::block_on(async {
            let (original, verification_id) = publish_fixture_api(root).await;
            let (competing, substitute) = publish_fixture_api(root).await;
            let binding = AssessmentBinding {
                campaign_id: original.campaign_id,
                revision: 1,
                goal_id: original.goal_id,
                operation_id: original.operation_id,
                verification_id,
            };
            let mut db = open(root, false).unwrap().unwrap();
            let before = {
                let tx = db.transaction().unwrap();
                load_for_draft(&tx, &binding).unwrap().unwrap()
            };
            assert_eq!(before.verification_id, verification_id);
            assert_eq!(
                db.execute(
                    "UPDATE attempts SET evidence=json_set(evidence,'$.postings[1].approval',
                  json_extract(evidence,'$.postings[0].approval'))
                 WHERE id=?1 AND json_extract(evidence,'$.postings[0].id')=?2
                   AND json_extract(evidence,'$.postings[1].id')=?3",
                    params![
                        competing.operation_id.to_string(),
                        competing.verification_id.to_string(),
                        substitute.to_string()
                    ],
                )
                .unwrap(),
                1
            );
            let tx = db.transaction().unwrap();
            assert!(matches!(
                load_for_draft(&tx, &binding),
                Err(Error::StoreUnavailable)
            ));
        });
    }

    #[test]
    fn retained_api_uses_one_reviewed_read_and_preserves_the_original_on_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        tauri::async_runtime::block_on(async {
            let reference = seed(root, SOURCE).await;
            let source = call(
                root,
                "posting",
                posting_body(reference, &json!(reference.verification_id)),
                offline,
            )
            .await
            .unwrap();
            let review = call(
                root,
                "review-official-source",
                review_body(reference),
                offline,
            )
            .await
            .unwrap();
            assert_eq!(review["sourceUrl"], SOURCE);
            assert_eq!(review["apiHost"], "api.lever.co");
            assert_eq!(review["sourceHost"], "jobs.lever.co");
            assert!(review["existingVerificationId"].is_null());
            for wrong in [
                Reference {
                    goal_id: Uuid::new_v4(),
                    ..reference
                },
                Reference {
                    operation_id: Uuid::new_v4(),
                    ..reference
                },
                Reference {
                    campaign_id: Uuid::new_v4(),
                    ..reference
                },
                Reference {
                    verification_id: Uuid::new_v4(),
                    ..reference
                },
            ] {
                assert!(
                    call(root, "review-official-source", review_body(wrong), offline)
                        .await
                        .is_err()
                );
                assert!(
                    call(
                        root,
                        "read-official-source",
                        read_body(wrong, &review),
                        offline
                    )
                    .await
                    .is_err()
                );
            }
            let request = read_body(reference, &review);
            let mut altered = request.clone();
            altered["reviewDigest"] = json!("a".repeat(64));
            assert!(
                call(root, "read-official-source", altered, offline)
                    .await
                    .is_err()
            );
            let calls = Cell::new(0);
            let saved = call(root, "read-official-source", request.clone(), |route| {
                let RouteRequest::OfficialApi(target) = route else {
                    panic!("expected official API")
                };
                assert_eq!(target.source_url, SOURCE);
                assert!(!target.api_url.contains("utm_"));
                calls.set(calls.get() + 1);
                // The independent caller arrives while the first request is in flight.
                std::thread::scope(|scope| {
                    let pending = scope
                        .spawn(|| {
                            tauri::async_runtime::block_on(call(
                                root,
                                "read-official-source",
                                request.clone(),
                                offline,
                            ))
                        })
                        .join()
                        .unwrap()
                        .unwrap();
                    assert_eq!(pending["status"], "pending");
                });
                ready(RouteOutcome::OfficialApi(Outcome::Verified(Box::new(
                    response(target),
                ))))
            })
            .await
            .unwrap();
            assert_eq!(calls.get(), 1);
            assert_eq!(saved["status"], "verified");
            assert_eq!(
                saved["parentVerificationId"],
                json!(reference.verification_id)
            );
            assert_ne!(saved["verificationId"], saved["parentVerificationId"]);
            assert_eq!(saved["authority"], "lever");
            assert_eq!(saved["description"]["text"], "Requirements\nInspect stock.");
            assert_eq!(saved["channels"]["candidates"][0]["authorizesSend"], false);
            assert_eq!(
                saved["channels"]["candidates"][0]["jsonPointer"],
                "/applyUrl"
            );
            let db = open(root, false).unwrap().unwrap();
            let tx = db.unchecked_transaction().unwrap();
            let binding = AssessmentBinding {
                campaign_id: reference.campaign_id,
                revision: 1,
                goal_id: reference.goal_id,
                operation_id: reference.operation_id,
                verification_id: serde_json::from_value(saved["verificationId"].clone()).unwrap(),
            };
            assert_eq!(
                load_for_matching(&tx, &binding)
                    .unwrap()
                    .unwrap()
                    .identity
                    .authority,
                "lever"
            );
            assert!(
                load_for_matching(
                    &tx,
                    &AssessmentBinding {
                        goal_id: Uuid::new_v4(),
                        ..binding
                    }
                )
                .is_err()
            );
            drop(tx);
            drop(db);
            // The child reopens solely by the operator's original reference and review digest.
            std::fs::write(
                root.join("reopen.json"),
                json!({"request":request,"reference":reference,"saved":saved,"source":source})
                    .to_string(),
            )
            .unwrap();
        });
        let result = Process::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "campaign::verify::official_api::tests::cold_reader_checks_local_receipts",
                "--nocapture",
            ])
            .env(COLD_ROOT, root)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
        );
        assert!(root.join("cold-ok").is_file());
    }

    #[test]
    fn cold_reader_checks_local_receipts() {
        let Some(root) = std::env::var_os(COLD_ROOT) else {
            return;
        };
        let root = Path::new(&root);
        let data: Value =
            serde_json::from_slice(&std::fs::read(root.join("reopen.json")).unwrap()).unwrap();
        tauri::async_runtime::block_on(async {
            let reference: Reference = serde_json::from_value(data["reference"].clone()).unwrap();
            let request = data["request"].clone();
            let saved = &data["saved"];
            assert_eq!(
                call(root, "read-official-source", request, offline)
                    .await
                    .unwrap(),
                *saved
            );
            let detail = call(
                root,
                "posting",
                posting_body(reference, &saved["verificationId"]),
                offline,
            )
            .await
            .unwrap();
            assert_eq!(detail["description"], saved["description"]);
            assert_eq!(detail["channels"], saved["channels"]);
            assert_eq!(
                call(
                    root,
                    "posting",
                    posting_body(reference, &json!(reference.verification_id)),
                    offline
                )
                .await
                .unwrap(),
                data["source"]
            );
            assert_eq!(
                call(
                    root,
                    "review-official-source",
                    review_body(reference),
                    offline
                )
                .await
                .unwrap()["existingVerificationId"],
                saved["verificationId"]
            );
        });
        std::fs::write(root.join("cold-ok"), b"ok").unwrap();
    }

    #[test]
    fn opening_the_original_citation_preserves_both_receipts_and_the_exact_url() {
        const CITATION: &str = "https://jobs.smartrecruiters.com/Example/123456-inventory-inspector?reference=warehouse%20team";
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let reference = tauri::async_runtime::block_on(seed_with_html(
            root,
            CITATION,
            ReadOutcome::RequiresCompanion,
        ));
        let input = |reference| ReviewInput {
            version: 1,
            reference,
        };
        assert!(matches!(
            CampaignCommand::from_name("open-retained-source"),
            Some(CampaignCommand::OpenRetainedSource)
        ));
        assert!(
            serde_json::from_value::<ReviewInput>(
                json!({"version":1,"reference":reference,"url":CITATION})
            )
            .is_err()
        );

        let child = tauri::async_runtime::block_on(async {
            let review = call(
                root,
                "review-official-source",
                review_body(reference),
                offline,
            )
            .await
            .unwrap();
            call(
                root,
                "read-official-source",
                read_body(reference, &review),
                |_| ready(RouteOutcome::OfficialApi(Outcome::InvalidResponse)),
            )
            .await
            .unwrap()
        });
        let db_path = root.join(FILE);
        let before = std::fs::read(&db_path).unwrap();
        let calls = Cell::new(0);
        let result = open_retained_source_with(root, input(reference), |url| {
            assert_eq!(url, CITATION);
            calls.set(calls.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(calls.get(), 1);
        assert_eq!(
            result,
            json!({"version":1,"status":"open_requested","reference":reference})
        );

        assert_eq!(
            open_retained_source_with(root, input(reference), |_| Err(std::io::Error::other(
                "synthetic opener failure"
            ))),
            Err(Error::OpenUnavailable)
        );
        for other in [
            Reference {
                goal_id: Uuid::new_v4(),
                ..reference
            },
            Reference {
                operation_id: Uuid::new_v4(),
                ..reference
            },
            Reference {
                campaign_id: Uuid::new_v4(),
                ..reference
            },
            Reference {
                verification_id: serde_json::from_value(child["verificationId"].clone()).unwrap(),
                ..reference
            },
        ] {
            assert_eq!(
                open_retained_source_with(root, input(other), |_| panic!("unexpected handoff")),
                Err(Error::ReviewUnavailable)
            );
        }
        assert_eq!(before, std::fs::read(db_path).unwrap());
    }

    #[test]
    fn opening_requires_the_current_supported_html_receipt() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let blocked = |reference| {
            open_retained_source_with(
                root,
                ReviewInput {
                    version: 1,
                    reference,
                },
                |_| panic!("unexpected handoff"),
            )
        };
        let wrong_state = tauri::async_runtime::block_on(seed(root, SOURCE));
        assert_eq!(blocked(wrong_state), Err(Error::ReviewUnavailable));
        let other_host = tauri::async_runtime::block_on(seed_with_html(
            root,
            "https://careers.example/opening/42",
            ReadOutcome::RequiresCompanion,
        ));
        assert_eq!(blocked(other_host), Err(Error::ReviewUnavailable));
        let stale = tauri::async_runtime::block_on(seed_with_html(
            root,
            SOURCE,
            ReadOutcome::RequiresCompanion,
        ));
        let db = open(root, false).unwrap().unwrap();
        db.execute(
            "UPDATE campaigns SET revision=revision+1 WHERE id=?1",
            [stale.campaign_id.to_string()],
        )
        .unwrap();
        drop(db);
        assert_eq!(blocked(stale), Err(Error::StaleRevision));
    }

    #[test]
    fn refusal_remains_terminal_when_reopened() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        tauri::async_runtime::block_on(async {
            let reference = seed(root, SOURCE).await;
            let review = call(
                root,
                "review-official-source",
                review_body(reference),
                offline,
            )
            .await
            .unwrap();
            let input = read_body(reference, &review);
            let refused = call(root, "read-official-source", input.clone(), |_| {
                ready(RouteOutcome::OfficialApi(Outcome::Refused))
            })
            .await
            .unwrap();
            assert_eq!(refused["status"], "refused");
            assert!(refused["description"].is_null() && refused["channels"].is_null());
            assert_eq!(
                call(root, "read-official-source", input, offline)
                    .await
                    .unwrap(),
                refused
            );
            let saved = call(
                root,
                "posting",
                posting_body(reference, &refused["verificationId"]),
                offline,
            )
            .await
            .unwrap();
            assert_eq!(saved["status"], "refused");
            assert_eq!(
                saved["parentVerificationId"],
                json!(reference.verification_id)
            );
        });
    }

    #[test]
    fn only_a_newer_observation_of_the_same_authority_can_supersede_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let other_authority = SOURCE.replace("jobs.lever.co", "jobs.eu.lever.co");
        tauri::async_runtime::block_on(async {
            let mut first = None;
            for (source, sha, expected) in [
                (SOURCE, "a", true),
                (other_authority.as_str(), "b", true),
                (SOURCE, "c", false),
            ] {
                let reference = seed(root, source).await;
                let review = call(
                    root,
                    "review-official-source",
                    review_body(reference),
                    offline,
                )
                .await
                .unwrap();
                let saved = call(
                    root,
                    "read-official-source",
                    read_body(reference, &review),
                    |request| {
                        let RouteRequest::OfficialApi(target) = request else {
                            panic!("expected ATS")
                        };
                        let mut posting = response(target);
                        posting.response_sha256 = sha.repeat(64);
                        ready(RouteOutcome::OfficialApi(Outcome::Verified(Box::new(
                            posting,
                        ))))
                    },
                )
                .await
                .unwrap();
                assert_eq!(saved["status"], "verified");
                let binding = first.get_or_insert_with(|| AssessmentBinding {
                    goal_id: reference.goal_id,
                    campaign_id: reference.campaign_id,
                    revision: 1,
                    operation_id: reference.operation_id,
                    verification_id: serde_json::from_value(saved["verificationId"].clone())
                        .unwrap(),
                });
                let db = open(root, false).unwrap().unwrap();
                let tx = db.unchecked_transaction().unwrap();
                let result = load_for_matching(&tx, binding);
                if expected {
                    assert_eq!(result.unwrap().unwrap().identity.authority, "lever");
                } else {
                    assert_eq!(result.unwrap_err(), Error::ReviewUnavailable);
                }
            }
        });
    }

    #[test]
    fn stale_review_does_not_read_and_wrong_response_identity_cannot_verify() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        tauri::async_runtime::block_on(async {
            let reference = seed(root, SOURCE).await;
            let review = call(
                root,
                "review-official-source",
                review_body(reference),
                offline,
            )
            .await
            .unwrap();
            let db = open(root, false).unwrap().unwrap();
            db.execute(
                "UPDATE campaigns SET revision=revision+1 WHERE id=?1",
                [reference.campaign_id.to_string()],
            )
            .unwrap();
            assert_eq!(
                call(
                    root,
                    "read-official-source",
                    read_body(reference, &review),
                    offline
                )
                .await,
                Err(Error::StaleRevision)
            );
            db.execute(
                "UPDATE campaigns SET revision=revision-1 WHERE id=?1",
                [reference.campaign_id.to_string()],
            )
            .unwrap();
            drop(db);
            let invalid = call(
                root,
                "read-official-source",
                read_body(reference, &review),
                |route| {
                    let RouteRequest::OfficialApi(mut target) = route else {
                        panic!("expected ATS")
                    };
                    target.tenant = "different".into();
                    ready(RouteOutcome::OfficialApi(Outcome::Verified(Box::new(
                        response(target),
                    ))))
                },
            )
            .await
            .unwrap();
            assert_eq!(invalid["status"], "invalid_response");
            assert!(invalid["description"].is_null() && invalid["channels"].is_null());
            assert_eq!(
                call(
                    root,
                    "read-official-source",
                    read_body(reference, &review),
                    offline
                )
                .await
                .unwrap(),
                invalid
            );
        });
    }
}
