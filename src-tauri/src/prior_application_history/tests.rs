//! Controlled setup and passive readback for the prior-application history fixture.
use super::*;
use crate::{
    application_actions, assessment_store, campaign_document_packet,
    goal_agent::{
        CampaignMailPacket,
        tests::{saved_mail_applications, submit_observed_mail},
    },
    vacancy_assessment::Selection,
    vacancy_store::VacancyStore,
};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
};

const FIRST_GOAL: &str = "First synthetic bakery goal";
const SECOND_GOAL: &str = "Second synthetic bakery goal";
const OTHER_GOAL: &str = "Separate goal in the first synthetic workspace";
const TITLE: &str = "Synthetic bakery posting";
const EMPLOYER: &str = "Synthetic Bakery";

fn evidence(work: &Path, name: &str, value: &Value) {
    let file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(work.join(name))
        .unwrap();
    serde_json::to_writer(file, value).unwrap();
}

fn load_evidence(work: &Path, name: &str) -> Value {
    serde_json::from_slice(&fs::read(work.join(name)).unwrap()).unwrap()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn work_directory() -> PathBuf {
    PathBuf::from(std::env::var_os("KAREERO_QA_NETWORK_WORK").expect("owned fixture required"))
}

fn loopback_port() -> u16 {
    let port = std::env::var("KAREERO_QA_NETWORK_PORT")
        .unwrap()
        .parse()
        .unwrap();
    assert!(port >= 1024);
    port
}

async fn save_official_occurrences(
    root: &Path,
    receiver: &Receiver,
    goal_title: &str,
    posting_ids: &[&str],
) -> (Uuid, Uuid, Vec<Value>) {
    let count = u8::try_from(posting_ids.len()).unwrap();
    let (goal, campaign) = approve_search(root, receiver, count, &[], goal_title).await;
    let state = discover_and_shortlist(root, receiver, goal, campaign).await;
    assert_eq!(
        state["shortlist"].as_array().unwrap().len(),
        posting_ids.len()
    );
    let shortlist =
        serde_json::to_value(matching::shortlist::list(root, goal, now()).unwrap()).unwrap();
    let eligible = shortlist["eligible"].as_array().unwrap();
    assert_eq!(eligible.len(), posting_ids.len());
    let picker = |input: Value| {
        packet_picker::execute(root, stored(&input.to_string()).unwrap(), now()).unwrap()
    };
    let list = picker(json!({"version":1,"action":"list","goalId":goal,"before":null}));
    let candidates = list["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), posting_ids.len());
    let occurrences = posting_ids.iter().map(|posting| {
        let identity = json!({"authority":"greenhouse","tenant":"synthetic","postingId":posting});
        let candidate = candidates.iter().find(|row| row["officialIdentity"] == identity).unwrap();
        assert_eq!(candidate["title"], TITLE);
        assert_eq!(candidate["organization"], EMPLOYER);
        assert!(eligible.iter().any(|entry| entry["assessmentId"] == candidate["assessmentId"]
            && entry["title"] == TITLE));
        assert!(state["shortlist"].as_array().unwrap().contains(&candidate["assessmentId"]));
        let adopted = picker(json!({"version":1,"action":"adopt","goalId":goal,"campaignId":campaign,
            "assessmentId":candidate["assessmentId"],"candidateDigest":candidate["candidateDigest"]}));
        assert_eq!(adopted["status"], "adopted");
        let selection: Selection = serde_json::from_value(adopted["selection"].clone()).unwrap();
        let vacancy = VacancyStore::new(root)
            .get(&selection.goal_id, &selection.vacancy_id)
            .unwrap()
            .unwrap();
        assert_eq!(vacancy.lead.title, TITLE);
        assert_eq!(vacancy.lead.employer.as_deref(), Some(EMPLOYER));
        let source = vacancy.official_source.unwrap();
        assert_eq!(source.posting_id, *posting);
        assert_eq!(source.authority, "greenhouse");
        assert_eq!(source.tenant, "synthetic");
        assert_eq!(
            adopted["eligibility"]["observationRevision"]["verificationId"],
            json!(source.verification_id)
        );
        json!({"candidate":candidate,"selection":selection,"source":source,"sourceUrl":vacancy.lead.job_url})
    }).collect();
    (goal, campaign, occurrences)
}

#[test]
#[ignore = "run through the independent prior-application fixture verifier"]
fn produce_same_title_official_occurrences_and_original_uncertain_attempt() {
    let (work, first, first_receiver) = setup();
    let second = work.join("second-app-profile");
    fs::create_dir(&second).expect("fresh second synthetic profile required");
    let second_receiver = Receiver::configure(&second.join(CATALOG), loopback_port()).unwrap();
    let owners = load_evidence(&work, "synthetic-workspace-owners.json");
    assert_ne!(owners["first"], owners["second"]);
    assert_ne!(first_receiver.provider.id, second_receiver.provider.id);
    tauri::async_runtime::block_on(async {
        let (goal, campaign, occurrences) =
            save_official_occurrences(&first, &first_receiver, FIRST_GOAL, &["42", "43"]).await;
        let (second_goal, second_campaign, second_occurrences) =
            save_official_occurrences(&second, &second_receiver, SECOND_GOAL, &["42"]).await;
        assert_ne!(goal, second_goal);
        assert_ne!(campaign, second_campaign);
        assert_eq!(occurrences[0]["sourceUrl"], SOURCE);
        assert_eq!(
            occurrences[0]["sourceUrl"],
            second_occurrences[0]["sourceUrl"]
        );
        assert_ne!(
            occurrences[0]["selection"],
            second_occurrences[0]["selection"]
        );
        assert_ne!(occurrences[0]["selection"], occurrences[1]["selection"]);
        let other_goal = Uuid::new_v4().to_string();
        GoalStore::new(&first)
            .create_goal(crate::goals::CreateGoalInput {
                id: other_goal.clone(),
                title: OTHER_GOAL.into(),
                aim: None,
            })
            .unwrap();
        evidence(
            &work,
            "saved-official-occurrences.json",
            &json!({
                "first":{"owner":owners["first"],"goal":goal,"campaign":campaign,"occurrences":occurrences},
                "second":{"owner":owners["second"],"goal":second_goal,"campaign":second_campaign,"occurrences":second_occurrences},
                "otherGoal":other_goal,
            }),
        );
        let selected = &occurrences[0];
        let assessment =
            serde_json::from_value(selected["candidate"]["assessmentId"].clone()).unwrap();
        let selection = serde_json::from_value(selected["selection"].clone()).unwrap();
        let members = [
            import(&first, "synthetic.pdf", Role::Cv),
            import(&first, "letter.docx", Role::CoverLetter),
        ];
        let reviews = Reviews::default();
        let preview = reviews
            .review(&first, campaign, assessment, &selection, &members)
            .unwrap();
        let saved = reviews.save(&first, &preview.operation).unwrap();
        assert!(saved.belongs_to(goal, campaign, assessment));
        assert_eq!(saved.selection(), &selection);
        assert_eq!(json!(saved.source().official_source), selected["source"]);
        evidence(&work, "original-packet-preview.json", &json!(preview));
        evidence(&work, "original-saved-packet.json", &json!(saved));
        submit_observed_mail(
            &first,
            &goal.to_string(),
            &first_receiver,
            CampaignMailPacket {
                campaign_id: campaign,
                assessment_id: assessment,
                operation: saved.operation,
            },
            Some(&work.join("connector-events.jsonl")),
        )
        .await;
        let attempt = load_evidence(&work, "terminal.json");
        assert_eq!(attempt["status"], "uncertain");
        assert!(attempt["receipt"].is_null());
    });
}

#[test]
#[ignore = "run in a distinct native process after the original producer exits"]
fn cold_read_original_attempt_and_distinguish_sibling_and_foreign_occurrences() {
    let work = work_directory();
    let saved = load_evidence(&work, "saved-official-occurrences.json");
    let first = work.join("app-profile");
    let second = work.join("second-app-profile");
    let first_goal = text(&saved["first"]["goal"]);
    let second_goal = text(&saved["second"]["goal"]);
    let other_goal = text(&saved["otherGoal"]);
    let first_posting = &saved["first"]["occurrences"][0];
    let first_occurrence = text(&first_posting["selection"]["vacancyId"]);
    let original_packet = load_evidence(&work, "original-saved-packet.json");
    let packet_operation = serde_json::from_value(original_packet["operation"].clone()).unwrap();
    let packet = campaign_document_packet::check(&first, &packet_operation)
        .unwrap()
        .unwrap();
    assert_eq!(json!(packet), original_packet);
    assert!(
        campaign_document_packet::check(&second, &packet_operation)
            .unwrap()
            .is_none()
    );
    let mut read_scopes = Vec::new();
    for (profile, owner, goal, goal_title) in [
        (&first, "first", first_goal, FIRST_GOAL),
        (&second, "second", second_goal, SECOND_GOAL),
    ] {
        let native_goal = GoalStore::new(profile).get_existing_goal(goal).unwrap();
        assert_eq!(native_goal.title, goal_title);
        let sources = saved[owner]["occurrences"].as_array().unwrap();
        let vacancies = VacancyStore::new(profile);
        assert_eq!(vacancies.list(goal).unwrap().len(), sources.len());
        for occurrence in sources {
            let selection: Selection =
                serde_json::from_value(occurrence["selection"].clone()).unwrap();
            let vacancy = vacancies.get(goal, &selection.vacancy_id).unwrap().unwrap();
            assert_eq!(json!(vacancy.official_source), occurrence["source"]);
            let choice = assessment_store::existing_adopted_choice(profile, &selection).unwrap();
            assert_eq!(choice.selection, selection);
        }
        assert!(
            application_actions::application_history(profile)
                .unwrap()
                .is_empty()
        );
        read_scopes
            .push(json!({"goal":native_goal,"officialOccurrences":sources,"portalAttempts":0}));
    }
    assert!(
        VacancyStore::new(&second)
            .get(second_goal, first_occurrence)
            .unwrap()
            .is_none()
    );
    assert!(
        VacancyStore::new(&first)
            .get(other_goal, first_occurrence)
            .unwrap()
            .is_none()
    );
    assert!(GoalStore::new(&first).get_existing_goal(other_goal).is_ok());
    assert!(
        VacancyStore::new(&first)
            .list(other_goal)
            .unwrap()
            .is_empty()
    );
    let applications = saved_mail_applications(&first, first_goal);
    assert_eq!(applications, json!([load_evidence(&work, "terminal.json")]));
    assert_eq!(saved_mail_applications(&second, second_goal), json!([]));
    assert_eq!(saved_mail_applications(&first, other_goal), json!([]));
    assert_eq!(
        applications[0]["review"]["campaignMail"]["verificationId"],
        first_posting["source"]["verificationId"]
    );
    assert_eq!(
        applications[0]["review"]["campaignMail"]["packet"]["operation"],
        original_packet["operation"]
    );
    evidence(
        &work,
        "cold-original-readback.json",
        &json!({"applications":applications,"packet":packet,
        "scopes":read_scopes,"otherGoal":other_goal,"foreignOccurrenceAvailable":false,"crossedGoalOccurrenceAvailable":false}),
    );
}

fn calibration_address() -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, loopback_port()))
}

