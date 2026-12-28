use super::*;
use provider_connections::discovery_diagnostics as diagnostics;

fn results_evidence(urls: &[&str]) -> Evidence {
    Evidence {
        leads: urls
            .iter()
            .map(|&url| Lead {
                title: "Synthetic recorded candidate".into(),
                source_url: url.into(),
            })
            .collect(),
        model: Some("private recorded model".into()),
        discovery_diagnostic: Some(ResponseDiagnostic {
            provider_status: diagnostics::ProviderStatus::Completed,
            envelope_state: Some(diagnostics::EnvelopeState::Consistent),
            ..ResponseDiagnostic::default()
        }),
        ..Evidence::default()
    }
}

fn requests(root: &Path) -> (Uuid, Uuid) {
    let (goal, campaign) = (key(101), key(1));
    for owner in [goal, key(102)] {
        create_goal(root, owner);
    }
    approve(root, goal, campaign, 0);
    approve(root, goal, campaign, 1);
    let db = open(root, false).unwrap().unwrap();
    // Historical unresolved rows model retained records below two later revisions.
    // The production authorizer continues to block creating such a replacement.
    for index in 0..8 {
        let (revision, status, evidence) = match index {
            0 => (1, "claimed", Evidence::default()),
            1 => (1, "uncertain", Evidence::default()),
            7 => (
                2,
                "completed",
                results_evidence(&["https://saved.example/hidden-path?private=value"]),
            ),
            _ => (1, "completed", Evidence::default()),
        };
        db.execute(
            "INSERT INTO attempts VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                key(300 + index).to_string(),
                campaign.to_string(),
                revision,
                CHECKED - 100 + index as i64,
                CHECKED - 20 + index as i64,
                status,
                wire(&evidence).unwrap()
            ],
        )
        .unwrap();
    }
    db.execute(
        "UPDATE campaigns SET used=1 WHERE id=?1",
        [campaign.to_string()],
    )
    .unwrap();
    (goal, campaign)
}

fn list(goal: Uuid, campaign: Uuid, group: &str, cursor: Value) -> Value {
    json!({"version":1,"action":"runs","goalId":goal,"campaignId":campaign,
           "revision":2,"group":group,"cursor":cursor})
}

fn open_results(goal: Uuid, campaign: Uuid, operation: Uuid, record: &Value) -> Value {
    json!({"version":1,"action":"run_results","goalId":goal,"campaignId":campaign,
           "revision":2,"operationId":operation,"recordKey":record})
}

#[test]
fn an_unconfirmed_run_cannot_start_before_its_due_time() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (goal, campaign) = requests(root);
    let connection = Connection::open(root.join(FILE)).unwrap();
    assert_eq!(
        connection
            .execute(
                "UPDATE attempts SET started=due-1 WHERE id=?1",
                [key(300).to_string()]
            )
            .unwrap(),
        1
    );
    drop(connection);
    let before = snapshots(root);
    assert_eq!(
        read_activity(root, list(goal, campaign, "unconfirmed", Value::Null))["status"],
        "unavailable"
    );
    assert_eq!(snapshots(root), before);
}

#[test]
fn separate_keysets_keep_older_unconfirmed_runs_and_refuse_crossed_cursors() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (goal, campaign) = requests(root);
    let baseline = snapshots(root);
    let read = |group, cursor| read_activity(root, list(goal, campaign, group, cursor));
    let blocked = read("unconfirmed", Value::Null);
    assert_eq!(blocked["status"], "runs");
    assert_eq!(blocked["checkedAt"], CHECKED);
    assert_eq!(blocked["group"], "unconfirmed");
    assert_eq!(blocked["row"]["goal"]["id"], json!(goal));
    assert_eq!(blocked["row"]["last"]["outcome"], "completed");
    assert_eq!(
        blocked["runs"],
        json!([
            {"operationId":key(301),"revision":1,"due":CHECKED-99,"startedAt":CHECKED-19,
             "outcome":"uncertain","candidateCount":null,"recordKey":null},
            {"operationId":key(300),"revision":1,"due":CHECKED-100,"startedAt":CHECKED-20,
             "outcome":"uncertain","candidateCount":null,"recordKey":null}
        ])
    );
    let first = read("all", Value::Null);
    let page = first["runs"].as_array().unwrap();
    assert_eq!(page.len(), 5);
    assert_eq!(page[0]["operationId"], json!(key(307)));
    assert_eq!(first["hasPrevious"], false);
    assert_eq!(first["hasNext"], true);
    let next = read(
        "all",
        json!({"direction":"next","operationId":page[4]["operationId"]}),
    );
    assert_eq!(next["runs"].as_array().unwrap().len(), 3);
    assert_eq!(next["hasPrevious"], true);
    assert_eq!(next["hasNext"], false);
    assert_eq!(
        read(
            "all",
            json!({"direction":"previous","operationId":next["runs"][0]["operationId"]})
        ),
        first
    );
    for operation in [key(307), key(999)] {
        assert_eq!(
            read(
                "unconfirmed",
                json!({"direction":"next","operationId":operation})
            )["status"],
            "stale"
        );
    }
    assert_eq!(
        read_activity(root, list(key(102), campaign, "all", Value::Null))["status"],
        "stale"
    );
    assert_eq!(snapshots(root), baseline);
}

