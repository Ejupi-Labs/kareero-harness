use super::*;
use serde_json::json;

const SOURCE: &str = "https://boards.greenhouse.io/synthetic/jobs/123";
const OTHER_BOARD: &str = "https://job-boards.greenhouse.io/synthetic/jobs/123";
const PAGE: &str = "https://careers.example.org/jobs/rail-engineer";
const BODY: &str = r#"{"id":123,"title":"Rail engineer","company_name":"Synthetic Rail Cooperative","location":{"name":"Utrecht"},"content":"<p>Synthetic posting</p> mailto:opening@example.org","absolute_url":"https://careers.example.org/jobs/rail-engineer"}"#;

fn request(source: &str) -> VerifyRequest {
    VerifyRequest {
        source_url: source.to_owned(),
        allowed_hosts: vec![
            "boards.greenhouse.io".into(),
            "job-boards.greenhouse.io".into(),
            API_HOST.into(),
        ],
    }
}

fn posting(outcome: VerifyOutcome) -> Box<PostingObservation> {
    let VerifyOutcome::Verified(posting) = outcome else {
        panic!("ordinary Greenhouse verification must still succeed");
    };
    posting
}

fn assert_ordinary_unchanged(bytes: &[u8], request: &VerifyRequest, actual: VerifyOutcome) {
    let target = target(request).ok().unwrap();
    let expected = posting(parse(bytes, &target));
    assert_eq!(
        serde_json::to_value(posting(actual)).unwrap(),
        serde_json::to_value(expected).unwrap()
    );
}

#[test]
fn the_literal_reverse_page_matches_only_its_exact_official_observation() {
    let selected = request(SOURCE);
    let (observed, proof) = observed_page(BODY.as_bytes(), &selected);
    let observed = posting(observed);
    let proof = proof.expect("the exact official response has one canonical reverse page");
    assert_eq!(observed.reported_posting_url.as_deref(), Some(PAGE));
    assert!(proof.matches(&observed));

    let mutations: [fn(&mut PostingObservation); 11] = [
        |posting| posting.source_url = OTHER_BOARD.into(),
        |posting| posting.api_url.push('/'),
        |posting| posting.tenant = "other-tenant".into(),
        |posting| posting.posting_id = "124".into(),
        |posting| posting.title.push_str(" II"),
        |posting| posting.company_name = Some("Other Synthetic Company".into()),
        |posting| posting.location = None,
        |posting| posting.content.push(' '),
        |posting| posting.response_sha256.clear(),
        |posting| posting.contact_hints[0].start += 1,
        |posting| posting.reported_posting_url = None,
    ];
    for mutate in mutations {
        let mut changed = observed.as_ref().clone();
        mutate(&mut changed);
        assert!(!proof.matches(&changed));
    }

    let (other, other_proof) = observed_page(BODY.as_bytes(), &request(OTHER_BOARD));
    let other = posting(other);
    let other_proof = other_proof.expect("the other supported board is also canonical");
    assert!(!proof.matches(&other));
    assert!(!other_proof.matches(&observed));
    assert!(other_proof.matches(&other));

    let different_bytes = format!("{BODY}\n");
    let (changed, _) = observed_page(different_bytes.as_bytes(), &selected);
    let changed = posting(changed);
    assert_eq!(changed.content, observed.content);
    assert!(!proof.matches(&changed));
}

#[test]
fn an_optional_proof_never_changes_an_ordinary_result_on_unsupported_or_ambiguous_evidence() {
    let selected = request(SOURCE);
    let original: Value = serde_json::from_str(BODY).unwrap();
    for reverse in [
        Value::Null,
        json!(["https://careers.example.org/jobs/rail-engineer"]),
        json!("http://careers.example.org/jobs/rail-engineer"),
        json!("https://CAREERS.example.org/jobs/rail-engineer"),
        json!("https://careers.example.org:443/jobs/rail-engineer"),
        json!("https://careers.example.org/jobs/../rail-engineer"),
        json!("https://careers.example.org/jobs%2Frail-engineer"),
        json!("https://careers.example.org/jobs/rail-engineer?campaign=synthetic"),
        json!("https://careers.example.org/jobs/rail-engineer#details"),
    ] {
        let mut body = original.clone();
        body["absolute_url"] = reverse;
        let bytes = serde_json::to_vec(&body).unwrap();
        let (ordinary, proof) = observed_page(&bytes, &selected);
        assert!(proof.is_none());
        assert_ordinary_unchanged(&bytes, &selected, ordinary);
    }

    for (field, invalid) in [
        ("company_name", Value::Null),
        ("company_name", json!(["Synthetic Rail Cooperative"])),
        ("company_name", json!(" Synthetic Rail Cooperative")),
        ("title", json!("Rail\nengineer")),
    ] {
        let mut body = original.clone();
        body[field] = invalid;
        let bytes = serde_json::to_vec(&body).unwrap();
        let (ordinary, proof) = observed_page(&bytes, &selected);
        assert!(proof.is_none());
        assert_ordinary_unchanged(&bytes, &selected, ordinary);
    }

    for extra in [
        r#""absolute_url":"https://careers.example.org/other","#,
        r#""company_name":"Other Synthetic Company","#,
        r#""metadata":{"literal":"first","literal":"second"},"#,
    ] {
        let duplicate = format!("{{{extra}{}", &BODY[1..]);
        let (ordinary, proof) = observed_page(duplicate.as_bytes(), &selected);
        assert!(proof.is_none());
        assert_ordinary_unchanged(duplicate.as_bytes(), &selected, ordinary);
    }
}

#[test]
fn optional_proof_qualifies_the_exact_input_spelling_but_grants_no_host_approval() {
    assert!(canonical_job(SOURCE));
    assert!(canonical_job(OTHER_BOARD));
    for alias in [
        "https://BOARDS.greenhouse.io/synthetic/jobs/123",
        "https://boards.greenhouse.io:443/synthetic/jobs/123",
        "https://boards.greenhouse.io/earlier/../synthetic/jobs/123",
        "  https://boards.greenhouse.io/synthetic/jobs/123",
    ] {
        assert!(!canonical_job(alias));
        let alias = request(alias);
        let (ordinary, proof) = observed_page(BODY.as_bytes(), &alias);
        assert!(proof.is_none());
        assert_ordinary_unchanged(BODY.as_bytes(), &alias, ordinary);
    }
    for source in [
        "https://boards.greenhouse.io/synthetic",
        "https://boards.greenhouse.io/synthetic/jobs/0123",
        "https://boards.greenhouse.io/synthetic/jobs/123#details",
        "https://boards.greenhouse.io.example.org/synthetic/jobs/123",
    ] {
        assert!(!canonical_job(source));
    }

    let mut denied = request(SOURCE);
    denied.allowed_hosts.retain(|host| host != API_HOST);
    assert!(matches!(
        observed_page(BODY.as_bytes(), &denied),
        (VerifyOutcome::Refused, None)
    ));
    assert!(matches!(
        observed_page(
            BODY.as_bytes(),
            &request("https://boards.greenhouse.io/synthetic/jobs/124")
        ),
        (VerifyOutcome::InvalidResponse, None)
    ));
}
