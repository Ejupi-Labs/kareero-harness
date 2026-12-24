use super::*;

const DIRECTORY: &str = "report-writer";

fn original(
    namespace: &FixtureNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    retain_only: bool,
) -> (ReportRequest, Value) {
    on_channel(
        namespace,
        held,
        posting,
        retain_only,
        ReportedChannel::Email,
    )
}

#[path = "response_tests.rs"]
mod personal_responses;

fn on_channel(
    namespace: &FixtureNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    retain_only: bool,
    channel: ReportedChannel,
) -> (ReportRequest, Value) {
    let read = namespace.files(false);
    let write = namespace.files(true);
    let form = OriginalReportForm::default();
    let request = ReportRequest {
        request_id: form.offer(held, posting).unwrap(),
        reported_channel: channel,
        application_date: Some("2028-02-29".into()),
    };
    let ReportAdmission::First(admitted) = form
        .claim_fixture_request(held, posting, namespace, &namespace.pair(&read), &request)
        .unwrap()
    else {
        panic!("a new original claim is required");
    };
    let lease = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
    if retain_only {
        assert!(
            admitted
                .retain(namespace, &lease, namespace.pair(&write))
                .is_ok()
        );
        return (request, Value::Null);
    }
    let receipt = json!(admitted.record(
        namespace,
        &lease,
        namespace.pair(&write),
        namespace.pair(&read)
    ));
    (request, receipt)
}

fn identity(receipt: &Value) -> ReportIdentity {
    serde_json::from_value(
        json!({"reportId":receipt["report"]["reportId"],"originalRequestId":receipt["requestId"]}),
    )
    .unwrap()
}

fn correction(
    id: &ReportIdentity,
    request: Uuid,
    revision: i64,
    channel: &str,
    date: Value,
) -> ReportChangeRequest {
    serde_json::from_value(json!({"reportId":id.report_id,"originalRequestId":id.original_request_id,
        "requestId":request,"expectedRevision":revision,"action":"correct","reportedChannel":channel,"applicationDate":date})).unwrap()
}

fn withdrawal(id: &ReportIdentity, request: Uuid, revision: i64) -> ReportChangeRequest {
    serde_json::from_value(
        json!({"reportId":id.report_id,"originalRequestId":id.original_request_id,
        "requestId":request,"expectedRevision":revision,"action":"withdraw"}),
    )
    .unwrap()
}

