//! One application, first retained and then recovered under independent native owners.
use super::super::super::report_changes::with_reviewed_pair;
use super::super::super::report_recovery::{ReportRecovery, recover_original};
use super::*;

fn request_from(save: &Value) -> Value {
    json!({"requestId":save["requestId"],"reportedChannel":save["reportedChannel"],
           "applicationDate":save["applicationDate"]})
}

impl ReportVisit {
    fn recovery(
        &self,
        child: Uuid,
        request: &Value,
        number: i64,
        consent: Option<&Value>,
    ) -> Result<Value, Unavailable> {
        let mut input = json!({"entry":child,"saveNumber":number,"request":request});
        let action = if let Some(id) = consent {
            input["consentId"] = id.clone();
            ReportRecovery::Retry(decode(input)?)
        } else {
            ReportRecovery::Prepare(decode(input)?)
        };
        self.visit(child, |held, posting, original, selected| {
            recover_original(held, posting, original, selected, &action)
        })
    }

    fn retain_without_recording(&self, request: &Value) {
        let request: ReportRequest = decode(request.clone()).unwrap();
        let reply = self
            .visit(self.child, |held, posting, original, selected| {
                assert!(original.form.validate_save(held, posting, &request)?);
                with_reviewed_pair(held, selected, WritingAccess::Write, |pair, custody| {
                    let ReportAdmission::First(admitted) = original
                        .form
                        .claim(held, posting, custody, &pair.read(), &request)
                        .map_err(|_| Unconfirmed)?
                    else {
                        return Err(Unconfirmed);
                    };
                    let current = |_| held.check_current().is_ok();
                    let settlement = ReportSettlementLease::hold(held, posting, &current)
                        .map_err(|_| Unconfirmed)?;
                    // Stop at the same durable boundary as an interrupted first Save.
                    let _retained = (*admitted)
                        .retain(custody, &settlement, pair.write()?)
                        .map_err(|_| Unconfirmed)?;
                    serialized(())
                })
            })
            .unwrap();
        assert!(reply.is_null());
    }

    fn verify_save(&self, evidence: &OrdinaryReportEvidence, state: &str) -> Value {
        let view = self.projection(self.child);
        let originals = view["originals"].as_array().unwrap();
        let reports = view["reports"].as_array().unwrap();
        let done = state == "committed_original";
        assert!(originals.len() == 3 && reports.len() == if done { 3 } else { 2 });
        assert!(view["posting"] == evidence.receipts[0]["posting"]);
        assert!(
            originals[0]["receipt"] == evidence.receipts[0]
                && originals[1]["receipt"] == evidence.receipts[1]
        );
        assert!(reports.contains(&evidence.receipts[1]["report"]));
        assert!(reports.iter().any(|r| r["reportId"]
            == evidence.receipts[0]["report"]["reportId"]
            && r["revision"] == 3
            && r["withdrawn"] == true));
        let save = &originals[2];
        assert!(save["state"] == state && save["saveNumber"] == 3);
        assert!(
            save["reportedChannel"] == evidence.requests[1]["reportedChannel"]
                && save["applicationDate"] == evidence.requests[1]["applicationDate"]
        );
        assert_new_request(evidence, &save["requestId"]);
        let request = request_from(save);
        let checked = self.original_check(self.child, &request).unwrap();
        assert!(checked["kind"] == state);
        if done {
            assert!(
                checked == save["receipt"]
                    && checked["requestId"] == request["requestId"]
                    && checked["posting"] == view["posting"]
                    && reports.contains(&checked["report"])
            );
            let report = &checked["report"];
            assert!(
                report["reportedChannel"] == request["reportedChannel"]
                    && report["applicationDate"] == request["applicationDate"]
                    && report["revision"] == 1
                    && report["withdrawn"] == false
            );
            assert!(
                evidence
                    .receipts
                    .iter()
                    .all(|r| r["report"]["reportId"] != report["reportId"])
            );
            let chain = self.history(self.child, &identity(&checked)).unwrap();
            verify_chain(&chain, &checked, 1, true);
            assert!(view["newReport"] == "offered");
        } else {
            assert!(save["receipt"].is_null() && view.get("newReport").is_none());
        }
        assert!(self.projection(self.child) == view);
        request
    }