#[test]
fn read_only_result_binding_rejects_replaced_bytes_and_never_releases_an_address() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (goal, campaign) = requests(root);
    let baseline = snapshots(root);
    let recorded = read_activity(root, list(goal, campaign, "all", Value::Null));
    let run = &recorded["runs"][0];
    assert_eq!(run["candidateCount"], 1);
    assert_eq!(recorded["runs"][1]["candidateCount"], Value::Null);
    assert_eq!(recorded["runs"][1]["recordKey"], Value::Null);
    let read = open_results(goal, campaign, key(307), &run["recordKey"]);
    let answer = read_activity(root, read.clone());
    assert_eq!(answer["status"], "run_results");
    assert_eq!(answer["run"], *run);
    assert_eq!(
        answer["candidates"],
        json!([{"title":"Synthetic recorded candidate","domain":"saved.example"}])
    );
    let projected = answer.to_string();
    for secret in ["hidden-path", "private=value", "private recorded model"] {
        assert!(!projected.contains(secret));
    }
    assert_eq!(snapshots(root), baseline);
    let replace = |evidence: Evidence| {
        let db = open(root, false).unwrap().unwrap();
        db.execute(
            "UPDATE attempts SET evidence=?1 WHERE id=?2",
            params![wire(&evidence).unwrap(), key(307).to_string()],
        )
        .unwrap();
    };
    replace(results_evidence(&["https://elsewhere.example/replacement"]));
    assert_eq!(read_activity(root, read)["status"], "stale");
    for urls in [
        vec![
            "https://saved.example/repeated",
            "https://saved.example/repeated",
        ],
        vec!["https://name:secret@saved.example/credential"],
        vec!["http://saved.example/plain"],
        vec!["https://127.0.0.1/local"],
        vec!["https://jobs.invalid/source"],
        vec!["https://jobs.onion/source"],
        vec!["https://home.arpa/source"],
        vec!["https://jobs.home.arpa/source"],
        vec!["https://jobs.12/source"],
        vec!["https://jobs.0x7f/source"],
    ] {
        replace(results_evidence(&urls));
        assert_eq!(
            read_activity(root, list(goal, campaign, "all", Value::Null))["status"],
            "unavailable"
        );
    }
}

#[test]
fn history_envelopes_fail_closed_without_creating_data() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let valid = list(key(101), key(1), "all", Value::Null);
    assert_eq!(read_activity(root, valid.clone())["status"], "stale");
    let mut missing = valid.clone();
    missing.as_object_mut().unwrap().remove("cursor");
    for malformed in [
        missing,
        list(
            key(101),
            key(1),
            "all",
            json!({"direction":"next","operationId":key(307),"extra":true}),
        ),
        list(key(101), key(1), "unknown", Value::Null),
        open_results(key(101), key(1), key(307), &json!("A".repeat(64))),
    ] {
        assert_eq!(read_activity(root, malformed)["status"], "unavailable");
    }
    assert_eq!(
        fixture_read(root, "other", json!({"input":valid}))["status"],
        "unavailable"
    );
    assert!(snapshots(root).is_empty());
}

