//! Exercise the existing report commands from a new native History owner.
use super::super::report_changes::{check_change, offer_change, review_changes, save_change};
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::FirstApplicantAuthority,
    prior_application_history::{ReportChangeRequest, ReportRequest},
};
use serde_json::json;

const CHANNEL: &str = "employer_website";
const DATE: &str = "2024-03-01";

struct ReportVisit {
    entries: Entries,
    caller: Caller,
    authority: FirstApplicantAuthority,
    child: Uuid,
}

fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, Unavailable> {
    serde_json::from_value(value).map_err(|_| Unavailable)
}

impl ReportVisit {
    fn open(profile: &Path, config: &Path, evidence: &OrdinaryReportEvidence, role: &str) -> Self {
        let row = ShortlistRow {
            campaign_id: evidence.campaign,
            assessment_id: evidence.assessment,
        };
        let (entries, caller, authority, child) =
            report_entry(profile, config, evidence.goal, row, role);
        Self {
            entries,
            caller,
            authority,
            child,
        }
    }

    fn visit(
        &self,
        child: Uuid,
        callback: impl FnOnce(
            &HeldSavedGoal<'_>,
            &OwnedPosting,
            &OriginalPosting,
            &dyn HeldApplicantSelection,
        ) -> Result<String, Unavailable>,
    ) -> Result<Value, Unavailable> {
        let body = route_checks::few_in_each_answer_unless_refused(|| {
            self.entries.with_original_history_authority(
                &self.caller,
                child,
                &self.authority,
                callback,
            )
        })?;
        serde_json::from_str(&body).map_err(|_| Unavailable)
    }

    fn projection(&self, child: Uuid) -> Value {
        self.visit(child, read_personal_report)
            .expect("personal application projection")
    }

    fn original_check(&self, child: Uuid, request: &Value) -> Result<Value, Unavailable> {
        let request: ReportRequest = decode(request.clone())?;
        self.visit(child, |held, posting, _, selected| {
            check_personal_report(held, posting, selected, &request)
        })
    }

    fn history(&self, child: Uuid, identity: &Value) -> Result<Value, Unavailable> {
        let input: ReadChangesInput =
            decode(json!({"entry":child,"identity":identity,"afterRevision":null}))?;
        self.visit(child, |held, posting, original, selected| {
            review_changes(held, posting, original, selected, &input)
        })
    }

    fn offer(&self, identity: &Value, revision: i64, action: &str) -> Result<Value, Unavailable> {
        let input: ChangeOfferInput = decode(
            json!({"entry":self.child,"identity":identity,"expectedRevision":revision,"action":action}),
        )?;
        self.visit(self.child, |held, posting, original, selected| {
            offer_change(held, posting, original, selected, &input)
        })
    }

    fn change(&self, child: Uuid, request: &Value, save: bool) -> Result<Value, Unavailable> {
        // The ordinary command envelope validates the same request and child
        // before the test calls its held implementation.
        let _: ChangeRequestInput = decode(json!({"entry":child,"request":request}))?;
        let request: ReportChangeRequest = decode(request.clone())?;
        self.visit(child, |held, posting, original, selected| {
            if save {
                save_change(held, posting, original, selected, &request)
            } else {
                check_change(held, posting, selected, &request)
            }
        })
    }

    fn namesake(&self, evidence: &OrdinaryReportEvidence) -> Uuid {
        assert!(evidence.assessment != evidence.namesake_assessment);
        let direct = self
            .entries
            .return_to_saved_goal(&self.caller, self.child, &self.authority)
            .unwrap();
        self.open_namesake_from(direct, evidence)
    }

    fn open_namesake_from(&self, direct: Uuid, evidence: &OrdinaryReportEvidence) -> Uuid {
        self.entries
            .open_application_history(
                &self.caller,
                direct,
                ShortlistRow {
                    campaign_id: evidence.campaign,
                    assessment_id: evidence.namesake_assessment,
                },
                &self.authority,
            )
            .unwrap()
    }
}

fn identity(original: &Value) -> Value {
    json!({"reportId":original["report"]["reportId"],"originalRequestId":original["requestId"]})
}

