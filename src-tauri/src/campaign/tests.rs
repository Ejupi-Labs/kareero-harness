use super::*;
use provider_connections::discovery_diagnostics as diagnostics;
use std::cell::Cell;

fn completed(leads: Vec<Lead>) -> DiscoveryResult {
    DiscoveryResult::Completed {
        leads,
        model: "fixture-model".into(),
        usage: Some(provider_connections::discovery::ObservedUsage {
            input_tokens: 7,
            output_tokens: 3,
            total_tokens: 10,
        }),
        diagnostic: ResponseDiagnostic {
            provider_status: diagnostics::ProviderStatus::Completed,
            envelope_state: Some(diagnostics::EnvelopeState::Consistent),
            model_relation: diagnostics::ModelRelation::Exact,
            counts: diagnostics::Counts {
                web_calls: 1,
                web_completed: 1,
                ..diagnostics::Counts::default()
            },
            ..ResponseDiagnostic::default()
        },
    }
}

fn review_input(goal: Uuid, campaign: Uuid, terms: &str, host: &str, at: i64) -> Review {
    Review {
        version: 1,
        request_id: Uuid::new_v4(),
        campaign_id: campaign,
        expected_revision: 0,
        goal_id: goal,
        connection_id: Uuid::new_v4(),
        connection_generation: Uuid::new_v4(),
        query: terms.into(),
        allowed_domains: vec![host.into()],
        max_candidates: 2,
        interval_minutes: 15,
        max_runs: 2,
        expires_at: at + 3600,
        matching: None,
        search_budget: None,
    }
}

fn accept(_: &Path, _: &Plan) -> Result<()> {
    Ok(())
}

