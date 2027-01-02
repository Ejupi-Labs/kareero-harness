//! The permission to search ends; what was found stays usable.
use super::*;
use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};

const URL: &str = "https://boards.greenhouse.io/synthetic/jobs/42";
const DAY: i64 = 86_400;

struct Vacancy {
    dir: std::rc::Rc<tempfile::TempDir>,
    goal: Uuid,
    campaign: Uuid,
    assessment: Uuid,
    /// When the plan was approved, the posting read and assessed.
    at: i64,
}

impl Vacancy {
    fn root(&self) -> &Path {
        self.dir.path()
    }
}

fn matching_plan(label: &str) -> Value {
    json!({
        "criteria":[{"key":"hours","label":label,"mode":"required",
          "rule":{"kind":"offer","phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],
          "accepted":"18 to 22 hours","values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}}],
        "selectedFacts":[],"unknownEvidence":"ask","coverage":{
          "headings":["Requirements"],"obligationMarkers":["must"],
          "contextSentences":[],"noRequirementsSentences":["None"]}
    })
}

fn posting(content: &str) -> PostingObservation {
    PostingObservation {
        source_url: URL.into(),
        api_url: "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42".into(),
        tenant: "synthetic".into(),
        posting_id: "42".into(),
        title: "Synthetic bakery posting".into(),
        company_name: None,
        location: None,
        content: content.into(),
        response_sha256: "f".repeat(64),
        contact_hints: Vec::new(),
        reported_posting_url: None,
    }
}

const CONTENT: &str = "<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p>";

fn review_plan(goal: Uuid, campaign: Uuid, label: &str, at: i64) -> Review {
    let mut input = review_input(
        goal,
        campaign,
        "part-time bakery",
        "boards.greenhouse.io",
        at,
    );
    input.matching = Some(stored(&matching_plan(label).to_string()).unwrap());
    input
}

/// Approve a one-hour plan, find one vacancy and assess it, all `age` ago.
fn found(age: i64) -> Vacancy {
    found_in(std::rc::Rc::new(tempfile::tempdir().unwrap()), age)
}

/// The same, for another goal and plan in an existing store.
fn found_in(dir: std::rc::Rc<tempfile::TempDir>, age: i64) -> Vacancy {
    let root = dir.path();
    let goal = Uuid::new_v4();
    GoalStore::new(root)
        .create_goal(crate::goals::CreateGoalInput {
            id: goal.to_string(),
            title: "Synthetic bakery goal".into(),
            aim: None,
        })
        .unwrap();
    let campaign = Uuid::new_v4();
    let at = now() - age;
    authorize_plan(root, review_plan(goal, campaign, "Weekly hours", at), at);
    let assessment = Uuid::new_v4();
    tauri::async_runtime::block_on(async {
        let attempt = run_due(
            root,
            RunDue { version: 1 },
            worker::Mode::Manual,
            || at,
            accept,
            |_| async {
                completed(vec![Lead {
                    source_url: URL.into(),
                    title: "Synthetic bakery posting".into(),
                }])
            },
        )
        .await
        .unwrap();
        let operation = attempt["operationId"].clone();
        let input = stored(
            &json!({"version":1,"campaignId":campaign,"operationId":operation,"sourceUrl":URL,
                "allowedHosts":["boards.greenhouse.io","boards-api.greenhouse.io"]})
            .to_string(),
        )
        .unwrap();
        let verification = verify::execute(
            root,
            input,
            || at,
            |_| async {
                verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(posting(
                    CONTENT,
                ))))
            },
        )
        .await
        .unwrap();
        let input = stored(
            &json!({"version":1,"campaignId":campaign,"requestId":assessment,"expectedRevision":1,
                "operationId":operation,"verificationId":verification["verificationId"]})
            .to_string(),
        )
        .unwrap();
        let decision = matching::assess(root, input, at).unwrap();
        assert_eq!(decision["assessment"]["status"], "eligible");
    });
    Vacancy {
        dir,
        goal,
        campaign,
        assessment,
        at,
    }
}

fn shortlist(vacancy: &Vacancy) -> Value {
    json!(matching::shortlist::list(vacancy.root(), vacancy.goal, now()).unwrap())
}

fn usable(vacancy: &Vacancy) -> Result<()> {
    matching::eligible_for_packet(vacancy.root(), vacancy.campaign, vacancy.assessment).map(drop)
}

#[test]
fn found_vacancies_stay_usable_after_the_search_permission_ends() {
    let vacancy = found(DAY * 2);
    let root = vacancy.root();
    let saved = shortlist(&vacancy);
    assert_eq!(
        saved["eligible"][0]["assessmentId"],
        json!(vacancy.assessment),
        "{saved}"
    );
    usable(&vacancy).unwrap();
    let listed = packet_picker::execute(
        root,
        stored(
            &json!({"version":1,"action":"list","goalId":vacancy.goal,"before":null}).to_string(),
        )
        .unwrap(),
        now(),
    )
    .unwrap();
    assert_eq!(listed["candidates"].as_array().unwrap().len(), 1);
    matching::adopt_for_packet(root, vacancy.campaign, vacancy.assessment).unwrap();

    // Nothing new starts under the ended permission.
    let idle = tauri::async_runtime::block_on(run_due(
        root,
        RunDue { version: 1 },
        worker::Mode::Manual,
        now,
        accept,
        |_| async { panic!("a search ran under an expired plan") },
    ))
    .unwrap();
    assert_eq!(idle["status"], "idle");
    let db = open(root, false).unwrap().unwrap();
    let (operation, verification): (String, String) = db
        .query_row(
            "SELECT id,json_extract(evidence,'$.postings[0].id') FROM attempts",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    drop(db);
    let again = stored(
        &json!({"version":1,"campaignId":vacancy.campaign,"requestId":Uuid::new_v4(),
            "expectedRevision":1,"operationId":operation,"verificationId":verification})
        .to_string(),
    )
    .unwrap();
    assert_eq!(
        matching::assess(root, again, now()),
        Err(Error::ReviewUnavailable)
    );
}

#[test]
fn a_renewed_plan_keeps_results_while_its_criteria_are_the_same() {
    let vacancy = found(DAY * 2);
    let root = vacancy.root();
    let renew = |label: &str, revision: i64| {
        let mut input = review_plan(vacancy.goal, vacancy.campaign, label, now());
        input.expected_revision = revision;
        let pending = review(root, input, now(), accept).unwrap();
        authorize(
            root,
            Authorize {
                version: 1,
                request_id: Uuid::new_v4(),
                campaign_id: vacancy.campaign,
                expected_revision: revision,
                review_digest: pending["reviewDigest"].as_str().unwrap().into(),
            },
            now(),
            accept,
        )
        .unwrap();
    };
    renew("Weekly hours", 1);
    usable(&vacancy).unwrap();
    assert_eq!(
        shortlist(&vacancy)["eligible"][0]["assessmentId"],
        json!(vacancy.assessment)
    );
    renew("Hours each week", 2);
    assert_eq!(usable(&vacancy), Err(Error::StaleRevision));
    assert_eq!(shortlist(&vacancy)["eligible"], json!([]));
    assert_eq!(
        shortlist(&vacancy)["otherDecisions"][0]["disposition"],
        "historical"
    );
}

fn hold(vacancy: &Vacancy) -> Option<&'static str> {
    source_check::send_hold(vacancy.root(), vacancy.campaign, vacancy.assessment, now()).unwrap()
}

/// One search of a plan which finds the posting and reads it.
async fn search_and_read(root: &Path, campaign: Uuid, at: i64) {
    let attempt = run_due(
        root,
        RunDue { version: 1 },
        worker::Mode::Manual,
        || at,
        accept,
        |_| async {
            completed(vec![Lead {
                source_url: URL.into(),
                title: "Synthetic bakery posting".into(),
            }])
        },
    )
    .await
    .unwrap();
    let input = stored(
        &json!({"version":1,"campaignId":campaign,"operationId":attempt["operationId"],
            "sourceUrl":URL,
            "allowedHosts":["boards.greenhouse.io","boards-api.greenhouse.io"]})
        .to_string(),
    )
    .unwrap();
    verify::execute(
        root,
        input,
        || at,
        |_| async {
            verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(posting(CONTENT))))
        },
    )
    .await
    .unwrap();
}