fn correction(identity: &Value, request_id: &Value) -> Value {
    json!({"reportId":identity["reportId"],"originalRequestId":identity["originalRequestId"],
        "requestId":request_id,"expectedRevision":1,"action":"correct","reportedChannel":CHANNEL,"applicationDate":DATE})
}

fn withdrawal(identity: &Value, request_id: &Value) -> Value {
    json!({"reportId":identity["reportId"],"originalRequestId":identity["originalRequestId"],
        "requestId":request_id,"expectedRevision":2,"action":"withdraw"})
}

fn assert_new_request(evidence: &OrdinaryReportEvidence, request_id: &Value) {
    let request_id: Uuid = decode(request_id.clone()).expect("native change request identity");
    assert!(!request_id.is_nil());
    assert!(
        evidence
            .requests
            .iter()
            .all(|request| request["requestId"] != json!(request_id))
    );
}

fn verify_offer(offer: &Value, original: &Value, id: &Value, revision: i64, action: &str) {
    assert!(
        offer["posting"] == original["posting"]
            && offer["identity"] == *id
            && offer["expectedRevision"] == revision
            && offer["action"] == action
    );
}

fn verify_chain<'a>(
    chain: &'a Value,
    original: &Value,
    revisions: usize,
    allowed: bool,
) -> &'a [Value] {
    assert!(
        chain["posting"] == original["posting"]
            && chain["reportId"] == original["report"]["reportId"]
            && chain["originalRequestId"] == original["requestId"]
            && chain["continuation"].is_null()
            && chain["changeAllowed"] == allowed
    );
    let entries = chain["entries"]
        .as_array()
        .expect("attributable revision entries");
    assert!(entries.len() == revisions);
    assert!(
        entries[0]
            == json!({"requestId":original["requestId"],"action":"recorded","report":original["report"]})
    );
    assert!(chain["current"] == entries.last().unwrap()["report"]);
    entries
}

fn verify_originals(visit: &ReportVisit, evidence: &OrdinaryReportEvidence, first_current: &Value) {
    assert!(evidence.requests.len() == 2 && evidence.receipts.len() == 2);
    let projection = visit.projection(visit.child);
    let reports = projection["reports"]
        .as_array()
        .expect("current personal reports");
    let originals = projection["originals"]
        .as_array()
        .expect("retained original receipts");
    assert!(projection["kind"] == "available" && reports.len() == 2 && originals.len() == 2);
    assert!(reports.contains(first_current) && reports.contains(&evidence.receipts[1]["report"]));
    assert!(
        evidence.receipts[0]["report"]["reportId"] != evidence.receipts[1]["report"]["reportId"]
    );
    for (number, ((request, receipt), retained)) in evidence
        .requests
        .iter()
        .zip(&evidence.receipts)
        .zip(originals)
        .enumerate()
    {
        assert!(
            receipt["kind"] == "committed_original"
                && receipt["requestId"] == request["requestId"]
                && receipt["posting"] == projection["posting"]
                && receipt["report"]["revision"] == 1
                && receipt["report"]["reportedChannel"] == request["reportedChannel"]
                && receipt["report"]["applicationDate"] == request["applicationDate"]
                && receipt["report"]["withdrawn"] == false
        );
        assert!(
            retained["receipt"] == *receipt
                && retained["requestId"] == request["requestId"]
                && retained["saveNumber"] == number + 1
                && retained["state"] == "committed_original"
                && retained["reportedChannel"] == request["reportedChannel"]
                && retained["applicationDate"] == request["applicationDate"]
        );
        assert!(visit.original_check(visit.child, request).unwrap() == *receipt);
    }
    let neighbor = &evidence.receipts[1];
    let history = visit.history(visit.child, &identity(neighbor)).unwrap();
    verify_chain(&history, neighbor, 1, true);
}

fn verify_change_entry(
    entry: &Value,
    original: &Value,
    previous: &Value,
    revision: i64,
    action: &str,
) {
    let report = &entry["report"];
    assert!(
        entry["action"] == action
            && report["revision"] == revision
            && report["reportId"] == original["report"]["reportId"]
            && report["origin"] == original["report"]["origin"]
            && report["reportedChannel"] == CHANNEL
            && report["applicationDate"] == DATE
            && report["savedAt"] == original["report"]["savedAt"]
            && report["withdrawn"] == (action == "withdrawn")
    );
    assert!(report["changedAt"].as_str().unwrap() >= previous["changedAt"].as_str().unwrap());
}