#[test]
fn verified_vacancy_assessment_reopens_and_guards_the_document_handoff() {
    tauri::async_runtime::block_on(async {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let at = now();
        let goal = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic bakery goal".into(),
                aim: None,
            })
            .unwrap();
        let campaign_id = Uuid::new_v4();
        let url = "https://boards.greenhouse.io/synthetic/jobs/42";
        let mut review = review_input(
            goal,
            campaign_id,
            "part-time bakery",
            "boards.greenhouse.io",
            at,
        );
        review.matching = Some(stored(&json!({
            "criteria":[{
              "key":"hours","label":"Weekly hours","mode":"required",
              "rule":{"kind":"offer","phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],
              "accepted":"18 to 22 hours","values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}
            }],
            "selectedFacts":[],"unknownEvidence":"ask","coverage":{
              "headings":["Requirements"],"obligationMarkers":["must"],
              "contextSentences":[],"noRequirementsSentences":["None"]
            },
            "semantic":{"connectionId":Uuid::new_v4(),"connectionGeneration":Uuid::new_v4(),
              "permission":"review","criteria":["hours"],"maxInterpretations":1}
        }).to_string()).unwrap());
        authorize_plan(root, review, at);
        let attempt = run_due(
            root,
            RunDue { version: 1 },
            || at,
            accept,
            |_| async {
                completed(vec![Lead {
                    source_url: url.into(),
                    title: "Synthetic bakery posting".into(),
                }])
            },
        )
        .await
        .unwrap();
        let operation_id = attempt["operationId"].as_str().unwrap();
        let verify_input = stored(
            &json!({
                "version":1,"campaignId":campaign_id,"operationId":operation_id,"sourceUrl":url,
                "allowedHosts":["boards.greenhouse.io","boards-api.greenhouse.io"]
            })
            .to_string(),
        )
        .unwrap();
        let verification = verify::execute(
            root,
            verify_input,
            || at,
            |_| async {
                provider_connections::greenhouse::VerifyOutcome::Verified(Box::new(
                    provider_connections::greenhouse::PostingObservation {
                        source_url: url.into(),
                        api_url: "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42"
                            .into(),
                        tenant: "synthetic".into(),
                        posting_id: "42".into(),
                        title: "Synthetic bakery posting".into(),
                        company_name: None,
                        location: None,
                        content: "<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p>"
                            .into(),
                        response_sha256: "f".repeat(64),
                        contact_hints: Vec::new(),
                        reported_posting_url: None,
                    },
                ))
            },
        )
        .await
        .unwrap();
        assert_eq!(verification["status"], "verified");
        let id = Uuid::new_v4();
        let request = json!({
            "version":1,"campaignId":campaign_id,"requestId":id,"expectedRevision":1,
            "operationId":operation_id,"verificationId":verification["verificationId"]
        });
        async fn local(root: &Path, name: &str, input: Value) -> Result<Value> {
            execute(
                root,
                Command::from_name(name).unwrap(),
                input.to_string().as_bytes(),
                |_| async { panic!("matching unexpectedly entered discovery") },
            )
            .await
        }
        let decision = local(root, "assess", request.clone()).await.unwrap();
        assert_eq!(decision["assessment"]["status"], "eligible");
        assert_eq!(
            local(root, "assess", request.clone()).await.unwrap(),
            decision
        );
        let get = json!({"version":1,"campaignId":campaign_id,"assessmentId":id});
        assert_eq!(
            local(root, "assessment", get.clone()).await.unwrap(),
            decision
        );
        assert_eq!(
            local(root, "eligibility", get.clone()).await.unwrap()["eligibility"]["goalId"],
            goal.to_string()
        );
        let adopted = local(root, "adopt-vacancy", get.clone()).await.unwrap();
        let vacancy_id = adopted["vacancyId"].as_str().unwrap();
        assert_eq!(adopted["selection"]["vacancyId"], vacancy_id);
        assert_eq!(adopted["selection"]["goalId"], goal.to_string());
        assert_eq!(
            adopted["eligibility"]["vacancySourceIdentity"]["tenant"],
            "synthetic"
        );
        assert_eq!(
            local(root, "adopt-vacancy", get.clone()).await.unwrap(),
            adopted
        );
        let selection = stored(&adopted["selection"].to_string()).unwrap();
        let legacy_draft = crate::application_packet::PacketDraft {
            selection,
            base_version: 0,
            name: String::new(),
            contact: String::new(),
            narrative: String::new(),
            narrative_approved: false,
            facts: Vec::new(),
        };
        let denied = crate::application_packet::PacketReviews::default()
            .preview(root, legacy_draft)
            .err()
            .unwrap();
        assert_eq!(denied.code, "campaign_packet_required");
        assert_eq!(
            decision["assessment"]["findings"][0]["citations"][0]["quote"],
            "Weekly hours: 20 hours"
        );
        let semantic_id = Uuid::new_v4();
        let mut semantic_request = request.clone();
        semantic_request["requestId"] = json!(semantic_id);
        let interpret = || stored::<matching::Assess>(&semantic_request.to_string()).unwrap();
        let calls = Cell::new(0);
        let dispatch_count = &calls;
        let timed_out = matching::assess_semantic(
            root,
            interpret(),
            || at,
            |_| Ok(()),
            |_, data| async move {
                dispatch_count.set(dispatch_count.get() + 1);
                assert!(data["passages"].is_array());
                Err(provider_connections::Failure::Timeout)
            },
        )
        .await
        .unwrap();
        assert_eq!(timed_out["semanticState"], "uncertain");
        let replayed = matching::assess_semantic(
            root,
            interpret(),
            || at,
            |_| Ok(()),
            |_, _| std::future::ready(Err(provider_connections::Failure::Timeout)),
        )
        .await
        .unwrap();
        assert_eq!(timed_out, replayed);
        assert_eq!(calls.get(), 1);
        let get_semantic = json!({"version":1,"campaignId":campaign_id,"assessmentId":semantic_id});
        assert_eq!(
            local(root, "assessment", get_semantic.clone())
                .await
                .unwrap(),
            timed_out
        );
        assert_eq!(
            local(root, "eligibility", get_semantic).await,
            Err(Error::ReviewUnavailable)
        );
        let mut changed_request = request;
        changed_request["expectedRevision"] = json!(2);
        assert_eq!(
            local(root, "assess", changed_request).await,
            Err(Error::RequestConflict)
        );
        let db = open(root, false).unwrap().unwrap();
        db.execute(
            "UPDATE campaigns SET revision=2 WHERE id=?1",
            [campaign_id.to_string()],
        )
        .unwrap();
        drop(db);
        assert_eq!(
            local(root, "eligibility", get.clone()).await,
            Err(Error::StaleRevision)
        );
        assert_eq!(
            local(root, "adopt-vacancy", get.clone()).await,
            Err(Error::StaleRevision)
        );
        assert_eq!(local(root, "assessment", get).await.unwrap(), decision);
    });
}

