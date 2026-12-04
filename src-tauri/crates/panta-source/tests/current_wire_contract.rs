use panta_source::{PageDisposition, Response, ReviewedBrief, SwissLocation};
use serde_json::{Value, json};
use time::macros::datetime;

fn brief(region: Option<&str>, location: Option<SwissLocation>, internship: bool) -> ReviewedBrief {
    ReviewedBrief::new("synthetic role", region, location, internship).unwrap()
}

fn page(rows: Vec<Value>) -> Value {
    json!({"count":null,"page_count":rows.len(),"limit":5,"offset":0,"has_more":false,"next_offset":null,
        "next_cursor":null,"sort":"relevance","snapshot_at":"2026-12-01T00:00:00Z",
        "query":"synthetic role","interpreted_terms":["synthetic","role"],"query_truncated":false,"jobs":rows})
}

fn job() -> Value {
    json!({"id":"synthetic-id","title":"Synthetic role","source_enabled":true,
        "source_id":"synthetic-source","matched_posting_id":"synthetic-posting",
        "source_url":"https://jobs.example.org/posting", "location_class":"physical_ch",
        "employment_type":"Internship", "matched_location":{"canton":"BS","basis":"observation",
        "source_id":"synthetic-source","source_job_id":"synthetic-posting",
        "location_text":"Synthetic workplace","source_url":"https://jobs.example.org/posting"}})
}

fn read(brief: &ReviewedBrief, rows: Vec<Value>) -> panta_source::SearchPage {
    let bytes = serde_json::to_vec(&page(rows)).unwrap();
    brief
        .read_first_page(&Response {
            status: 200,
            content_type: Some("application/json"),
            retry_after: None,
            received_at: datetime!(2026-12-01 09:00:00 UTC),
            body: &bytes,
        })
        .unwrap()
}

#[test]
fn request_uses_only_current_documented_parameters() {
    for location in [
        Some(SwissLocation::Physical),
        Some(SwissLocation::RemoteEligible),
        Some(SwissLocation::MultiCountry),
        None,
    ] {
        let url = brief(Some("BS"), location, true).first_page_url();
        let pairs = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect::<Vec<_>>();
        assert_eq!(
            pairs,
            vec![
                ("q".into(), "synthetic role".into()),
                ("limit".into(), "5".into()),
                ("region".into(), "BS".into()),
                ("engagement".into(), "internship".into())
            ]
        );
        assert!(
            !pairs
                .iter()
                .any(|(key, _)| ["canton", "location_class", "contract_type"]
                    .contains(&key.as_str()))
        );
    }
}

#[test]
fn local_criteria_do_not_turn_missing_evidence_into_matches() {
    let brief = brief(Some("BS"), Some(SwissLocation::Physical), true);
    let matched = read(&brief, vec![job()]);
    assert_eq!(
        (matched.leads.len(), matched.unresolved, matched.excluded),
        (1, 0, 0)
    );
    for field in ["location_class", "matched_location", "employment_type"] {
        let mut row = job();
        row.as_object_mut().unwrap().remove(field);
        let page = read(&brief, vec![row]);
        assert_eq!(
            (page.leads.len(), page.unresolved, page.disposition()),
            (0, 1, PageDisposition::Partial)
        );
    }
    let mut row = job();
    row["location_class"] = json!("remote_ch_eligible");
    let page = read(&brief, vec![row]);
    assert_eq!((page.leads.len(), page.excluded), (0, 1));
    let mut row = job();
    row["employment_type"] = json!("Full-time");
    let page = read(&brief, vec![row]);
    assert_eq!((page.leads.len(), page.unresolved), (0, 1));
    let mut row = job();
    row["matched_location"]["source_url"] = Value::Null;
    let page = read(&brief, vec![row]);
    assert_eq!((page.leads.len(), page.unresolved), (0, 1));
}

#[test]
fn continuation_preserves_the_reviewed_filters_and_rejects_bad_envelopes() {
    let brief = brief(Some("BS"), Some(SwissLocation::Physical), true);
    let mut body = page(vec![job()]);
    body["has_more"] = json!(true);
    body["next_offset"] = json!(5);
    let bytes = serde_json::to_vec(&body).unwrap();
    let response = Response {
        status: 200,
        content_type: Some("application/json"),
        retry_after: None,
        received_at: datetime!(2026-12-01 09:00:00 UTC),
        body: &bytes,
    };
    let page = brief.read_first_page(&response).unwrap();
    let url = page.next_page_url().unwrap();
    let pairs = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect::<Vec<_>>();
    assert_eq!(
        pairs,
        vec![
            ("q".into(), "synthetic role".into()),
            ("limit".into(), "5".into()),
            ("region".into(), "BS".into()),
            ("engagement".into(), "internship".into()),
            ("offset".into(), "5".into())
        ]
    );
    body["next_offset"] = Value::Null;
    let bytes = serde_json::to_vec(&body).unwrap();
    let response = Response {
        status: 200,
        content_type: Some("application/json"),
        retry_after: None,
        received_at: datetime!(2026-12-01 09:00:00 UTC),
        body: &bytes,
    };
    assert!(brief.read_first_page(&response).is_err());
}
