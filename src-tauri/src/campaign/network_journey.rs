use super::*;
use crate::campaign_document_packet::{Member, Reviews, Role};
use provider_connections::campaign_fixture::{Receiver, SOURCE};
use std::{fs, path::PathBuf};

#[path = "../prior_application_history/tests.rs"]
mod prior_application_history;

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

async fn committed_fixture_mail_control(
    work: &Path,
    root: &Path,
    goal: Uuid,
    receiver: &Receiver,
    control: &str,
) {
    use crate::goal_agent::gmail_mandate::worker_tests::{network_earlier_command, network_status};
    use provider_connections::config::ProviderStore;
    use std::time::{Duration, SystemTime};

    let request = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            match fs::read(work.join("mail-control-request.json")) {
                Ok(bytes) => break serde_json::from_slice::<Value>(&bytes).unwrap(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
                Err(error) => panic!("mail control request read failed: {error}"),
            }
        }
    })
    .await
    .expect("receiver reached the declared hold");
    let original = network_status(root, goal)["mandates"][0].clone();
    let attempt = &original["attempts"][0];
    let revision = original["revision"].as_u64().unwrap();
    assert_eq!(request["control"], control);
    assert_eq!(request["attemptId"], attempt["attemptId"]);
    assert_eq!(attempt["status"], "uncertain");
    assert_eq!(original["used"], 1);
    assert_eq!(revision, 1);

    let expected_revision = match control {
        "pause-first"
        | "resume-before-message"
        | "message-before-pause"
        | "revoke-first"
        | "message-before-revoke" => {
            let change = |name, expected_revision| {
                network_earlier_command(
                    root,
                    goal,
                    json!({"version":1,"action":"control","goalId":goal,"requestId":Uuid::new_v4(),
                    "mandateId":original["id"],"expectedRevision":expected_revision,"change":name}),
                    receiver,
                )
            };
            let (action, expected) = if matches!(control, "revoke-first" | "message-before-revoke")
            {
                ("revoke", "revoked")
            } else {
                ("pause", "paused")
            };
            let changed = change(action, revision);
            assert_eq!(changed["status"], "controlled");
            assert_eq!(changed["mandate"]["status"], expected);
            if control == "resume-before-message" {
                let resumed = change("resume", revision + 1);
                assert_eq!(resumed["status"], "controlled");
                assert_eq!(resumed["mandate"]["status"], "active");
                revision + 2
            } else {
                revision + 1
            }
        }
        "generation-first" | "message-before-generation" => {
            let mut catalog = ProviderStore::open(&root.join(CATALOG)).unwrap();
            let mut successor = receiver.account.clone();
            successor.generation = Uuid::new_v4();
            catalog
                .save_gmail(&successor, Some(receiver.account.generation))
                .unwrap();
            assert!(
                catalog
                    .resolve_gmail(successor.id, successor.generation)
                    .unwrap()
                    == successor
            );
            assert!(matches!(
                catalog.resolve_gmail(successor.id, receiver.account.generation),
                Err(provider_connections::Failure::Disconnected)
            ));
            revision
        }
        _ => panic!("unknown controlled mail comparison: {control}"),
    };
    let current = network_status(root, goal)["mandates"][0].clone();
    assert_eq!(current["revision"], expected_revision);
    assert_eq!(current["used"], 1);
    assert_eq!(current["attempts"][0], *attempt);
    let observed = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let record = json!({"control":control,"attemptId":attempt["attemptId"],
        "observedUnixNs":u64::try_from(observed).unwrap(),"mandateRevision":expected_revision});
    fs::write(
        work.join("mail-control-receipt.tmp"),
        serde_json::to_vec(&record).unwrap(),
    )
    .unwrap();
    fs::rename(
        work.join("mail-control-receipt.tmp"),
        work.join("mail-control-receipt.json"),
    )
    .unwrap();
}
async fn approve_search(
    root: &Path,
    receiver: &Receiver,
    count: u8,
    context: &[&str],
    goal_title: &str,
) -> (Uuid, Uuid) {
    let goal = Uuid::new_v4();
    GoalStore::new(root)
        .create_goal(crate::goals::CreateGoalInput {
            id: goal.to_string(),
            title: goal_title.into(),
            aim: Some("Part-time bakery work".into()),
        })
        .unwrap();
    let campaign =
        authorize_search_for_goal(root, receiver, goal, count, context, "18 to 22 hours").await;
    (goal, campaign)
}

