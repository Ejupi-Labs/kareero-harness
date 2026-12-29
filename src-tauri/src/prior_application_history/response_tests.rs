//! The applicant can have two independent applications on the same listing.
use super::*;
use crate::saved_goal_entries::with_fixture_reopened_history;

fn reply(
    id: &ReportIdentity,
    revision: i64,
    ticket: (Uuid, i64),
    answer: &str,
) -> ReportResponseRequest {
    reply_on("2028-02-29", id, revision, ticket, answer)
}

fn reply_on(
    day: &str,
    id: &ReportIdentity,
    revision: i64,
    ticket: (Uuid, i64),
    answer: &str,
) -> ReportResponseRequest {
    serde_json::from_value(json!({
        "reportId": id.report_id, "originalRequestId": id.original_request_id,
        "requestId": ticket.0, "expectedRevision": revision, "expectedSequence": ticket.1,
        "response": answer, "receivedOn": day, "note": "Monday morning\nBring the <sample> folder."
    }))
    .unwrap()
}

#[test]
fn the_interview_belongs_only_to_the_second_website_application_after_reopening() {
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
            let (_, first) = on_channel(
                &namespace,
                held,
                posting,
                false,
                ReportedChannel::EmployerWebsite,
            );
            let (initial, second) = on_channel(
                &namespace,
                held,
                posting,
                false,
                ReportedChannel::EmployerWebsite,
            );
            let id = identity(&second);
            let other = identity(&first);
            assert_ne!(other.report_id, id.report_id);
            let form = ReportChangeForm::default();
            let other_window = ReportChangeForm::default();
            let lease = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
            let history = |id: &ReportIdentity| {
                json!(
                    read_report_responses(
                        namespace.pair(&read),
                        &namespace,
                        held,
                        posting,
                        id,
                        None
                    )
                    .unwrap()
                )
            };
            let offer = |active: &ReportChangeForm, rev| {
                active
                    .responses
                    .offer(namespace.pair(&read), &namespace, held, posting, &id, rev)
                    .unwrap()
            };
            let save = |active: &ReportChangeForm, request: &ReportResponseRequest| {
                json!(active.responses.save(
                    request,
                    &namespace,
                    &lease,
                    namespace.pair(&write),
                    namespace.pair(&read)
                ))
            };
            let check = |request: &ReportResponseRequest| {
                json!(check_report_response(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    request
                ))
            };

            let before = file_bytes(&profile.join(DIRECTORY));
            assert_eq!(history(&id)["entries"], json!([]));
            assert_eq!(history(&id)["current"], second["report"]);
            let ticket = offer(&form, 1);
            assert_eq!(ticket.1, 0);
            let interview = reply(&id, 1, ticket, "interview");
            let competitor = reply(&id, 1, offer(&other_window, 1), "reply");
            assert_eq!(check(&interview)["kind"], "unconfirmed");
            assert_eq!(save(&other_window, &interview)["kind"], "unconfirmed");
            assert_eq!(file_bytes(&profile.join(DIRECTORY)), before);

            // Deliberately discard the first acknowledgement. A later Check finds
            // this exact choice, without creating an additional response.
            let _lost = save(&form, &interview);
            let confirmed = check(&interview);
            assert_eq!(confirmed["kind"], "committed_response");
            assert_eq!(confirmed["reportId"], second["report"]["reportId"]);
            assert_eq!(confirmed["originalRequestId"], second["requestId"]);
            assert_eq!(confirmed["entry"]["sequence"], 1);
            assert_eq!(confirmed["entry"]["response"], "interview");
            assert_eq!(
                confirmed["entry"]["note"],
                "Monday morning\nBring the <sample> folder."
            );
            assert_eq!(confirmed["entry"]["reportRevision"], 1);
            assert_eq!(confirmed["entry"]["receivedOn"], "2028-02-29");
            assert!(
                confirmed["entry"]["recordedAt"]
                    .as_str()
                    .unwrap()
                    .ends_with('Z')
            );
            let written = file_bytes(&profile.join(DIRECTORY));
            assert_eq!(save(&form, &interview), confirmed);
            assert_eq!(save(&other_window, &competitor)["kind"], "stale");
            for wrong in [
                reply(&id, 1, ticket, "offer"),
                reply(&other, 1, ticket, "interview"),
            ] {
                assert_eq!(check(&wrong)["kind"], "unavailable");
                assert_eq!(save(&form, &wrong)["kind"], "unavailable");
            }
            assert_eq!(history(&other)["total"], 0);
            assert_eq!(history(&id)["entries"], json!([confirmed["entry"]]));
            assert_eq!(file_bytes(&profile.join(DIRECTORY)), written);
            (initial, first, second, interview, confirmed, written)
        },
        |held, posting, _, (initial, first, second, interview, confirmed, written)| {
            let namespace = FixtureNamespace::new(&profile, DIRECTORY, held.applicant);
            let write = namespace.files(true);
            let read = namespace.files(false);
            let id = identity(&second);
            let check = |request: &ReportResponseRequest| {
                json!(check_report_response(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    request
                ))
            };
            let history = |id: &ReportIdentity| {
                json!(
                    read_report_responses(
                        namespace.pair(&read),
                        &namespace,
                        held,
                        posting,
                        id,
                        None
                    )
                    .unwrap()
                )
            };
            assert_eq!(check(&interview), confirmed);
            assert_eq!(history(&id)["entries"], json!([confirmed["entry"]]));
            assert_eq!(history(&identity(&first))["entries"], json!([]));
            assert_eq!(file_bytes(&profile.join(DIRECTORY)), written);
            let form = ReportChangeForm::default();
            let lease = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
            let change = |request: &ReportChangeRequest| {
                json!(form.save(
                    request,
                    &namespace,
                    &lease,
                    namespace.pair(&write),
                    namespace.pair(&read)
                ))
            };
            let reserve = |revision, action| {
                form.offer(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &id,
                    revision,
                    action,
                )
                .unwrap()
            };
            let ask = |rev| {
                form.responses
                    .offer(namespace.pair(&read), &namespace, held, posting, &id, rev)
            };
            let save = |request: &ReportResponseRequest| {
                json!(form.responses.save(
                    request,
                    &namespace,
                    &lease,
                    namespace.pair(&write),
                    namespace.pair(&read)
                ))
            };

            let abandoned = reply(&id, 1, ask(1).unwrap(), "reply");
            let corrected = correction(
                &id,
                reserve(1, ReportChangeKind::Correct),
                1,
                "employer_website",
                json!("2028-02-28"),
            );
            assert_eq!(change(&corrected)["kind"], "committed_change");
            assert_eq!(save(&abandoned)["kind"], "stale");
            let ticket = ask(2).unwrap();
            assert_eq!(ticket.1, 1);
            // The report now says 28 February: an earlier response saves nothing.
            let unchanged = file_bytes(&profile.join(DIRECTORY));
            let early = reply_on("2028-02-27", &id, 2, ticket, "offer");
            assert_eq!(save(&early)["kind"], "unavailable");
            assert_eq!(file_bytes(&profile.join(DIRECTORY)), unchanged);
            // A refused Save spends its offer, so the next one asks again.
            let offer = reply(&id, 2, ask(2).unwrap(), "offer");
            let accepted = save(&offer);
            assert_eq!(accepted["kind"], "committed_response");
            assert_eq!(accepted["entry"]["sequence"], 2);
            assert_eq!(accepted["entry"]["reportRevision"], 2);
            assert_eq!(
                change(&withdrawal(&id, reserve(2, ReportChangeKind::Withdraw), 2))["kind"],
                "committed_change"
            );
            let final_bytes = file_bytes(&profile.join(DIRECTORY));
            assert!(ask(3).is_err());
            assert_eq!(history(&id)["current"]["withdrawn"], true);
            assert_eq!(
                history(&id)["entries"],
                json!([confirmed["entry"], accepted["entry"]])
            );
            assert_eq!(history(&identity(&first))["total"], 0);
            assert_eq!(check(&interview), confirmed);
            assert_eq!(save(&interview), confirmed);
            assert_eq!(check(&offer), accepted);
            assert_eq!(
                json!(read_admitted_original(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &initial
                )),
                second
            );
            assert_eq!(file_bytes(&profile.join(DIRECTORY)), final_bytes);
        },
    );
}