fn authorize_plan(root: &Path, input: Review, at: i64) -> Uuid {
    let campaign = input.campaign_id;
    let receipt = review(root, input, at, accept).unwrap();
    let input = Authorize {
        version: 1,
        request_id: Uuid::new_v4(),
        campaign_id: campaign,
        expected_revision: 0,
        review_digest: receipt["reviewDigest"].as_str().unwrap().into(),
    };
    let receipt = authorize(root, input, at, accept).unwrap();
    assert_eq!(receipt["status"], "authorized");
    campaign
}

#[test]
fn legacy_review_bytes_and_digest_still_authorize_default_limits() {
    let dir = tempfile::tempdir().unwrap();
    let campaign = Uuid::new_v4();
    let input = review_input(Uuid::new_v4(), campaign, "fixture", "jobs.example.com", 10);
    let goal = input.goal_id;
    let connection = input.connection_id;
    let generation = input.connection_generation;
    let request = input.request_id;
    let legacy_plan = format!(
        r#"{{"goalId":"{goal}","connectionId":"{connection}","connectionGeneration":"{generation}","query":"fixture","allowedDomains":["jobs.example.com"],"maxCandidates":2,"intervalMinutes":15,"maxRuns":2,"expiresAt":3610}}"#
    );
    let wire = format!(r#"["review","{campaign}",0,{legacy_plan}]"#);
    let reviewed = format!("{:x}", Sha256::digest(wire.as_bytes()));
    let old_receipt = json!({"version":1,"status":"review","campaignId":campaign,
        "revision":0,"reviewDigest":reviewed,"plan":serde_json::from_str::<Value>(&legacy_plan).unwrap()});
    {
        let db = open(dir.path(), true).unwrap().unwrap();
        db.execute(
            "INSERT INTO reviews VALUES(?1,?2,0,?3)",
            params![reviewed, campaign.to_string(), legacy_plan],
        )
        .unwrap();
        db.execute(
            "INSERT INTO requests VALUES(?1,?2,?3)",
            params![request.to_string(), reviewed, old_receipt.to_string()],
        )
        .unwrap();
    }
    let replayed = review(dir.path(), input, 10, |_, _| {
        panic!("a replay must not rebind")
    })
    .unwrap();
    assert_eq!(replayed, old_receipt);
    authorize(
        dir.path(),
        Authorize {
            version: 1,
            request_id: Uuid::new_v4(),
            campaign_id: campaign,
            expected_revision: 0,
            review_digest: reviewed,
        },
        10,
        accept,
    )
    .unwrap();
    assert_eq!(
        claim(dir.path(), 10)
            .unwrap()
            .unwrap()
            .plan
            .effective_search_budget(),
        SearchBudget::default()
    );
}

#[test]
fn explicit_request_limits_are_shown_and_bound_to_the_exact_review() {
    let dir = tempfile::tempdir().unwrap();
    let campaign = Uuid::new_v4();
    let original = review_input(Uuid::new_v4(), campaign, "fixture", "jobs.example.com", 10);
    let mut updated = review_input(
        original.goal_id,
        campaign,
        "fixture",
        "jobs.example.com",
        10,
    );
    updated.connection_id = original.connection_id;
    updated.connection_generation = original.connection_generation;
    let before = review(dir.path(), original, 10, accept).unwrap();
    assert_eq!(
        before["effectiveSearchBudget"],
        json!({"maxWebCalls":1,"maxOutputTokens":2048})
    );
    let budget = SearchBudget {
        max_web_calls: 3,
        max_output_tokens: 8192,
    };
    updated.search_budget = Some(budget);
    let after = review(dir.path(), updated, 10, accept).unwrap();
    assert_ne!(before["reviewDigest"], after["reviewDigest"]);
    assert_eq!(
        after["effectiveSearchBudget"],
        json!({"maxWebCalls":3,"maxOutputTokens":8192})
    );
    authorize(
        dir.path(),
        Authorize {
            version: 1,
            request_id: Uuid::new_v4(),
            campaign_id: campaign,
            expected_revision: 0,
            review_digest: after["reviewDigest"].as_str().unwrap().to_owned(),
        },
        10,
        accept,
    )
    .unwrap();
    assert_eq!(
        claim(dir.path(), 10)
            .unwrap()
            .unwrap()
            .plan
            .effective_search_budget(),
        budget
    );
    assert_eq!(
        authorize(
            dir.path(),
            Authorize {
                version: 1,
                request_id: Uuid::new_v4(),
                campaign_id: campaign,
                expected_revision: 0,
                review_digest: before["reviewDigest"].as_str().unwrap().to_owned(),
            },
            10,
            accept
        ),
        Err(Error::StaleRevision)
    );
}

#[test]
fn invalid_search_budget_is_refused_before_review_or_store_creation() {
    let dir = tempfile::tempdir().unwrap();
    let mut input = review_input(
        Uuid::new_v4(),
        Uuid::new_v4(),
        "fixture",
        "jobs.example.com",
        10,
    );
    input.search_budget = Some(SearchBudget {
        max_web_calls: 9,
        max_output_tokens: 2048,
    });
    assert_eq!(
        review(dir.path(), input, 10, |_, _| panic!(
            "invalid budget must not bind"
        )),
        Err(Error::InvalidRequest)
    );
    assert!(!dir.path().join(FILE).exists());
    assert!(serde_json::from_value::<SearchBudget>(json!({"maxWebCalls":2})).is_err());
}

#[test]
fn separate_goal_queries_use_the_same_claim_and_receipt_path() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let a = authorize_plan(
            dir.path(),
            review_input(
                Uuid::new_v4(),
                Uuid::new_v4(),
                "part-time bakery in a coastal market",
                "bakes.example.com",
                10,
            ),
            10,
        );
        let b = authorize_plan(
            dir.path(),
            review_input(
                Uuid::new_v4(),
                Uuid::new_v4(),
                "operations weekdays accessible by transit",
                "ops.example.org",
                11,
            ),
            11,
        );
        let posted = Cell::new(0);
        let first = run_due(
            dir.path(),
            RunDue { version: 1 },
            || 11,
            accept,
            |work| {
                assert_eq!(work.plan.query, "part-time bakery in a coastal market");
                assert_eq!(work.plan.allowed_domains, ["bakes.example.com"]);
                posted.set(posted.get() + 1);
                std::future::ready(completed(vec![Lead {
                    source_url: "https://bakes.example.com/postings/1".into(),
                    title: "Fixture posting".into(),
                }]))
            },
        )
        .await
        .unwrap();
        assert_eq!(first["campaignId"], a.to_string());
        assert_eq!(first["leads"].as_array().unwrap().len(), 1);
        assert_eq!(first["model"], "fixture-model");
        assert_eq!(first["usage"]["totalTokens"], 10);
        assert_eq!(first["discoveryDiagnostic"]["counts"]["webCompleted"], 1);
        let second = run_due(
            dir.path(),
            RunDue { version: 1 },
            || 11,
            accept,
            |work| {
                assert_eq!(work.plan.query, "operations weekdays accessible by transit");
                posted.set(posted.get() + 1);
                std::future::ready(completed(Vec::new()))
            },
        )
        .await
        .unwrap();
        assert_eq!(second["campaignId"], b.to_string());
        assert_eq!(second["status"], "completed");
        assert_eq!(second["leads"], json!([]));
        assert_eq!(posted.get(), 2);
        let snapshot = status(
            dir.path(),
            Status {
                version: 1,
                campaign_id: Some(a),
                ..Status::default()
            },
            12,
        )
        .unwrap();
        assert_eq!(snapshot["campaigns"][0]["used"], 1);
        assert_eq!(
            snapshot["campaigns"][0]["attempts"][0]["operationId"],
            first["operationId"]
        );
    });
}

