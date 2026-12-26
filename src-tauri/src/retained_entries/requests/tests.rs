use super::*;
use serde_json::{Value, json};

#[test]
fn retained_request_keeps_the_exact_renderer_envelope() {
    fn invoke_shape<T: serde::de::DeserializeOwned>(input: Value) -> T {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Invocation<T> {
            input: T,
        }
        serde_json::from_value::<Invocation<T>>(json!({ "input": input }))
            .unwrap()
            .input
    }
    let entry = Uuid::new_v4().to_string();
    let collection = Uuid::new_v4().to_string();
    let consent = Uuid::new_v4().to_string();
    let probe: EntryRequest = invoke_shape(json!({ "entry": entry }));
    assert_eq!(probe.entry, entry);
    let review: ReviewRequest = invoke_shape(json!({
        "entry": entry,
        "brief": {"terms":"water engineer","canton":"ZH","location":"physical","internshipOnly":false}
    }));
    assert_eq!(review.entry, entry);
    assert_eq!(review.brief.terms, "water engineer");
    assert_eq!(review.brief.canton.as_deref(), Some("ZH"));
    assert_eq!(review.brief.location, Some(SwissLocation::Physical));
    assert!(!review.brief.internship_only);
    let confirm: ConsentRequest = invoke_shape(json!({ "entry": entry, "consent": consent }));
    assert_eq!(
        (confirm.entry, confirm.consent),
        (entry.clone(), consent.clone())
    );
    let open: OpenRequest =
        invoke_shape(json!({ "entry": entry, "collection": collection, "originalRead": consent }));
    assert_eq!(
        (open.entry, open.collection, open.original_read),
        (entry, collection, consent)
    );
}

#[test]
fn retained_request_rejects_noncanonical_authority_and_missing_explicit_filters() {
    let entry = "10000000-0000-4000-8000-00000000000a";
    assert!(request_id(entry).is_ok());
    for id in [
        "10000000-0000-4000-8000-00000000000A",
        "1000000000004000800000000000000a",
        "10000000-0000-4000-7000-00000000000a",
        "10000000-0000-1000-8000-00000000000a",
    ] {
        assert!(request_id(id).is_err());
    }
    for unauthorized in ["profile", "goal", "route", "time", "receiver", "url"] {
        let mut input = json!({"entry":entry,"brief":{
            "terms":"water engineer","canton":null,"location":null,"internshipOnly":false
        }});
        input[unauthorized] = json!("synthetic");
        assert!(serde_json::from_value::<ReviewRequest>(input.clone()).is_err());
        input.as_object_mut().unwrap().remove(unauthorized);
        input["brief"][unauthorized] = json!("synthetic");
        assert!(serde_json::from_value::<ReviewRequest>(input).is_err());
    }
    for unavailable in ["canton", "location", "internshipOnly"] {
        let mut brief =
            json!({"terms":"water engineer","canton":null,"location":null,"internshipOnly":false});
        brief.as_object_mut().unwrap().remove(unavailable);
        assert!(serde_json::from_value::<BriefRequest>(brief).is_err());
    }
}

#[test]
fn retained_review_uses_the_canonical_outbound_fields_and_keeps_location_local() {
    let brief = ReviewedBrief::new(
        " water + engineer ",
        Some("ZH"),
        Some(SwissLocation::Physical),
        true,
    )
    .unwrap();
    let collection = Uuid::new_v4();
    let consent = Uuid::new_v4();
    assert_eq!(
        serde_json::to_value(ReviewReply::new(collection, consent, brief)).unwrap(),
        json!({
            "collection": collection, "consent": consent,
            "brief": {"terms":"water + engineer","canton":"ZH","location":"physical","internshipOnly":true},
            "fields": [{"name":"q","value":"water + engineer"},{"name":"limit","value":"5"},
                       {"name":"region","value":"ZH"},{"name":"engagement","value":"internship"}]
        })
    );
}
