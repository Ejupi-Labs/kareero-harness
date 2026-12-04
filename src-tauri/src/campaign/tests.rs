use super::*;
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
    }
}

fn accept(_: &Path, _: &Plan) -> Result<()> {
    Ok(())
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
