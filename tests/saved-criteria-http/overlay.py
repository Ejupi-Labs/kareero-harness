"""Produce the two disposable source replacements from the pinned application.

The caller authenticates the input files, creates the isolated build, and
compares its contents against the returned strings. This module writes nothing.
"""

from pathlib import Path


FRAGMENTS = Path(__file__).parent


def _fragment(name: str) -> str:
    return (FRAGMENTS / name).read_text(encoding="utf-8")


def _replace_once(source: str, original: str, replacement: str) -> str:
    if source.count(original) != 1:
        raise ValueError("unexpected saved-criteria source binding")
    return source.replace(original, replacement, 1)


def instrument(transport: str, journey: str) -> tuple[str, str]:
    transport = _replace_once(
        transport,
        """pub(crate) async fn get(client: &Client, reviewed: Url) -> Result<Reply, ReadFailure> {
    get_with_deadline(client, provider_url(&reviewed)?, DEADLINE).await
}
""",
        _fragment("transport.rs"),
    )

    journey = _replace_once(
        journey,
        """    for stage in ["save", "reopen_and_confirm", "remove", "reopen_removed"] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                &format!("{module}::visit_goal_in_a_separate_process"),
            ])
            .env(STAGE, stage)
            .env(OWNER, &owner)
            .current_dir(root.path())
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{stage}: {}\\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            fs::read_to_string(root.path().join("completed")).unwrap(),
            stage
        );
    }
""",
        _fragment("parent_stages.rs"),
    )

    # Keep the original one-request receiver and all its controls verbatim;
    # nest the additional scenario so it can reuse the same HTTP-header policy.
    original_receiver = _fragment("receiver.rs")
    if not original_receiver.endswith("}\n"):
        raise ValueError("unexpected controlled receiver boundary")
    receiver = original_receiver[:-2] + _fragment("follow_up.rs") + "}\n"

    journey = _replace_once(
        journey,
        """fn confirm_fixture(
    service: &VacancyService,
    input: ReviewInput,
) -> Result<ReadOutcome, VacancyError> {
    tauri::async_runtime::block_on(service.confirm_fixture(
        input,
        200,
        serde_json::to_vec(&fixture_page()).unwrap(),
    ))
}

fn assert_confirmed_search(caller: &Caller, review_id: &str) {
    let db =
        Connection::open_with_flags(ledger_path(caller), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let (consent, operation, status, retry_at): (String, Vec<u8>, String, i64) = db
        .query_row(
            "SELECT consent,operation,state,retry_at FROM attempts",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(consent, review_id);
    assert_eq!(status, "finished");
    assert_eq!(retry_at, 0);
    let url = "https://withpanta.com/api/v1/jobs?q=boulanger+p%C3%A2tissier&limit=5&region=VD&engagement=internship";
    assert_eq!(operation, Sha256::digest(url.as_bytes()).to_vec());
    assert_eq!(count(caller), 1);
}
""",
        receiver + "\n" + _fragment("confirmation.rs"),
    )

    journey = _replace_once(
        journey,
        "fn reopen_and_confirm(caller: &Caller, evidence: &mut Value) {",
        """fn reopen_and_confirm(caller: &Caller, evidence: &mut Value, receiver: &counted_http::Receiver) {""",
    )
    journey = _replace_once(
        journey,
        """    assert_eq!(saved["criteria"], first_criteria());
    assert!(!caller.profile.join("swiss-listing-access").exists());
""",
        """    assert_eq!(saved["criteria"], first_criteria());
    assert!(!caller.profile.join("swiss-listing-access").exists());
    assert!(receiver.checkpoint(0).is_none());
""",
    )
    journey = _replace_once(
        journey,
        """    let initial_budget = ledger_digest(caller);
    assert_eq!(count(caller), 0);
    assert!(
""",
        """    let initial_budget = ledger_digest(caller);
    assert_eq!(count(caller), 0);
    assert!(receiver.checkpoint(0).is_none());
    assert!(
""",
    )
    journey = _replace_once(
        journey,
        """        confirm_fixture(
            &service,
""",
        """        confirm_ordinary(
            &service,
""",
    )
    journey = _replace_once(
        journey,
        """    assert_eq!(ledger_digest(caller), initial_budget);

    let review = prepare_from_copy(&service, FIRST, &working);
""",
        """    assert_eq!(ledger_digest(caller), initial_budget);
    assert!(receiver.checkpoint(0).is_none());

    let review = prepare_from_copy(&service, FIRST, &working);
""",
    )
    journey = _replace_once(
        journey,
        """    let outcome = confirm_fixture(&service, confirmation()).unwrap();
    assert_eq!(outcome.status, "partial");
""",
        """    receiver.approve(caller, &review.review_id);
    let outcome = confirm_ordinary(&service, confirmation()).unwrap();
    let observed = receiver.checkpoint(1).expect("missing in-flight HTTP debit");
    assert!(outcome.goal_id == FIRST && outcome.read_id == review.review_id);
    assert_eq!(outcome.provider_request_id.as_deref(), Some(counted_http::REQUEST_ID));
    assert_eq!(outcome.status, "partial");
    assert_eq!(outcome.loaded, Some(3));
    assert!(!outcome.has_more && !outcome.can_read_next);
""",
    )
    journey = _replace_once(
        journey,
        """    assert_confirmed_search(caller, &review.review_id);
""",
        """    assert_confirmed_search(caller, &review.review_id, &observed);
""",
    )
    journey = _replace_once(
        journey,
        """        confirm_fixture(&service, confirmation()).unwrap_err().code,
        "stale_review"
    );
""",
        """        confirm_ordinary(&service, confirmation()).unwrap_err().code,
        "stale_review"
    );
    assert!(receiver.checkpoint(1).is_some());
    assert_eq!(count(caller), 1);
    assert_eq!(ledger_digest(caller), settled_budget);
""",
    )
    journey = _replace_once(
        journey,
        """    evidence["replacement"] = replacement;
""",
        """    assert!(receiver.checkpoint(1).is_some());
    evidence["replacement"] = replacement;
""",
    )
    journey = _replace_once(
        journey,
        """    // Test-owned receipts live beside, outside the actual application profile.
""",
        """    let receiver = counted_http::Receiver::bind();
    assert!(receiver.checkpoint(0).is_none());
    // Test-owned receipts live beside, outside the actual application profile.
""",
    )
    journey = _replace_once(
        journey,
        """        "reopen_and_confirm" => reopen_and_confirm(&caller, &mut evidence),
""",
        """        "reopen_and_confirm" => reopen_and_confirm(&caller, &mut evidence, &receiver),
""",
    )
    journey = _replace_once(
        journey,
        """    fs::write(witness, serde_json::to_vec(&evidence).unwrap()).unwrap();
    fs::write(root.join("completed"), stage).unwrap();
""",
        """    fs::write(witness, serde_json::to_vec(&evidence).unwrap()).unwrap();
    let expected_exchanges = if stage == "reopen_and_confirm" { 1 } else { 0 };
    let observed = receiver.finish(expected_exchanges).expect("HTTP stage observation failed");
    fs::write(root.join("http-observed"), format!("{stage}:{observed}")).unwrap();
    fs::write(root.join("completed"), stage).unwrap();
""",
    )
    return transport, journey