#[test]
#[ignore = "run only against the controlled loopback calibration receiver"]
fn calibration_connection_reaches_independent_receiver() {
    let deadline = Duration::from_secs(3);
    let mut stream = TcpStream::connect_timeout(&calibration_address(), deadline).unwrap();
    stream.set_read_timeout(Some(deadline)).unwrap();
    stream
        .write_all(b"GET /prior-application-calibration HTTP/1.0\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    assert!(reply.starts_with("HTTP/1.0 200 "));
    assert!(reply.ends_with("\r\n\r\n{\"calibration\": true}"));
}

#[test]
#[ignore = "run only against the verifier-owned non-listening loopback port"]
fn calibration_connection_refused_without_receiver_arrival() {
    let failure =
        TcpStream::connect_timeout(&calibration_address(), Duration::from_secs(3)).unwrap_err();
    assert_eq!(failure.kind(), io::ErrorKind::ConnectionRefused);
}

/// Populate the other saved goal through the ordinary Campaign writer. The resulting
/// two-goal fixture is shared byte-for-byte by the original and corrected entry checks.
#[test]
#[ignore = "requires a disposable copy of the original fixture and its loopback ATS receiver"]
fn retain_public_postings_for_both_goals_before_comparing_application_history() {
    let work = work_directory();
    let root = work.join("app-profile");
    let original = load_evidence(&work, "saved-official-occurrences.json");
    let selected_goal: Uuid = serde_json::from_value(original["first"]["goal"].clone()).unwrap();
    let other_goal: Uuid = serde_json::from_value(original["otherGoal"].clone()).unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let receiver = Receiver::configure(&temporary.path().join(CATALOG), loopback_port()).unwrap();
    ProviderStore::open(&root.join(CATALOG))
        .unwrap()
        .save(&receiver.provider, None)
        .unwrap();
    let campaign = tauri::async_runtime::block_on(async {
        let campaign =
            authorize_search_for_goal(&root, &receiver, other_goal, 2, &[], "18 to 22 hours").await;
        let result = discover_and_shortlist(&root, &receiver, other_goal, campaign).await;
        assert_eq!(result["shortlist"].as_array().unwrap().len(), 2);
        campaign
    });
    // The later records are genuine assessments of the other goal's posting. The
    // normal review-only tail is generated separately by the Campaign CLI.
    let other = json!(matching::shortlist::list(&root, other_goal, now()).unwrap());
    let latest = other["eligible"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| {
            row["sourceUrl"]
                .as_str()
                .is_some_and(|url| url.ends_with("/43"))
        })
        .unwrap();
    let db = open(&root, false).unwrap().unwrap();
    let original: String = db
        .query_row(
            "SELECT receipt FROM requests WHERE id=?1",
            [latest["assessmentId"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    let saved: Value = serde_json::from_str(&original).unwrap();
    let binding = &saved["assessment"]["binding"];
    let mut bytes = 0;
    let mut count = 0;
    let at = now();
    while bytes <= 24 * 1024 * 1024 {
        let input = json!({"version":1,"requestId":Uuid::new_v4(),"campaignId":campaign,
            "expectedRevision":binding["revision"],"operationId":binding["operationId"],
            "verificationId":binding["verificationId"]});
        let receipt = matching::assess(&root, serde_json::from_value(input).unwrap(), at).unwrap();
        assert_eq!(
            receipt["assessment"]["binding"]["goalId"],
            json!(other_goal)
        );
        let stored_bytes: i64 = db
            .query_row(
                "SELECT length(CAST(receipt AS BLOB)) FROM requests WHERE id=?1",
                [receipt["assessment"]["assessmentId"].as_str().unwrap()],
                |r| r.get(0),
            )
            .unwrap();
        assert!(stored_bytes > 0);
        bytes += stored_bytes;
        count += 1;
    }
    drop(db);
    let mut views = Vec::new();
    for goal in [selected_goal, other_goal] {
        let shortlist = json!(matching::shortlist::list(&root, goal, now()).unwrap());
        let rows: Vec<_> = ["eligible", "otherDecisions"]
            .into_iter()
            .flat_map(|group| shortlist[group].as_array().unwrap())
            .collect();
        assert_eq!(rows.len(), 2);
        let mut sources: Vec<_> = rows
            .iter()
            .map(|row| {
                assert_eq!(row["organization"], EMPLOYER);
                assert_eq!(row["title"], TITLE);
                row["sourceUrl"].as_str().unwrap()
            })
            .collect();
        sources.sort();
        assert_eq!(
            sources,
            [SOURCE, "https://boards.greenhouse.io/synthetic/jobs/43"]
        );
        views.push(shortlist);
    }
    let earlier = views[1]["eligible"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["sourceUrl"] == SOURCE)
        .unwrap()["assessmentId"]
        .clone();
    let newer = tauri::async_runtime::block_on(async {
        let second_search =
            authorize_search_for_goal(&root, &receiver, other_goal, 1, &[], "36 to 40 hours").await;
        let result = discover_and_assess(&root, &receiver, other_goal, second_search).await;
        assert_eq!(result["status"], "exhausted", "{result}");
        let after = json!(matching::shortlist::list(&root, other_goal, now()).unwrap());
        let replacement = after["otherDecisions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["sourceUrl"] == SOURCE)
            .unwrap();
        assert_eq!(replacement["disposition"], "skipped");
        assert_ne!(replacement["assessmentId"], earlier);
        assert!(
            ["eligible", "otherDecisions"]
                .into_iter()
                .flat_map(|group| after[group].as_array().unwrap())
                .all(|row| row["assessmentId"] != earlier)
        );
        replacement.clone()
    });
    evidence(
        &work,
        "both-goals-saved-postings.json",
        &json!({
            "selectedGoal":selected_goal, "otherGoal":other_goal, "otherCampaign":campaign, "shortlists":views,
            "foreignAssessmentCount":count,"foreignAssessmentBytes":bytes,
            "supersededAssessment":earlier,"newerIneligibleAssessment":newer
        }),
    );
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires a disposable original Campaign and its independent loopback ATS receiver"]
fn a_new_skipped_assessment_retires_open_and_new_history_for_only_its_goal_below_the_read_limit() {
    use crate::{
        campaign::prior_application_history::ShortlistRow,
        saved_goal_entries::compare_history_before_and_after_reassessment,
    };

    fn locator(row: &Value) -> ShortlistRow {
        ShortlistRow {
            campaign_id: serde_json::from_value(row["campaignId"].clone()).unwrap(),
            assessment_id: serde_json::from_value(row["assessmentId"].clone()).unwrap(),
        }
    }

    fn charge(root: &Path, goal: Uuid, original: Uuid) -> (i64, i64) {
        open(root, false)
            .unwrap()
            .unwrap()
            .query_row(
                "SELECT count(*),sum(length(CAST(receipt AS BLOB))) FROM requests
             WHERE rowid >= (SELECT rowid FROM requests WHERE id=?1)
             AND json_extract(receipt,'$.kind')='vacancy_assessment'
             AND json_extract(receipt,'$.assessment.binding.goalId')=?2",
                [original.to_string(), goal.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    }

    let work = work_directory();
    let root = work.join("app-profile");
    let owners = load_evidence(&work, "saved-official-occurrences.json");
    let other_goal: Uuid = serde_json::from_value(owners["otherGoal"].clone()).unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let receiver = Receiver::configure(&temporary.path().join(CATALOG), loopback_port()).unwrap();
    ProviderStore::open(&root.join(CATALOG))
        .unwrap()
        .save(&receiver.provider, None)
        .unwrap();
    tauri::async_runtime::block_on(async {
        let campaign =
            authorize_search_for_goal(&root, &receiver, other_goal, 2, &[], "18 to 22 hours").await;
        let result = discover_and_shortlist(&root, &receiver, other_goal, campaign).await;
        assert_eq!(result["shortlist"].as_array().unwrap().len(), 2);
    });
    let before = json!(matching::shortlist::list(&root, other_goal, now()).unwrap());
    let original = before["eligible"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["sourceUrl"] == SOURCE)
        .unwrap();
    assert_eq!(original["sourceUrl"], SOURCE);
    let original_row = locator(original);
    let before_charge = charge(&root, other_goal, original_row.assessment_id);
    assert!((1..=2).contains(&before_charge.0));
    assert!((1..64 * 1024).contains(&before_charge.1));

    let mut after = Value::Null;
    let observed = compare_history_before_and_after_reassessment(
        &root,
        &owners["first"],
        other_goal,
        original_row,
        || {
            tauri::async_runtime::block_on(async {
                let campaign = authorize_search_for_goal(
                    &root,
                    &receiver,
                    other_goal,
                    1,
                    &[],
                    "36 to 40 hours",
                )
                .await;
                let result = discover_and_assess(&root, &receiver, other_goal, campaign).await;
                assert_eq!(result["status"], "exhausted", "{result}");
            });
            after = json!(matching::shortlist::list(&root, other_goal, now()).unwrap());
            let eligible = after["eligible"].as_array().unwrap();
            assert_eq!(eligible.len(), 1);
            assert!(eligible[0]["sourceUrl"].as_str().unwrap().ends_with("/43"));
            let decisions = after["otherDecisions"].as_array().unwrap();
            assert_eq!(decisions.len(), 1);
            let skipped = &decisions[0];
            assert_eq!(skipped["disposition"], "skipped");
            assert_eq!(skipped["sourceUrl"], SOURCE);
            locator(skipped)
        },
    );
    let after_charge = charge(&root, other_goal, original_row.assessment_id);
    assert_eq!(after_charge.0, before_charge.0 + 1);
    assert!(after_charge.1 > before_charge.1 && after_charge.1 < 64 * 1024);
    evidence(
        &work,
        "under-limit-reassessment.json",
        &json!({
            "goal":other_goal, "beforeShortlist":before, "afterShortlist":after,
            "beforeAssessmentRows":before_charge.0,"beforeChargedBytes":before_charge.1,
            "afterAssessmentRows":after_charge.0,"afterChargedBytes":after_charge.1,"readLimitBytes":24 * 1024 * 1024,
            "history":observed
        }),
    );
}