fn expected_change(original: &Value, request: &Value, entry: &Value) -> Value {
    assert!(entry["requestId"] == request["requestId"]);
    json!({"kind":"committed_change","requestId":request["requestId"],
        "originalRequestId":original["requestId"],"posting":original["posting"],
        "action":request["action"],"report":entry["report"]})
}

fn verify_terminal(visit: &ReportVisit, id: &Value) {
    assert!(visit.offer(id, 3, "correct").is_err());
    assert!(visit.offer(id, 3, "withdraw").is_err());
}

fn verify_namesake(
    visit: &ReportVisit,
    evidence: &OrdinaryReportEvidence,
    changes: [&Value; 2],
    response: &Value,
    role: &str,
) {
    assert_campaign_email(
        &visit.entries,
        &visit.caller,
        &visit.authority,
        visit.child,
        &evidence.receipts[0]["posting"],
        Some(evidence.campaign_attempt),
    );
    println!("\nKAREERO_REPORT_PROGRESS {role} original_email");
    let namesake = visit.namesake(evidence);
    let other = visit.projection(namesake);
    assert_empty_namesake(&evidence.receipts[0]["posting"], &other);
    assert_campaign_email(
        &visit.entries,
        &visit.caller,
        &visit.authority,
        namesake,
        &other["posting"],
        None,
    );
    println!("\nKAREERO_REPORT_PROGRESS {role} sibling_email");
    for (request, receipt) in evidence.requests.iter().zip(&evidence.receipts) {
        assert!(visit.original_check(namesake, request).unwrap()["kind"] == "unavailable");
        assert!(visit.history(namesake, &identity(receipt)).is_err());
    }
    for request in changes {
        assert!(visit.change(namesake, request, false).unwrap()["kind"] == "unavailable");
    }
    reported_responses::verify_namesake(visit, evidence, namesake, response);
}

pub(crate) fn change_ordinary_reports(
    profile: &Path,
    config: &Path,
    evidence: &OrdinaryReportEvidence,
) {
    let visit = ReportVisit::open(profile, config, evidence, "editor");
    let original = &evidence.receipts[0];
    let id = identity(original);
    verify_originals(&visit, evidence, &original["report"]);
    let chain = visit.history(visit.child, &id).unwrap();
    verify_chain(&chain, original, 1, true);
    println!("\nKAREERO_REPORT_PROGRESS editor originals");

    let offer = visit.offer(&id, 1, "correct").unwrap();
    verify_offer(&offer, original, &id, 1, "correct");
    assert_new_request(evidence, &offer["requestId"]);
    let corrected = correction(&id, &offer["requestId"]);
    println!("\nKAREERO_REPORT_PROGRESS editor correction_offer");
    let _ = visit.change(visit.child, &corrected, true).unwrap();
    println!("\nKAREERO_REPORT_PROGRESS editor correction_save");
    let correction_receipt = visit.change(visit.child, &corrected, false).unwrap();
    let chain = visit.history(visit.child, &id).unwrap();
    let entries = verify_chain(&chain, original, 2, true);
    verify_change_entry(&entries[1], original, &original["report"], 2, "corrected");
    assert!(correction_receipt == expected_change(original, &corrected, &entries[1]));
    verify_originals(&visit, evidence, &correction_receipt["report"]);
    for (field, changed) in [
        ("reportedChannel", json!("other")),
        ("applicationDate", json!("2024-03-02")),
        (
            "reportId",
            evidence.receipts[1]["report"]["reportId"].clone(),
        ),
        (
            "originalRequestId",
            evidence.receipts[1]["requestId"].clone(),
        ),
    ] {
        let mut altered = corrected.clone();
        altered[field] = changed;
        assert!(visit.change(visit.child, &altered, false).unwrap()["kind"] == "unavailable");
    }
    println!("\nKAREERO_REPORT_PROGRESS editor correction_check");

    let offer = visit.offer(&id, 2, "withdraw").unwrap();
    verify_offer(&offer, original, &id, 2, "withdraw");
    assert_new_request(evidence, &offer["requestId"]);
    assert!(offer["requestId"] != corrected["requestId"]);
    let withdrawn = withdrawal(&id, &offer["requestId"]);
    println!("\nKAREERO_REPORT_PROGRESS editor withdrawal_offer");
    let _ = visit.change(visit.child, &withdrawn, true).unwrap();
    let withdrawal_receipt = visit.change(visit.child, &withdrawn, false).unwrap();
    let chain = visit.history(visit.child, &id).unwrap();
    let entries = verify_chain(&chain, original, 3, false);
    assert!(expected_change(original, &corrected, &entries[1]) == correction_receipt);
    verify_change_entry(
        &entries[2],
        original,
        &correction_receipt["report"],
        3,
        "withdrawn",
    );
    assert!(withdrawal_receipt == expected_change(original, &withdrawn, &entries[2]));
    verify_terminal(&visit, &id);
    verify_originals(&visit, evidence, &withdrawal_receipt["report"]);
    println!("\nKAREERO_REPORT_PROGRESS editor withdrawal_check");
    assert!(visit.change(visit.child, &corrected, false).unwrap() == correction_receipt);
    println!("\nKAREERO_REPORT_PROGRESS editor earlier_correction");
    let response = reported_responses::record_interview(&visit, evidence);
    println!("\nKAREERO_REPORT_PROGRESS editor responses");
    verify_namesake(
        &visit,
        evidence,
        [&corrected, &withdrawn],
        &response,
        "editor",
    );
    println!("\nKAREERO_REPORT_PROGRESS editor namesake");
    assert!(evidence.unrelated == unrelated_report_state(profile, config));
    println!("\nKAREERO_REPORT_PROGRESS editor unrelated");
}

