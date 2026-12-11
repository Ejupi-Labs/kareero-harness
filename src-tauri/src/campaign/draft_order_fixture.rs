//! Synthetic adoption through the ordinary campaign and retained Panta commands.
use super::*;
use crate::{campaign_document_packet::Scope, vacancy_assessment::Selection};

pub(crate) struct Adoption {
    pub scope: Scope,
    pub assessment: Uuid,
    pub selection: Selection,
}

fn matching(title: &str) -> Value {
    json!({
        "criteria":[{"key":"title","label":"Position","mode":"required","rule":{
            "kind":"metadata","field":"title","accepted":title,
            "values":{"kind":"choice","terms":[title],"alternativeSeparator":null}
        }}],"selectedFacts":[],"unknownEvidence":"ask","coverage":{"headings":["Requirements"],
            "obligationMarkers":["required"],"contextSentences":[],"noRequirementsSentences":["No requirements."]}
    })
}

async fn local(root: &Path, command: Command, input: Value) -> Value {
    execute_with_reader(
        root,
        command,
        input.to_string().as_bytes(),
        |_| async { panic!("unexpected discovery") },
        |_| async { panic!("unexpected publication read") },
    )
    .await
    .unwrap()
}

pub(crate) async fn assessment_only(root: &Path, goal: Uuid, posting_id: &str) -> Adoption {
    use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};
    let at = now();
    let campaign_id = Uuid::new_v4();
    let host = "boards.greenhouse.io";
    let title = "Synthetic warehouse role";
    let url = format!("https://{host}/synthetic/jobs/{posting_id}");
    let planned = review(
        root,
        Review {
            version: 1,
            request_id: Uuid::new_v4(),
            campaign_id,
            expected_revision: 0,
            goal_id: goal,
            connection_id: Uuid::new_v4(),
            connection_generation: Uuid::new_v4(),
            query: "warehouse".into(),
            allowed_domains: vec![host.into()],
            max_candidates: 2,
            interval_minutes: 15,
            max_runs: 1,
            expires_at: at - 1,
            matching: None,
            source_policy: None,
            search_budget: None,
        },
        at - 60,
        |_, _| Ok(()),
    )
    .unwrap();
    authorize(
        root,
        Authorize {
            version: 1,
            request_id: Uuid::new_v4(),
            campaign_id,
            expected_revision: 0,
            review_digest: planned["reviewDigest"].as_str().unwrap().into(),
        },
        at - 60,
        |_, _| Ok(()),
    )
    .unwrap();
    let attempt = run_due(
        root,
        RunDue { version: 1 },
        worker::Mode::Manual,
        || at - 60,
        |_, _| Ok(()),
        |_| async {
            use provider_connections::discovery_diagnostics as diagnostics;
            DiscoveryResult::Completed {
                leads: vec![Lead {
                    source_url: url.clone(),
                    title: title.into(),
                }],
                model: "synthetic-model".into(),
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
        },
    )
    .await
    .unwrap();
    let operation = &attempt["operationId"];
    let verified = verify::execute(
        root,
        serde_json::from_value(json!({
            "version":1,"campaignId":campaign_id,"operationId":operation,"sourceUrl":url,
            "allowedHosts":[host,"boards-api.greenhouse.io"]
        }))
        .unwrap(),
        || at - 59,
        |_| async {
            verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(
                PostingObservation {
                    source_url: url.clone(),
                    api_url: format!(
                        "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/{posting_id}"
                    ),
                    tenant: "synthetic".into(),
                    posting_id: posting_id.into(),
                    title: title.into(),
                    company_name: None,
                    location: None,
                    content: "<h2>Requirements</h2><p>No requirements.</p>".into(),
                    response_sha256: "d".repeat(64),
                    contact_hints: Vec::new(),
                    reported_posting_url: None,
                },
            )))
        },
    )
    .await
    .unwrap();
    assert_eq!(verified["status"], "verified");
    let reviewed = local(root, Command::Review, json!({"version":1,"requestId":Uuid::new_v4(),"assessmentOnly":{
        "goalId":goal,"campaignId":campaign_id,"operationId":operation,"sourceRevision":1,
        "verificationId":verified["verificationId"],"matching":matching(title),"expiresAt":at+600
    }})).await;
    let assessment = Uuid::new_v4();
    let evaluated = local(
        root,
        Command::Authorize,
        json!({"version":1,"requestId":assessment,"assessmentOnly":{
            "goalId":goal,"reviewId":reviewed["reviewId"],"reviewDigest":reviewed["reviewDigest"]
        }}),
    )
    .await;
    assert_eq!(evaluated["assessment"]["status"], "eligible");
    let approval = local(
        root,
        Command::Review,
        json!({"version":1,"requestId":Uuid::new_v4(),"adoptAssessmentOnly":{
            "goalId":goal,"campaignId":campaign_id,"assessmentId":assessment,"expiresAt":at+600
        }}),
    )
    .await;
    let adopted = local(
        root,
        Command::Authorize,
        json!({"version":1,"requestId":Uuid::new_v4(),"adoptAssessmentOnly":{
            "goalId":goal,"reviewId":approval["reviewId"],"reviewDigest":approval["reviewDigest"]
        }}),
    )
    .await;
    assert_eq!(adopted["status"], "adopted");
    Adoption {
        scope: Scope::Campaign(campaign_id),
        assessment,
        selection: serde_json::from_value(adopted["selection"].clone()).unwrap(),
    }
}

