use super::retained_outcome::*;
use super::{Header, operation_key, start_origin};
use crate::{
    PageDisposition, ProviderFailure, ReadFailure, Response, RetryDelay, ReviewedBrief, SourceLink,
    SwissLocation, UnresolvedReason,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use url::Url;
use uuid::Uuid;

#[path = "retained_progression_tests.rs"]
mod progression;

fn context<'a>(brief: &'a ReviewedBrief, header: &'a [u8]) -> Binding<'a> {
    let (goal, collection, brief_id, consent) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    Binding {
        store: [1; 32],
        goal,
        collection,
        brief_id,
        consent,
        brief,
        header,
        operation: operation_key(brief),
        origin: start_origin(collection, goal, brief_id, consent, 1000, header),
        started: 1000,
        observed: 2000,
        ordinal: 1,
        format: 1,
    }
}

fn projection() -> ReviewedBrief {
    ReviewedBrief::new("synthetic role", None, Some(SwissLocation::Physical), false).unwrap()
}

fn page(
    brief: &ReviewedBrief,
    jobs: Vec<Value>,
    echo: &str,
    next: Option<u16>,
) -> Box<crate::SearchPage> {
    let body = serde_json::to_vec(&json!({
        "count": null, "page_count": jobs.len(), "limit": 5, "offset": 0,
        "has_more": next.is_some(), "next_offset": next, "snapshot_at": "2026-12-01T00:00:00Z",
        "query": echo, "interpreted_terms": ["synthetic", "role"], "query_truncated": false, "jobs": jobs,
    })).unwrap();
    brief
        .read_first_page(&Response {
            status: 200,
            content_type: Some("application/json"),
            retry_after: None,
            received_at: OffsetDateTime::from_unix_timestamp(2).unwrap(),
            body: &body,
        })
        .map(Box::new)
        .unwrap()
}

fn job(id: &str, location: &str) -> Value {
    json!({"id": id, "title": "Synthetic role", "source_enabled": true,
        "location_class": location, "source_url": "https://jobs.example.org/posting"})
}

#[test]
fn original_first_page_round_trips_with_typed_rows_and_local_workplace() {
    let brief = projection();
    let header = serde_json::to_vec(&Header::from_brief(&brief)).unwrap();
    let binding = context(&brief, &header);
    let source = page(
        &brief,
        vec![
            job("matched", "physical_ch"),
            job("unknown", "unknown"),
            json!({}),
        ],
        "synthetic role",
        Some(41),
    );
    let outcome = Outcome::Page {
        page: source,
        request_id: Some("ID._:-9".into()),
    };
    let encoded = encode(&binding, &outcome).unwrap();
    let Outcome::Page { page, request_id } =
        decode(&binding, &encoded.bytes, &encoded.digest).unwrap()
    else {
        panic!("expected page");
    };
    assert_eq!(request_id.as_deref(), Some("ID._:-9"));
    assert_eq!((page.loaded, page.unresolved, page.leads.len()), (3, 2, 1));
    assert_eq!(page.unresolved_leads[0].lead.id(), "unknown");
    assert_eq!(
        page.leads[0].source.source_url,
        SourceLink::Https(Url::parse("https://jobs.example.org/posting").unwrap())
    );
    assert_eq!(
        page.next_page_url()
            .unwrap()
            .query_pairs()
            .find(|(k, _)| k == "offset")
            .unwrap()
            .1,
        "41"
    );
    assert_eq!(
        encoded.bytes,
        encode(&binding, &Outcome::Page { page, request_id })
            .unwrap()
            .bytes
    );

    let other = ReviewedBrief::new(
        "synthetic role",
        None,
        Some(SwissLocation::RemoteEligible),
        false,
    )
    .unwrap();
    assert_eq!(brief.first_page_url(), other.first_page_url());
    let other_header = serde_json::to_vec(&Header::from_brief(&other)).unwrap();
    assert!(
        decode(
            &Binding {
                brief: &other,
                header: &other_header,
                ..binding
            },
            &encoded.bytes,
            &encoded.digest
        )
        .is_err()
    );
}

#[test]
fn counts_grouping_links_and_context_fail_closed() {
    let brief = projection();
    let header = serde_json::to_vec(&Header::from_brief(&brief)).unwrap();
    let binding = context(&brief, &header);
    let mut bad = page(&brief, vec![json!({})], "synthetic role", None);
    bad.unresolved = 0;
    bad.duplicates = 1;
    assert!(
        encode(
            &binding,
            &Outcome::Page {
                page: bad,
                request_id: None
            }
        )
        .is_err()
    );

    let mut bad = page(
        &brief,
        vec![job("same", "physical_ch"), job("other", "unknown")],
        "synthetic role",
        None,
    );
    bad.unresolved_leads[0].lead = bad.leads[0].clone();
    bad.unresolved_leads[0].lead.source.source_enabled = None;
    bad.unresolved_leads[0].reasons = vec![UnresolvedReason::SourceStatus];
    assert!(
        encode(
            &binding,
            &Outcome::Page {
                page: bad,
                request_id: None
            }
        )
        .is_err()
    );

    let mut bad = page(
        &brief,
        vec![job("matched", "physical_ch")],
        "synthetic role",
        None,
    );
    bad.leads[0].source.source_url =
        SourceLink::Https(Url::parse("https://user@jobs.example.org/").unwrap());
    assert!(
        encode(
            &binding,
            &Outcome::Page {
                page: bad,
                request_id: None
            }
        )
        .is_err()
    );

    let source = page(
        &brief,
        vec![job("..", "physical_ch")],
        "different echo",
        None,
    );
    let encoded = encode(
        &binding,
        &Outcome::Page {
            page: source,
            request_id: None,
        },
    )
    .unwrap();
    let Outcome::Page { page: restored, .. } =
        decode(&binding, &encoded.bytes, &encoded.digest).unwrap()
    else {
        panic!("expected page");
    };
    assert_eq!(
        (
            restored.unresolved,
            restored.unresolved_leads.len(),
            restored.disposition(),
            restored.has_more()
        ),
        (1, 0, PageDisposition::Partial, false)
    );
    for crossed in [
        Binding {
            goal: Uuid::new_v4(),
            ..binding
        },
        Binding {
            format: 2,
            ..binding
        },
        Binding {
            observed: 2001,
            ..binding
        },
        Binding {
            operation: [9; 32],
            ..binding
        },
    ] {
        assert!(decode(&crossed, &encoded.bytes, &encoded.digest).is_err());
    }
    assert!(decode(&binding, &encoded.bytes, &[0; 32]).is_err());
    let mut trailing = encoded.bytes.clone();
    trailing.push(0);
    assert!(decode(&binding, &trailing, &digest_test(&binding, &trailing)).is_err());

    let source = page(
        &brief,
        vec![job("id", "physical_ch")],
        "synthetic role",
        None,
    );
    let mut invalid_id = encode(
        &binding,
        &Outcome::Page {
            page: source,
            request_id: None,
        },
    )
    .unwrap()
    .bytes;
    let field = br#""id":"id""#;
    let start = invalid_id
        .windows(field.len())
        .position(|candidate| candidate == field)
        .unwrap();
    invalid_id[start..start + field.len()].copy_from_slice(br#""id":"..""#);
    assert!(decode(&binding, &invalid_id, &digest_test(&binding, &invalid_id)).is_err());
}

#[test]
fn format_one_frames_bound_rows_before_decoding() {
    let metadata = [0];
    let row = vec![0; 24 * 1024];
    assert!(frame_test(1, &metadata, &[&row]).is_ok());
    assert!(frame_test(1, &metadata, &[&vec![0; 24 * 1024 + 1]]).is_err());
    assert!(frame_test(1, &metadata, &[&[0][..]; 6]).is_err());
    assert!(frame_test(1, &metadata, &[row.as_slice(); 3]).is_err());
    let last = vec![0; 64 * 1024 - 12 - 2 * row.len()];
    assert_eq!(
        frame_test(1, &metadata, &[&row, &row, &last])
            .unwrap()
            .len(),
        64 * 1024
    );
    assert!(frame_test(1, &[0, 0], &[&row, &row, &last]).is_err());
    assert!(frame_test(2, &metadata, &[&row]).is_err());
    assert!(frame_test(0, &metadata, &[]).is_err());
}

#[test]
fn failure_outcomes_preserve_closed_retry_and_validate_request_ids() {
    let brief = projection();
    let header = serde_json::to_vec(&Header::from_brief(&brief)).unwrap();
    let binding = context(&brief, &header);
    for failure in [
        Failure::Withdrawn,
        Failure::Dispatched {
            failure: ReadFailure::Timeout,
            retry_at: Some(12_001),
        },
        Failure::Response {
            failure: ProviderFailure::RateLimited(RetryDelay::Indefinite),
            retry_at: Some(i64::MAX),
        },
        Failure::Response {
            failure: ProviderFailure::AccessRefused,
            retry_at: None,
        },
    ] {
        let encoded = encode(
            &binding,
            &Outcome::Failure {
                failure,
                request_id: None,
            },
        )
        .unwrap();
        let Outcome::Failure {
            failure: decoded,
            request_id,
        } = decode(&binding, &encoded.bytes, &encoded.digest).unwrap()
        else {
            panic!("expected failure");
        };
        assert_eq!((decoded, request_id), (failure, None));
    }
    let failure = Failure::Response {
        failure: ProviderFailure::AccessRefused,
        retry_at: None,
    };
    for bad in ["".into(), "has space".into(), "é".into(), "x".repeat(129)] {
        assert!(
            encode(
                &binding,
                &Outcome::Failure {
                    failure,
                    request_id: Some(bad)
                }
            )
            .is_err()
        );
    }
    assert!(
        encode(
            &binding,
            &Outcome::Failure {
                failure,
                request_id: Some("x".repeat(128))
            }
        )
        .is_ok()
    );
    assert!(
        encode(
            &binding,
            &Outcome::Failure {
                failure: Failure::Withdrawn,
                request_id: Some("id".into())
            }
        )
        .is_err()
    );
}

#[test]
fn retained_page_receipt_stays_within_the_original_charge_clock() {
    let brief = projection();
    let header = serde_json::to_vec(&Header::from_brief(&brief)).unwrap();
    let binding = context(&brief, &header);
    for millis in [999, 1000, 2000, 2001] {
        let mut first = page(&brief, vec![], "synthetic role", None);
        first.received_at = OffsetDateTime::from_unix_timestamp_nanos(millis * 1_000_000).unwrap();
        let encoded = encode(
            &binding,
            &Outcome::Page {
                page: first,
                request_id: None,
            },
        );
        assert_eq!(encoded.is_ok(), (1000..=2000).contains(&millis));
        if let Ok(encoded) = encoded {
            assert!(decode(&binding, &encoded.bytes, &encoded.digest).is_ok());
        }
    }

    let first = page(&brief, vec![], "synthetic role", None);
    let sealed = encode(
        &binding,
        &Outcome::Page {
            page: first,
            request_id: None,
        },
    )
    .unwrap();
    let metadata = std::str::from_utf8(&sealed.bytes[5..]).unwrap();
    let early = metadata.replace("\"received_ns\":2000000000", "\"received_ns\":999000000");
    assert_ne!(early, metadata);
    let early = frame_test(1, early.as_bytes(), &[]).unwrap();
    assert!(decode(&binding, &early, &digest_test(&binding, &early)).is_err());

    let terms = std::iter::repeat_n("\"term\"", 13)
        .collect::<Vec<_>>()
        .join(",");
    let long = metadata.replace("[\"synthetic\",\"role\"]", &format!("[{terms}]"));
    assert_ne!(long, metadata);
    let long = frame_test(1, long.as_bytes(), &[]).unwrap();
    assert!(decode(&binding, &long, &digest_test(&binding, &long)).is_err());

    let mut broken = sealed.bytes;
    broken[3..5].copy_from_slice(&u16::MAX.to_be_bytes());
    assert!(decode(&binding, &broken, &digest_test(&binding, &broken)).is_err());
}

#[test]
fn first_page_dispositions_and_finite_retry_round_trip_only_with_original_bounds() {
    let brief = projection();
    let header = serde_json::to_vec(&Header::from_brief(&brief)).unwrap();
    let binding = context(&brief, &header);
    for (jobs, truncated, expected) in [
        (
            vec![job("one", "physical_ch"), job("one", "physical_ch")],
            false,
            PageDisposition::Partial,
        ),
        (
            vec![job("one", "physical_ch")],
            true,
            PageDisposition::Partial,
        ),
        (
            vec![job("one", "not_ch")],
            false,
            PageDisposition::FilteredOut,
        ),
        (vec![], false, PageDisposition::Empty),
    ] {
        let mut first = page(&brief, jobs, "synthetic role", None);
        first.query_truncated = truncated;
        let sealed = encode(
            &binding,
            &Outcome::Page {
                page: first,
                request_id: None,
            },
        )
        .unwrap();
        let Outcome::Page { page, .. } = decode(&binding, &sealed.bytes, &sealed.digest).unwrap()
        else {
            panic!("page required");
        };
        assert_eq!(page.disposition(), expected);
    }
    for deadline in [12_000, 12_001, 12_002] {
        let outcome = Outcome::Failure {
            failure: Failure::Response {
                failure: ProviderFailure::RateLimited(RetryDelay::Seconds(10)),
                retry_at: Some(deadline),
            },
            request_id: None,
        };
        assert_eq!(encode(&binding, &outcome).is_ok(), deadline == 12_001);
    }
}
