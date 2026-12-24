//! Both sides come from the same parsers as the independently authorized reads.
use super::*;
use crate::{
    company_source::observed_opening,
    greenhouse::{VerifyOutcome, VerifyRequest, observed_page},
};
use serde_json::json;

const BOARD: &str = "https://boards.greenhouse.io/alder/jobs/41";
const NAME: &str = "Alder Works";
const TITLE: &str = "Rail engineer";
const RAIL: &str = "https://alder.example/teams/rail/jobs/engineer";
const PORT: &str = "https://alder.example/teams/port/jobs/engineer";

fn employer(team: &str, registration: &str, board: &str) -> (CompanyObservation, CompanyJob) {
    let authority = format!("https://alder.example/teams/{team}");
    let page = format!("{authority}/jobs/engineer");
    let node = format!("{authority}#organization");
    let graph = json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "Organization", "@id": node, "name": NAME, "url": authority,
                "identifier": {
                    "@type": "PropertyValue", "propertyID": "Trade register", "value": registration
                }
            },
            {
                "@type": "JobPosting", "title": TITLE, "hiringOrganization": {"@id": node},
                "mainEntityOfPage": page, "url": board
            }
        ]
    });
    let body = format!(
        r#"<html><head><script type="application/ld+json">{graph}</script></head>
        <body><main><h1>{NAME}</h1><p>{TITLE}</p></main></body></html>"#
    );
    let (observed, claim) = observed_opening(body.as_bytes(), &page, 1_722_000_000).unwrap();
    (observed, claim.expect("one verified company job page"))
}

fn opening(
    source: &str,
    page: &str,
    name: &str,
    title: &str,
) -> (Box<PostingObservation>, ReportedPage) {
    let request = VerifyRequest {
        source_url: source.to_owned(),
        allowed_hosts: vec![
            url::Url::parse(source)
                .unwrap()
                .host_str()
                .unwrap()
                .to_owned(),
            "boards-api.greenhouse.io".into(),
        ],
    };
    let id: u64 = source.rsplit('/').next().unwrap().parse().unwrap();
    let raw = json!({
        "id": id, "title": title, "company_name": name, "absolute_url": page,
        "content": "<p>Maintain regional rail equipment.</p>"
    });
    let (result, proof) = observed_page(&serde_json::to_vec(&raw).unwrap(), &request);
    let VerifyOutcome::Verified(posting) = result else {
        panic!("official posting should be readable");
    };
    (
        posting,
        proof.expect("single employer page returned by the official posting"),
    )
}

#[test]
fn same_host_and_display_name_do_not_connect_another_company() {
    let (rail, rail_job) = employer("rail", "Synthetic 47", BOARD);
    let (port, port_job) = employer("port", "Synthetic 82", BOARD);
    let (posting, page) = opening(BOARD, RAIL, NAME, TITLE);
    let (namesake, other_page) = opening(BOARD, PORT, NAME, TITLE);
    let found = identify(&rail, &rail_job, &posting, &page).unwrap();
    assert_eq!(found.company_body_digest(), &rail.source_body_digest);
    assert_eq!(found.posting_response_digest(), posting.response_sha256);
    assert!(identify(&port, &port_job, &namesake, &other_page).is_some());
    assert!(identify(&rail, &rail_job, &namesake, &other_page).is_none());
    assert!(identify(&port, &port_job, &posting, &page).is_none());
    assert!(identify(&rail, &port_job, &posting, &page).is_none());
    assert!(identify(&rail, &rail_job, &posting, &other_page).is_none());
}

#[test]
fn independent_valid_reads_must_name_the_same_posting_in_both_directions() {
    let (company, job) = employer("rail", "Synthetic 47", BOARD);
    for (board, page, name, title) in [
        (
            "https://job-boards.greenhouse.io/alder/jobs/41",
            RAIL,
            NAME,
            TITLE,
        ),
        (
            "https://boards.greenhouse.io/another/jobs/41",
            RAIL,
            NAME,
            TITLE,
        ),
        (
            "https://boards.greenhouse.io/alder/jobs/42",
            RAIL,
            NAME,
            TITLE,
        ),
        (
            BOARD,
            "https://alder.example/teams/rail/jobs/other",
            NAME,
            TITLE,
        ),
        (BOARD, RAIL, "Other Alder Works", TITLE),
        (BOARD, RAIL, NAME, "Senior rail engineer"),
    ] {
        let (posting, page) = opening(board, page, name, title);
        assert!(identify(&company, &job, &posting, &page).is_none());
    }
}

#[test]
fn later_or_mutated_observations_cannot_borrow_the_first_match() {
    let (company, job) = employer("rail", "Synthetic 47", BOARD);
    let (posting, page) = opening(BOARD, RAIL, NAME, TITLE);
    let mut later = company.clone();
    later.observed_at += 1;
    assert!(identify(&later, &job, &posting, &page).is_none());
    let mut replaced = company.clone();
    replaced.source_body_digest[0] ^= 1;
    assert!(identify(&replaced, &job, &posting, &page).is_none());
    let mut crossed = company.clone();
    crossed.source_proof.organization_identifier = Some("Trade register: Synthetic 82".into());
    assert!(identify(&crossed, &job, &posting, &page).is_none());
    let mut changed = posting.clone();
    changed.content.push('.');
    assert!(identify(&company, &job, &changed, &page).is_none());
    let mut wrong = posting.clone();
    wrong.response_sha256 = "77".repeat(32);
    assert!(identify(&company, &job, &wrong, &page).is_none());
    assert!(identify(&company, &job, &posting, &page).is_some());
}

#[test]
fn an_equivalent_navigation_target_is_not_the_original_publisher_spelling() {
    assert!(canonical_page(RAIL));
    assert!(canonical_page("https://alder.example/"));
    for invalid in [
        "https://alder.example",
        "https://ALDER.example/jobs/41",
        "https://alder.example:443/jobs/41",
        "https://alder.example/jobs/41?",
        "https://alder.example/jobs/41#organization",
        "https://alder.example/jobs/../41",
        "https://alder.example/jobs/%34%31",
        "https://alder.example/jobs//41",
        "https://alder.example/jobs/41?lang=en",
        "https://@alder.example/jobs/41",
        "https://alder.example/jobs\\41",
        "http://alder.example/jobs/41",
        "https://alder.example./jobs/41",
        "https://127.0.0.1/jobs/41",
    ] {
        assert!(!canonical_page(invalid));
    }
}
