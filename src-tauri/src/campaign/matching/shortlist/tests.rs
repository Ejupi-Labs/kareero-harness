use super::*;
use crate::profile_facts::{ConfirmationInput, ConfirmationResult};
use provider_connections::{
    discovery_diagnostics::{Counts, ModelRelation},
    greenhouse::{PostingObservation, VerifyOutcome},
};

#[tokio::test]
async fn goal_shortlist_projects_only_the_exact_retained_panta_adoption() {
    use crate::{campaign::draft_order_fixture, campaign_document_packet::Scope};

    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let create_goal = || {
        let id = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: id.to_string(),
                title: "Warehouse search".into(),
                aim: None,
            })
            .unwrap();
        id
    };
    let goal = create_goal();
    let other_goal = create_goal();
    let campaign = draft_order_fixture::current_campaign(root, goal, "87242").await;
    let panta = draft_order_fixture::retained_panta(root, goal).await;
    let Scope::Panta { context, .. } = panta.scope else {
        panic!("expected retained Panta scope");
    };
    let at = now();
    let vacancy_store = root.join("goal-vacancies.sqlite3");
    let store_bytes = || {
        (
            std::fs::read(root.join(FILE)).unwrap(),
            std::fs::read(&vacancy_store).unwrap(),
        )
    };
    let before = store_bytes();
    let ordinary = serde_json::to_value(list(root, goal, at).unwrap()).unwrap();
    assert!(ordinary.get("retainedPanta").is_none());
    assert_eq!(
        ordinary["eligible"][0]["assessmentId"],
        json!(campaign.assessment)
    );
    let direct =
        serde_json::to_value(list_with_retained_panta(root, goal, at, true).unwrap()).unwrap();
    assert_eq!(direct["eligible"], ordinary["eligible"]);
    assert_eq!(direct["otherDecisions"], ordinary["otherDecisions"]);
    let saved = &direct["retainedPanta"];
    assert_eq!(saved["unavailable"], false);
    assert_eq!(saved["rows"].as_array().unwrap().len(), 1);
    let row = &saved["rows"][0];
    assert_eq!(row["assessmentId"], json!(panta.assessment));
    assert_eq!(row["contextId"], json!(context));
    assert_eq!(row["selection"], json!(panta.selection));
    assert_eq!(
        row["observation"]["title"],
        ordinary["eligible"][0]["title"]
    );
    assert_eq!(row["eligible"], true);
    let lookup = packet_picker::execute(
        root,
        packet_picker::Input::GetPanta {
            version: 1,
            goal_id: goal,
            context_id: context,
            assessment_id: panta.assessment,
            draft_source: None,
        },
        at,
    )
    .unwrap();
    assert_eq!(
        row["observation"],
        lookup["eligibility"]["observationRevision"]
    );
    let readback = packet_picker::execute(
        root,
        packet_picker::Input::AdoptPanta {
            version: 1,
            goal_id: goal,
            context_id: context,
            assessment_id: panta.assessment,
            candidate_digest: lookup["candidateDigest"].as_str().unwrap().into(),
        },
        at,
    )
    .unwrap();
    assert_eq!(readback["selection"], row["selection"]);
    assert_eq!(
        readback["eligibility"]["observationRevision"],
        row["observation"]
    );
    let foreign =
        serde_json::to_value(list_with_retained_panta(root, other_goal, at, true).unwrap())
            .unwrap();
    assert_eq!(foreign["retainedPanta"]["rows"], json!([]));
    let later = serde_json::to_value(list_with_retained_panta(root, goal, at + 601, true).unwrap())
        .unwrap();
    let mut historical = row.clone();
    historical["eligible"] = json!(false);
    assert_eq!(
        later["retainedPanta"],
        json!({"unavailable":false,"rows":[historical]})
    );
    assert_eq!(store_bytes(), before);

    let saved_vacancies = root.join("adopted-vacancies-backup.sqlite3");
    std::fs::rename(&vacancy_store, &saved_vacancies).unwrap();
    // A readable but uninitialized SQLite header used to be initialized by the
    // write-capable vacancy reader. A passive shortlist must leave it untouched.
    let blank = rusqlite::Connection::open(&vacancy_store).unwrap();
    blank.execute_batch("VACUUM").unwrap();
    drop(blank);
    let uninitialized = store_bytes();
    let paused =
        serde_json::to_value(list_with_retained_panta(root, goal, at, true).unwrap()).unwrap();
    assert_eq!(paused["retainedPanta"], later["retainedPanta"]);
    assert_eq!(store_bytes(), uninitialized);
    for suffix in ["-wal", "-shm", "-journal"] {
        assert!(
            !root
                .join(format!("goal-vacancies.sqlite3{suffix}"))
                .exists()
        );
    }
    std::fs::rename(saved_vacancies, &vacancy_store).unwrap();

    let distinct = draft_order_fixture::prepare_panta_verification_for_posting(
        root,
        goal,
        context,
        "https://jobs.lever.co/fixture/d3eb4326-2a5a-45b0-962c-beef75d56f45",
    )
    .await;
    draft_order_fixture::persist_panta_verification(root, &distinct, &"c".repeat(64))
        .await
        .unwrap();
    let listed = || {
        serde_json::to_value(list_with_retained_panta(root, goal, now(), true).unwrap()).unwrap()
    };
    assert_eq!(listed()["retainedPanta"], *saved);

    let newer = draft_order_fixture::prepare_panta_verification(root, goal, context).await;
    let current_time = row["observation"]["observedAt"].as_i64().unwrap();
    draft_order_fixture::persist_panta_verification(root, &newer, &"d".repeat(64))
        .await
        .unwrap();
    draft_order_fixture::edit_panta_request(root, &newer["requestId"], |receipt| {
        receipt["observation"]["observedAt"] = json!(current_time + 1);
    });
    let before_refusal = store_bytes();
    assert_eq!(listed()["retainedPanta"], later["retainedPanta"]);
    assert!(matches!(
        packet_picker::execute(
            root,
            packet_picker::Input::GetPanta {
                version: 1,
                goal_id: goal,
                context_id: context,
                assessment_id: panta.assessment,
                draft_source: None,
            },
            now()
        ),
        Err(Error::StaleRevision)
    ));
    assert!(matches!(
        packet_picker::execute(
            root,
            packet_picker::Input::AdoptPanta {
                version: 1,
                goal_id: goal,
                context_id: context,
                assessment_id: panta.assessment,
                candidate_digest: lookup["candidateDigest"].as_str().unwrap().into(),
            },
            now()
        ),
        Err(Error::StaleRevision)
    ));
    assert_eq!(store_bytes(), before_refusal);
}