#[test]
fn a_durable_claim_prevents_another_dispatch_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let campaign = authorize_plan(
        dir.path(),
        review_input(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "search term",
            "jobs.example.com",
            10,
        ),
        10,
    );
    let work = claim(dir.path(), 10).unwrap().unwrap();
    assert!(claim(dir.path(), 2000).unwrap().is_none());
    let snapshot = status(
        dir.path(),
        Status {
            version: 1,
            campaign_id: Some(campaign),
            ..Status::default()
        },
        11,
    )
    .unwrap();
    assert_eq!(snapshot["campaigns"][0]["status"], "uncertain");
    assert_eq!(
        snapshot["campaigns"][0]["attempts"][0]["operationId"],
        work.id.to_string()
    );
    assert_eq!(snapshot["campaigns"][0]["used"], 1);
    assert_eq!(
        finish(dir.path(), work, DiscoveryResult::Uncertain).unwrap()["status"],
        "uncertain"
    );
    assert!(claim(dir.path(), 2500).unwrap().is_none());
}

#[test]
fn absent_status_creates_nothing_and_malformed_requests_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        status(
            dir.path(),
            Status {
                version: 1,
                campaign_id: None,
                ..Status::default()
            },
            10
        )
        .unwrap()["campaigns"],
        json!([])
    );
    assert!(!dir.path().join(FILE).exists());
    assert!(matches!(
        read::<RunDue>(&b"{\"version\":1,\"query\":\"changed\"}"[..]),
        Err(Error::InvalidRequest)
    ));
    assert!(matches!(
        read::<RunDue>(&b"{\"version\":1,\"version\":1}"[..]),
        Err(Error::InvalidRequest)
    ));
}

