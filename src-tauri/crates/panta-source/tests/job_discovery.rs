use panta_source::*;
use serde_json::{Value, json};
use time::{OffsetDateTime, macros::datetime};

fn now() -> OffsetDateTime {
    datetime!(2026-12-01 09:00:00 UTC)
}
fn brief() -> ReviewedBrief {
    ReviewedBrief::new("environmental", None, Some(SwissLocation::Physical), true).unwrap()
}
fn page(jobs: Vec<Value>) -> Value {
    json!({"count":null,"page_count":jobs.len(),"limit":5,"offset":0,"has_more":false,"next_offset":null,
           "snapshot_at":"2026-11-30T12:15:12Z","query":"environmental","interpreted_terms":["environmental"],"query_truncated":false,"jobs":jobs})
}
fn posting(id: &str) -> Value {
    json!({"id":id,"title":"Water quality intern","company":"Synthetic lab","location_class":"physical_ch",
           "source_id":"lab-board","source_kind":"employer","source_enabled":true,"source_freshness":"stale",
           "source_tier":"current","source_status":"ok","source_last_synced_at":"2026-11-25T02:00:00Z",
           "source_url":"https://careers.example.org/water","matched_posting_id":"lab-record",
           "verified_open_at":"2026-10-10T11:00:00Z","observed_open_at":"2026-11-21T11:00:00Z",
           "employment_type":"Internship","description":"Private fixture sentinel, never projected"})
}
fn response(body: &[u8]) -> Response<'_> {
    Response {
        status: 200,
        content_type: Some("application/json; charset=utf-8"),
        retry_after: None,
        received_at: now(),
        body,
    }
}
fn read(brief: &ReviewedBrief, body: &Value) -> Result<SearchPage, ProviderFailure> {
    brief.read_first_page(&response(&serde_json::to_vec(body).unwrap()))
}

#[test]
fn three_briefs_expose_only_the_intended_query_and_filters() {
    assert_eq!(
        ReviewedBrief::new(
            "research coordinator",
            Some("BS"),
            Some(SwissLocation::Physical),
            false
        )
        .unwrap()
        .first_page_url()
        .as_str(),
        "https://withpanta.com/api/v1/jobs?q=research+coordinator&limit=5&canton=BS&location_class=physical_ch"
    );
    assert_eq!(
        ReviewedBrief::new(
            "service delivery",
            None,
            Some(SwissLocation::RemoteEligible),
            false
        )
        .unwrap()
        .first_page_url()
        .as_str(),
        "https://withpanta.com/api/v1/jobs?q=service+delivery&limit=5&location_class=remote_ch_eligible"
    );
    assert_eq!(
        brief().first_page_url().as_str(),
        "https://withpanta.com/api/v1/jobs?q=environmental&limit=5&location_class=physical_ch&contract_type=internship"
    );
    let terms = ReviewedBrief::new("Développeur C++", None, None, false).unwrap();
    assert_eq!(
        terms.first_page_url().query_pairs().next().unwrap().1,
        "Développeur C++"
    );
}

#[test]
fn overlimit_contact_and_identifier_inputs_must_be_edited() {
    let terms = "C# .NET R&D UX/UI";
    let tech = ReviewedBrief::new(terms, None, None, false).unwrap();
    assert_eq!(tech.first_page_url().query_pairs().next().unwrap().1, terms);
    for s in [
        "",
        "a@b.ch",
        "https://example.org",
        "WWW.example.ch",
        "/Users/private",
        "0041 000 000 00",
        "environmental\nnotes",
        &"é".repeat(101),
        &vec!["job"; 13].join(" "),
        "6a0683ec-56da-49e9-9455-ed06321e5151",
    ] {
        assert_eq!(
            ReviewedBrief::new(s, None, None, false),
            Err(BriefError::RoleTerms)
        );
    }
    assert_eq!(
        ReviewedBrief::new("stage", Some("XX"), None, false),
        Err(BriefError::Canton)
    );
}

