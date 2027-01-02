use super::*;
use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};
use std::future::{Ready, ready};

fn seed(root: &Path) -> (Uuid, Occurrence) {
    seed_candidates(root, 2, None)
}

fn seed_candidates(root: &Path, count: u8, matching: Option<MatchingPlan>) -> (Uuid, Occurrence) {
    let (goal, scope) = unapproved(root, count, matching);
    let review = inspect(root, goal, scope, 11, true).unwrap();
    snapshot(
        root,
        goal,
        scope,
        11,
        review["reviewDigest"].as_str(),
        false,
        Origin::Foreground,
    )
    .unwrap();
    (goal, scope)
}

pub(super) fn unapproved(
    root: &Path,
    count: u8,
    matching: Option<MatchingPlan>,
) -> (Uuid, Occurrence) {
    let goal = Uuid::new_v4();
    GoalStore::new(root)
        .create_goal(crate::goals::CreateGoalInput {
            id: goal.to_string(),
            title: "Synthetic goal".into(),
            aim: None,
        })
        .unwrap();
    let scope = Occurrence {
        version: 1,
        campaign_id: Uuid::new_v4(),
        expected_revision: 1,
        operation_id: Uuid::new_v4(),
    };
    let plan = Plan {
        goal_id: goal,
        connection_id: Uuid::new_v4(),
        connection_generation: Uuid::new_v4(),
        query: "synthetic".into(),
        allowed_domains: vec!["boards.greenhouse.io".into()],
        max_candidates: count,
        interval_minutes: 15,
        max_runs: 1,
        expires_at: 100,
        matching,
        search_budget: None,
        source_policy: None,
    };
    let evidence = Evidence {
        leads: (1..=count)
            .map(|id| Lead {
                title: format!("Synthetic job {id}"),
                source_url: format!("https://boards.greenhouse.io/example/jobs/{id}"),
            })
            .collect(),
        discovery_diagnostic: Some(ResponseDiagnostic {
            provider_status: ProviderStatus::Completed,
            envelope_state: Some(EnvelopeState::Consistent),
            ..Default::default()
        }),
        ..Default::default()
    };
    let db = open(root, true).unwrap().unwrap();
    db.execute(
        "INSERT INTO campaigns VALUES(?1,1,?2,100,1)",
        params![scope.campaign_id.to_string(), wire(&plan).unwrap()],
    )
    .unwrap();
    db.execute(
        "INSERT INTO attempts VALUES(?1,?2,1,10,10,'completed',?3)",
        params![
            scope.operation_id.to_string(),
            scope.campaign_id.to_string(),
            wire(&evidence).unwrap()
        ],
    )
    .unwrap();
    (goal, scope)
}
pub(super) fn control(root: &Path, goal: Uuid, s: Occurrence, revision: i64, action: &str) {
    let input = dto(json!({
        "version": 1,
        "requestId": Uuid::new_v4(),
        "campaignId": s.campaign_id,
        "goalId": goal,
        "expectedRevision": 1,
        "expectedControlRevision": revision,
        "action": action,
    }))
    .unwrap();
    worker::change(root, input, 11).unwrap();
}
fn unavailable() -> Ready<verify::RouteOutcome> {
    ready(verify::RouteOutcome::Greenhouse(VerifyOutcome::Unavailable))
}
fn no_read(_: verify::RouteRequest) -> Ready<verify::RouteOutcome> {
    panic!("unexpected source read")
}
#[test]
fn pausing_or_disabling_background_during_a_source_read_remains_resumable() {
    for (interrupt, resume) in [
        ("pause", "resume"),
        ("disable_background", "enable_background"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (goal, scope) = seed(root);
        control(root, goal, scope, 0, "enable_background");
        let first = background_step(root, 11).unwrap().unwrap();
        let grant_id = first.permit.id().unwrap();
        let mut reads = Vec::new();
        tauri::async_runtime::block_on(run_background(
            root,
            first,
            || 11,
            |r| {
                let verify::RouteRequest::Greenhouse(r) = r else {
                    panic!("wrong route")
                };
                reads.push(r.source_url);
                control(root, goal, scope, 1, interrupt);
                unavailable()
            },
        ))
        .unwrap();
        assert!(background_step(root, 12).unwrap().is_none());
        let before = inspect(root, goal, scope, 12, false).unwrap();
        let saved = before["candidates"][0]["verificationId"].clone();
        assert!(saved.is_string());
        // Older app versions could have marked this approval finished at this point.
        let db = open(root, false).unwrap().unwrap();
        let finished: Option<i64> = db
            .query_row(
                "SELECT json_extract(receipt,'$.finished') FROM requests WHERE id=?1",
                [grant_id.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(finished, None);
        db.execute(
            "UPDATE requests SET receipt=json_set(receipt,'$.finished',1) WHERE id=?1",
            [grant_id.to_string()],
        )
        .unwrap();
        drop(db);
        control(root, goal, scope, 2, resume);
        let next = background_step(root, 13).unwrap().unwrap();
        tauri::async_runtime::block_on(run_background(
            root,
            next,
            || 13,
            |r| {
                let verify::RouteRequest::Greenhouse(r) = r else {
                    panic!("wrong route")
                };
                reads.push(r.source_url);
                unavailable()
            },
        ))
        .unwrap();
        assert_eq!(
            reads,
            [
                "https://boards.greenhouse.io/example/jobs/1",
                "https://boards.greenhouse.io/example/jobs/2"
            ]
        );
        assert_eq!(
            inspect(root, goal, scope, 14, false).unwrap()["candidates"][0]["verificationId"],
            saved
        );
        assert!(background_step(root, 14).unwrap().is_none());
    }
}

#[test]
fn polling_reaches_other_grants_and_handles_post_selection_revocation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for _ in 0..GRANT_PAGE {
        seed(root);
    }
    let (a, sa) = seed(root);
    let (b, sb) = seed(root);
    control(root, a, sa, 0, "enable_background");
    control(root, b, sb, 0, "enable_background");
    let first = background_step(root, 11).unwrap().unwrap();
    assert_eq!(first.permit.goal, a);
    let next = background_step(root, 12).unwrap().unwrap();
    assert_eq!(next.permit.goal, b);
    // The launcher already released its guard; no child may consume the revoked grant.
    control(root, a, sa, 1, "revoke");
    tauri::async_runtime::block_on(run_background(root, first, || 13, no_read)).unwrap();
    assert!(inspect(root, a, sa, 13, false).unwrap()["candidates"][0]["verificationId"].is_null());
    let id = next.permit.id().unwrap();
    let db = open(root, false).unwrap().unwrap();
    db.execute(
        "UPDATE requests SET digest='damaged' WHERE id=?1",
        [id.to_string()],
    )
    .unwrap();
    drop(db);
    assert_eq!(
        tauri::async_runtime::block_on(run_background(root, next, || 13, no_read)),
        Err(Error::RequestConflict)
    );
    assert!(matches!(
        background_step(root, 13),
        Err(Error::RequestConflict)
    ));
}

#[test]
fn late_source_receipt_after_idle_poll_is_assessed_without_another_source_read() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    use crate::profile_fact_store::ProfileFactStore;
    use crate::profile_facts::{ConfirmationInput, ConfirmationResult};
    let facts = ProfileFactStore::new(root);
    let initial = ConfirmationInput {
        request_id: Uuid::new_v4().to_string(),
        fact_id: None,
        expected_revision: None,
        kind: "employment".into(),
        contribution: "Confirmed skill: systems".into(),
        source: "Synthetic experience".into(),
    };
    let ConfirmationResult::Committed { current_fact, .. } =
        facts.confirm(initial.clone()).unwrap()
    else {
        panic!("failed to save synthetic fact")
    };
    let matching = dto(json!({
        "criteria":[{"key":"hours","label":"Weekly hours","mode":"required","rule":{"kind":"offer",
            "accepted":"20 hours","values":{"kind":"number","unit":"hours","rangeSeparator":" to "},
            "phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}]}},
            {"key":"skill","label":"Preferred skill","mode":"preferred","rule":{"kind":"employer",
                "clauses":[{"force":"preferred","phrase":{"kind":"capture","prefix":"Preferred skill: ","suffix":""}}],
                "factPhrases":[{"kind":"capture","prefix":"Confirmed skill: ","suffix":""}],
                "factExhaustive":true,"values":{"kind":"choice","terms":["systems","platform"]}}}],
        "selectedFacts":[{"id":current_fact.id,"revision":current_fact.revision}],
        "unknownEvidence":"ask","coverage":{
            "headings":["Requirements"],"obligationMarkers":["must"],
            "contextSentences":[],"noRequirementsSentences":["None"]
        }
    }))
    .unwrap();
    let (goal, scope) = seed_candidates(root, 1, Some(matching));
    control(root, goal, scope, 0, "enable_background");
    let step = background_step(root, 11).unwrap().unwrap();
    let id = step.permit.id().unwrap();
    let mut reads = 0;
    tauri::async_runtime::block_on(run_background(
        root,
        step,
        || 11,
        |r| {
            let verify::RouteRequest::Greenhouse(r) = r else {
                panic!("unexpected route")
            };
            reads += 1;
            // A separate poll has only the pending receipt while this transport is in flight.
            assert!(background_step(root, 11).unwrap().is_none());
            let waiting = inspect(root, goal, scope, 11, false).unwrap();
            assert_eq!(
                waiting["candidates"][0]["reason"],
                "source_read_unconfirmed"
            );
            open(root, false)
                .unwrap()
                .unwrap()
                .execute(
                    "UPDATE requests SET receipt=json_set(receipt,'$.finished',1) WHERE id=?1",
                    [id.to_string()],
                )
                .unwrap();
            ready(verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(
                Box::new(PostingObservation {
                    source_url: r.source_url,
                    api_url: "https://boards-api.greenhouse.io/v1/boards/example/jobs/1".into(),
                    tenant: "example".into(),
                    posting_id: "1".into(),
                    title: "Synthetic job 1".into(),
                    company_name: None,
                    location: Some("Synthetic market".into()),
                    content: "<p>Weekly hours: 18 to 22 hours</p><h2>Requirements</h2><p>Preferred skill: systems</p>".into(),
                    response_sha256: "d".repeat(64),
                    contact_hints: Vec::new(),
                    reported_posting_url: None,
                }),
            )))
        },
    ))
    .unwrap();
    let assessment = background_step(root, 12).unwrap().unwrap();
    assert!(matches!(assessment.work, Some(Work::Assess(_))));
    tauri::async_runtime::block_on(run_background(root, assessment, || 12, no_read)).unwrap();
    let result = inspect(root, goal, scope, 13, false).unwrap();
    let decision = result["candidates"][0]["assessmentId"].clone();
    assert!(decision.is_string());
    assert_eq!(result["candidates"][0]["stage"], "eligible");
    let changed = facts
        .confirm(ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: Some(current_fact.id),
            expected_revision: Some(current_fact.revision),
            contribution: "Confirmed skill: platform".into(),
            ..initial
        })
        .unwrap();
    assert!(matches!(changed, ConfirmationResult::Committed { .. }));
    let reopened = inspect(root, goal, scope, 13, false).unwrap();
    assert_eq!(reopened["candidates"][0]["assessmentId"], decision);
    assert_eq!(
        reopened["candidates"][0]["reason"],
        "eligibility_requires_review"
    );
    assert_eq!(reopened["shortlist"], json!([]));
    assert_eq!(reads, 1);
    assert!(background_step(root, 13).unwrap().is_none());
}

#[test]
fn a_posting_too_long_to_ask_about_holds_its_one_job() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (goal, scope) = seed(root);
    control(root, goal, scope, 0, "enable_background");
    let step = background_step(root, 11).unwrap().unwrap();
    let child = step.permit.children[0].0;
    complete_assessment(root, &step.permit, child, Err(Error::InvalidRequest), 11).unwrap();
    let db = open(root, false).unwrap().unwrap();
    let tx = db.unchecked_transaction().unwrap();
    assert!(held(&tx, child).unwrap());
}