#[test]
fn exact_change_receipts_survive_later_withdrawal_and_new_history_child() {
    use crate::saved_goal_entries::with_fixture_reopened_history;
    let (_scratch, profile, owner) = personal_report_fixture();
    with_fixture_reopened_history(
        &profile,
        &owner,
        |held, posting, _| {
            let namespace = FixtureNamespace::new(&profile, DIRECTORY, held.applicant);
            namespace.create_pair();
            let write = namespace.files(true);
            let read = namespace.files(false);
            assert_eq!(
                initialize_original(namespace.pair(&write), &namespace, held, posting),
                PreparedPairResult::CommittedCandidate(())
            );
            let (initial, receipt) = original(&namespace, held, posting, false);
            let (_, neighbor) = original(&namespace, held, posting, false);
            assert_eq!(receipt["kind"], "committed_original");
            let id = identity(&receipt);
            let form = ReportChangeForm::default();
            let competing = ReportChangeForm::default();
            let guard = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
            let read_chain = || {
                json!(
                    read_report_changes(
                        namespace.pair(&read),
                        &namespace,
                        held,
                        posting,
                        &id,
                        None
                    )
                    .unwrap()
                )
            };
            let offer = |form: &ReportChangeForm, revision, action| {
                form.offer(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &id,
                    revision,
                    action,
                )
            };
            let save = |form: &ReportChangeForm, request: &ReportChangeRequest| {
                json!(form.save(
                    request,
                    &namespace,
                    &guard,
                    namespace.pair(&write),
                    namespace.pair(&read)
                ))
            };
            let check = |request: &ReportChangeRequest| {
                json!(check_report_change(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    request
                ))
            };
            let before = file_bytes(&profile.join(DIRECTORY));
            let initial_chain = read_chain();
            assert_eq!(initial_chain["entries"].as_array().unwrap().len(), 1);
            assert_eq!(initial_chain["entries"][0]["report"], receipt["report"]);
            assert_eq!(initial_chain["changeAllowed"], true);
            let independent = correction(
                &id,
                offer(&competing, 1, ReportChangeKind::Correct).unwrap(),
                1,
                "other",
                Value::Null,
            );
            let same = correction(
                &id,
                offer(&form, 1, ReportChangeKind::Correct).unwrap(),
                1,
                "email",
                json!("2028-02-29"),
            );
            assert_eq!(save(&form, &same)["kind"], "unavailable");
            assert_eq!(file_bytes(&profile.join(DIRECTORY)), before);
            let corrected = correction(
                &id,
                offer(&form, 1, ReportChangeKind::Correct).unwrap(),
                1,
                "unknown",
                Value::Null,
            );
            assert_ne!(json!(same)["requestId"], json!(corrected)["requestId"]);
            let first = save(&form, &corrected);
            assert_eq!(first["kind"], "committed_change");
            assert_eq!(first["report"]["revision"], 2);
            assert_eq!(first["report"]["applicationDate"], Value::Null);
            assert_eq!(first["report"]["savedAt"], receipt["report"]["savedAt"]);
            assert_eq!(save(&competing, &independent)["kind"], "unavailable");
            assert_eq!(check(&corrected), first);
            let altered = correction(
                &id,
                serde_json::from_value(first["requestId"].clone()).unwrap(),
                1,
                "other",
                Value::Null,
            );
            assert_eq!(save(&form, &altered)["kind"], "unavailable");
            assert_eq!(check(&altered)["kind"], "unavailable");
            assert!(offer(&form, 1, ReportChangeKind::Withdraw).is_err());
            let withdrawn =
                withdrawal(&id, offer(&form, 2, ReportChangeKind::Withdraw).unwrap(), 2);
            let second = save(&form, &withdrawn);
            assert_eq!(second["kind"], "committed_change");
            assert_eq!(second["report"]["revision"], 3);
            assert_eq!(second["report"]["withdrawn"], true);
            assert_eq!(second["report"]["reportedChannel"], "unknown");
            assert_eq!(second["report"]["applicationDate"], Value::Null);
            assert_eq!(save(&form, &corrected), first);
            assert!(offer(&form, 3, ReportChangeKind::Withdraw).is_err());
            let chain = read_chain();
            assert_eq!(chain["changeAllowed"], false);
            assert_eq!(chain["entries"].as_array().unwrap().len(), 3);
            assert_eq!(chain["entries"][1]["report"], first["report"]);
            assert_eq!(chain["entries"][2]["report"], second["report"]);
            let before_read = file_bytes(&profile.join(DIRECTORY));
            assert_eq!(
                json!(read_admitted_original(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &initial
                )),
                receipt
            );
            let projection = json!(
                read_personal_reports(Some(namespace.pair(&read)), &namespace, held, posting)
                    .unwrap()
            );
            assert_eq!(projection["originals"][0]["receipt"], receipt);
            assert_eq!(projection["originals"][1]["receipt"], neighbor);
            assert_eq!(file_bytes(&profile.join(DIRECTORY)), before_read);
            (
                initial,
                receipt,
                corrected,
                first,
                withdrawn,
                second,
                before_read,
            )
        },
        |held, posting, _, (initial, receipt, corrected, first, withdrawn, second, before_read)| {
            let namespace = FixtureNamespace::new(&profile, DIRECTORY, held.applicant);
            let read = namespace.files(false);
            let id = identity(&receipt);
            let chain = json!(
                read_report_changes(namespace.pair(&read), &namespace, held, posting, &id, None)
                    .unwrap()
            );
            assert_eq!(chain["entries"][0]["report"], receipt["report"]);
            assert_eq!(chain["entries"][1]["requestId"], first["requestId"]);
            assert_eq!(chain["entries"][2]["requestId"], second["requestId"]);
            for (request, receipt) in [(corrected, first), (withdrawn, second)] {
                assert_eq!(
                    json!(check_report_change(
                        namespace.pair(&read),
                        &namespace,
                        held,
                        posting,
                        &request
                    )),
                    receipt
                );
            }
            assert_eq!(
                json!(read_admitted_original(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &initial
                )),
                receipt
            );
            assert_eq!(file_bytes(&profile.join(DIRECTORY)), before_read);
        },
    );
}