struct Fixture {
    profile: &'static str,
    hours: &'static str,
    skill: &'static str,
    titles: [&'static str; 3],
    employers: [Option<&'static str>; 3],
    postings: [&'static str; 3],
}

async fn save_assessments(root: &Path, fixture: Fixture) -> Uuid {
    let goal_id = Uuid::new_v4();
    let campaign_id = Uuid::new_v4();
    GoalStore::new(root)
        .create_goal(crate::goals::CreateGoalInput {
            id: goal_id.to_string(),
            title: fixture.profile.into(),
            aim: None,
        })
        .unwrap();
    let ConfirmationResult::Committed { current_fact, .. } = ProfileFactStore::new(root)
        .confirm(ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: None,
            expected_revision: None,
            kind: "employment".into(),
            contribution: format!("Confirmed skill: {}", fixture.skill),
            source: "Synthetic work history".into(),
        })
        .unwrap()
    else {
        panic!("fixture profile fact was not saved");
    };
    let plan = Plan {
        goal_id, connection_id: Uuid::new_v4(), connection_generation: Uuid::new_v4(),
        query: fixture.profile.into(), allowed_domains: vec!["boards.greenhouse.io".into()],
        max_candidates: 3, interval_minutes: 15, max_runs: 1, expires_at: 20,
        matching: Some(stored(&json!({
            "criteria": [
                {"key":"hours","label":"Weekly hours","mode":"required","rule":{"kind":"offer",
                    "accepted":fixture.hours,"values":{"kind":"number","unit":"hours","rangeSeparator":" to "},
                    "phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}]}},
                {"key":"skill","label":"Preferred skill","mode":"preferred","rule":{"kind":"employer",
                    "clauses":[{"force":"preferred","phrase":{"kind":"capture","prefix":"Preferred skill: ","suffix":""}}],
                    "factPhrases":[{"kind":"capture","prefix":"Confirmed skill: ","suffix":""}],
                    "factExhaustive":true,"values":{"kind":"choice","terms":["sourdough","pastry","systems","platform"]}}}
            ],
            "selectedFacts":[{"id":current_fact.id,"revision":current_fact.revision}],
            "unknownEvidence":"ask","coverage":{
                "headings":["Requirements"],"obligationMarkers":["must"],
                "contextSentences":[],"noRequirementsSentences":["None"]
            }
        }).to_string()).unwrap()),
        search_budget: None, source_policy: None,
    };
    open(root, true)
        .unwrap()
        .unwrap()
        .execute(
            "INSERT INTO campaigns VALUES(?1,1,?2,10,0)",
            params![campaign_id.to_string(), wire(&plan).unwrap()],
        )
        .unwrap();
    let claim = claim(root, 10, worker::Mode::Manual).unwrap().unwrap();
    let operation_id = claim.id;
    let leads = fixture
        .titles
        .iter()
        .enumerate()
        .map(|(index, title)| Lead {
            title: (*title).into(),
            source_url: format!("https://boards.greenhouse.io/synthetic/jobs/{}", index + 1),
        })
        .collect::<Vec<_>>();
    finish(
        root,
        claim,
        DiscoveryResult::Completed {
            leads: leads.clone(),
            model: "synthetic".into(),
            usage: None,
            diagnostic: ResponseDiagnostic {
                provider_status: ProviderStatus::Completed,
                envelope_state: Some(EnvelopeState::Consistent),
                model_relation: ModelRelation::Exact,
                counts: Counts {
                    web_calls: 1,
                    web_completed: 1,
                    ..Counts::default()
                },
                ..ResponseDiagnostic::default()
            },
        },
    )
    .unwrap();
    let scope = advance::Occurrence {
        version: 1,
        campaign_id,
        expected_revision: 1,
        operation_id,
    };
    let review = advance::inspect(root, goal_id, scope, 11, true).unwrap();
    assert_eq!(review["authorized"], false);
    assert_eq!(review["candidates"][0]["sourceUrl"], leads[0].source_url);
    let approve = || {
        serde_json::from_value(json!({"version":1,"campaignId":campaign_id,"expectedRevision":1,"operationId":operation_id,"reviewDigest":review["reviewDigest"]})).unwrap()
    };
    let calls = std::cell::RefCell::new(Vec::new());
    let reader = |request| {
        let verify::RouteRequest::Greenhouse(request) = request else {
            panic!("unreviewed route")
        };
        let index = leads
            .iter()
            .position(|l| l.source_url == request.source_url)
            .unwrap();
        assert!(
            !calls.borrow().contains(&index),
            "a source read was repeated"
        );
        calls.borrow_mut().push(index);
        let source = PostingObservation {
            source_url: leads[index].source_url.clone(),
            api_url: format!(
                "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/{}",
                index + 1
            ),
            tenant: "synthetic".into(),
            posting_id: (index + 1).to_string(),
            title: leads[index].title.clone(),
            company_name: fixture.employers[index].map(str::to_owned),
            location: Some("Synthetic market".into()),
            content: fixture.postings[index].into(),
            response_sha256: "d".repeat(64),
            contact_hints: Vec::new(),
            reported_posting_url: None,
        };
        async move {
            tokio::task::yield_now().await;
            verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(source)))
        }
    };
    let control = |expected: i64, action: &str| {
        let input=serde_json::from_value(json!({"version":1,"requestId":Uuid::new_v4(),"campaignId":campaign_id,"goalId":goal_id,"expectedRevision":1,"expectedControlRevision":expected,"action":action})).unwrap();
        worker::change(root, input, 11).unwrap();
    };
    control(0, "pause");
    let paused = advance::execute(root, goal_id, approve(), || 11, reader)
        .await
        .unwrap();
    assert_eq!(paused["status"], "blocked");
    assert_eq!(paused["authorized"], false);
    assert!(calls.borrow().is_empty());
    control(1, "resume");
    control(2, "enable_background");
    assert!(advance::background_step(root, 11).unwrap().is_none());
    let mut stale = scope;
    stale.expected_revision = 2;
    assert!(matches!(
        advance::inspect(root, goal_id, stale, 11, true),
        Err(Error::StaleRevision)
    ));
    let (a, b) = tokio::join!(
        advance::execute(root, goal_id, approve(), || 11, reader),
        advance::execute(root, goal_id, approve(), || 11, reader)
    );
    a.unwrap();
    b.unwrap();
    // A worker admitted after the overlapping manual calls continues the same occurrence.
    if let Some(step) = advance::background_step(root, 11).unwrap() {
        advance::act(root, step, || 11, reader).await.unwrap();
    } else {
        panic!("expected a reviewed worker step");
    }
    let mut view = advance::inspect(root, goal_id, scope, 11, false).unwrap();
    for _ in 0..8 {
        if view["status"] != "progressed" {
            break;
        }
        view = advance::execute(root, goal_id, approve(), || 11, reader)
            .await
            .unwrap();
    }
    assert_eq!(view["status"], "shortlisted");
    assert_eq!(view["shortlist"].as_array().unwrap().len(), 2);
    assert_eq!(calls.borrow().len(), 3);
    assert_eq!(
        advance::execute(root, goal_id, approve(), || 11, reader)
            .await
            .unwrap(),
        view
    );
    let db = open(root, false).unwrap().unwrap();
    assert_eq!(
        db.query_row(
            "SELECT used FROM campaigns WHERE id=?1",
            [campaign_id.to_string()],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM attempts", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(db.query_row("SELECT COUNT(*) FROM requests WHERE json_extract(receipt,'$.kind')='vacancy_assessment'",[],|r|r.get::<_,i64>(0)).unwrap(),3);
    drop(db);
    std::fs::write(
        root.join("restart.json"),
        json!({"scope":scope,"goal":goal_id,"reply":view}).to_string(),
    )
    .unwrap();
    let test = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "campaign::matching::shortlist::tests::reopen_approved_occurrence_from_another_process",
        ])
        .env("KAREERO_SYNTHETIC_OCCURRENCE_ROOT", root)
        .output()
        .unwrap();
    assert!(
        test.status.success(),
        "{}",
        String::from_utf8_lossy(&test.stdout)
    );
    assert!(root.join("restart-ok").is_file());
    goal_id
}

#[test]
fn reopen_approved_occurrence_from_another_process() {
    let Some(dir) = std::env::var_os("KAREERO_SYNTHETIC_OCCURRENCE_ROOT") else {
        return;
    };
    let root = Path::new(&dir);
    let saved: Value =
        serde_json::from_slice(&std::fs::read(root.join("restart.json")).unwrap()).unwrap();
    let scope = serde_json::from_value(saved["scope"].clone()).unwrap();
    let goal = serde_json::from_value(saved["goal"].clone()).unwrap();
    assert_eq!(
        advance::inspect(root, goal, scope, 11, false).unwrap(),
        saved["reply"]
    );
    std::fs::write(root.join("restart-ok"), b"ok").unwrap();
}

#[test]
fn bakery_and_operations_shortlists_reopen_from_native_matching_receipts() {
    tauri::async_runtime::block_on(async {
        for (fixture, first, expected_quote) in [
            (
                Fixture {
                    profile: "Part-time bakery",
                    hours: "20 hours",
                    skill: "sourdough",
                    titles: [
                        "Pastry assistant",
                        "Sourdough baker",
                        "Bakery assistant with unknown hours",
                    ],
                    employers: [None; 3],
                    postings: [
                        "<p>Weekly hours: 18 to 22 hours</p><h2>Requirements</h2><p>Preferred skill: pastry</p>",
                        "<p>Weekly hours: 18 to 22 hours</p><h2>Requirements</h2><p>Preferred skill: sourdough</p>",
                        "<h2>Requirements</h2><p>Preferred skill: sourdough</p>",
                    ],
                },
                "Sourdough baker",
                "Weekly hours: 18 to 22 hours",
            ),
            (
                Fixture {
                    profile: "Technical operations",
                    hours: "40 hours",
                    skill: "systems",
                    titles: [
                        "Systems operator",
                        "Platform technician",
                        "Operations role with unknown hours",
                    ],
                    employers: [None; 3],
                    postings: [
                        "<p>Weekly hours: 36 to 40 hours</p><h2>Requirements</h2><p>Preferred skill: systems</p>",
                        "<p>Weekly hours: 38 to 42 hours</p><h2>Requirements</h2><p>Preferred skill: platform</p>",
                        "<h2>Requirements</h2><p>Preferred skill: systems</p>",
                    ],
                },
                "Systems operator",
                "Weekly hours: 36 to 40 hours",
            ),
        ] {
            let fixture_root = tempfile::tempdir().unwrap();
            let root = fixture_root.path();
            let goal = save_assessments(root, fixture).await;
            let first_read = serde_json::to_value(list(root, goal, 12).unwrap()).unwrap();
            let cold = serde_json::to_value(list(root, goal, 12).unwrap()).unwrap();
            assert_eq!(first_read, cold);
            println!("Synthetic shortlist {} = {cold}", first);
            assert_eq!(cold["eligible"].as_array().unwrap().len(), 2);
            assert_eq!(cold["eligible"][0]["title"], first);
            assert_eq!(
                cold["eligible"][0]["findings"][0]["citations"][0]["quote"],
                expected_quote
            );
            assert_eq!(
                cold["eligible"][1]["findings"][1]["finding"]["outcome"],
                "gap"
            );
            assert_eq!(cold["otherDecisions"][0]["disposition"], "needs_review");
            assert_eq!(
                cold["otherDecisions"][0]["findings"][0]["finding"]["outcome"],
                "unknown"
            );
            let expired = serde_json::to_value(list(root, goal, 21).unwrap()).unwrap();
            assert_eq!(expired["eligible"], json!([]));
            assert!(
                expired["otherDecisions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|entry| entry["disposition"] == "historical")
            );
            let foreign = Uuid::new_v4();
            GoalStore::new(root)
                .create_goal(crate::goals::CreateGoalInput {
                    id: foreign.to_string(),
                    title: "Another synthetic goal".into(),
                    aim: None,
                })
                .unwrap();
            let foreign = list(root, foreign, 12).unwrap();
            assert!(foreign.eligible.is_empty() && foreign.other_decisions.is_empty());
        }
    });
}

#[tokio::test]
async fn eligible_shortlist_keeps_verified_current_posting_when_original_history_is_unavailable() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let goal = save_assessments(root, Fixture {
        profile: "Part-time bakery",
        hours: "20 hours",
        skill: "sourdough",
        titles: ["Bakery role"; 3],
        employers: [Some("Synthetic Bakery"), None, Some("Another Bakery")],
        postings: [
            "<p>Weekly hours: 18 to 22 hours</p><h2>Requirements</h2><p>Preferred skill: sourdough</p>",
            "<p>Weekly hours: 18 to 22 hours</p><h2>Requirements</h2><p>Preferred skill: pastry</p>",
            "<h2>Requirements</h2><p>Preferred skill: sourdough</p>",
        ],
    }).await;
    let read = |at| serde_json::to_value(list(root, goal, at).unwrap()).unwrap();
    let original = read(12);
    let eligible = original["eligible"].as_array().unwrap();
    assert_eq!(eligible.len(), 2);
    assert_eq!(
        eligible[0]["sourceUrl"],
        "https://boards.greenhouse.io/synthetic/jobs/1"
    );
    assert_eq!(eligible[0]["organization"], "Synthetic Bakery");
    assert_eq!(
        eligible[1]["sourceUrl"],
        "https://boards.greenhouse.io/synthetic/jobs/2"
    );
    assert!(eligible[1].get("organization").is_none());
    assert!(
        eligible
            .iter()
            .all(|row| row.get("currentPosting").is_none())
    );

    // History requires the original producer admission. Eligibility independently
    // verifies the current saved official observation against this assessment.
    let db = open(root, false).unwrap().unwrap();
    assert_eq!(
        db.execute(
            "UPDATE requests SET digest='damaged' WHERE id LIKE 'campaign-publication-producer:%'",
            [],
        )
        .unwrap(),
        3
    );
    drop(db);
    let before = std::fs::read(root.join(FILE)).unwrap();
    let current = read(12);
    let rows = current["eligible"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for (row, old) in rows.iter().zip(eligible) {
        assert_eq!(row["campaignId"], old["campaignId"]);
        assert_eq!(row["assessmentId"], old["assessmentId"]);
        assert_eq!(row["title"], old["title"]);
        assert_eq!(row["rank"], old["rank"]);
        assert_eq!(row["findings"], old["findings"]);
        assert_eq!(
            row["currentPosting"],
            json!({
                "sourceUrl": old["sourceUrl"], "organization": old["organization"]
            })
        );
        assert!(row.get("organization").is_none() && row.get("sourceUrl").is_none());
    }
    let other = current["otherDecisions"].as_array().unwrap();
    assert_eq!(other.len(), 1);
    assert_eq!(other[0]["disposition"], "needs_review");
    assert!(other[0].get("currentPosting").is_none());
    let expired = read(21);
    assert_eq!(expired["eligible"], json!([]));
    assert!(
        expired["otherDecisions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row.get("currentPosting").is_none())
    );
    assert_eq!(read(12), current);
    assert_eq!(std::fs::read(root.join(FILE)).unwrap(), before);
}

#[tokio::test]
async fn current_shortlist_context_refuses_a_crossed_official_source() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let goal = Uuid::new_v4();
    GoalStore::new(root)
        .create_goal(crate::goals::CreateGoalInput {
            id: goal.to_string(),
            title: "Synthetic search".into(),
            aim: None,
        })
        .unwrap();
    let adoption =
        crate::campaign::draft_order_fixture::current_campaign(root, goal, "87242").await;
    let crate::campaign_document_packet::Scope::Campaign(campaign) = adoption.scope else {
        panic!("expected Campaign scope");
    };
    let crossed = "https://job-boards.greenhouse.io/synthetic/jobs/9999";
    let db = open(root, false).unwrap().unwrap();
    assert_eq!(db.execute(
        "UPDATE attempts SET evidence=json_set(evidence,'$.leads[0].sourceUrl',?1,
            '$.postings[0].sourceUrl',?1,'$.postings[0].observation.sourceUrl',?1) WHERE campaign=?2",
        params![crossed, campaign.to_string()],
    ).unwrap(), 1);
    assert_eq!(db.execute(
        "UPDATE requests SET receipt=json_set(receipt,'$.assessment.observation.sourceUrl',?1) WHERE id=?2",
        params![crossed, adoption.assessment.to_string()],
    ).unwrap(), 1);
    drop(db);
    let before = std::fs::read(root.join(FILE)).unwrap();
    let view = serde_json::to_value(list(root, goal, now()).unwrap()).unwrap();
    // A public source label must not treat a structurally matching but crossed
    // URL as the verified publication for a human-facing current row.
    assert_eq!(
        view["eligible"][0]["assessmentId"],
        json!(adoption.assessment)
    );
    assert!(view["eligible"][0].get("currentPosting").is_none());
    assert!(view["eligible"][0].get("sourceUrl").is_none());
    assert_eq!(std::fs::read(root.join(FILE)).unwrap(), before);
}