pub(crate) async fn retained_panta(root: &Path, goal: Uuid) -> Adoption {
    let context = Uuid::new_v4();
    let title = "Synthetic warehouse role";
    let expires = now() + 600;
    let url = "https://jobs.lever.co/fixture/3e4be417-5d1b-4797-a7fe-48ef6c20f5aa?ref=synthetic";
    let context_review = local(
        root,
        Command::ReviewLocalContext,
        json!({
            "version":1,"requestId":Uuid::new_v4(),"goalId":goal,"contextId":context,
            "expectedRevision":0,"expiresAt":expires,"matching":matching(title)
        }),
    )
    .await;
    local(root, Command::AuthorizeLocalContext, json!({"version":1,"requestId":Uuid::new_v4(),"goalId":goal,
        "contextId":context,"expectedRevision":0,"reviewId":context_review["reviewId"],"reviewDigest":context_review["reviewDigest"]
    })).await;
    let mut hash = Sha256::new();
    for part in ["posting", "p1", "s1", url] {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part.as_bytes());
    }
    let source_key = format!("{:x}", hash.finalize());
    let lead = serde_json::from_value(json!({"listingId":"synthetic","title":title,"employer":null,
        "locationClass":"unknown","locationText":null,"employmentType":null,"jobUrl":null,"jobOpenKey":null,
        "activeInIndex":null,"matchedLocation":null,"countries":[],"sources":[{"postingId":"p1","sourceId":"s1",
        "sourceName":"Synthetic source","sourceKind":null,"sourceUrl":url,"openKey":source_key,"linkStatus":"https",
        "availability":"unknown","freshness":null,"observedOpenAt":null,"verifiedOpenAt":null,"lastSeenAt":null,
        "publishedAt":null,"active":null,"sourceEnabled":true}]})).unwrap();
    let pending = crate::pending_source_store::keep(
        root,
        &goal.to_string(),
        "synthetic-read",
        "323e4567-e89b-42d3-a456-426614174000",
        lead,
        vec!["workplace".into()],
        "2026-01-01T00:00:00Z".into(),
    )
    .unwrap();
    let intake_id = Uuid::new_v4();
    let intake = local(root, Command::ReviewPantaIntake, json!({"version":1,"requestId":intake_id,"goalId":goal,
        "scope":{"kind":"local","contextId":context,"expectedRevision":1},
        "source":{"goalId":goal,"pendingId":pending.id,"sourceKey":source_key},"expiresAt":expires
    })).await;
    let operation = Uuid::new_v4();
    local(
        root,
        Command::AuthorizePantaIntake,
        json!({"version":1,"requestId":operation,"goalId":goal,
        "reviewId":intake_id,"reviewDigest":intake["reviewDigest"]}),
    )
    .await;
    let official = local(
        root,
        Command::ReviewPantaOfficial,
        json!({"version":1,"goalId":goal,"operationId":operation}),
    )
    .await;
    let verification = Uuid::new_v4();
    let read = json!({"version":1,"requestId":verification,"goalId":goal,"operationId":operation,"reviewDigest":official["reviewDigest"]});
    let verified = execute_with_reader(
        root,
        Command::ReadPantaOfficial,
        read.to_string().as_bytes(),
        |_| async { panic!("unexpected discovery") },
        |route| async move {
            let verify::RouteRequest::OfficialApi(target) = route else {
                panic!("unexpected reader");
            };
            verify::RouteOutcome::OfficialApi(provider_connections::ats_posting::Outcome::Verified(
                Box::new(provider_connections::ats_posting::Posting {
                    target,
                    title: title.into(),
                    organization: None,
                    location: None,
                    content: "<h2>Requirements</h2><p>No requirements.</p>".into(),
                    response_sha256: "a".repeat(64),
                    apply_url: None,
                }),
            ))
        },
    )
    .await
    .unwrap();
    assert_eq!(verified["status"], "verified");
    let review_id = Uuid::new_v4();
    let reviewed = local(
        root,
        Command::ReviewPantaAssessment,
        json!({"version":1,"requestId":review_id,"goalId":goal,
        "operationId":operation,"verificationId":verification,"expiresAt":expires}),
    )
    .await;
    let assessment = Uuid::new_v4();
    let assessed = local(
        root,
        Command::AuthorizePantaAssessment,
        json!({"version":1,"requestId":assessment,"goalId":goal,
        "reviewId":review_id,"reviewDigest":reviewed["reviewDigest"]}),
    )
    .await;
    assert_eq!(assessed["assessment"]["status"], "eligible");
    let approval_id = Uuid::new_v4();
    let approval = local(
        root,
        Command::ReviewPantaAdoption,
        json!({"version":1,"requestId":approval_id,"goalId":goal,
        "assessmentId":assessment,"expiresAt":expires}),
    )
    .await;
    let adopted = local(
        root,
        Command::AdoptPanta,
        json!({"version":1,"requestId":Uuid::new_v4(),"goalId":goal,
        "reviewId":approval_id,"reviewDigest":approval["reviewDigest"]}),
    )
    .await;
    assert_eq!(adopted["status"], "adopted");
    Adoption {
        scope: Scope::Panta { goal, context },
        assessment,
        selection: serde_json::from_value(adopted["selection"].clone()).unwrap(),
    }
}