#[test]
fn full_original_population_still_allows_changes_and_outstanding_original_holds_them() {
    let (_scratch, profile, owner) = personal_report_fixture();
    with_fixture_report_form(&profile, &owner, 0, |held, posting, _, _| {
        let namespace = FixtureNamespace::new(&profile, DIRECTORY, held.applicant);
        namespace.create_pair();
        let write = namespace.files(true);
        let read = namespace.files(false);
        assert_eq!(
            initialize_original(namespace.pair(&write), &namespace, held, posting),
            PreparedPairResult::CommittedCandidate(())
        );
        let (_, receipt) = original(&namespace, held, posting, false);
        let id = identity(&receipt);
        for _ in 1..20 {
            assert_eq!(
                original(&namespace, held, posting, false).1["kind"],
                "committed_original"
            );
        }
        let form = ReportChangeForm::default();
        let request = withdrawal(
            &id,
            form.offer(
                namespace.pair(&read),
                &namespace,
                held,
                posting,
                &id,
                1,
                ReportChangeKind::Withdraw,
            )
            .unwrap(),
            1,
        );
        let guard = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
        assert_eq!(
            json!(form.save(
                &request,
                &namespace,
                &guard,
                namespace.pair(&write),
                namespace.pair(&read)
            ))["kind"],
            "committed_change"
        );
        let personal = json!(
            read_personal_reports(Some(namespace.pair(&read)), &namespace, held, posting).unwrap()
        );
        assert_eq!(personal["originals"].as_array().unwrap().len(), 20);
        assert!(personal.get("newReport").is_none());
        assert_eq!(personal["originals"][0]["receipt"], receipt);
    })
    .unwrap();
    let (_scratch, profile, owner) = personal_report_fixture();
    with_fixture_report_form(&profile, &owner, 0, |held, posting, _, _| {
        let namespace = FixtureNamespace::new(&profile, DIRECTORY, held.applicant);
        namespace.create_pair();
        let write = namespace.files(true);
        let read = namespace.files(false);
        assert_eq!(
            initialize_original(namespace.pair(&write), &namespace, held, posting),
            PreparedPairResult::CommittedCandidate(())
        );
        let (_, receipt) = original(&namespace, held, posting, false);
        let id = identity(&receipt);
        let form = ReportChangeForm::default();
        let request = withdrawal(
            &id,
            form.offer(
                namespace.pair(&read),
                &namespace,
                held,
                posting,
                &id,
                1,
                ReportChangeKind::Withdraw,
            )
            .unwrap(),
            1,
        );
        original(&namespace, held, posting, true);
        assert_eq!(
            json!(
                read_report_changes(namespace.pair(&read), &namespace, held, posting, &id, None)
                    .unwrap()
            )["changeAllowed"],
            false
        );
        assert!(
            ReportChangeForm::default()
                .offer(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &id,
                    1,
                    ReportChangeKind::Withdraw
                )
                .is_err()
        );
        let guard = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
        assert_eq!(
            json!(form.save(
                &request,
                &namespace,
                &guard,
                namespace.pair(&write),
                namespace.pair(&read)
            ))["kind"],
            "unavailable"
        );
        assert_eq!(
            json!(check_report_change(
                namespace.pair(&read),
                &namespace,
                held,
                posting,
                &request
            ))["kind"],
            "unconfirmed"
        );
    })
    .unwrap();
}

#[test]
fn change_request_requires_exact_action_fields() {
    let id = Uuid::new_v4();
    let base = json!({"reportId":id,"originalRequestId":Uuid::new_v4(),"requestId":Uuid::new_v4(),"expectedRevision":1,"action":"correct","reportedChannel":"email"});
    assert!(serde_json::from_value::<ReportChangeRequest>(base.clone()).is_err());
    let mut valid = base.clone();
    valid["applicationDate"] = Value::Null;
    assert!(serde_json::from_value::<ReportChangeRequest>(valid.clone()).is_ok());
    valid["action"] = json!("withdraw");
    assert!(serde_json::from_value::<ReportChangeRequest>(valid).is_err());
}

