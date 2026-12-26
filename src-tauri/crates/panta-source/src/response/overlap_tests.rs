use super::{LeadPosition, ProviderFailure, RepeatOrigin, Response, SearchPage};
use crate::ReviewedBrief;
use serde_json::{Value, json};
use time::macros::datetime;

fn page(offset: u16, next: Option<u16>, jobs: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "count": null,
        "page_count": jobs.len(),
        "limit": 5,
        "offset": offset,
        "has_more": next.is_some(),
        "next_offset": next,
        "snapshot_at": "2026-11-30T12:15:12Z",
        "query": "synthetic engineer",
        "interpreted_terms": ["synthetic", "engineer"],
        "query_truncated": false,
        "jobs": jobs,
    }))
    .unwrap()
}

fn job(id: &str, enabled: Option<bool>) -> Value {
    json!({
        "id": id, "title": "Synthetic role", "location_class": "physical_ch",
        "source_enabled": enabled, "source_url": "https://example.invalid/original",
    })
}

fn unidentified(id: &str) -> Value {
    let mut row = job(id, Some(true));
    row.as_object_mut().unwrap().remove("title");
    row
}

fn reply(body: &[u8]) -> Response<'_> {
    Response {
        status: 200,
        content_type: Some("application/json"),
        retry_after: None,
        received_at: datetime!(2026-12-01 09:00:00 UTC),
        body,
    }
}

fn first(jobs: Vec<Value>) -> SearchPage {
    ReviewedBrief::new("synthetic engineer", None, None, false)
        .unwrap()
        .read_first_page(&reply(&page(0, Some(7), jobs)))
        .unwrap()
}

#[test]
fn second_observation_keeps_the_original_and_never_opens_a_third_page() {
    let original = first(vec![job("a", Some(true))]);
    let mut revised = job("a", Some(true));
    revised["title"] = json!("Another observed title");
    revised["source_url"] = json!("https://example.invalid/later");
    let later_body = page(7, Some(14), vec![revised, job("b", Some(true))]);
    let mut repeats = Vec::new();
    let later = original
        .read_next_page_with_overlap(&reply(&later_body), |item| {
            repeats.push((item.listing_id.to_owned(), item.earlier, item.position));
        })
        .unwrap();
    assert_eq!(
        repeats,
        [(
            "a".to_owned(),
            RepeatOrigin::First(LeadPosition::Matched(0)),
            0
        )]
    );
    assert_eq!(original.leads[0].title, "Synthetic role");
    assert_eq!(original.leads[0].id(), "a");
    assert_eq!(
        (later.leads[0].id(), later.loaded, later.duplicates),
        ("b", 2, 1)
    );
    let ordinary = original.read_next_page(&reply(&later_body)).unwrap();
    assert_eq!(ordinary.leads, later.leads);
    assert_eq!(ordinary.duplicates, later.duplicates);
    assert_eq!(ordinary.next_offset, later.next_offset);
    assert_eq!(later.next_offset, Some(14));
    assert!(later.next_page_url().is_none());
    assert_eq!(
        later
            .read_next_page_with_overlap(&reply(&page(14, None, vec![])), |_| panic!(
                "third observation"
            ))
            .unwrap_err(),
        ProviderFailure::NoNextPage
    );
}

#[test]
fn overlap_distinguishes_known_unresolved_leads_from_filters_and_missing_identity() {
    let original = first(vec![
        job("new", Some(false)),
        unidentified("absent"),
        job("known", None),
        job("match", Some(true)),
    ]);
    assert_eq!(
        (original.excluded, original.unresolved, original.duplicates),
        (1, 2, 0)
    );
    let body = page(
        7,
        None,
        vec![
            job("known", Some(false)),
            job("new", Some(true)),
            unidentified("known"),
            job("known", Some(true)),
            job("new", None),
        ],
    );
    let mut repeats = Vec::new();
    let later = original
        .read_next_page_with_overlap(&reply(&body), |item| {
            repeats.push((item.listing_id.to_owned(), item.earlier, item.position));
        })
        .unwrap();
    assert_eq!(
        repeats,
        [
            (
                "known".to_owned(),
                RepeatOrigin::First(LeadPosition::Unresolved(0)),
                3
            ),
            (
                "new".to_owned(),
                RepeatOrigin::Later(LeadPosition::Matched(0)),
                4
            ),
        ]
    );
    assert_eq!(
        (later.excluded, later.unresolved, later.duplicates),
        (1, 1, 2)
    );
    assert_eq!(later.leads[0].id(), "new");
    assert!(later.unresolved_leads.is_empty());
}

#[test]
fn first_identified_later_row_owns_its_duplicate_after_unidentified_and_excluded_rows() {
    let original = first(vec![unidentified("later"), job("a", Some(true))]);
    let body = page(
        7,
        None,
        vec![
            job("later", Some(false)),
            job("later", None),
            job("a", None),
            job("later", Some(true)),
        ],
    );
    let mut repeats = Vec::new();
    let later = original
        .read_next_page_with_overlap(&reply(&body), |item| {
            repeats.push((item.earlier, item.position));
        })
        .unwrap();
    assert_eq!(
        repeats,
        [
            (RepeatOrigin::First(LeadPosition::Matched(0)), 2),
            (RepeatOrigin::Later(LeadPosition::Unresolved(0)), 3),
        ]
    );
    assert_eq!(later.unresolved_leads[0].lead.id(), "later");
    assert_eq!(
        (later.excluded, later.unresolved, later.duplicates),
        (1, 1, 2)
    );
}

#[test]
fn first_page_keeps_existing_counts_and_original_identified_rows() {
    let original = first(vec![
        job("a", Some(false)),
        job("a", Some(true)),
        job("a", None),
        unidentified("missing"),
        job("b", None),
    ]);
    assert_eq!(
        (
            original.loaded,
            original.excluded,
            original.unresolved,
            original.duplicates
        ),
        (5, 1, 2, 1)
    );
    assert_eq!(original.leads[0].id(), "a");
    assert_eq!(original.unresolved_leads[0].lead.id(), "b");
    assert_eq!(original.next_offset, Some(7));
}