#[test]
fn stale_binding_and_foreign_leads_cannot_be_accepted() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let a = authorize_plan(
            dir.path(),
            review_input(
                Uuid::new_v4(),
                Uuid::new_v4(),
                "search term",
                "jobs.example.com",
                10,
            ),
            10,
        );
        let refusal = run_due(
            dir.path(),
            RunDue { version: 1 },
            || 10,
            |_, _| Err(Error::ConnectionUnavailable),
            |_| async { panic!("discovery entered") },
        )
        .await
        .unwrap();
        assert_eq!(refusal["status"], "unavailable");
        let attempt = run_due(
            dir.path(),
            RunDue { version: 1 },
            || 910,
            accept,
            |_| async {
                completed(vec![Lead {
                    source_url: "https://foreign.example.org/posting".into(),
                    title: "Unbound".into(),
                }])
            },
        )
        .await
        .unwrap();
        assert_eq!(attempt["campaignId"], a.to_string());
        assert_eq!(attempt["status"], "invalid_response");
        assert_eq!(attempt["leadRejection"], "campaign_scope_or_limit");
        assert_eq!(
            attempt["discoveryDiagnostic"]["providerStatus"],
            "completed"
        );
        assert_eq!(attempt["leads"], json!([]));
        assert_eq!(attempt["leads"], json!([]));
    });
}