/// A later search reads the posting again and leaves it unassessed.
fn read_again(vacancy: &Vacancy, goal: Uuid, criteria: bool) -> Uuid {
    let root = vacancy.root();
    let campaign = Uuid::new_v4();
    let at = now();
    let mut plan = review_plan(goal, campaign, "Weekly hours", at);
    if !criteria {
        plan.matching = None;
    }
    authorize_plan(root, plan, at);
    tauri::async_runtime::block_on(search_and_read(root, campaign, at));
    campaign
}

#[test]
fn a_result_replaced_by_a_newer_read_says_so_and_offers_no_check() {
    for same_goal in [true, false] {
        let vacancy = found(DAY * 2);
        let goal = if same_goal {
            vacancy.goal
        } else {
            let goal = Uuid::new_v4();
            GoalStore::new(vacancy.root())
                .create_goal(crate::goals::CreateGoalInput {
                    id: goal.to_string(),
                    title: "Synthetic second goal".into(),
                    aim: None,
                })
                .unwrap();
            goal
        };
        read_again(&vacancy, goal, false);
        let row = shortlist(&vacancy)["otherDecisions"][0].clone();
        assert_eq!(row["disposition"], "historical");
        let reason = row["holds"][0].as_str().unwrap();
        assert!(reason.contains("replaced this result"), "{reason}");
        assert_eq!(
            reason.contains("that search has no matching criteria"),
            same_goal,
            "{reason}"
        );
        assert_eq!(reason.contains("for another goal"), !same_goal, "{reason}");
        assert!(row.get("sourceCheck").is_none(), "{row}");
        // The box beside an application prepared earlier says the same.
        let reply = check(&vacancy, read_of(CONTENT));
        assert_eq!(reply["result"], "unchanged");
        assert_eq!(reply["replaced"], true);
        assert_eq!(usable(&vacancy), Err(Error::ReviewUnavailable));
    }
}

