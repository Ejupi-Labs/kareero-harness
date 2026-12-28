use super::*;
use serde_json::json;

#[test]
fn readiness_wire_requires_the_exact_saved_identity_and_closed_reply() {
    let identity = Uuid::new_v4();
    let generation = Uuid::parse_str("abcd1234-1234-4123-a123-123456789abc").unwrap();
    let wire = json!({"version":1,"connectionId":identity,"generation":generation});
    assert!(serde_json::from_value::<Input>(json!([1, identity, generation])).is_err());
    let input: Input = serde_json::from_value(wire.clone()).unwrap();
    assert!(input.supported_version());
    assert_eq!(
        serde_json::to_value(Reply::new(input, Status::Unavailable)).unwrap(),
        json!({"version":1,"connectionId":identity,"generation":generation,"status":"unavailable"}),
    );
    for field in [
        "port",
        "url",
        "model",
        "applicant",
        "headers",
        "proof",
        "payload",
    ] {
        let mut malformed = wire.clone();
        malformed[field] = Value::Null;
        assert!(serde_json::from_value::<Input>(malformed).is_err());
    }
    for value in [
        json!(null),
        json!("not-an-id"),
        json!(generation.to_string().to_uppercase()),
    ] {
        let mut malformed = wire.clone();
        malformed["generation"] = value;
        assert!(serde_json::from_value::<Input>(malformed).is_err());
    }
    let mut retired = wire;
    retired["version"] = json!(2);
    let retired: Input = serde_json::from_value(retired).unwrap();
    assert!(!retired.supported_version());
}