#[test]
fn request_identity_is_replayable_but_cannot_be_repurposed() {
    let dir = tempfile::tempdir().unwrap();
    let campaign = Uuid::new_v4();
    let input = review_input(
        Uuid::new_v4(),
        campaign,
        "reviewed terms",
        "jobs.example.com",
        10,
    );
    let same = || Review {
        query: input.query.clone(),
        allowed_domains: input.allowed_domains.clone(),
        matching: input.matching.clone(),
        ..input
    };
    let shown = review(dir.path(), same(), 10, accept).unwrap();
    assert_eq!(
        review(dir.path(), same(), 5000, |_, _| panic!(
            "revalidated replay"
        ))
        .unwrap(),
        shown
    );
    let changed = Review {
        query: "changed".into(),
        ..same()
    };
    assert_eq!(
        review(dir.path(), changed, 10, accept),
        Err(Error::RequestConflict)
    );
    let stale = Authorize {
        version: 1,
        request_id: Uuid::new_v4(),
        campaign_id: campaign,
        expected_revision: 0,
        review_digest: "0".repeat(64),
    };
    assert_eq!(
        authorize(dir.path(), stale, 10, accept),
        Err(Error::ReviewUnavailable)
    );
}

#[test]
fn an_expiry_crossed_during_binding_blocks_dispatch() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let campaign = authorize_plan(
            dir.path(),
            review_input(
                Uuid::new_v4(),
                Uuid::new_v4(),
                "search term",
                "jobs.example.com",
                10,
            ),
            10,
        );
        let at = Cell::new(10);
        let result = run_due(
            dir.path(),
            RunDue { version: 1 },
            || at.get(),
            |_, _| {
                at.set(3610);
                Ok(())
            },
            |_| async { panic!("expired discovery entered") },
        )
        .await
        .unwrap();
        assert_eq!(result["campaignId"], campaign.to_string());
        assert_eq!(result["status"], "unavailable");
    });
}