#[test]
fn a_newer_read_is_named_before_an_earlier_changed_or_closed_answer() {
    for criteria in [false, true] {
        for (read, code) in [
            (
                read_of("<p>Weekly hours: 30 hours</p><h2>Requirements</h2><p>None</p>"),
                "vacancy_changed",
            ),
            (source_check::Reread::Gone, "vacancy_closed"),
        ] {
            let vacancy = found(DAY * 2);
            check(&vacancy, read);
            read_again(&vacancy, vacancy.goal, criteria);
            let row = shortlist(&vacancy)["otherDecisions"][0].clone();
            let reason = row["holds"][0].as_str().unwrap();
            assert!(reason.contains("replaced this result"), "{reason}");
            assert_eq!(reason.contains("is not assessed yet"), criteria, "{reason}");
            assert!(row.get("sourceCheck").is_none(), "{row}");
            // The send stays refused for what the check found.
            assert_eq!(hold(&vacancy), Some(code));
        }
    }
}

#[test]
fn a_newer_search_which_cannot_assess_now_says_what_it_needs() {
    let vacancy = found(DAY * 2);
    let root = vacancy.root();
    let newer = read_again(&vacancy, vacancy.goal, true);
    let reason = || {
        shortlist(&vacancy)["otherDecisions"][0]["holds"][0]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert!(reason().contains("choose Open retained candidates on that search"));
    change_control(root, newer, 1, 0, "pause").unwrap();
    assert!(reason().contains("that search is paused: choose Resume campaign"));
    change_control(root, newer, 1, 1, "revoke").unwrap();
    assert!(reason().contains("revoked before it assessed the posting, so start a new campaign"));
}

#[test]
fn only_a_newer_read_of_the_same_campaign_takes_a_result_out_of_its_approval() {
    for same_campaign in [true, false] {
        let vacancy = found(DAY * 2);
        let root = vacancy.root();
        let class = gmail_candidates::Class {
            goal_id: vacancy.goal,
            campaign_id: vacancy.campaign,
            revision: 1,
            query: "part-time bakery".into(),
            expires_at: now() + DAY,
            matching: stored(&matching_plan("Weekly hours").to_string()).unwrap(),
        };
        let replaced = || {
            gmail_candidates::replaced_by(root, &class, vacancy.assessment, now())
                == Some(vacancy.campaign)
        };
        assert!(!replaced());
        if same_campaign {
            let mut input = review_plan(vacancy.goal, vacancy.campaign, "Weekly hours", now());
            input.expected_revision = 1;
            let pending = review(root, input, now(), accept).unwrap();
            let input = Authorize {
                version: 1,
                request_id: Uuid::new_v4(),
                campaign_id: vacancy.campaign,
                expected_revision: 1,
                review_digest: pending["reviewDigest"].as_str().unwrap().into(),
            };
            authorize(root, input, now(), accept).unwrap();
            tauri::async_runtime::block_on(search_and_read(root, vacancy.campaign, now()));
        } else {
            read_again(&vacancy, vacancy.goal, false);
        }
        assert_eq!(replaced(), same_campaign);
    }
}

#[test]
fn a_changed_answer_of_another_program_is_not_replaced_by_an_unchanged_one() {
    let vacancy = found(DAY * 2);
    let (root, campaign, assessment) = (vacancy.root(), vacancy.campaign, vacancy.assessment);
    let posting = crate::vacancy_assessment::official_observation::OfficialIdentity {
        authority: "greenhouse".into(),
        tenant: "synthetic".into(),
        posting_id: "42".into(),
    };
    // Saved past the order of this program, as the other one saves it.
    let reply = tauri::async_runtime::block_on(source_check::check(
        root,
        campaign,
        assessment,
        now,
        |_| {
            source_check::save_answer(root, &posting, now(), source_check::Found::Changed);
            std::future::ready(read_of(CONTENT))
        },
    ))
    .unwrap();
    assert_eq!(reply["result"], "changed");
    assert_eq!(hold(&vacancy), Some("vacancy_changed"));
    // A check which starts afterwards is the newer answer.
    assert_eq!(check(&vacancy, read_of(CONTENT))["result"], "unchanged");
    assert_eq!(hold(&vacancy), None);
}

#[test]
fn of_two_overlapping_checks_the_later_answer_of_the_source_wins() {
    let vacancy = found(DAY * 2);
    let (root, campaign, assessment) = (vacancy.root(), vacancy.campaign, vacancy.assessment);
    let overtaken = Cell::new(false);
    // The source answers this press first; another press is answered and saved
    // before this one is saved.
    let first = tauri::async_runtime::block_on(source_check::check(
        root,
        campaign,
        assessment,
        || {
            if !overtaken.replace(true) {
                std::thread::scope(|scope| {
                    scope.spawn(|| {
                        tauri::async_runtime::block_on(source_check::check(
                            root,
                            campaign,
                            assessment,
                            now,
                            |_| std::future::ready(source_check::Reread::Gone),
                        ))
                        .unwrap();
                    });
                });
            }
            now()
        },
        |_| std::future::ready(read_of(CONTENT)),
    ))
    .unwrap();
    assert_eq!(first["result"], "closed");
    assert_eq!(hold(&vacancy), Some("vacancy_closed"));
}

#[test]
fn a_stopped_plan_does_not_call_a_usable_vacancy_expired() {
    let vacancy = found(DAY * 2);
    let operation: String = open(vacancy.root(), false)
        .unwrap()
        .unwrap()
        .query_row("SELECT id FROM attempts", [], |row| row.get(0))
        .unwrap();
    let candidates = || {
        let scope = stored(
            &json!({"version":1,"campaignId":vacancy.campaign,"expectedRevision":1,
                "operationId":operation})
            .to_string(),
        )
        .unwrap();
        advance::inspect(vacancy.root(), vacancy.goal, scope, now(), false).unwrap()
    };
    let view = candidates();
    assert_eq!(view["candidates"][0]["stage"], "eligible", "{view}");
    assert_eq!(view["status"], "shortlisted");
    assert_eq!(view["shortlist"], json!([vacancy.assessment]));
    check(&vacancy, source_check::Reread::Gone);
    let view = candidates();
    assert_eq!(view["candidates"][0]["stage"], "blocked");
    assert_eq!(view["candidates"][0]["reason"], "expired");
    assert_eq!(view["status"], "blocked");
}

/// Press the check once, against what the source answers.
fn check(vacancy: &Vacancy, answer: source_check::Reread) -> Value {
    let reads = Cell::new(0);
    let reply = tauri::async_runtime::block_on(source_check::check(
        vacancy.root(),
        vacancy.campaign,
        vacancy.assessment,
        now,
        |request| {
            reads.set(reads.get() + 1);
            assert!(matches!(
                request,
                verify::RouteRequest::Greenhouse(request) if request.source_url == URL
            ));
            std::future::ready(answer)
        },
    ))
    .unwrap();
    assert_eq!(reads.get(), 1);
    reply
}

fn answer(outcome: VerifyOutcome) -> source_check::Reread {
    source_check::Reread::Answered(Box::new(verify::RouteOutcome::Greenhouse(outcome)))
}

fn read_of(content: &str) -> source_check::Reread {
    let mut source = posting(content);
    // A source may date its answer without changing the posting.
    source.response_sha256 = "e".repeat(64);
    answer(VerifyOutcome::Verified(Box::new(source)))
}

#[test]
fn a_send_needs_an_official_check_less_than_a_day_old() {
    assert_eq!(hold(&found(DAY - 60)), None);
    let vacancy = found(DAY + 60);
    assert_eq!(hold(&vacancy), Some("vacancy_check_needed"));
    let before = json!(
        source_check::status(vacancy.root(), vacancy.campaign, vacancy.assessment, now()).unwrap()
    );
    assert_eq!(before["checkedAt"], vacancy.at);
    assert_eq!(before["recent"], false);
    assert_eq!(before["host"], "boards-api.greenhouse.io");
    assert_eq!(before["sourceUrl"], URL);

    let reply = check(&vacancy, read_of(CONTENT));
    assert_eq!(reply["result"], "unchanged");
    assert_eq!(reply["recent"], true);
    assert!(reply["checkedAt"].as_i64().unwrap() > vacancy.at + DAY);
    assert_eq!(hold(&vacancy), None);
    usable(&vacancy).unwrap();
    // The check is read back from the store, and ages like the first read.
    let checked = reply["checkedAt"].as_i64().unwrap();
    let later = |at| {
        source_check::send_hold(vacancy.root(), vacancy.campaign, vacancy.assessment, at).unwrap()
    };
    assert_eq!(later(checked + DAY - 1), None);
    assert_eq!(later(checked + DAY), Some("vacancy_check_needed"));
    // A small clock adjustment passes; a clock moved back further does not.
    assert_eq!(later(checked - 600), None);
    assert_eq!(later(checked - 601), Some("vacancy_check_needed"));
}

#[test]
fn a_changed_or_closed_posting_stays_refused() {
    let vacancy = found(DAY * 2);
    for (read, result, code, reason) in [
        (
            read_of("<p>Weekly hours: 30 hours</p><h2>Requirements</h2><p>None</p>"),
            "changed",
            "vacancy_changed",
            "The posting changed since Kareero read it.",
        ),
        (
            source_check::Reread::Gone,
            "closed",
            "vacancy_closed",
            "The official source no longer lists this posting.",
        ),
    ] {
        let reply = check(&vacancy, read);
        assert_eq!(reply["result"], result);
        assert_eq!(reply["found"], result);
        assert_eq!(hold(&vacancy), Some(code));
        assert_eq!(usable(&vacancy), Err(Error::ReviewUnavailable));
        let saved = shortlist(&vacancy);
        assert_eq!(saved["eligible"], json!([]));
        let row = &saved["otherDecisions"][0];
        assert_eq!(row["disposition"], "historical");
        assert_eq!(row["holds"], json!([reason]));
        assert_eq!(row["sourceCheck"]["found"], result);
    }
    // The posting is back as it was assessed.
    assert_eq!(check(&vacancy, read_of(CONTENT))["result"], "unchanged");
    assert_eq!(hold(&vacancy), None);
    usable(&vacancy).unwrap();
}

#[test]
fn an_unconfirmed_check_saves_nothing() {
    let vacancy = found(DAY * 2);
    let stored = || std::fs::read(vacancy.root().join(FILE)).unwrap();
    let before = stored();
    for outcome in [
        VerifyOutcome::Unavailable,
        VerifyOutcome::Refused,
        VerifyOutcome::InvalidResponse,
    ] {
        let reply = check(&vacancy, answer(outcome));
        assert_eq!(reply["result"], "unconfirmed");
        assert_eq!(reply["checkedAt"], vacancy.at);
    }
    assert_eq!(stored(), before);
    assert_eq!(hold(&vacancy), Some("vacancy_check_needed"));
}

#[test]
fn a_check_answers_for_every_saved_read_of_the_same_posting() {
    let older = found(DAY - 7200);
    let newer = found_in(older.dir.clone(), DAY / 2);
    assert_eq!(hold(&newer), None);
    usable(&newer).unwrap();

    assert_eq!(
        check(&older, source_check::Reread::Gone)["result"],
        "closed"
    );
    assert_eq!(hold(&newer), Some("vacancy_closed"));
    assert_eq!(usable(&newer), Err(Error::ReviewUnavailable));

    assert_eq!(check(&older, read_of(CONTENT))["result"], "unchanged");
    assert_eq!(hold(&newer), None);
    usable(&newer).unwrap();

    let changed = "<p>Weekly hours: 30 hours</p><h2>Requirements</h2><p>None</p>";
    assert_eq!(check(&older, read_of(changed))["result"], "changed");
    assert_eq!(hold(&newer), Some("vacancy_changed"));
    assert_eq!(usable(&newer), Err(Error::ReviewUnavailable));
}

/// What the list of an approval keeps of a vacancy which was passed by for its
/// posting.
fn listed_set_aside(vacancy: &Vacancy) -> Value {
    let class = gmail_candidates::Class {
        goal_id: vacancy.goal,
        campaign_id: vacancy.campaign,
        revision: 1,
        query: "part-time bakery".into(),
        expires_at: now() + DAY,
        matching: stored(&matching_plan("Weekly hours").to_string()).unwrap(),
    };
    let mut check = json!({"setAside":[{"assessmentId":vacancy.assessment}]});
    let root = vacancy.root();
    crate::goal_agent::gmail_mandate::drop_superseded(root, None, &class, &mut check, now());
    check["setAside"].clone()
}

#[test]
fn a_second_search_of_the_same_plan_takes_the_passed_by_vacancy_off_the_list() {
    let vacancy = found(DAY * 2);
    assert_eq!(listed_set_aside(&vacancy).as_array().unwrap().len(), 1);
    // The plan searches again after its interval and reads the posting anew.
    let again = vacancy.at + 15 * 60;
    tauri::async_runtime::block_on(search_and_read(vacancy.root(), vacancy.campaign, again));
    assert_eq!(listed_set_aside(&vacancy), json!([]));
}

#[test]
fn a_passed_by_vacancy_which_another_campaign_read_again_stays_without_a_check() {
    let vacancy = found(DAY * 2);
    read_again(&vacancy, vacancy.goal, false);
    let listed = listed_set_aside(&vacancy);
    assert_eq!(listed[0]["assessmentId"], json!(vacancy.assessment));
    assert_eq!(listed[0]["replacedElsewhere"], true);
}
