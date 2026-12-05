use super::*;
use crate::campaign_document_packet::{Member, Reviews, Role};
use provider_connections::campaign_fixture::{Receiver, SOURCE};
use std::{fs, path::PathBuf};

async fn invoke(root: &Path, receiver: &Receiver, name: &str, input: Value) -> Value {
    let result = execute_with_reader(
        root,
        Command::from_name(name).unwrap(),
        input.to_string().as_bytes(),
        |work| async move {
            let budget = work.plan.effective_search_budget();
            receiver
                .discover(DiscoveryRequest {
                    operation_id: work.operation_id,
                    connection_id: work.plan.connection_id,
                    connection_generation: work.plan.connection_generation,
                    query: work.plan.query,
                    allowed_domains: work.plan.allowed_domains,
                    max_candidates: work.plan.max_candidates.into(),
                    search_budget: budget,
                })
                .await
        },
        |route| async move {
            let verify::RouteRequest::Greenhouse(request) = route else {
                panic!("unexpected source request")
            };
            verify::RouteOutcome::Greenhouse(receiver.verify_posting(request).await)
        },
    )
    .await;
    result.unwrap_or_else(|error| panic!("{name} failed: {error:?}"))
}

fn import(root: &Path, filename: &str, role: Role) -> Member {
    let bytes = fs::read(root.parent().unwrap().join(filename)).unwrap();
    let document = crate::career_documents::inspect(filename, bytes).unwrap();
    let meta = document.metadata();
    let saved = crate::career_documents::DocumentStore::new(root)
        .import(
            &document,
            &meta.token,
            &meta.content_digest,
            "document",
            None,
            &Uuid::new_v4().to_string(),
        )
        .unwrap();
    Member {
        role,
        file_version_id: saved.file_version_id,
        filename: saved.filename,
        content_digest: saved.content_digest,
    }
}

#[test]
#[ignore = "run via tests/application-delivery/run_campaign_network.py with a fresh external receiver"]
fn submit() {
    let work = PathBuf::from(std::env::var_os("KAREERO_QA_NETWORK_WORK").unwrap());
    let root = work.join("app-profile");
    fs::create_dir(&root).expect("fresh synthetic profile required");
    let port = std::env::var("KAREERO_QA_NETWORK_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let receiver = Receiver::configure(&root.join(CATALOG), port).unwrap();
    tauri::async_runtime::block_on(async {
        let goal = Uuid::new_v4();
        let campaign = Uuid::new_v4();
        GoalStore::new(&root)
            .create_goal(crate::goals::CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic bakery goal".into(),
                aim: Some("Part-time bakery work".into()),
            })
            .unwrap();
        let plan = invoke(&root, &receiver, "review", json!({
            "version":1,"requestId":Uuid::new_v4(),"campaignId":campaign,"expectedRevision":0,
            "goalId":goal,"connectionId":receiver.provider.id,"connectionGeneration":receiver.provider.generation,
            "query":"part-time bakery","allowedDomains":["boards.greenhouse.io"],"maxCandidates":1,"intervalMinutes":15,
            "maxRuns":1,"expiresAt":now()+3600,"sourcePolicy":"official_boards_v1","matching":{
                "criteria":[{"key":"hours","label":"Weekly hours","mode":"required","rule":{"kind":"offer",
                    "phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],"accepted":"18 to 22 hours",
                    "values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}}],"selectedFacts":[],
                "unknownEvidence":"ask","coverage":{"headings":["Requirements"],"obligationMarkers":["must"],
                    "contextSentences":[],"noRequirementsSentences":["None"]}}
            })).await;
        assert_eq!(plan["status"], "review");
        let authorization = invoke(
            &root,
            &receiver,
            "authorize",
            json!({"version":1,"requestId":Uuid::new_v4(),
            "campaignId":campaign,"expectedRevision":0,"reviewDigest":plan["reviewDigest"]}),
        )
        .await;
        assert_eq!(authorization["status"], "authorized");
        let run = invoke(&root, &receiver, "run-due", json!({"version":1})).await;
        let operation = &run["operationId"];
        let scope =
            json!({"version":1,"campaignId":campaign,"expectedRevision":1,"operationId":operation});
        let status_request = json!({"goalId":goal,"request":scope});
        let mut state = invoke(&root, &receiver, "candidate-status", status_request.clone()).await;
        assert_eq!(state["authorized"], true, "{state}");
        for _ in 0..8 {
            if state["status"] != "progressed" {
                break;
            }
            let mut action = scope.clone();
            action["reviewDigest"] = state["reviewDigest"].clone();
            state = invoke(
                &root,
                &receiver,
                "advance-candidates",
                json!({"goalId":goal,"request":action}),
            )
            .await;
        }
        assert_eq!(state["status"], "shortlisted", "{state}");
        assert_eq!(state["candidates"][0]["sourceUrl"], SOURCE);
        assert_eq!(
            invoke(&root, &receiver, "candidate-status", status_request).await["shortlist"],
            state["shortlist"]
        );
        let assessment: Uuid =
            serde_json::from_value(state["candidates"][0]["assessmentId"].clone()).unwrap();
        assert_eq!(state["shortlist"], json!([assessment]));
        let picker = |input: Value| {
            packet_picker::execute(&root, stored(&input.to_string()).unwrap(), now()).unwrap()
        };
        let list = picker(json!({"version":1,"action":"list","goalId":goal,"before":null}));
        let [entry] = list["candidates"].as_array().unwrap().as_slice() else {
            panic!("expected one eligible result")
        };
        assert_eq!(entry["assessmentId"], json!(assessment));
        assert_eq!(
            entry["officialIdentity"],
            json!({"authority":"greenhouse","tenant":"synthetic","postingId":"42"})
        );
        let adopted = picker(
            json!({"version":1,"action":"adopt","goalId":goal,"campaignId":campaign,
            "assessmentId":assessment,"candidateDigest":entry["candidateDigest"]}),
        );
        let members = [
            import(&root, "synthetic.pdf", Role::Cv),
            import(&root, "letter.docx", Role::CoverLetter),
        ];
        let selection = stored(&adopted["selection"].to_string()).unwrap();
        let reviews = Reviews::default();
        let preview = reviews
            .review(&root, campaign, assessment, &selection, &members)
            .unwrap();
        let saved = reviews.save(&root, &preview.operation).unwrap();
        crate::goal_agent::tests::network_mail_attempt(
            &root,
            &goal.to_string(),
            &receiver,
            crate::goal_agent::CampaignMailPacket {
                campaign_id: campaign,
                assessment_id: assessment,
                operation: saved.operation,
            },
        )
        .await;
    });
}
