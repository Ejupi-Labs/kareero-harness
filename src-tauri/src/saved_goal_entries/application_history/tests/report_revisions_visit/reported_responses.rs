//! Read and append through the same inputs and held History operations as the commands.
use super::super::super::report_responses::{
    check_response, offer_response, read_responses, save_response,
};
use super::*;
use crate::prior_application_history::ReportResponseRequest;

struct ResponseFixture {
    response: &'static str,
    day: Option<&'static str>,
    note: &'static str,
    sequence: i64,
}

const INTERVIEW: ResponseFixture = ResponseFixture {
    response: "interview",
    day: Some("2024-03-05"),
    note: "Synthetic invitation\nBring a sample.",
    sequence: 1,
};
const OFFER: ResponseFixture = ResponseFixture {
    response: "offer",
    day: None,
    note: "Synthetic follow-up.",
    sequence: 2,
};

impl ReportVisit {
    fn response_history(&self, child: Uuid, id: &Value) -> Result<Value, Unavailable> {
        let input: ReadReportResponsesInput = decode(json!({
            "child": child, "identity": id, "afterSequence": null,
        }))?;
        self.visit(child, |held, posting, _, selected| {
            read_responses(held, posting, selected, &input)
        })
    }

    fn response_offer(&self, child: Uuid, id: &Value) -> Result<Value, Unavailable> {
        let input: ReportResponseOfferInput = decode(json!({
            "child": child, "identity": id, "expectedRevision": 1,
        }))?;
        self.visit(child, |held, posting, original, selected| {
            offer_response(held, posting, original, selected, &input)
        })
    }

    fn response_submission(
        &self,
        child: Uuid,
        request: &Value,
        save: bool,
    ) -> Result<Value, Unavailable> {
        let _: ReportResponseSubmitInput = decode(json!({"child": child, "request": request}))?;
        let request: ReportResponseRequest = decode(request.clone())?;
        self.visit(child, |held, posting, original, selected| {
            if save {
                save_response(held, posting, original, selected, &request)
            } else {
                check_response(held, posting, selected, &request)
            }
        })
    }
}

fn request(original: &Value, id: &Value, fixture: &ResponseFixture) -> Value {
    json!({
        "reportId": original["report"]["reportId"], "originalRequestId": original["requestId"],
        "requestId": id, "expectedRevision": 1, "expectedSequence": fixture.sequence - 1,
        "response": fixture.response, "receivedOn": fixture.day, "note": fixture.note,
    })
}

fn assert_no_first_response(visit: &ReportVisit, evidence: &OrdinaryReportEvidence) {
    let first = &evidence.receipts[0];
    let page = visit
        .response_history(visit.child, &identity(first))
        .unwrap();
    assert!(
        page["posting"] == first["posting"]
            && page["reportId"] == first["report"]["reportId"]
            && page["originalRequestId"] == first["requestId"]
            && page["current"]["reportId"] == first["report"]["reportId"]
            && page["current"]["withdrawn"] == true
            && page["current"]["revision"] == 3
            && page["total"] == 0
            && page["entries"] == json!([])
            && page["continuation"].is_null(),
        "the earlier personal report acquired an unrelated response"
    );
}

fn second_timeline(
    visit: &ReportVisit,
    evidence: &OrdinaryReportEvidence,
    total: usize,
) -> Vec<Value> {
    let second = &evidence.receipts[1];
    assert!(
        second["report"]["reportedChannel"] == "email"
            && second["report"]["origin"] == "applicant_reported"
            && second["report"]["revision"] == 1
    );
    let page = visit
        .response_history(visit.child, &identity(second))
        .unwrap();
    let entries = page["entries"]
        .as_array()
        .expect("second report response entries");
    assert!(
        page.as_object().unwrap().len() == 7
            && page["posting"] == second["posting"]
            && page["reportId"] == second["report"]["reportId"]
            && page["originalRequestId"] == second["requestId"]
            && page["current"] == second["report"]
            && page["total"] == total
            && entries.len() == total
            && page["continuation"].is_null(),
        "the response list lost its original numbered report"
    );
    entries.clone()
}

fn verified_request(
    evidence: &OrdinaryReportEvidence,
    entry: &Value,
    fixture: &ResponseFixture,
) -> Value {
    let second = &evidence.receipts[1];
    assert_new_request(evidence, &entry["requestId"]);
    let recorded_time = entry["recordedAt"].as_str().expect("native response time");
    assert!(
        entry.as_object().unwrap().len() == 7
            && entry["sequence"] == fixture.sequence
            && entry["reportRevision"] == 1
            && entry["response"] == fixture.response
            && entry["receivedOn"] == json!(fixture.day)
            && entry["note"] == fixture.note
            && recorded_time.ends_with('Z')
            && time::OffsetDateTime::parse(
                recorded_time,
                &time::format_description::well_known::Rfc3339
            )
            .is_ok(),
        "the original response changed during recovery"
    );
    request(second, &entry["requestId"], fixture)
}