    fn back_with_summary(&self, config: &Path, child: Uuid, summary: Value) -> Uuid {
        let fingerprint = || accepted_campaign_mail::native_state(&self.caller.profile, config);
        let before = fingerprint();
        let reply = self
            .entries
            .return_personal_application_history(&self.caller, child, &self.authority)
            .expect("return from the current personal history");
        let parent = reply.entry;
        assert!(parent != child && !parent.is_nil());
        assert!(
            serde_json::to_value(&reply).unwrap() == json!({"entry": parent, "summary": summary})
        );
        assert!(self.entries.get(&self.caller, child).is_err());
        assert!(
            self.entries
                .return_personal_application_history(&self.caller, child, &self.authority)
                .is_err()
        );
        let next = self.entries.get(&self.caller, parent).unwrap();
        assert!(matches!(next.route, Route::Direct));
        assert!(
            before == fingerprint(),
            "a read-only return changed the native records"
        );
        parent
    }

    fn finish_return(
        &self,
        config: &Path,
        evidence: &OrdinaryReportEvidence,
        request: &Value,
        role: &str,
    ) {
        let unfinished = match role {
            "retainer" | "resolver" => true,
            "retrier" | "witness" => false,
            _ => panic!("unknown recovery role"),
        };
        // The second and third saves share all visible details but are distinct.
        // The first has a correction and a later withdrawal.
        let direct = self.back_with_summary(
            config,
            self.child,
            json!({
                "goalId": evidence.goal, "campaignId": evidence.campaign,
                "assessmentId": evidence.assessment, "posting": evidence.receipts[0]["posting"],
                "activeCount": if unfinished { 1 } else { 2 }, "withdrawnCount": 1,
                "latest": {"reportedChannel": "email", "applicationDate": "2024-02-29"},
                "unsettled": unfinished,
            }),
        );
        println!("\nKAREERO_REPORT_PROGRESS {role} shortlist");
        let other = self.open_namesake_from(direct, evidence);
        assert!(self.recovery(self.child, request, 3, None).is_err());
        assert_empty_namesake(&evidence.receipts[0]["posting"], &self.projection(other));
        assert!(self.original_check(other, request).unwrap()["kind"] == "unavailable");
        assert!(self.recovery(other, request, 3, None).unwrap()["kind"] == "unavailable");
        let empty = self.projection(other);
        assert_empty_namesake(&evidence.receipts[0]["posting"], &empty);
        let restored = self.back_with_summary(
            config,
            other,
            json!({
                "goalId": evidence.goal, "campaignId": evidence.campaign,
                "assessmentId": evidence.namesake_assessment, "posting": empty["posting"],
                "activeCount": 0, "withdrawnCount": 0, "latest": null, "unsettled": false,
            }),
        );
        assert!(direct != restored);
        println!("\nKAREERO_REPORT_PROGRESS {role} namesake");
    }

    fn resolve(&self, evidence: &OrdinaryReportEvidence, request: &Value) -> Value {
        let offer = self.recovery(self.child, request, 3, None).unwrap();
        assert!(
            offer.as_object().unwrap().len() == 5
                && offer["kind"] == "retry_offered"
                && offer["request"] == *request
                && offer["saveNumber"] == 3
                && offer["posting"] == evidence.receipts[0]["posting"]
        );
        let id: Uuid = decode(offer["consentId"].clone()).unwrap();
        assert!(!id.is_nil());
        offer["consentId"].clone()
    }
}

