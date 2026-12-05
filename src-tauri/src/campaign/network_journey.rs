use super::*;
use crate::campaign_document_packet::{Member, Reviews, Role};
use provider_connections::campaign_fixture::{Receiver, SOURCE};
use std::{fs, path::PathBuf};

async fn discover(receiver: &Receiver, work: Discovery) -> DiscoveryResult {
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
}
async fn read_board(receiver: &Receiver, route: verify::RouteRequest) -> verify::RouteOutcome {
    let verify::RouteRequest::Greenhouse(request) = route else {
        panic!("unreviewed source request")
    };
    verify::RouteOutcome::Greenhouse(receiver.verify_posting(request).await)
}
async fn invoke(root: &Path, receiver: &Receiver, name: &str, input: Value) -> Value {
    execute_with_reader(
        root,
        Command::from_name(name).unwrap(),
        input.to_string().as_bytes(),
        |w| discover(receiver, w),
        |r| read_board(receiver, r),
    )
    .await
    .unwrap_or_else(|e| panic!("{name} failed: {e:?}"))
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

fn setup() -> (PathBuf, PathBuf, Receiver) {
    let work = PathBuf::from(std::env::var_os("KAREERO_QA_NETWORK_WORK").unwrap());
    let root = work.join("app-profile");
    fs::create_dir(&root).expect("fresh synthetic profile required");
    let port = std::env::var("KAREERO_QA_NETWORK_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let receiver = Receiver::configure(&root.join(CATALOG), port).unwrap();
    (work, root, receiver)
}
async fn approve_search(
    root: &Path,
    receiver: &Receiver,
    count: u8,
    context: &[&str],
) -> (Uuid, Uuid) {
    let goal = Uuid::new_v4();
    let campaign = Uuid::new_v4();
    GoalStore::new(root)
        .create_goal(crate::goals::CreateGoalInput {
            id: goal.to_string(),
            title: "Synthetic bakery goal".into(),
            aim: Some("Part-time bakery work".into()),
        })
        .unwrap();
    let hours_phrases = if context.is_empty() {
        json!([{"kind":"capture","prefix":"Weekly hours: ","suffix":""}])
    } else {
        json!([
            {"kind":"exact","text":"Weekly hours: 20 hours","value":"20 hours"},
            {"kind":"exact","text":"Weekly hours: 40 hours","value":"40 hours"},
            {"kind":"capture","prefix":"Weekly hours: ","suffix":" (include a recent portrait with your CV)"}
        ])
    };
    let plan = invoke(root, receiver, "review", json!({
            "version":1,"requestId":Uuid::new_v4(),"campaignId":campaign,"expectedRevision":0,
            "goalId":goal,"connectionId":receiver.provider.id,"connectionGeneration":receiver.provider.generation,
            "query":"part-time bakery","allowedDomains":["boards.greenhouse.io"],"maxCandidates":count,"intervalMinutes":15,
            "maxRuns":1,"expiresAt":now()+3600,"sourcePolicy":"official_boards_v1","matching":{
                "criteria":[{"key":"hours","label":"Weekly hours","mode":"required","rule":{"kind":"offer",
                    "phrases":hours_phrases,"accepted":"18 to 22 hours",
                    "values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}}],"selectedFacts":[],
                "unknownEvidence":"ask","coverage":{"headings":["Requirements"],"obligationMarkers":["must"],
                    "contextSentences":context,"noRequirementsSentences":["None"]}}
            })).await;
    assert_eq!(plan["status"], "review");
    let authorization = invoke(
        root,
        receiver,
        "authorize",
        json!({"version":1,"requestId":Uuid::new_v4(),
            "campaignId":campaign,"expectedRevision":0,"reviewDigest":plan["reviewDigest"]}),
    )
    .await;
    assert_eq!(authorization["status"], "authorized");
    (goal, campaign)
}
#[test]
#[ignore = "run via tests/application-delivery/run_campaign_network.py with a fresh external receiver"]
fn submit() {
    let (_, root, receiver) = setup();
    tauri::async_runtime::block_on(async {
        let (goal, campaign) = approve_search(&root, &receiver, 1, &[]).await;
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

#[test]
#[ignore = "run via tests/application-delivery/run_campaign_network.py --journey delegated"]
fn delegated() {
    use crate::goal_agent::gmail_mandate::worker_tests::{
        network_command, network_poll, network_status,
    };
    let (work, root, receiver) = setup();
    tauri::async_runtime::block_on(async {
        let future_employers = std::env::var("KAREERO_QA_NETWORK_SCOPE").as_deref() == Ok("future");
        let count = if future_employers { 7 } else { 3 };
        let context: &[&str] = if future_employers {
            &["Include a recent photo with your CV."]
        } else {
            &[]
        };
        let (goal, campaign) = approve_search(&root, &receiver, count, context).await;
        let cv = import(&root, "synthetic.pdf", Role::Cv);
        let mut input = json!({"version":1,"goalId":goal,"action":"review","requestId":Uuid::new_v4(),"draft":{
            "campaignId":campaign,"campaignRevision":1,"accountId":receiver.account.id,"accountGeneration":receiver.account.generation,
            "tenant":"synthetic","mailbox":"hiring@example.invalid","subject":"Synthetic bakery application","body":"Please find my approved CV attached.",
            "document":{"fileVersionId":cv.file_version_id,"filename":cv.filename,"contentDigest":cv.content_digest},
            "intervalMinutes":15,"maxAttempts":3,"expiresAt":now()+3300}});
        if future_employers {
            input["draft"]["tenant"] = json!("");
            input["draft"]["mailbox"] = json!("");
            input["draft"]["futureEmployers"] = json!({"domains":["breadworks.example.invalid"]});
        }
        let review = network_command(&root, goal, input, &receiver);
        assert_eq!(review["status"], "review");
        let grant = network_command(
            &root,
            goal,
            json!({"version":1,"goalId":goal,"action":"authorize","requestId":Uuid::new_v4(),
             "reviewId":review["review"]["id"],"reviewDigest":review["reviewDigest"]}),
            &receiver,
        );
        assert_eq!(grant["status"], "authorized");
        let control=invoke(&root,&receiver,"control",json!({"version":1,"requestId":Uuid::new_v4(),"goalId":goal,
            "campaignId":campaign,"expectedRevision":1,"expectedControlRevision":0,"action":"enable_background"})).await;
        assert_eq!(control["control"]["backgroundEnabled"], true);
        fs::write(
            work.join("delegation.json"),
            serde_json::to_vec(
                &json!({"goalId":goal,"campaignId":campaign,"review":review,"grant":grant}),
            )
            .unwrap(),
        )
        .unwrap();
        if future_employers {
            // Only observations strictly newer than the approved second are admissible.
            let authorized = grant["mandate"]["authorizedAt"].as_i64().unwrap();
            let wait = (authorized + 1 - now()).clamp(0, 1) as u64;
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
        }
        let finished = tokio::sync::Notify::new();
        let held = std::cell::RefCell::new(Vec::new());
        let tick = || async {
            let reply = network_poll(&root, &receiver).await?;
            match reply["status"].as_str() {
                Some("held") => held.borrow_mut().push(reply.clone()),
                Some("connector_accepted" | "uncertain") if reply["attempt"].is_object() => {
                    finished.notify_one()
                }
                _ => (),
            }
            Ok(reply)
        };
        let stop = async {
            tokio::time::timeout(std::time::Duration::from_secs(30), finished.notified())
                .await
                .map_err(|_| std::io::Error::other("delegated worker did not settle"))
        };
        worker::serve_until_with(
            &root,
            std::time::Duration::from_millis(5),
            stop,
            |w| discover(&receiver, w),
            |r| read_board(&receiver, r),
            tick,
        )
        .await
        .unwrap();
        let holds = held.into_inner();
        assert_eq!(holds.len(), usize::from(count - 1));
        assert!(
            holds
                .iter()
                .all(|hold| hold["reason"] == "candidate_outside_class")
        );
        let result = network_status(&root, goal)["mandates"][0].clone();
        assert_eq!(result["used"], 1);
        let attempt = &result["attempts"][0];
        assert!(
            holds
                .iter()
                .all(|hold| hold["assessmentId"] != attempt["assessmentId"])
        );
        let lost = std::env::var("KAREERO_QA_NETWORK_MODE").unwrap() == "lost";
        assert_eq!(
            attempt["status"],
            if lost {
                "uncertain"
            } else {
                "connector_accepted"
            }
        );
        fs::write(work.join("held.json"), serde_json::to_vec(&holds).unwrap()).unwrap();
        fs::write(
            work.join("terminal.json"),
            serde_json::to_vec(attempt).unwrap(),
        )
        .unwrap();
    });
}

#[test]
#[ignore = "run after the delegated writer exits"]
fn delegated_cold() {
    use crate::goal_agent::gmail_mandate::worker_tests::{network_status, no_remaining_delivery};
    let work = PathBuf::from(std::env::var_os("KAREERO_QA_NETWORK_WORK").unwrap());
    let root = work.join("app-profile");
    let scope: Value =
        serde_json::from_slice(&fs::read(work.join("delegation.json")).unwrap()).unwrap();
    let goal = serde_json::from_value(scope["goalId"].clone()).unwrap();
    let saved = network_status(&root, goal)["mandates"][0].clone();
    assert_eq!(saved["used"], 1);
    assert_eq!(saved["review"]["draft"]["maxAttempts"], 3);
    let next = saved["nextAt"].as_i64().unwrap() + 1;
    assert!(next < saved["review"]["draft"]["expiresAt"].as_i64().unwrap());
    tauri::async_runtime::block_on(no_remaining_delivery(&root, next));
    let before = network_status(&root, goal)["mandates"][0].clone();
    assert_eq!(before, saved);
    assert_eq!(saved["attempts"].as_array().unwrap().len(), 1);
    fs::write(
        work.join("cold.json"),
        serde_json::to_vec(&saved["attempts"][0]).unwrap(),
    )
    .unwrap();
}