#[test]
fn distinguishes_saved_partial_and_empty_results_from_missing_or_oversized_evidence() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (goal, campaign) = requests(root);
    let list = list(goal, campaign, "all", Value::Null);
    let operation = key(307);
    let replace = |raw: String| {
        let db = open(root, false).unwrap().unwrap();
        db.execute(
            "UPDATE attempts SET evidence=?1 WHERE id=?2",
            params![raw, operation.to_string()],
        )
        .unwrap();
    };
    let mut partial = results_evidence(&["https://saved.example/partial"]);
    let reason = PartialReason::UnfinishedSearchItems;
    partial.partial = Some(PartialAdmission {
        reason,
        search_budget: SearchBudget::default(),
    });
    let diagnostic = partial.discovery_diagnostic.as_mut().unwrap();
    diagnostic.model_relation = diagnostics::ModelRelation::Exact;
    diagnostic.partial_reason = Some(reason);
    diagnostic.partial_validation = Some(diagnostics::PartialValidation {
        phase: diagnostics::FinalMessagePhase::FinalAnswer,
        commentary_messages: 0,
        output_text: 1,
        citations: 1,
        outside_scope: 0,
    });
    diagnostic.counts = diagnostics::Counts {
        web_calls: 2,
        web_completed: 1,
        web_completed_search: 1,
        web_action_search: 2,
        web_searching: 1,
        web_incomplete: 1,
        assistant_messages: 1,
        message_completed: 1,
        output_text: 1,
        citation: 1,
        ..Default::default()
    };
    replace(wire(&partial).unwrap());
    let saved = read_activity(root, list.clone());
    let run = &saved["runs"][0];
    assert_eq!(run["outcome"], "partial");
    assert_eq!(run["candidateCount"], 1);
    let select = |key| open_results(goal, campaign, operation, key);
    assert_eq!(
        read_activity(root, select(&run["recordKey"]))["status"],
        "run_results"
    );
    // Older unresolved attempts block processing but never hide the partial result.
    let process = || {
        let mut db = open(root, false).unwrap().unwrap();
        let tx = db.transaction().unwrap();
        let scope = advance::Occurrence {
            version: 1,
            campaign_id: campaign,
            expected_revision: 2,
            operation_id: operation,
        };
        activity::check_recorded(
            &tx,
            goal,
            scope,
            CHECKED - 1,
            run["recordKey"].as_str().unwrap(),
        )
    };
    assert_eq!(process(), Err(Error::UncertainAttempt));
    open(root, false)
        .unwrap()
        .unwrap()
        .execute(
            "DELETE FROM attempts WHERE revision=1 AND status IN ('claimed','uncertain')",
            [],
        )
        .unwrap();
    assert_eq!(process(), Ok(()));
    partial.discovery_diagnostic = None;
    replace(wire(&partial).unwrap());
    let unverified = read_activity(root, list.clone());
    assert_eq!(unverified["runs"][0]["outcome"], "partial");
    assert_eq!(unverified["runs"][0]["candidateCount"], Value::Null);
    assert_eq!(
        read_activity(root, select(&run["recordKey"]))["status"],
        "stale"
    );

    replace(wire(&results_evidence(&[])).unwrap());
    let zero = read_activity(root, list.clone());
    assert_eq!(zero["runs"][0]["candidateCount"], 0);
    assert_eq!(
        read_activity(root, select(&zero["runs"][0]["recordKey"]))["candidates"],
        json!([])
    );
    let mut large = wire(&results_evidence(&[])).unwrap();
    large.push_str(&" ".repeat(4 * 1024 * 1024));
    replace(large);
    assert_eq!(read_activity(root, list)["status"], "unavailable");
}

#[cfg(target_os = "linux")]
#[test]
fn selected_run_rechecks_the_original_stores_before_disclosing_results() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (goal, campaign) = requests(root);
    let list = read_activity(root, list(goal, campaign, "all", Value::Null));
    let query = open_results(goal, campaign, key(307), &list["runs"][0]["recordKey"]);
    let retirement = tempfile::tempdir().unwrap();
    let before = snapshots(root);
    for leaf in [FILE, "goals.sqlite3"] {
        let original = root.join(leaf);
        let saved = retirement.path().join(leaf);
        let replaced = std::cell::Cell::new(false);
        let result = activity::read_fixture(root, "main", &json!({"input":query}), CHECKED, || {
            assert!(!replaced.replace(true));
            fs::rename(&original, &saved).unwrap();
            fs::copy(&saved, &original).unwrap();
        });
        assert!(replaced.get());
        assert_eq!(json!(result), json!({"version":1,"status":"unavailable"}));
        assert_eq!(snapshots(root), before);
        fs::remove_file(&original).unwrap();
        fs::rename(&saved, &original).unwrap();
    }
}
