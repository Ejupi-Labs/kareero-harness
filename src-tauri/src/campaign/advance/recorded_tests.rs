use super::*;
use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};
use std::future::{Ready, ready};
use worker_tests::{control, unapproved};

fn request(goal: Uuid, scope: Occurrence, key: &str, step: &str) -> Value {
    json!({"action":"recorded_candidates","goalId":goal,"request":{
        "version":1,"campaignId":scope.campaign_id,"expectedRevision":scope.expected_revision,
        "operationId":scope.operation_id,"recordKey":key,"step":step
    }})
}

fn run(
    root: &Path,
    input: Value,
    reader: impl FnOnce(verify::RouteRequest) -> Ready<verify::RouteOutcome>,
) -> Result<Value> {
    let GoalCampaignSearch::RecordedCandidates { goal_id, request } =
        serde_json::from_value(input).unwrap()
    else {
        panic!("wrong action")
    };
    tauri::async_runtime::block_on(recorded::execute(root, goal_id, request, || 11, reader))
}

fn no_read(_: verify::RouteRequest) -> Ready<verify::RouteOutcome> {
    panic!("unexpected source read")
}

fn key(root: &Path, goal: Uuid, scope: Occurrence) -> String {
    let input = json!({"input":{"version":1,"action":"runs","goalId":goal,
        "campaignId":scope.campaign_id,"revision":scope.expected_revision,
        "group":"all","cursor":null}});
    let results = json!(activity::read_fixture(root, "main", &input, 11, || {}));
    let run = &results["runs"][0];
    assert_eq!(run["operationId"], json!(scope.operation_id));
    run["recordKey"].as_str().unwrap().to_owned()
}