#[test]
fn unindexed_operation_capacity_allows_the_last_append_and_preserves_every_original() {
    for change_last in [false, true] {
        let (_scratch, profile, owner) = personal_report_fixture();
        with_fixture_report_form(&profile, &owner, 0, |held, posting, _, _| {
            let namespace = FixtureNamespace::new(&profile, DIRECTORY, held.applicant);
            namespace.create_pair();
            let write = namespace.files(true);
            let read = namespace.files(false);
            let physical = physical_scope(&namespace.pair(&write), &namespace).unwrap();
            let mut unrelated = ReportSelection::from_entry(held, posting).unwrap();
            assert_eq!(
                write_prepared_pair(namespace.pair(&write), &namespace, |rows| {
                    schema::initialize_unindexed_fixture(rows, unrelated.applicant, &physical)?;
                    for number in 0u16..254 {
                        unrelated.occurrence = Sha256::digest(number.to_be_bytes()).into();
                        populate_existing_report(rows, &unrelated, Uuid::new_v4(), Uuid::new_v4())?;
                    }
                    Ok(())
                }),
                PreparedPairResult::CommittedCandidate(())
            );
            let (initial, receipt) = original(&namespace, held, posting, false);
            assert_eq!(receipt["kind"], "committed_original");
            let id = identity(&receipt);
            let form = ReportChangeForm::default();
            let request = withdrawal(
                &id,
                form.offer(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &id,
                    1,
                    ReportChangeKind::Withdraw,
                )
                .unwrap(),
                1,
            );
            let guard = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
            if change_last {
                assert_eq!(
                    json!(form.save(
                        &request,
                        &namespace,
                        &guard,
                        namespace.pair(&write),
                        namespace.pair(&read)
                    ))["kind"],
                    "committed_change"
                );
            } else {
                assert_eq!(
                    original(&namespace, held, posting, false).1["kind"],
                    "committed_original"
                );
                assert_eq!(
                    json!(form.save(
                        &request,
                        &namespace,
                        &guard,
                        namespace.pair(&write),
                        namespace.pair(&read)
                    ))["kind"],
                    "unavailable"
                );
            }
            let before = file_bytes(&profile.join(DIRECTORY));
            assert_eq!(
                original(&namespace, held, posting, false).1["kind"],
                "unavailable"
            );
            assert_eq!(file_bytes(&profile.join(DIRECTORY)), before);
            let chain = json!(
                read_report_changes(namespace.pair(&read), &namespace, held, posting, &id, None)
                    .unwrap()
            );
            assert_eq!(chain["changeAllowed"], false);
            assert_eq!(chain["entries"][0]["report"], receipt["report"]);
            assert_eq!(
                json!(read_admitted_original(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &initial
                )),
                receipt
            );
            assert!(
                !read_personal_reports(Some(namespace.pair(&read)), &namespace, held, posting)
                    .unwrap()
                    .new_report_offered()
            );
            assert_eq!(
                read_prepared_pair(namespace.pair(&read), &namespace, |rows| {
                    Ok(
                        rows.query_row("SELECT count(*) FROM report_operations", [], |row| {
                            row.get::<_, i64>(0)
                        })?,
                    )
                })
                .unwrap(),
                256
            );
            assert_eq!(file_bytes(&profile.join(DIRECTORY)), before);
        })
        .unwrap();
    }
}