pub(crate) fn verify_ordinary_report_changes(
    profile: &Path,
    config: &Path,
    evidence: &OrdinaryReportEvidence,
) {
    let before = accepted_campaign_mail::native_state(profile, config);
    let visit = ReportVisit::open(profile, config, evidence, "verifier");
    let original = &evidence.receipts[0];
    let id = identity(original);
    let chain = visit.history(visit.child, &id).unwrap();
    let entries = verify_chain(&chain, original, 3, false);
    verify_change_entry(&entries[1], original, &original["report"], 2, "corrected");
    verify_change_entry(&entries[2], original, &entries[1]["report"], 3, "withdrawn");
    assert_new_request(evidence, &entries[1]["requestId"]);
    assert_new_request(evidence, &entries[2]["requestId"]);
    assert!(entries[1]["requestId"] != entries[2]["requestId"]);
    // The immutable writer handoff contains the original requests only. The
    // two new request identities are recovered from their attributable chain.
    let corrected = correction(&id, &entries[1]["requestId"]);
    let withdrawn = withdrawal(&id, &entries[2]["requestId"]);
    println!("\nKAREERO_REPORT_PROGRESS verifier chain");
    assert!(
        visit.change(visit.child, &corrected, false).unwrap()
            == expected_change(original, &corrected, &entries[1])
    );
    println!("\nKAREERO_REPORT_PROGRESS verifier correction_check");
    assert!(
        visit.change(visit.child, &withdrawn, false).unwrap()
            == expected_change(original, &withdrawn, &entries[2])
    );
    println!("\nKAREERO_REPORT_PROGRESS verifier withdrawal_check");
    verify_terminal(&visit, &id);
    verify_originals(&visit, evidence, &entries[2]["report"]);
    println!("\nKAREERO_REPORT_PROGRESS verifier originals");
    let response = reported_responses::read_interview(&visit, evidence);
    println!("\nKAREERO_REPORT_PROGRESS verifier responses");
    verify_namesake(
        &visit,
        evidence,
        [&corrected, &withdrawn],
        &response,
        "verifier",
    );
    println!("\nKAREERO_REPORT_PROGRESS verifier namesake");
    assert!(evidence.unrelated == unrelated_report_state(profile, config));
    assert!(before == accepted_campaign_mail::native_state(profile, config));
    println!("\nKAREERO_REPORT_PROGRESS verifier unrelated");
}

mod interrupted_report;
pub(crate) use interrupted_report::{
    read_the_recovered_personal_report_after_restart,
    resolve_the_interrupted_personal_report_after_restart, retain_the_interrupted_personal_report,
    retry_the_verified_personal_report_after_restart,
};
mod reported_responses;
