use super::*;
use serde_json::json;

fn id(number: u128) -> Uuid {
    Uuid::from_u128(number)
}

fn today() -> Date {
    Date::parse("2026-12-27").unwrap()
}

fn company() -> CompanyEvidence {
    CompanyEvidence {
        association: id(2),
        label: "Alder Works".into(),
        official: None,
    }
}

fn save(history: &mut GoalHistory, request: u128, change: serde_json::Value) -> Preview {
    let preview = history.preview(
        id(2), id(request), 1_798_329_600 + request as i64, today(),
        Change::decode(&change.to_string()).unwrap(), &[company()], request == 3,
    ).unwrap();
    history.apply(preview.event.clone()).unwrap();
    preview
}

fn personal(team: Option<&str>) -> serde_json::Value {
    json!({"kind":"personal","description":"An attributed account","sourceType":"Interview",
        "url":"https://example.org/account","quote":"Literal \n evidence · 𝄞",
        "accessed":"2026-12-27","published":null,"team":team})
}

#[test]
fn wire_rejects_unscoped_or_malformed_input_and_keeps_literal_unicode() {
    for input in [
        json!({"kind":"criteria","criteria":[[null,"Shift",null,1]]}),
        json!({"kind":"criteria","criteria":[{"text":"Shift","team":null,"importance":true}]}),
        json!({"kind":"withdraw","judgment":id(9),"company":id(2)}),
        json!({"kind":"add","criterion":id(3),"direction":"supports","source":{"kind":"official","digest":"mine"}}),
    ] {
        assert!(Change::decode(&input.to_string()).is_err());
    }
    for url in ["http://example.org/a","https://127.0.0.1/a","https://[::1]/a",
        "https://10.2.3.4/a","https://user@example.org/a","https://example.org/a?q=x",
        "https://example.org/a#x","https://example.local/a","https://localhost/a"]
    {
        let mut source = personal(None);
        source["url"] = json!(url);
        assert!(Change::decode(&json!({"kind":"add","criterion":id(3),"direction":"supports","source":source}).to_string()).is_err());
    }
    assert!(Date::parse("2026-02-29").is_err());
    assert!(Date::parse("2024-02-29").is_ok());
    let source = personal(None);
    let change = Change::decode(&json!({"kind":"add","criterion":id(3),"direction":"supports","source":source}).to_string()).unwrap();
    assert!(serde_json::to_string(&change).unwrap().contains("Literal \\n evidence · 𝄞"));
}

#[test]
fn preserves_the_exact_scope_and_counts_each_priority_once() {
    let mut history = GoalHistory::replay(id(1), &[]).unwrap();
    let first = save(&mut history, 3, json!({"kind":"criteria","criteria":[
        {"text":"Predictable shifts","team":"Platform","importance":3},
        {"text":"Remote","team":null,"importance":2},
        {"text":"Training","team":null,"importance":1},
        {"text":"Nearby","team":null,"importance":2}
    ]}));
    assert!(first.first_save);
    assert_eq!(first.assessment.attention, None);
    let ids: Vec<_> = first.assessment.criteria.iter().map(|row| row.criterion.id).collect();
    let original = history.clone();
    assert!(history.preview(id(2), id(4), 1_798_329_604, today(),
        Change::decode(&json!({"kind":"add","criterion":ids[0],"direction":"supports","source":personal(None)}).to_string()).unwrap(),
        &[company()], false).is_err());
    assert_eq!(history.assessment(id(2), &[company()]).unwrap(), original.assessment(id(2), &[company()]).unwrap());

    for (request, index, direction, team) in [(4,0,"supports",Some("Platform")),
        (5,0,"supports",Some("Platform")),(6,1,"opposes",None),(7,2,"supports",None),(8,2,"opposes",None)]
    {
        save(&mut history, request, json!({"kind":"add","criterion":ids[index],
            "direction":direction,"source":personal(team)}));
    }
    let scored = history.assessment(id(2), &[company()]).unwrap();
    assert_eq!((scored.components.favorable,scored.components.contrary,
                scored.components.conflicting,scored.components.unknown,scored.attention),
                (3,2,1,2,Some(1)));
    let next = save(&mut history, 9, json!({"kind":"criteria","criteria":[
        {"id":ids[0],"text":"Predictable shifts","team":"Platform","importance":3},
        {"id":ids[1],"text":"Remote","team":null,"importance":3},
        {"id":ids[2],"text":"Training","team":null,"importance":1},
        {"id":ids[3],"text":"Nearby","team":null,"importance":2}
    ]}));
    assert_eq!(next.assessment.attention, Some(0));
    assert_eq!(history.historical(id(2), id(8)).unwrap().attention, Some(1));
    assert!(history.apply(next.event.clone()).is_err());
    assert!(GoalHistory::replay(id(99), &[next.event]).is_err());
}