#[test]
fn a_foreign_child_cannot_spend_an_offer_and_damaged_predecessors_withhold_changes() {
    use crate::saved_goal_entries::with_fixture_reopened_history;
    let (_scratch, profile, owner) = personal_report_fixture();
    with_fixture_reopened_history(
        &profile,
        &owner,
        |held, posting, _| {
            let namespace = FixtureNamespace::new(&profile, DIRECTORY, held.applicant);
            namespace.create_pair();
            let read = namespace.files(false);
            let write = namespace.files(true);
            assert_eq!(
                initialize_original(namespace.pair(&write), &namespace, held, posting),
                PreparedPairResult::CommittedCandidate(())
            );
            let (_, receipt) = original(&namespace, held, posting, false);
            let id = identity(&receipt);
            let form = ReportChangeForm::default();
            let guard = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
            let first = correction(
                &id,
                form.offer(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &id,
                    1,
                    ReportChangeKind::Correct,
                )
                .unwrap(),
                1,
                "other",
                Value::Null,
            );
            assert_eq!(
                json!(form.save(
                    &first,
                    &namespace,
                    &guard,
                    namespace.pair(&write),
                    namespace.pair(&read)
                ))["kind"],
                "committed_change"
            );
            let second = correction(
                &id,
                form.offer(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &id,
                    2,
                    ReportChangeKind::Correct,
                )
                .unwrap(),
                2,
                "unknown",
                Value::Null,
            );
            assert_eq!(
                json!(form.save(
                    &second,
                    &namespace,
                    &guard,
                    namespace.pair(&write),
                    namespace.pair(&read)
                ))["kind"],
                "committed_change"
            );
            let pending = withdrawal(
                &id,
                form.offer(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &id,
                    3,
                    ReportChangeKind::Withdraw,
                )
                .unwrap(),
                3,
            );
            (receipt, form, first, second, pending)
        },
        |held, posting, _, (receipt, old_form, first, second, pending)| {
            let namespace = FixtureNamespace::new(&profile, DIRECTORY, held.applicant);
            let read = namespace.files(false);
            let write = namespace.files(true);
            let id = identity(&receipt);
            let guard = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
            let before = file_bytes(&profile.join(DIRECTORY));
            assert_eq!(
                json!(old_form.save(
                    &pending,
                    &namespace,
                    &guard,
                    namespace.pair(&write),
                    namespace.pair(&read)
                ))["kind"],
                "unavailable"
            );
            assert_eq!(file_bytes(&profile.join(DIRECTORY)), before);
            let first_id: Uuid = serde_json::from_value(json!(first)["requestId"].clone()).unwrap();
            let selection = ReportSelection::from_entry(held, posting).unwrap();
            let falsified_intent = selection
                .frozen_intent(
                    first_id,
                    "corrected",
                    Some((id.report_id, 1)),
                    Some((&ReportedChannel::Email, Some("2028-02-29"))),
                )
                .unwrap();
            // Both independently stored rows agree, but this intermediate correction
            // is actually unchanged from the original and therefore impossible.
            assert_eq!(
                write_prepared_pair(namespace.pair(&write), &namespace, |rows| {
                    rows.execute(
                        "UPDATE report_operations SET frozen_intent=?1 WHERE request=?2",
                        params![falsified_intent, first_id.as_bytes()],
                    )?;
                    rows.execute("UPDATE report_revisions SET channel='email', application_date='2028-02-29' WHERE request=?1", [first_id.as_bytes()])?;
                    Ok(())
                }),
                PreparedPairResult::CommittedCandidate(())
            );
            let damaged = file_bytes(&profile.join(DIRECTORY));
            assert!(
                read_report_changes(namespace.pair(&read), &namespace, held, posting, &id, None)
                    .is_err()
            );
            assert!(
                ReportChangeForm::default()
                    .offer(
                        namespace.pair(&read),
                        &namespace,
                        held,
                        posting,
                        &id,
                        3,
                        ReportChangeKind::Withdraw
                    )
                    .is_err()
            );
            assert_eq!(
                json!(check_report_change(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &second
                ))["kind"],
                "unavailable"
            );
            assert_eq!(file_bytes(&profile.join(DIRECTORY)), damaged);
        },
    );
}