pub(crate) fn retain_the_interrupted_personal_report(
    profile: &Path,
    config: &Path,
    evidence: &OrdinaryReportEvidence,
) {
    let visit = ReportVisit::open(profile, config, evidence, "retainer");
    let offer = visit.visit(visit.child, offer_personal_report).unwrap();
    assert!(offer["posting"] == evidence.receipts[0]["posting"]);
    let mut request = evidence.requests[1].clone();
    request["requestId"] = offer["requestId"].clone();
    assert_new_request(evidence, &request["requestId"]);
    visit.retain_without_recording(&request);
    assert!(visit.verify_save(evidence, "unconfirmed") == request);
    println!("\nKAREERO_REPORT_PROGRESS retainer retained");
    visit.finish_return(config, evidence, &request, "retainer");
    assert!(evidence.unrelated == unrelated_report_state(profile, config));
}

pub(crate) fn resolve_the_interrupted_personal_report_after_restart(
    profile: &Path,
    config: &Path,
    evidence: &OrdinaryReportEvidence,
) {
    let visit = ReportVisit::open(profile, config, evidence, "resolver");
    let request = visit.verify_save(evidence, "unconfirmed");
    let mut changed = request.clone();
    changed["applicationDate"] = Value::Null;
    for (fields, number) in [(&request, 2), (&changed, 3)] {
        assert!(
            visit.recovery(visit.child, fields, number, None).unwrap()["kind"] == "unavailable"
        );
    }
    assert!(visit.original_check(visit.child, &request).unwrap()["kind"] == "unconfirmed");
    let _unused_consent = visit.resolve(evidence, &request);
    assert!(visit.verify_save(evidence, "proved_absent") == request);
    println!("\nKAREERO_REPORT_PROGRESS resolver fenced");
    visit.finish_return(config, evidence, &request, "resolver");
    assert!(evidence.unrelated == unrelated_report_state(profile, config));
}

pub(crate) fn retry_the_verified_personal_report_after_restart(
    profile: &Path,
    config: &Path,
    evidence: &OrdinaryReportEvidence,
) {
    let visit = ReportVisit::open(profile, config, evidence, "retrier");
    let request = visit.verify_save(evidence, "proved_absent");
    let consent = visit.resolve(evidence, &request);
    let unrelated = json!(Uuid::new_v4());
    assert!(
        visit
            .recovery(visit.child, &request, 3, Some(&unrelated))
            .unwrap()["kind"]
            == "unavailable"
    );
    assert!(visit.original_check(visit.child, &request).unwrap()["kind"] == "proved_absent");
    // Discard the first response. Only the original Check supplies this receipt.
    let _ = visit
        .recovery(visit.child, &request, 3, Some(&consent))
        .unwrap();
    let receipt = visit.original_check(visit.child, &request).unwrap();
    assert!(receipt["kind"] == "committed_original");
    assert!(
        visit
            .recovery(visit.child, &request, 3, Some(&consent))
            .unwrap()
            == receipt
    );
    assert!(visit.verify_save(evidence, "committed_original") == request);
    println!("\nKAREERO_REPORT_PROGRESS retrier recovered");
    reported_responses::record_later_offer(&visit, evidence);
    println!("\nKAREERO_REPORT_PROGRESS retrier responses");
    visit.finish_return(config, evidence, &request, "retrier");
    assert!(evidence.unrelated == unrelated_report_state(profile, config));
}

pub(crate) fn read_the_recovered_personal_report_after_restart(
    profile: &Path,
    config: &Path,
    evidence: &OrdinaryReportEvidence,
) {
    let before = accepted_campaign_mail::native_state(profile, config);
    let visit = ReportVisit::open(profile, config, evidence, "witness");
    let request = visit.verify_save(evidence, "committed_original");
    let receipt = visit.original_check(visit.child, &request).unwrap();
    assert!(visit.recovery(visit.child, &request, 3, None).unwrap() == receipt);
    println!("\nKAREERO_REPORT_PROGRESS witness committed");
    reported_responses::read_interview_and_offer(&visit, evidence);
    println!("\nKAREERO_REPORT_PROGRESS witness responses");
    visit.finish_return(config, evidence, &request, "witness");
    assert!(evidence.unrelated == unrelated_report_state(profile, config));
    assert!(before == accepted_campaign_mail::native_state(profile, config));
}