#[test]
fn competing_workers_admit_one_claim_and_keep_its_budget() {
    let dir = tempfile::tempdir().unwrap();
    let campaign = authorize_plan(
        dir.path(),
        review_input(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "synthetic terms",
            "jobs.example.com",
            10,
        ),
        10,
    );
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let handles = (0..2)
        .map(|_| {
            let path = dir.path().to_owned();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                claim(&path, 10).unwrap().is_some()
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(
        handles
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .filter(|claimed| *claimed)
            .count(),
        1
    );
    let status = status(
        dir.path(),
        Status {
            version: 1,
            campaign_id: Some(campaign),
            ..Status::default()
        },
        11,
    )
    .unwrap();
    assert_eq!(status["campaigns"][0]["used"], 1);
    assert_eq!(
        status["campaigns"][0]["attempts"].as_array().unwrap().len(),
        1
    );
}

#[test]
fn command_path_binds_the_actual_goal_and_catalog_before_one_discovery() {
    use crate::goals::CreateGoalInput;
    use provider_connections::{
        config::{ProviderConnection, ProviderRoute},
        vault::SecretRef,
    };

    tauri::async_runtime::block_on(async {
        let session = tempfile::tempdir().unwrap();
        let root = session.path();
        let goal = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic goal".into(),
                aim: None,
            })
            .unwrap();
        let id = Uuid::new_v4();
        let generation = Uuid::new_v4();
        ProviderStore::open(&root.join(CATALOG))
            .unwrap()
            .save(
                &ProviderConnection {
                    id,
                    generation,
                    route: ProviderRoute::OpenAiApi {
                        model: "fixture-model".into(),
                        credential_ref: SecretRef::fresh().id(),
                    },
                },
                None,
            )
            .unwrap();
        let campaign = Uuid::new_v4();
        let mut input = json!({
            "version":1,"requestId":Uuid::new_v4(),"campaignId":campaign,"expectedRevision":0,
            "goalId":goal,"connectionId":id,"connectionGeneration":Uuid::new_v4(),
            "query":"synthetic vacancies","allowedDomains":[],"maxCandidates":1,"intervalMinutes":10,
            "maxRuns":1,"expiresAt":now()+3600
        });
        let unused = |_| async { panic!("review or authorization dispatched") };
        assert_eq!(
            execute(
                root,
                Command::Review,
                wire(&input).unwrap().as_bytes(),
                unused
            )
            .await,
            Err(Error::ConnectionUnavailable)
        );
        input["connectionGeneration"] = json!(generation);
        let review = execute(
            root,
            Command::Review,
            wire(&input).unwrap().as_bytes(),
            unused,
        )
        .await
        .unwrap();
        let approval = json!({"version":1,"requestId":Uuid::new_v4(),"campaignId":campaign,
            "expectedRevision":0,"reviewDigest":review["reviewDigest"]});
        let authorized = execute(
            root,
            Command::Authorize,
            wire(&approval).unwrap().as_bytes(),
            unused,
        )
        .await
        .unwrap();
        assert_eq!(authorized["revision"], 1);
        let result = execute(
            root,
            Command::RunDue,
            &b"{\"version\":1}"[..],
            |discovery| async move {
                assert_eq!(discovery.plan.goal_id, goal);
                assert_eq!(discovery.plan.connection_generation, generation);
                completed(vec![])
            },
        )
        .await
        .unwrap();
        assert_eq!(result["status"], "completed");
        let later = execute(
            root,
            Command::Status,
            &b"{\"version\":1,\"includeChoices\":true}"[..],
            unused,
        )
        .await
        .unwrap();
        assert_eq!(later["choices"]["goals"][0]["id"], goal.to_string());
        assert_eq!(
            later["choices"]["connections"][0]["generation"],
            generation.to_string()
        );
        assert!(
            later["choices"]["connections"][0]
                .get("credentialRef")
                .is_none()
        );
        assert_eq!(later["campaigns"][0]["status"], "budget_exhausted");
        assert_eq!(
            later["campaigns"][0]["attempts"][0]["operationId"],
            result["operationId"]
        );
    });
}

#[test]
fn incomplete_discovery_persists_observations_without_admitting_leads_or_retrying() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let at = now();
        let mut plan = review_input(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "fixture",
            "jobs.example.com",
            at,
        );
        plan.max_runs = 1;
        let campaign = authorize_plan(dir.path(), plan, at);
        let attempt = run_due(
            dir.path(),
            RunDue { version: 1 },
            || at,
            accept,
            |_| {
                std::future::ready(DiscoveryResult::InvalidResponse {
                    diagnostic: ResponseDiagnostic {
                        reason: Some(diagnostics::InvalidReason::ProviderStatus),
                        provider_status: diagnostics::ProviderStatus::Incomplete,
                        incomplete_reason: diagnostics::IncompleteReason::MaxOutputTokens,
                        model_relation: diagnostics::ModelRelation::KnownAlias,
                        usage_state: diagnostics::UsageState::Valid,
                        usage: Some(diagnostics::Usage {
                            input_tokens: 42,
                            output_tokens: 2048,
                            total_tokens: 2090,
                        }),
                        counts: diagnostics::Counts {
                            web_calls: 1,
                            web_completed: 1,
                            web_action_search: 1,
                            citation: 1,
                            ..diagnostics::Counts::default()
                        },
                        ..ResponseDiagnostic::default()
                    },
                })
            },
        )
        .await
        .unwrap();
        assert_eq!(attempt["status"], "invalid_response");
        assert_eq!(attempt["leads"], json!([]));
        assert!(attempt["model"].is_null());
        assert!(attempt["usage"].is_null());
        let evidence = &attempt["discoveryDiagnostic"];
        assert_eq!(evidence["reason"], "provider_status");
        assert_eq!(evidence["providerStatus"], "incomplete");
        assert_eq!(evidence["incompleteReason"], "max_output_tokens");
        assert_eq!(evidence["modelRelation"], "known_alias");
        assert_eq!(evidence["counts"]["webCompleted"], 1);
        assert_eq!(evidence["counts"]["webActionSearch"], 1);
        assert_eq!(evidence["counts"]["webActionOpenPage"], 0);
        assert_eq!(evidence["counts"]["webActionFindInPage"], 0);
        assert_eq!(evidence["usage"]["totalTokens"], 2090);

        let input = format!(r#"{{"version":1,"campaignId":"{campaign}"}}"#);
        let reopened = execute(dir.path(), Command::Status, input.as_bytes(), |_| async {
            panic!("a stored receipt must not dispatch")
        })
        .await
        .unwrap();
        let campaign = &reopened["campaigns"][0];
        assert_eq!(campaign["used"], 1);
        assert_eq!(campaign["status"], "budget_exhausted");
        let saved = &campaign["attempts"][0];
        for field in [
            "operationId",
            "status",
            "leads",
            "model",
            "usage",
            "rejection",
            "discoveryDiagnostic",
            "leadRejection",
        ] {
            assert_eq!(saved[field], attempt[field], "{field}");
        }
        assert!(claim(dir.path(), at + 900).unwrap().is_none());
    });
}

