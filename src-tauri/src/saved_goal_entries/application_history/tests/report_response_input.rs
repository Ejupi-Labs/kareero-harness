use super::super::report_responses::{
    ReadReportResponsesInput, ReportResponseOfferInput, ReportResponseSubmitInput,
};
use serde_json::{Value, json};

const CHILD: &str = "11000000-0000-4000-8000-000000000001";
const REPORT: &str = "11000000-0000-4000-8000-000000000002";
const ORIGINAL: &str = "11000000-0000-4000-8000-000000000003";
const REQUEST: &str = "11000000-0000-4000-8000-000000000004";
const NIL: &str = "00000000-0000-0000-0000-000000000000";

fn identity() -> Value {
    json!({"reportId": REPORT, "originalRequestId": ORIGINAL})
}

fn submission() -> Value {
    json!({"child": CHILD, "request": {
        "reportId": REPORT,
        "originalRequestId": ORIGINAL,
        "requestId": REQUEST,
        "expectedRevision": 1,
        "expectedSequence": 0,
        "response": "interview",
        "receivedOn": "2024-02-29",
        "note": "Interview invitation\nBring a portfolio."
    }})
}

#[test]
fn response_read_and_offer_require_the_exact_child_identity_and_bounds() {
    let first = json!({"child": CHILD, "identity": identity(), "afterSequence": null});
    assert!(serde_json::from_value::<ReadReportResponsesInput>(first.clone()).is_ok());
    for next in [1, 21, 512] {
        let mut read = first.clone();
        read["afterSequence"] = json!(next);
        assert!(serde_json::from_value::<ReadReportResponsesInput>(read).is_ok());
    }
    for pointer in ["child", "afterSequence", "identity"] {
        let mut missing = first.clone();
        missing.as_object_mut().unwrap().remove(pointer);
        assert!(serde_json::from_value::<ReadReportResponsesInput>(missing).is_err());
    }
    for (field, invalid) in [
        ("child", json!(NIL)),
        ("afterSequence", json!(0)),
        ("afterSequence", json!(513)),
        ("afterSequence", json!(1.5)),
        ("entry", json!(CHILD)),
        ("goal", json!(REPORT)),
        (
            "identity",
            json!({"reportId": NIL, "originalRequestId": ORIGINAL}),
        ),
        (
            "identity",
            json!({"reportId": REPORT, "originalRequestId": ORIGINAL, "posting": REPORT}),
        ),
    ] {
        let mut read = first.clone();
        read[field] = invalid;
        assert!(serde_json::from_value::<ReadReportResponsesInput>(read).is_err());
    }

    let offer = json!({"child": CHILD, "identity": identity(), "expectedRevision": 1});
    assert!(serde_json::from_value::<ReportResponseOfferInput>(offer.clone()).is_ok());
    for (field, invalid) in [
        ("child", json!(NIL)),
        (
            "identity",
            json!({"reportId": REPORT, "originalRequestId": NIL}),
        ),
        ("expectedRevision", json!(0)),
        ("expectedRevision", json!(9_007_199_254_740_992_i64)),
        ("requestId", json!(REQUEST)),
        ("expectedSequence", json!(0)),
    ] {
        let mut offer = offer.clone();
        offer[field] = invalid;
        assert!(serde_json::from_value::<ReportResponseOfferInput>(offer).is_err());
    }
}

#[test]
fn response_save_and_check_share_one_closed_validated_request() {
    let valid = submission();
    assert!(serde_json::from_value::<ReportResponseSubmitInput>(valid.clone()).is_ok());
    for choice in ["reply", "interview", "offer", "rejection"] {
        let mut request = valid.clone();
        request["request"]["response"] = json!(choice);
        request["request"]["note"] = json!("");
        request["request"]["receivedOn"] = Value::Null;
        assert!(serde_json::from_value::<ReportResponseSubmitInput>(request).is_ok());
    }
    for (field, invalid) in [
        ("response", json!("verified")),
        ("requestId", json!(NIL)),
        ("expectedRevision", json!(0)),
        ("expectedSequence", json!(-1)),
        ("expectedSequence", json!(513)),
        ("expectedSequence", json!(0.5)),
        ("receivedOn", json!("2025-02-29")),
        ("receivedOn", json!("2024-2-29")),
        ("note", json!(" untrimmed")),
        ("note", json!("\u{0000} ignored")),
        ("note", json!("x".repeat(2001))),
        ("posting", json!(REPORT)),
        ("recordedAt", json!("2024-02-29T10:00:00Z")),
    ] {
        let mut request = valid.clone();
        request["request"][field] = invalid;
        assert!(serde_json::from_value::<ReportResponseSubmitInput>(request).is_err());
    }
    for field in ["receivedOn", "note"] {
        let mut request = valid.clone();
        request["request"].as_object_mut().unwrap().remove(field);
        assert!(serde_json::from_value::<ReportResponseSubmitInput>(request).is_err());
    }
    for invalid in [
        json!({"child": NIL, "request": valid["request"]}),
        json!({"entry": CHILD, "request": valid["request"]}),
        json!({"child": CHILD, "request": valid["request"], "owner": REPORT}),
    ] {
        assert!(serde_json::from_value::<ReportResponseSubmitInput>(invalid).is_err());
    }

    let mut invalid = valid;
    invalid["request"]["response"] = json!("Personal fixture note");
    let error = serde_json::from_value::<ReportResponseSubmitInput>(invalid)
        .err()
        .expect("invalid response");
    assert!(!error.to_string().contains("Personal fixture note"));
}