fn seed(root: &Path) -> (Uuid, Occurrence, String) {
    // All discovery runs have already been spent. This does not block review.
    let matching = dto(json!({
        "criteria":[{"key":"hours","label":"Weekly hours","mode":"required","rule":{"kind":"offer",
            "accepted":"20 hours","values":{"kind":"number","unit":"hours","rangeSeparator":" to "},
            "phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}]}}],
        "selectedFacts":[],"unknownEvidence":"ask","coverage":{"headings":["Requirements"],
            "obligationMarkers":["must"],"contextSentences":[],"noRequirementsSentences":["None"]}
    }))
    .unwrap();
    let (goal, scope) = unapproved(root, 1, Some(matching));
    open(root, false)
        .unwrap()
        .unwrap()
        .execute(
            "UPDATE attempts SET evidence=json_set(evidence,'$.model','synthetic')",
            [],
        )
        .unwrap();
    (goal, scope, key(root, goal, scope))
}

fn grants(root: &Path) -> i64 {
    open(root, false)
        .unwrap()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM requests WHERE json_extract(receipt,'$.kind')=?1",
            [KIND],
            |row| row.get(0),
        )
        .unwrap()
}

fn approve(root: &Path, goal: Uuid, scope: Occurrence, key: &str) -> Value {
    let review = run(
        root,
        request(goal, scope, key, "review_candidates"),
        no_read,
    )
    .unwrap();
    assert_eq!(review["status"], "review");
    assert_eq!(review["recordKey"], key);
    let mut approval = request(goal, scope, key, "advance_candidates");
    approval["request"]["reviewDigest"] = review["reviewDigest"].clone();
    approval
}

#[test]
fn recorded_steps_reject_mixed_or_missing_fields() {
    let scope = Occurrence {
        version: 1,
        campaign_id: Uuid::new_v4(),
        expected_revision: 1,
        operation_id: Uuid::new_v4(),
    };
    let goal = Uuid::new_v4();
    let original = request(goal, scope, &"a".repeat(64), "candidate_status");
    let rejects = |input| assert!(serde_json::from_value::<GoalCampaignSearch>(input).is_err());
    for step in [
        "candidate_status",
        "review_candidates",
        "advance_candidates",
    ] {
        let mut input = request(goal, scope, &"a".repeat(64), step);
        let mut positional = json!([
            1,
            scope.campaign_id,
            1,
            scope.operation_id,
            "a".repeat(64),
            step
        ]);
        if step == "advance_candidates" {
            input["request"]["reviewDigest"] = json!("b".repeat(64));
            positional
                .as_array_mut()
                .unwrap()
                .push(json!("b".repeat(64)));
        }
        assert!(serde_json::from_value::<GoalCampaignSearch>(input.clone()).is_ok());
        rejects(json!(["recorded_candidates", goal, input["request"]]));
        rejects(json!(["recorded_candidates", goal, positional]));
        input["request"] = positional;
        rejects(input);
    }
    let raw = original.to_string();
    assert!(serde_json::from_str::<GoalCampaignSearch>(&raw).is_ok());
    let duplicate = raw.replace(r#""version":1"#, r#""version":1,"version":1"#);
    assert!(serde_json::from_str::<GoalCampaignSearch>(&duplicate).is_err());
    for field in ["goalId", "request", "action"] {
        let duplicate = format!(r#"{{"{field}":{},{}"#, original[field], &raw[1..]);
        assert!(serde_json::from_str::<GoalCampaignSearch>(&duplicate).is_err());
        let mut missing = original.clone();
        missing.as_object_mut().unwrap().remove(field);
        rejects(missing);
    }
    let mut invalid = original.clone();
    invalid["goalId"] = json!(goal.simple().to_string());
    rejects(invalid);
    for name in [
        "version",
        "campaignId",
        "expectedRevision",
        "operationId",
        "recordKey",
        "step",
    ] {
        let mut input = original.clone();
        input["request"].as_object_mut().unwrap().remove(name);
        rejects(input);
    }
    for change in [
        json!({"step":"advance_candidates"}),
        json!({"step":"advance_candidates","reviewDigest":"invalid"}),
        json!({"step":"review_candidates","reviewDigest":"a".repeat(64)}),
        json!({"step":{"candidate_status":null}}),
        json!({"step":"run_due"}),
        json!({"reviewDigest":null}),
        json!({"reviewDigest":"a".repeat(64)}),
        json!({"recordKey":"F".repeat(64)}),
        json!({"recordKey":null}),
        json!({"sourceUrl":"extra"}),
        json!({"version":2}),
        json!({"expectedRevision":0}),
        json!({"operationId":Uuid::nil()}),
        json!({"campaignId":scope.campaign_id.simple().to_string()}),
    ] {
        let mut input = original.clone();
        input["request"]
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        rejects(input);
    }
    let mut extra = original.clone();
    extra["reviewDigest"] = json!("d".repeat(64));
    rejects(extra);
    let mut legacy = original;
    legacy["action"] = json!("candidate_status");
    rejects(legacy.clone());
    legacy["request"] = json!(scope);
    assert!(matches!(
        serde_json::from_value::<GoalCampaignSearch>(legacy),
        Ok(GoalCampaignSearch::CandidateStatus { .. })
    ));
}

#[test]
fn same_display_changed_url_refuses_status_review_and_grant() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (goal, scope, selected) = seed(root);
    let approval = approve(root, goal, scope, &selected);
    let mut wrong = approval.clone();
    wrong["request"]["reviewDigest"] = json!("0".repeat(64));
    assert_eq!(run(root, wrong, no_read), Err(Error::ReviewUnavailable));
    open(root, false)
        .unwrap()
        .unwrap()
        .execute(
            "UPDATE attempts SET evidence=replace(evidence,'/jobs/1','/jobs/2')",
            [],
        )
        .unwrap();
    let fresh = key(root, goal, scope);
    assert_ne!(fresh, selected);
    let mut new_digest = approve(root, goal, scope, &fresh);
    new_digest["request"]["recordKey"] = json!(selected);
    for input in [
        request(goal, scope, &selected, "candidate_status"),
        request(goal, scope, &selected, "review_candidates"),
        approval,
        new_digest,
    ] {
        assert_eq!(run(root, input, no_read), Err(Error::StaleEvidence));
    }
    assert_eq!(grants(root), 0);
}

#[test]
fn recorded_approval_rechecks_controls_and_occurrence_before_committing() {
    for fault in [
        "pause",
        "revoke",
        "revision",
        "unresolved",
        "empty",
        "expired",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (goal, scope, selected) = seed(root);
        let mut approval = approve(root, goal, scope, &selected);
        match fault {
            "pause" | "revoke" => control(root, goal, scope, 0, fault),
            "revision" => {
                open(root, false)
                    .unwrap()
                    .unwrap()
                    .execute("UPDATE campaigns SET revision=2,used=0", [])
                    .unwrap();
            }
            "unresolved" => {
                let db = open(root, false).unwrap().unwrap();
                db.execute(
                    "UPDATE campaigns SET plan=json_set(plan,'$.maxRuns',2),used=2",
                    [],
                )
                .unwrap();
                db.execute(
                    "INSERT INTO attempts VALUES(?1,?2,1,11,11,'claimed',?3)",
                    params![
                        Uuid::new_v4().to_string(),
                        scope.campaign_id.to_string(),
                        wire(&Evidence::default()).unwrap()
                    ],
                )
                .unwrap();
            }
            "empty" => {
                open(root, false)
                    .unwrap()
                    .unwrap()
                    .execute(
                        "UPDATE attempts SET evidence=json_set(evidence,'$.leads',json('[]'))",
                        [],
                    )
                    .unwrap();
                approval["request"]["recordKey"] = json!(key(root, goal, scope));
            }
            "expired" => {
                open(root, false)
                    .unwrap()
                    .unwrap()
                    .execute(
                        "UPDATE campaigns SET plan=json_set(plan,'$.expiresAt',11)",
                        [],
                    )
                    .unwrap();
            }
            _ => unreachable!(),
        }
        let mut status = approval.clone();
        status["request"]
            .as_object_mut()
            .unwrap()
            .remove("reviewDigest");
        status["request"]["step"] = json!("candidate_status");
        assert!(run(root, status, no_read).is_err(), "{fault}");
        assert!(run(root, approval, no_read).is_err(), "{fault}");
        assert_eq!(grants(root), 0);
    }
}

#[test]
fn an_existing_grant_still_rechecks_the_exact_selection_before_child_work() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (goal, scope, selected) = seed(root);
    let approval = approve(root, goal, scope, &selected);
    let first = snapshot(
        root,
        goal,
        scope,
        11,
        approval["request"]["reviewDigest"].as_str(),
        false,
        Origin::Recorded(selected.clone()),
    )
    .unwrap();
    assert!(matches!(first.work, Some(Work::Read(_))));
    let mut db = open(root, false).unwrap().unwrap();
    let tx = db.transaction().unwrap();
    // Changing only whitespace preserves the approval digest and the entire projection.
    tx.execute("UPDATE attempts SET evidence=evidence || ' '", [])
        .unwrap();
    assert_eq!(first.permit.check(&tx, 11), Err(Error::StaleEvidence));
    tx.rollback().unwrap();
    drop(db);
    assert_eq!(key(root, goal, scope), selected);
    control(root, goal, scope, 0, "pause");
    assert_eq!(
        tauri::async_runtime::block_on(act(root, first, || 11, no_read)),
        Err(Error::ReviewUnavailable)
    );
    assert_eq!(grants(root), 1);
}

#[test]
fn explicit_step_reuses_one_grant_and_requires_fresh_results_after_a_posting_write() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (goal, scope, selected) = seed(root);
    let status = run(
        root,
        request(goal, scope, &selected, "candidate_status"),
        no_read,
    )
    .unwrap();
    let mut ordinary = inspect(root, goal, scope, 11, false).unwrap();
    assert!(ordinary.get("recordKey").is_none());
    ordinary["recordKey"] = json!(selected);
    assert_eq!(ordinary, status);
    assert_eq!(status["authorized"], false);
    let mut approval = approve(root, goal, scope, &selected);
    assert_eq!(grants(root), 0);
    let mut reads = 0;
    let answer = run(root, approval.clone(), |route| {
        let verify::RouteRequest::Greenhouse(input) = route else {
            panic!("wrong route")
        };
        reads += 1;
        ready(verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(
            Box::new(PostingObservation {
                source_url: input.source_url,
                api_url: "https://boards-api.greenhouse.io/v1/boards/example/jobs/1".into(),
                tenant: "example".into(),
                posting_id: "1".into(),
                title: "Synthetic job 1".into(),
                company_name: None,
                location: Some("Synthetic market".into()),
                content: "<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p>".into(),
                response_sha256: "d".repeat(64),
                contact_hints: Vec::new(),
                reported_posting_url: None,
            }),
        )))
    });
    assert_eq!(reads, 1);
    assert_eq!(answer, Err(Error::StaleEvidence));
    assert_eq!(grants(root), 1);
    let fresh = key(root, goal, scope);
    assert_ne!(fresh, selected);
    let resumed = run(
        root,
        request(goal, scope, &fresh, "candidate_status"),
        no_read,
    )
    .unwrap();
    assert_eq!(resumed["authorized"], true);
    assert_eq!(resumed["reviewDigest"], status["reviewDigest"]);
    assert_eq!(resumed["candidates"][0]["stage"], "pending_assessment");
    assert!(resumed["shortlist"].as_array().unwrap().is_empty());
    approval["request"]["recordKey"] = json!(fresh);
    let finished = run(root, approval, no_read).unwrap();
    assert_eq!(finished["recordKey"], fresh);
    assert_eq!(finished["status"], "shortlisted");
    assert_eq!(finished["candidates"][0]["stage"], "eligible");
    assert!(finished["candidates"][0]["assessmentId"].is_string());
    assert_eq!(
        finished["shortlist"],
        json!([finished["candidates"][0]["assessmentId"]])
    );
    assert_eq!(
        run(
            root,
            request(goal, scope, &fresh, "candidate_status"),
            no_read
        )
        .unwrap(),
        finished
    );
    assert_eq!(grants(root), 1);
}