#[test]
fn a_result_preserves_separate_clocks_links_and_unknown_evidence() {
    let result = read(&brief(), &page(vec![posting("source:42")])).unwrap();
    assert_eq!(result.disposition(), PageDisposition::Matches);
    let lead = &result.leads[0];
    assert_eq!(lead.id(), "source:42");
    assert_eq!(
        lead.advertised_employment_type.as_deref(),
        Some("Internship")
    );
    assert_eq!(
        lead.source.verified_open_at.as_deref(),
        Some("2026-10-10T11:00:00Z")
    );
    assert_eq!(
        lead.source.observed_open_at.as_deref(),
        Some("2026-11-21T11:00:00Z")
    );
    assert_eq!(lead.source.posting_id.as_deref(), Some("lab-record"));
    assert_eq!(lead.source.freshness.as_deref(), Some("stale"));
    assert_eq!(lead.source.source_tier.as_deref(), Some("current"));
    assert_eq!(lead.source.source_status.as_deref(), Some("ok"));
    assert_eq!(
        lead.source.source_last_synced_at.as_deref(),
        Some("2026-11-25T02:00:00Z")
    );
    assert_eq!(INDEX_NAME, "Panta");
    assert_eq!(lead.source.availability, Availability::Unknown);
    assert_eq!(lead.source.published_at, None);
    assert_eq!(result.snapshot_at.as_deref(), Some("2026-11-30T12:15:12Z"));
    assert_eq!(result.received_at, now());
    assert!(!format!("{lead:?}").contains("sentinel"));
}

#[test]
fn empty_filtered_partial_and_invalid_are_distinct() {
    let search = brief();
    assert_eq!(
        read(&search, &page(vec![])).unwrap().disposition(),
        PageDisposition::Empty
    );
    let mut other = posting("outside");
    other["location_class"] = json!("not_ch");
    assert_eq!(
        read(&search, &page(vec![other])).unwrap().disposition(),
        PageDisposition::FilteredOut
    );
    let malformed = read(
        &search,
        &page(vec![posting("ok"), json!({"title":"unidentified"})]),
    )
    .unwrap();
    assert_eq!(
        (
            malformed.disposition(),
            malformed.leads.len(),
            malformed.unresolved
        ),
        (PageDisposition::Partial, 1, 1)
    );
    let mut empty = page(vec![]);
    empty["has_more"] = json!(true);
    empty["next_offset"] = json!(5);
    assert_eq!(
        read(&search, &empty).unwrap().disposition(),
        PageDisposition::Partial
    );
    empty.as_object_mut().unwrap().remove("next_offset");
    assert_eq!(
        read(&search, &empty).unwrap_err(),
        ProviderFailure::InvalidResponse
    );
}

#[test]
fn checks_canton_at_the_cited_posting_and_keeps_that_source_separate() {
    let search = ReviewedBrief::new(
        "environmental",
        Some("BS"),
        Some(SwissLocation::Physical),
        false,
    )
    .unwrap();
    let mut matched = posting("lab");
    matched["canton"] = json!("ZH");
    matched["matched_location"] = json!({"canton":"BS","basis":"advertised_options","source_id":"campus-options","source_job_id":"BS-5","location_text":"Basel","source_url":"https://campus.example.org/openings/5"});
    let mut headquarters = posting("wrong");
    headquarters["headquarters_canton"] = json!("BS");
    let result = read(&search, &page(vec![matched, headquarters])).unwrap();
    assert_eq!((result.leads.len(), result.excluded), (1, 1));
    let lead = &result.leads[0];
    assert_eq!(lead.source.source_id.as_deref(), Some("lab-board"));
    assert_eq!(
        lead.matched_location.as_ref().unwrap().source_id,
        "campus-options"
    );
}