fn verify_receipt(evidence: &OrdinaryReportEvidence, entry: &Value, checked: &Value) {
    let second = &evidence.receipts[1];
    assert!(
        *checked
            == json!({
                "kind": "committed_response", "posting": second["posting"],
                "reportId": second["report"]["reportId"], "originalRequestId": second["requestId"],
                "entry": entry,
            }),
        "the exact Check did not recover the response"
    );
}

fn exact_check(
    visit: &ReportVisit,
    evidence: &OrdinaryReportEvidence,
    entry: &Value,
    fixture: &ResponseFixture,
) -> Value {
    let request = verified_request(evidence, entry, fixture);
    let checked = visit
        .response_submission(visit.child, &request, false)
        .unwrap();
    verify_receipt(evidence, entry, &checked);
    request
}

fn append(
    visit: &ReportVisit,
    evidence: &OrdinaryReportEvidence,
    fixture: &ResponseFixture,
) -> (Value, Value) {
    let second = &evidence.receipts[1];
    let id = identity(second);
    let offer = visit.response_offer(visit.child, &id).unwrap();
    assert!(
        offer.as_object().unwrap().len() == 5
            && offer["posting"] == second["posting"]
            && offer["identity"] == id
            && offer["expectedRevision"] == 1
            && offer["expectedSequence"] == fixture.sequence - 1,
        "the response offer failed to bind the second report"
    );
    assert_new_request(evidence, &offer["requestId"]);
    let request = request(second, &offer["requestId"], fixture);
    // Drop the Save acknowledgement, then Check the original frozen choice
    // without first recovering it from the response list.
    let _ = visit
        .response_submission(visit.child, &request, true)
        .unwrap();
    let checked = visit
        .response_submission(visit.child, &request, false)
        .unwrap();
    assert!(checked["kind"] == "committed_response");
    (request, checked)
}

pub(super) fn record_interview(visit: &ReportVisit, evidence: &OrdinaryReportEvidence) -> Value {
    let (submitted, checked) = append(visit, evidence, &INTERVIEW);
    let page = second_timeline(visit, evidence, 1);
    verify_receipt(evidence, &page[0], &checked);
    assert!(verified_request(evidence, &page[0], &INTERVIEW) == submitted);

    let first = &evidence.receipts[0];
    let mut crossed = submitted.clone();
    crossed["reportId"] = first["report"]["reportId"].clone();
    crossed["originalRequestId"] = first["requestId"].clone();
    let mut changed = submitted.clone();
    changed["note"] = json!("A different synthetic choice.");
    for rejected in [&changed, &crossed] {
        for save in [false, true] {
            assert!(
                visit
                    .response_submission(visit.child, rejected, save)
                    .unwrap()["kind"]
                    == "unavailable"
            );
        }
    }
    assert_no_first_response(visit, evidence);
    assert!(second_timeline(visit, evidence, 1) == page);
    submitted
}

pub(super) fn read_interview(visit: &ReportVisit, evidence: &OrdinaryReportEvidence) -> Value {
    assert_no_first_response(visit, evidence);
    let page = second_timeline(visit, evidence, 1);
    exact_check(visit, evidence, &page[0], &INTERVIEW)
}

pub(super) fn verify_namesake(
    visit: &ReportVisit,
    evidence: &OrdinaryReportEvidence,
    namesake: Uuid,
    request: &Value,
) {
    let id = identity(&evidence.receipts[1]);
    assert!(
        visit
            .response_submission(visit.child, request, false)
            .is_err()
    );
    assert!(visit.response_history(namesake, &id).is_err());
    assert!(visit.response_offer(namesake, &id).is_err());
    assert!(visit.response_submission(namesake, request, false).unwrap()["kind"] == "unavailable");
}

pub(super) fn record_later_offer(visit: &ReportVisit, evidence: &OrdinaryReportEvidence) {
    let before = second_timeline(visit, evidence, 1);
    let (submitted, checked) = append(visit, evidence, &OFFER);
    let after = second_timeline(visit, evidence, 2);
    assert!(after[0] == before[0] && after[0]["requestId"] != after[1]["requestId"]);
    verify_receipt(evidence, &after[1], &checked);
    assert!(verified_request(evidence, &after[1], &OFFER) == submitted);
}

pub(super) fn read_interview_and_offer(visit: &ReportVisit, evidence: &OrdinaryReportEvidence) {
    assert_no_first_response(visit, evidence);
    let page = second_timeline(visit, evidence, 2);
    assert!(page[0]["requestId"] != page[1]["requestId"]);
    assert!(page[0]["recordedAt"].as_str().unwrap() <= page[1]["recordedAt"].as_str().unwrap());
    let _ = exact_check(visit, evidence, &page[0], &INTERVIEW);
    let _ = exact_check(visit, evidence, &page[1], &OFFER);
}