#[test]
fn a_change_interrupted_at_the_physical_commit_has_only_its_cold_exact_outcome() {
    use crate::saved_goal_entries::with_fixture_reopened_history;
    use std::cell::Cell;
    for cut in [
        PreparedPairUse::BeforeHeaderInvalidation,
        PreparedPairUse::AfterHeaderSync,
    ] {
        let (_scratch, profile, owner) = personal_report_fixture();
        let foreign = std::cell::RefCell::new(None);
        with_fixture_reopened_history(
            &profile,
            &owner,
            |held, posting, _| {
                let namespace = FixtureNamespace::new(&profile, DIRECTORY, held.applicant);
                namespace.create_pair();
                let write = namespace.files(true);
                let read = namespace.files(false);
                assert_eq!(
                    initialize_original(namespace.pair(&write), &namespace, held, posting),
                    PreparedPairResult::CommittedCandidate(())
                );
                let (initial, receipt) = original(&namespace, held, posting, false);
                let id = identity(&receipt);
                let form = ReportChangeForm::default();
                let request = withdrawal(
                    &id,
                    form.offer(
                        namespace.pair(&read),
                        &namespace,
                        held,
                        posting,
                        &id,
                        1,
                        ReportChangeKind::Withdraw,
                    )
                    .unwrap(),
                    1,
                );
                let reached = Cell::new(false);
                let current = |at| {
                    if at == cut {
                        reached.set(true);
                    }
                    !reached.get()
                };
                let lease = ReportSettlementLease::hold(held, posting, &current).unwrap();
                assert_eq!(
                    json!(form.save(
                        &request,
                        &namespace,
                        &lease,
                        namespace.pair(&write),
                        namespace.pair(&read)
                    ))["kind"],
                    "unavailable"
                );
                assert!(reached.get());
                (
                    initial,
                    receipt,
                    request,
                    held.applicant,
                    file_bytes(&profile.join(DIRECTORY)),
                )
            },
            |held, posting, _, (initial, receipt, request, enrolled, before)| {
                assert_eq!(held.applicant, enrolled);
                let namespace = FixtureNamespace::new(&profile, DIRECTORY, held.applicant);
                let read = namespace.files(false);
                let outcome = json!(check_report_change(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &request
                ));
                let chain = read_report_changes(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &identity(&receipt),
                    None,
                );
                let original = json!(read_admitted_original(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &initial
                ));
                if cut == PreparedPairUse::BeforeHeaderInvalidation {
                    assert_eq!(outcome["kind"], "unconfirmed");
                    assert!(
                        chain.is_err(),
                        "the hot original must remain held without cold replay"
                    );
                    assert_eq!(original["kind"], "unconfirmed");
                } else {
                    assert_eq!(outcome["kind"], "committed_change");
                    let chain = json!(chain.unwrap());
                    assert_eq!(chain["entries"].as_array().unwrap().len(), 2);
                    assert_eq!(chain["entries"][1]["report"], outcome["report"]);
                    assert_eq!(original, receipt);
                }
                assert_eq!(file_bytes(&profile.join(DIRECTORY)), before);
                foreign.replace(Some((receipt, request, before)));
            },
        );
        let (receipt, request, before) = foreign.into_inner().unwrap();
        with_fixture_selected_posting(&profile, &owner, 1, |held, posting| {
            let namespace = FixtureNamespace::new(&profile, DIRECTORY, held.applicant);
            let read = namespace.files(false);
            assert!(
                read_report_changes(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &identity(&receipt),
                    None
                )
                .is_err()
            );
            let expected = if cut == PreparedPairUse::BeforeHeaderInvalidation {
                "unconfirmed"
            } else {
                "unavailable"
            };
            assert_eq!(
                json!(check_report_change(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &request
                ))["kind"],
                expected
            );
        });
        assert_eq!(file_bytes(&profile.join(DIRECTORY)), before);
    }
}

#[test]
fn revision_pages_include_the_same_verified_head_and_never_skip_an_intermediate() {
    let (_scratch, profile, owner) = personal_report_fixture();
    with_fixture_report_form(&profile, &owner, 0, |held, posting, _, _| {
        let namespace = FixtureNamespace::new(&profile, DIRECTORY, held.applicant);
        namespace.create_pair();
        let read = namespace.files(false);
        let write = namespace.files(true);
        assert_eq!(
            initialize_original(namespace.pair(&write), &namespace, held, posting),
            PreparedPairResult::CommittedCandidate(())
        );
        let (_, receipt) = original(&namespace, held, posting, false);
        let id = identity(&receipt);
        let form = ReportChangeForm::default();
        let lease = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
        for revision in 1..22 {
            let request = correction(
                &id,
                form.offer(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &id,
                    revision,
                    ReportChangeKind::Correct,
                )
                .unwrap(),
                revision,
                if revision % 2 == 0 {
                    "unknown"
                } else {
                    "other"
                },
                Value::Null,
            );
            assert_eq!(
                json!(form.save(
                    &request,
                    &namespace,
                    &lease,
                    namespace.pair(&write),
                    namespace.pair(&read)
                ))["kind"],
                "committed_change"
            );
        }
        let first = json!(
            read_report_changes(namespace.pair(&read), &namespace, held, posting, &id, None)
                .unwrap()
        );
        assert_eq!(first["entries"].as_array().unwrap().len(), 20);
        assert_eq!(first["continuation"], 20);
        let second = json!(
            read_report_changes(
                namespace.pair(&read),
                &namespace,
                held,
                posting,
                &id,
                Some(20)
            )
            .unwrap()
        );
        assert_eq!(second["current"], first["current"]);
        assert_eq!(second["entries"].as_array().unwrap().len(), 2);
        assert_eq!(second["entries"][0]["report"]["revision"], 21);
        assert_eq!(second["entries"][1]["report"]["revision"], 22);
        assert_eq!(second["continuation"], Value::Null);
        assert!(
            read_report_changes(
                namespace.pair(&read),
                &namespace,
                held,
                posting,
                &id,
                Some(22)
            )
            .is_err()
        );
    })
    .unwrap();
}