#[test]
fn remote_work_alone_and_multi_country_are_not_swiss_remote_eligibility() {
    let search = ReviewedBrief::new(
        "environmental",
        None,
        Some(SwissLocation::RemoteEligible),
        false,
    )
    .unwrap();
    let mut rows = Vec::new();
    for class in [
        "remote_ch_eligible",
        "multi_country_ch",
        "physical_ch",
        "not_ch",
        "ambiguous",
    ] {
        let mut job = posting(class);
        job["location_class"] = json!(class);
        job["geography_class"] = json!("remote");
        rows.push(job);
    }
    let result = read(&search, &page(rows)).unwrap();
    assert_eq!((result.leads.len(), result.excluded), (1, 4));
    assert_eq!(result.leads[0].id(), "remote_ch_eligible");
}

#[test]
fn continuation_uses_the_returned_cursor_and_preserves_distinct_ids() {
    let mut first = page(vec![posting("a")]);
    first["has_more"] = json!(true);
    first["next_offset"] = json!(7);
    let first = read(&brief(), &first).unwrap();
    assert_eq!(
        first
            .next_page_url()
            .unwrap()
            .query_pairs()
            .last()
            .unwrap()
            .1,
        "7"
    );
    let mut second = page(vec![posting("a"), posting("b")]);
    second["offset"] = json!(7);
    second["next_offset"] = json!(14);
    second["has_more"] = json!(true);
    let bytes = serde_json::to_vec(&second).unwrap();
    let next = first.read_next_page(&response(&bytes)).unwrap();
    assert_eq!((next.leads[0].id(), next.duplicates), ("b", 1));
    assert!(next.has_more());
    assert!(next.next_page_url().is_none());
    assert_eq!(
        next.read_next_page(&response(&bytes)).unwrap_err(),
        ProviderFailure::NoNextPage
    );
}

#[test]
fn query_mismatches_and_inconsistent_envelopes_cannot_claim_completion() {
    let mut result = page(vec![]);
    result["query_truncated"] = json!(true);
    assert_eq!(
        read(&brief(), &result).unwrap().disposition(),
        PageDisposition::Partial
    );
    result["query_truncated"] = json!(false);
    result["interpreted_terms"] = json!(["internship"]);
    assert!(read(&brief(), &result).unwrap().interpretation_changed());
    for (field, val) in [
        ("count", json!(0)),
        ("limit", json!(10)),
        ("offset", json!(100)),
        ("page_count", json!(1)),
        ("next_offset", json!(1)),
    ] {
        let mut invalid = page(vec![]);
        invalid[field] = val;
        assert_eq!(
            read(&brief(), &invalid).unwrap_err(),
            ProviderFailure::InvalidResponse
        );
    }
}

#[test]
fn detail_must_belong_to_the_selected_lead_and_keeps_each_posting() {
    let initial = read(&brief(), &page(vec![posting("a/b?#")])).unwrap();
    let lead = &initial.leads[0];
    assert_eq!(
        lead.detail_url().as_str(),
        "https://withpanta.com/api/v1/jobs/a%2Fb%3F%23"
    );
    let mut body = json!({"job":{"id":"a/b?#","title":"Water quality intern","active":false,"location_class":"ambiguous"},
       "countries":[{"country_code":"CH","evidence":"an advertised option"}],
       "postings":[{"id":"one","source_url":"https://lab.example.org/1","availability":"uncertain","active":true},
                   {"id":"two","source_url":null,"availability":"closed","active":false} ]});
    let detail = lead
        .read_detail(&response(&serde_json::to_vec(&body).unwrap()))
        .unwrap();
    assert_eq!(detail.active_in_index, Some(false));
    assert_eq!(detail.location, LocationClass::Ambiguous);
    assert_eq!(detail.postings[0].availability, Availability::Uncertain);
    assert_eq!(detail.postings[1].source_url, SourceLink::Missing);
    assert_eq!(detail.countries[0].country_code.as_deref(), Some("CH"));
    body["job"]["id"] = json!("other");
    assert_eq!(
        lead.read_detail(&response(&serde_json::to_vec(&body).unwrap()))
            .unwrap_err(),
        ProviderFailure::InvalidResponse
    );
    for id in [".", ".."] {
        assert!(
            read(&brief(), &page(vec![posting(id)]))
                .unwrap()
                .leads
                .is_empty()
        );
    }
}