async fn authorize_search_for_goal(
    root: &Path,
    receiver: &Receiver,
    goal: Uuid,
    count: u8,
    context: &[&str],
    accepted_hours: &str,
) -> Uuid {
    let campaign = Uuid::new_v4();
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
                    "phrases":hours_phrases,"accepted":accepted_hours,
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
    campaign
}

async fn discover_and_shortlist(
    root: &Path,
    receiver: &Receiver,
    goal: Uuid,
    campaign: Uuid,
) -> Value {
    let state = discover_and_assess(root, receiver, goal, campaign).await;
    assert_eq!(state["status"], "shortlisted", "{state}");
    state
}

async fn discover_and_assess(
    root: &Path,
    receiver: &Receiver,
    goal: Uuid,
    campaign: Uuid,
) -> Value {
    let run = invoke(root, receiver, "run-due", json!({"version":1})).await;
    let operation = &run["operationId"];
    let scope =
        json!({"version":1,"campaignId":campaign,"expectedRevision":1,"operationId":operation});
    let status_request = json!({"goalId":goal,"request":scope});
    let mut state = invoke(root, receiver, "candidate-status", status_request.clone()).await;
    assert_eq!(state["authorized"], true, "{state}");
    for _ in 0..8 {
        if state["status"] != "progressed" {
            break;
        }
        let mut action = scope.clone();
        action["reviewDigest"] = state["reviewDigest"].clone();
        state = invoke(
            root,
            receiver,
            "advance-candidates",
            json!({"goalId":goal,"request":action}),
        )
        .await;
    }
    assert_eq!(
        invoke(root, receiver, "candidate-status", status_request).await["shortlist"],
        state["shortlist"]
    );
    state
}

