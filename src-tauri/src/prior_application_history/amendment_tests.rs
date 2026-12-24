use super::*;

const DIRECTORY: &str = "report-writer";

fn original(
    namespace: &FixtureNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    retain_only: bool,
) -> (ReportRequest, Value) {
    let read = namespace.files(false);
    let write = namespace.files(true);
    let form = OriginalReportForm::default();
    let request = ReportRequest {
        request_id: form.offer(held, posting).unwrap(),
        reported_channel: ReportedChannel::Email,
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
            assert_eq!(&file_bytes(&profile.join(DIRECTORY)), before_read);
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