#[test]
fn unsupported_source_links_are_not_offered_for_navigation() {
    for input in [
        "javascript:alert(1)",
        "https://user:pw@example.org",
        "http://example.org",
        "https://127.0.0.1/x",
        "https://[::1]/x",
        "https://intranet/x",
        "https://printer.local/x",
        "https://example.org:8080/a",
        "/unknown",
    ] {
        let mut job = posting("a");
        job["source_url"] = json!(input);
        let result = read(&brief(), &page(vec![job])).unwrap();
        assert_eq!(result.leads[0].source.source_url, SourceLink::Unusable);
    }
}

#[test]
fn response_status_precedes_content_and_never_implies_no_results() {
    let search = brief();
    let lead = &read(&search, &page(vec![posting("id")])).unwrap().leads[0];
    for (status, expected) in [
        (400, ProviderFailure::InvalidBrief),
        (401, ProviderFailure::AccessRefused),
        (403, ProviderFailure::AccessRefused),
        (404, ProviderFailure::UnsupportedEndpoint),
        (405, ProviderFailure::UnsupportedEndpoint),
        (302, ProviderFailure::UnexpectedHttpStatus(302)),
        (503, ProviderFailure::Unavailable(RetryDelay::Seconds(10))),
    ] {
        let res = Response {
            status,
            ..response(b"bad")
        };
        assert_eq!(search.read_first_page(&res).unwrap_err(), expected);
        if status == 404 {
            assert_eq!(
                lead.read_detail(&res).unwrap_err(),
                ProviderFailure::MissingDetail
            );
        }
    }
    let bytes = serde_json::to_vec(&page(vec![])).unwrap();
    let html = Response {
        content_type: Some("text/html"),
        ..response(&bytes)
    };
    assert_eq!(
        search.read_first_page(&html).unwrap_err(),
        ProviderFailure::InvalidResponse
    );
    assert_eq!(
        search
            .read_first_page(&response(&vec![b' '; 512 * 1024 + 1]))
            .unwrap_err(),
        ProviderFailure::InvalidResponse
    );
}

#[test]
fn provider_waits_use_seconds_dates_and_honest_fallbacks() {
    for date in [
        "Tuesday, 01-Dec-26 09:01:40 GMT",
        "Tue Dec  1 09:01:40 2026",
    ] {
        let res = Response {
            status: 429,
            retry_after: Some(date),
            ..response(b"")
        };
        assert_eq!(
            brief().read_first_page(&res).unwrap_err(),
            ProviderFailure::RateLimited(RetryDelay::Seconds(100))
        );
    }
    for (status, header, expected) in [
        (
            429,
            None,
            ProviderFailure::RateLimited(RetryDelay::Seconds(60)),
        ),
        (
            429,
            Some("broken"),
            ProviderFailure::RateLimited(RetryDelay::Seconds(60)),
        ),
        (
            429,
            Some("125"),
            ProviderFailure::RateLimited(RetryDelay::Seconds(125)),
        ),
        (
            429,
            Some("Tue, 01 Dec 2026 09:01:40 GMT"),
            ProviderFailure::RateLimited(RetryDelay::Seconds(100)),
        ),
        (
            429,
            Some("99999999999999999999999999"),
            ProviderFailure::RateLimited(RetryDelay::Indefinite),
        ),
        (
            503,
            Some("3"),
            ProviderFailure::Unavailable(RetryDelay::Seconds(10)),
        ),
        (
            503,
            Some("300"),
            ProviderFailure::Unavailable(RetryDelay::Seconds(300)),
        ),
    ] {
        let res = Response {
            status,
            retry_after: header,
            ..response(b"")
        };
        assert_eq!(brief().read_first_page(&res).unwrap_err(), expected);
    }
}