#[test]
fn a_personal_response_cannot_supply_new_authority_or_noncanonical_notes() {
    let id = ReportIdentity {
        report_id: Uuid::new_v4(),
        original_request_id: Uuid::new_v4(),
    };
    let exact = json!(reply(&id, 1, (Uuid::new_v4(), 0), "interview"));
    for (field, value) in [
        ("expectedSequence", json!(512)),
        ("expectedSequence", json!(-1)),
        ("expectedRevision", json!(257)),
        ("requestId", json!(Uuid::nil())),
        ("reportId", json!(Uuid::nil())),
        ("response", json!("sent")),
        ("note", json!(" leading")),
        ("note", json!("line\rbreak")),
        ("note", json!("😀".repeat(2001))),
        ("receivedOn", json!("2029-02-29")),
        ("receivedOn", json!("0000-01-01")),
        ("sender", json!("employer")),
    ] {
        let mut wrong = exact.clone();
        wrong[field] = value;
        assert!(
            !serde_json::from_value::<ReportResponseRequest>(wrong)
                .is_ok_and(|input| input.validate_input().is_ok())
        );
    }
    for field in [
        "receivedOn",
        "note",
        "originalRequestId",
        "requestId",
        "response",
        "expectedSequence",
    ] {
        let mut wrong = exact.clone();
        wrong.as_object_mut().unwrap().remove(field);
        assert!(serde_json::from_value::<ReportResponseRequest>(wrong).is_err());
    }
    let mut full = exact;
    full["receivedOn"] = Value::Null;
    full["note"] = json!("😀".repeat(2000));
    serde_json::from_value::<ReportResponseRequest>(full)
        .unwrap()
        .validate_input()
        .unwrap();
}

#[test]
fn first_website_response_and_its_table_share_the_physical_commit() {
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
                let request = reply(
                    &id,
                    1,
                    form.responses
                        .offer(namespace.pair(&read), &namespace, held, posting, &id, 1)
                        .unwrap(),
                    "interview",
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
                    json!(form.responses.save(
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
                let outcome = json!(check_report_response(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    &request
                ));
                let chain = read_report_responses(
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
                    assert_eq!(outcome["kind"], "committed_response");
                    let chain = json!(chain.unwrap());
                    assert_eq!(chain["entries"].as_array().unwrap().len(), 1);
                    assert_eq!(chain["entries"][0], outcome["entry"]);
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
                read_report_responses(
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
                json!(check_report_response(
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
fn only_a_day_which_has_not_begun_anywhere_is_in_the_future() {
    let day = |ahead: i64| {
        let when = time::OffsetDateTime::now_utc() + time::Duration::days(ahead);
        format!(
            "{:04}-{:02}-{:02}",
            when.year(),
            u8::from(when.month()),
            when.day()
        )
    };
    assert!(begun_somewhere(None));
    assert!(begun_somewhere(Some(&day(-1))));
    assert!(begun_somewhere(Some(&day(0))));
    assert!(!begun_somewhere(Some(&day(2))));
}