#[test]
#[ignore = "run via tests/application-delivery/run_campaign_network.py with a fresh external receiver"]
fn submit() {
    let (_, root, receiver) = setup();
    tauri::async_runtime::block_on(async {
        let (goal, campaign) =
            approve_search(&root, &receiver, 1, &[], "Synthetic bakery goal").await;
        let state = discover_and_shortlist(&root, &receiver, goal, campaign).await;
        assert_eq!(state["candidates"][0]["sourceUrl"], SOURCE);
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
        network_command, network_earlier_command, network_poll, network_status,
    };
    let (work, root, receiver) = setup();
    tauri::async_runtime::block_on(async {
        let scope = std::env::var("KAREERO_QA_NETWORK_SCOPE").unwrap();
        let future_employers = scope == "future";
        let ordinary_finite = scope == "delegated";
        #[cfg(not(target_os = "linux"))]
        assert!(
            ordinary_finite || future_employers,
            "the controlled finite fixture requires Linux"
        );
        let expire = scope == "delegated-expiry";
        let admission_cut = std::env::var("KAREERO_QA_MAIL_ADMISSION_CUT").ok();
        let catalogue_substitution =
            admission_cut.as_deref() == Some("catalogue-replaced-during-preflight");
        let control = std::env::var("KAREERO_QA_MAIL_CONTROL").ok();
        assert!(control.is_none() || scope == "delegated-legacy");
        let count = if future_employers { 7 } else { 3 };
        let context: &[&str] = if future_employers {
            &["Include a recent photo with your CV."]
        } else {
            &[]
        };
        let (goal, campaign) =
            approve_search(&root, &receiver, count, context, "Synthetic bakery goal").await;
        let cv = import(&root, "synthetic.pdf", Role::Cv);
        let expires_at = now()
            + if expire || (admission_cut.is_some() && !catalogue_substitution) {
                6
            } else {
                3300
            };
        let mut input = json!({"version":1,"goalId":goal,"action":"review","requestId":Uuid::new_v4(),"draft":{
            "campaignId":campaign,"campaignRevision":1,"accountId":receiver.account.id,"accountGeneration":receiver.account.generation,
            "tenant":"synthetic","mailbox":"hiring@example.invalid","subject":"Synthetic bakery application","body":"Please find my approved CV attached.",
            "document":{"fileVersionId":cv.file_version_id,"filename":cv.filename,"contentDigest":cv.content_digest},
            "intervalMinutes":15,"maxAttempts":3,"expiresAt":expires_at}});
        if future_employers {
            input["draft"]["tenant"] = json!("");
            input["draft"]["mailbox"] = json!("");
            input["draft"]["futureEmployers"] = json!({"domains":["breadworks.example.invalid"]});
        }
        // An approval for one employer is no longer offered: these scopes start
        // from one which an earlier version saved.
        let approve = if future_employers {
            network_command
        } else {
            network_earlier_command
        };
        let review = approve(&root, goal, input, &receiver);
        assert_eq!(review["status"], "review");
        let grant = approve(
            &root,
            goal,
            json!({"version":1,"goalId":goal,"action":"authorize","requestId":Uuid::new_v4(),
             "reviewId":review["review"]["id"],"reviewDigest":review["reviewDigest"]}),
            &receiver,
        );
        assert_eq!(grant["status"], "authorized");
        let background=invoke(&root,&receiver,"control",json!({"version":1,"requestId":Uuid::new_v4(),"goalId":goal,
            "campaignId":campaign,"expectedRevision":1,"expectedControlRevision":0,"action":"enable_background"})).await;
        assert_eq!(background["control"]["backgroundEnabled"], true);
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
        let actual_turn = std::cell::RefCell::new(None);
        let tick = || async {
            let before = ordinary_finite.then(|| finite_hold_readback(&root, goal));
            #[cfg(target_os = "linux")]
            let reply = if ordinary_finite || future_employers {
                network_poll(&root, &receiver).await?
            } else {
                use crate::goal_agent::gmail_mandate::worker_tests::network_poll_legacy_fixture;
                use private_sqlite::MailAdmissionPhase::{AfterJournalUnlink, BeforeFinalization};
                let phase = match admission_cut.as_deref() {
                    Some("before-finalization") => Some(BeforeFinalization),
                    Some("after-journal-unlink") => Some(AfterJournalUnlink),
                    None | Some("catalogue-replaced-during-preflight") => None,
                    Some(cut) => panic!("unknown admission cut: {cut}"),
                };
                match network_poll_legacy_fixture(&root, &receiver, phase).await {
                    Err(error)
                        if admission_cut.is_some() && error.code == "write_outcome_unknown" =>
                    {
                        json!({"status":"admission_unproved"})
                    }
                    result => result?,
                }
            };
            #[cfg(not(target_os = "linux"))]
            let reply = network_poll(&root, &receiver).await?;
            if let Some(before) = before {
                assert_eq!(finite_hold_readback(&root, goal), before);
                if reply["status"] != "idle" {
                    assert_eq!(
                        reply,
                        json!({"status":"held","reason":"mail_authority_unavailable"})
                    );
                    // The hold already applies to the first public posting. Let
                    // independent discovery assess the entire shortlist too.
                    let catalog = rusqlite::Connection::open_with_flags(
                        root.join("campaigns.sqlite3"),
                        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                    )
                    .unwrap();
                    let assessed: i64 = catalog.query_row(
                        "SELECT count(*) FROM requests WHERE json_extract(receipt,'$.kind')='vacancy_assessment'",
                        [], |row| row.get(0)
                    ).unwrap();
                    assert!(assessed <= i64::from(count));
                    if assessed == i64::from(count) {
                        actual_turn.replace(Some(json!({"hold":reply,"stored":before})));
                        finished.notify_one();
                    }
                }
                return Ok(reply);
            }
            match reply["status"].as_str() {
                Some("held") if admission_cut.is_some() && reply["reason"] == "mandate_expired" => {
                    actual_turn.replace(Some(reply.clone()));
                    finished.notify_one();
                }
                Some("admission_unproved") => {
                    actual_turn.replace(Some(reply.clone()));
                    finished.notify_one();
                }
                Some("held") => held.borrow_mut().push(reply.clone()),
                Some("connector_accepted" | "uncertain" | "not_sent")
                    if reply["attempt"].is_object() =>
                {
                    actual_turn.replace(Some(reply.clone()));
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
        let worker = worker::serve_until_with(
            &root,
            std::time::Duration::from_millis(5),
            stop,
            |w| discover(&receiver, w),
            |r| read_board(&receiver, r),
            tick,
        );
        if let Some(control) = &control {
            let (result, ()) = tokio::join!(
                worker,
                committed_fixture_mail_control(&work, &root, goal, &receiver, control)
            );
            result.unwrap();
            let result = actual_turn.borrow();
            fs::write(
                work.join("mail-control-native-result.json"),
                serde_json::to_vec(result.as_ref().unwrap()).unwrap(),
            )
            .unwrap();
        } else {
            worker.await.unwrap();
        }
        let holds = held.into_inner();
        if ordinary_finite {
            assert!(holds.is_empty());
            assert!(receiver.mail_handoff_observations().is_empty());
            let receipt = actual_turn.into_inner().unwrap();
            assert_eq!(finite_hold_readback(&root, goal), receipt["stored"]);
            fs::write(
                work.join("terminal.json"),
                serde_json::to_vec(&receipt).unwrap(),
            )
            .unwrap();
            return;
        }
        assert_eq!(holds.len(), usize::from(count - 1));
        assert!(
            holds
                .iter()
                .all(|hold| hold["reason"] == "candidate_outside_class")
        );
        let result = network_status(&root, goal)["mandates"][0].clone();
        if let Some(cut) = admission_cut {
            let expected = if cut == "before-finalization" {
                "held"
            } else {
                "admission_unproved"
            };
            assert_eq!(actual_turn.into_inner().unwrap()["status"], expected);
            assert!(receiver.mail_handoff_observations().is_empty());
            if catalogue_substitution {
                assert!(
                    now() < expires_at,
                    "catalogue refusal must occur before expiry"
                );
            }
            let receipt = mail_admission_fixture_readback(&root, &result, &cut);
            fs::write(
                work.join("terminal.json"),
                serde_json::to_vec(&receipt).unwrap(),
            )
            .unwrap();
            return;
        }
        assert_eq!(result["used"], 1);
        let attempt = &result["attempts"][0];
        assert!(
            holds
                .iter()
                .all(|hold| hold["assessmentId"] != attempt["assessmentId"])
        );
        let lost = std::env::var("KAREERO_QA_NETWORK_MODE").unwrap() == "lost";
        let control_first = control.as_deref().is_some_and(|control| {
            !matches!(
                control,
                "message-before-pause" | "message-before-revoke" | "message-before-generation"
            )
        });
        assert_eq!(
            attempt["status"],
            if expire {
                "not_sent"
            } else if lost || control_first {
                "uncertain"
            } else {
                "connector_accepted"
            }
        );
        if expire {
            assert_eq!(
                attempt["expiryBeforeHandoff"]["attemptId"],
                attempt["attemptId"]
            );
            assert!(attempt["expiryBeforeHandoff"]["observedAt"].is_string());
            assert!(attempt["providerReference"].is_null());
        }
        fs::write(work.join("held.json"), serde_json::to_vec(&holds).unwrap()).unwrap();
        fs::write(
            work.join("mail-handoff-observations.json"),
            serde_json::to_vec(&receiver.mail_handoff_observations()).unwrap(),
        )
        .unwrap();
        fs::write(
            work.join("terminal.json"),
            serde_json::to_vec(attempt).unwrap(),
        )
        .unwrap();
    });
}

fn finite_hold_readback(root: &Path, goal: Uuid) -> Value {
    use crate::goal_agent::gmail_mandate::worker_tests::network_status;
    use sha2::{Digest, Sha256};

    let state = network_status(root, goal);
    let [mandate] = state["mandates"].as_array().unwrap().as_slice() else {
        panic!("one original fixed-employer mandate is required");
    };
    assert_eq!(mandate["status"], "cannot_send");
    assert_eq!(mandate["used"], 0);
    assert_eq!(mandate["attempts"], json!([]));
    let db = rusqlite::Connection::open_with_flags(
        root.join("goal-agent.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let counts = db
        .query_row(
            "SELECT (SELECT count(*) FROM gmail_mandate_attempts),
                (SELECT count(*) FROM submission_sources), (SELECT count(*) FROM delivery_claims)",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(counts, (0, 0, 0));
    drop(db);
    let store_digests: std::collections::BTreeMap<_, _> = [
        "campaigns.sqlite3",
        "career-documents.sqlite3",
        "goal-agent.sqlite3",
        CATALOG,
    ]
    .into_iter()
    .map(|leaf| {
        let bytes = fs::read(root.join(leaf)).unwrap();
        (leaf, format!("{:x}", Sha256::digest(bytes)))
    })
    .collect();
    json!({
        "mandate": mandate,
        "attemptCount": counts.0,
        "historyClaimCount": counts.1,
        "deliveryClaimCount": counts.2,
        "storeDigests": store_digests,
    })
}

fn mail_admission_fixture_readback(root: &Path, mandate: &Value, cut: &str) -> Value {
    let expected_use = u64::from(cut == "after-journal-unlink");
    assert_eq!(mandate["used"], expected_use);
    let attempts = mandate["attempts"].as_array().unwrap();
    assert_eq!(attempts.len() as u64, expected_use);
    let db = rusqlite::Connection::open_with_flags(
        root.join("goal-agent.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let attempt = if let Some(original) = attempts.first() {
        assert_eq!(original["status"], "uncertain");
        assert!(original["providerReference"].is_null());
        let id = original["attemptId"].as_str().unwrap();
        let count = db.query_row(
            "SELECT count(*) FROM submission_sources WHERE attempt=?1 AND channel='mail' AND settled=0",
            [id], |row| row.get::<_, i64>(0),
        ).unwrap();
        assert_eq!(count, 1);
        original.clone()
    } else {
        let counts = db.query_row(
            "SELECT (SELECT count(*) FROM gmail_mandate_attempts)+(SELECT count(*) FROM submission_sources)",
            [], |row| row.get::<_, i64>(0),
        ).unwrap();
        assert_eq!(counts, 0);
        Value::Null
    };
    json!({"cut":cut,"mandateId":mandate["id"],"used":mandate["used"],"attempt":attempt,"nextAt":mandate["nextAt"]})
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
    if std::env::var("KAREERO_QA_NETWORK_SCOPE").as_deref() == Ok("delegated") {
        let terminal: Value =
            serde_json::from_slice(&fs::read(work.join("terminal.json")).unwrap()).unwrap();
        assert_eq!(
            terminal["hold"],
            json!({"status":"held","reason":"mail_authority_unavailable"})
        );
        let cutoff = saved["review"]["draft"]["expiresAt"].as_i64().unwrap();
        let before = finite_hold_readback(&root, goal);
        assert_eq!(before, terminal["stored"]);
        tauri::async_runtime::block_on(no_remaining_delivery(&root, cutoff + 1));
        let cold = finite_hold_readback(&root, goal);
        assert_eq!(cold, before);
        fs::write(
            work.join("cold.json"),
            serde_json::to_vec(&json!({"hold":terminal["hold"],"stored":cold})).unwrap(),
        )
        .unwrap();
        return;
    }
    if let Ok(cut) = std::env::var("KAREERO_QA_MAIL_ADMISSION_CUT") {
        let cutoff = saved["review"]["draft"]["expiresAt"].as_i64().unwrap();
        tauri::async_runtime::block_on(no_remaining_delivery(&root, cutoff + 1));
        let cold = network_status(&root, goal)["mandates"][0].clone();
        let receipt = mail_admission_fixture_readback(&root, &cold, &cut);
        fs::write(
            work.join("cold.json"),
            serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap();
        return;
    }
    assert_eq!(saved["used"], 1);
    assert_eq!(saved["review"]["draft"]["maxAttempts"], 3);
    let cutoff = saved["review"]["draft"]["expiresAt"].as_i64().unwrap();
    let expire = std::env::var("KAREERO_QA_NETWORK_SCOPE").as_deref() == Ok("delegated-expiry");
    let next = if expire {
        cutoff + 1
    } else {
        saved["nextAt"].as_i64().unwrap() + 1
    };
    if !expire {
        assert!(next < cutoff);
    }
    tauri::async_runtime::block_on(no_remaining_delivery(&root, next));
    let before = network_status(&root, goal)["mandates"][0].clone();
    assert_eq!(before, saved);
    assert_eq!(saved["attempts"].as_array().unwrap().len(), 1);
    if expire {
        let attempt = saved["attempts"][0]["attemptId"].as_str().unwrap();
        let db = rusqlite::Connection::open_with_flags(
            root.join("goal-agent.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM submission_sources WHERE attempt=?1",
                [attempt],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
    }
    fs::write(
        work.join("cold.json"),
        serde_json::to_vec(&saved["attempts"][0]).unwrap(),
    )
    .unwrap();
}
