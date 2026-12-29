use super::*;

fn personal_request(operation: &str, kind: &str) -> Value {
    json!({"request":{
        "operation":operation, "entry":Uuid::new_v4(), "evidence":Uuid::new_v4(),
        "kind":kind, "requestId":Uuid::new_v4(), "date":null, "report":1
    }})
}

#[test]
fn explicit_unknown_date_and_exact_fields_only_on_the_original_desktop() {
    for operation in ["save", "check"] {
        for kind in ["applied", "offer", "interview", "withdrawn"] {
            let input = personal_request(operation, kind);
            assert!(decode("main", &InvokeBody::Json(input.clone())).is_ok());
            assert!(decode("agent", &InvokeBody::Json(input.clone())).is_err());
            for field in [
                "date",
                "report",
                "requestId",
                "entry",
                "operation",
                "kind",
                "evidence",
            ] {
                let mut missing = input.clone();
                missing["request"].as_object_mut().unwrap().remove(field);
                assert!(decode("main", &InvokeBody::Json(missing)).is_err());
            }
            for (field, value) in [
                ("report", json!(0)),
                ("report", json!(65)),
                ("report", json!("1")),
                ("requestId", json!(Uuid::nil())),
                ("date", json!("2025-02-29")),
                ("date", json!("2024-2-29")),
                ("recordedAt", json!(0)),
                ("channel", json!("mail")),
                ("draft", json!({})),
                ("note", json!("")),
                ("kind", json!("accepted")),
                ("operation", json!("deliver")),
            ] {
                let mut changed = input.clone();
                changed["request"][field] = value;
                assert!(
                    decode("main", &InvokeBody::Json(changed)).is_err(),
                    "{field}"
                );
            }
            let mut dated = input;
            dated["request"]["date"] = json!("2024-02-29");
            assert_eq!(
                decode("main", &InvokeBody::Json(dated)).is_ok(),
                kind != "withdrawn"
            );
        }
    }
}

#[test]
fn a_history_read_requires_the_complete_bounded_draft_and_no_write_fields() {
    let entry = Uuid::new_v4();
    let evidence = Uuid::new_v4();
    for draft in [
        json!({"revision":1}),
        json!(true),
        json!(null),
        json!({"revision":"1"}),
        json!({"revision":1,"introduction":"x".repeat(4097),"document":{},"source":{},"savedAt":0}),
    ] {
        let body =
            json!({"request":{"operation":"read","entry":entry,"evidence":evidence,"draft":draft}});
        assert!(decode("main", &InvokeBody::Json(body)).is_err());
    }
    let mut extra = personal_request("save", "applied");
    extra["account"] = json!({});
    assert!(decode("main", &InvokeBody::Json(extra)).is_err());
    assert!(decode("main", &InvokeBody::Raw(vec![])).is_err());
}

#[test]
fn matching_an_application_never_reuses_another_report_or_synthesizes_a_destination() {
    let value = event_value(&Event {
        request: Uuid::new_v4(),
        position: 5,
        report: 3,
        kind: EventKind::Interview,
        date: Some("2026-03-19".to_owned()),
        recorded_at: 1774000000,
    });
    assert_eq!(
        value,
        json!({"position":5,"report":3,"kind":"interview","date":"2026-03-19","recordedAt":1774000000})
    );
}