#[test]
fn legacy_invalid_response_keeps_its_original_outcome_without_inferred_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let campaign = authorize_plan(
        dir.path(),
        review_input(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "fixture",
            "jobs.example.com",
            10,
        ),
        10,
    );
    let work = claim(dir.path(), 10).unwrap().unwrap();
    let id = work.id;
    {
        let db = open(dir.path(), false).unwrap().unwrap();
        assert_eq!(
            db.execute(
                "UPDATE attempts SET status='invalid_response', evidence=?2 WHERE id=?1",
                params![
                    id.to_string(),
                    r#"{"leads":[],"model":null,"usage":null,"rejection":null,"postings":[]}"#
                ],
            )
            .unwrap(),
            1
        );
    }

    let view = status(
        dir.path(),
        Status {
            version: 1,
            campaign_id: Some(campaign),
            ..Status::default()
        },
        10,
    )
    .unwrap();
    assert_eq!(view["campaigns"][0]["used"], 1);
    let saved = &view["campaigns"][0]["attempts"][0];
    assert_eq!(saved["operationId"], id.to_string());
    assert_eq!(saved["status"], "invalid_response");
    assert_eq!(saved["leads"], json!([]));
    assert_eq!(saved.get("discoveryDiagnostic"), Some(&Value::Null));
    assert_eq!(saved.get("leadRejection"), Some(&Value::Null));
    assert!(claim(dir.path(), 10).unwrap().is_none());
}

#[test]
fn http_rejection_has_its_own_receipt_and_does_not_repeat_the_occurrence() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let campaign = authorize_plan(
            dir.path(),
            review_input(
                Uuid::new_v4(),
                Uuid::new_v4(),
                "fixture",
                "jobs.example.com",
                10,
            ),
            10,
        );
        let refused = run_due(
            dir.path(),
            RunDue { version: 1 },
            || 10,
            accept,
            |_| {
                std::future::ready(DiscoveryResult::Rejected {
                    reason: RejectionReason::RateLimited,
                })
            },
        )
        .await
        .unwrap();
        assert_eq!(refused["status"], "rejected");
        assert_eq!(refused["rejection"], "rate_limited");
        let view = status(
            dir.path(),
            Status {
                version: 1,
                campaign_id: Some(campaign),
                ..Status::default()
            },
            10,
        )
        .unwrap();
        assert_eq!(view["campaigns"][0]["used"], 1);
        assert_eq!(view["campaigns"][0]["attempts"][0]["status"], "rejected");
        assert!(claim(dir.path(), 10).unwrap().is_none());
    });
}
