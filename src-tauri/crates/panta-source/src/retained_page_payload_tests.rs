use super::{
    Binding, Failure, Header, Outcome, decode as decode_first, encode as encode_first,
    followup::{self, Observation, Repeat, RepeatSource},
    json, operation_key, start_origin,
};
use crate::{AccessError, ProviderFailure, Response, ReviewedBrief, SearchPage};
use serde_json::{Value, json};
use time::macros::datetime;
use uuid::Uuid;

const RECEIVED: time::OffsetDateTime = datetime!(2026-12-01 09:00:00 UTC);

fn brief() -> ReviewedBrief {
    ReviewedBrief::new("synthetic engineer", None, None, false).unwrap()
}

fn job(id: &str, enabled: Option<bool>) -> Value {
    json!({
        "id": id, "title": "Synthetic role", "location_class": "physical_ch",
        "source_enabled": enabled, "source_url": "https://example.invalid/original",
    })
}

fn body(offset: u16, next: Option<u16>, jobs: Vec<Value>) -> Vec<u8> {
    json!({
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
    })
    .to_string()
    .into_bytes()
}

fn response(body: &[u8]) -> Response<'_> {
    Response {
        status: 200,
        content_type: Some("application/json"),
        retry_after: None,
        received_at: RECEIVED,
        body,
    }
}

fn first(jobs: Vec<Value>) -> SearchPage {
    brief()
        .read_first_page(&response(&body(0, Some(7), jobs)))
        .unwrap()
}

fn binding<'a>(brief: &'a ReviewedBrief, header: &'a [u8], ordinal: u8, format: u8) -> Binding<'a> {
    let started = RECEIVED.unix_timestamp() * 1000;
    let (goal, collection, brief_id, consent) = (
        Uuid::from_u128(1),
        Uuid::from_u128(2),
        Uuid::from_u128(3),
        Uuid::from_u128(u128::from(ordinal) + 10),
    );
    Binding {
        store: [5; 32],
        goal,
        collection,
        brief_id,
        consent,
        brief,
        header,
        operation: operation_key(brief),
        origin: start_origin(collection, goal, brief_id, consent, started, header),
        started,
        observed: started + 3,
        ordinal,
        format,
    }
}

fn page(observation: &Observation) -> &SearchPage {
    let Outcome::Page { page, .. } = &observation.outcome else {
        panic!("expected successful page");
    };
    page
}

fn assert_refused(binding: &Binding<'_>, first: Option<&SearchPage>, bytes: &[u8]) {
    assert!(matches!(
        followup::decode(binding, first, bytes),
        Err(AccessError::LocalStateUnavailable)
    ));
}

#[test]
fn first_retry_keeps_the_ordinary_frame_and_all_first_page_accounting() {
    let brief = brief();
    let header = json(&Header::from_brief(&brief)).unwrap();
    let ordinary_binding = binding(&brief, &header, 1, 1);
    let repeat_binding = binding(&brief, &header, 2, 2);
    let wire = body(0, Some(7), vec![job("a", Some(true)), job("a", None)]);
    let ordinary = brief.read_first_page(&response(&wire)).unwrap();
    let observed = Observation::read(None, &brief, &response(&wire), None).unwrap();
    assert_eq!(ordinary.duplicates, 1);
    assert!(observed.repeats().is_empty());
    let original = encode_first(&ordinary_binding, &observed.outcome).unwrap();
    let bytes = followup::encode(&repeat_binding, None, &observed).unwrap();
    assert_eq!(&bytes[..2], &[2, 0]);
    assert_eq!(&bytes[2..], original.bytes.as_slice());
    let recovered = followup::decode(&repeat_binding, None, &bytes).unwrap();
    assert_eq!(page(&recovered).duplicates, 1);
    assert_eq!(page(&recovered).leads, ordinary.leads);
    assert_eq!(page(&recovered).next_offset, Some(7));
    assert!(decode_first(&ordinary_binding, &original.bytes, &original.digest).is_ok());
    assert_refused(&ordinary_binding, None, &bytes);
    assert_refused(&binding(&brief, &header, 3, 2), None, &bytes);
}

#[test]
fn later_mixed_and_all_repeat_pages_preserve_the_first_rows_and_reported_cursor() {
    let brief = brief();
    let header = json(&Header::from_brief(&brief)).unwrap();
    let first = first(vec![
        job("original-match", Some(true)),
        job("original-unresolved", None),
    ]);
    let mixed = body(
        7,
        Some(14),
        vec![
            job("original-match", None),
            job("new", Some(true)),
            job("original-unresolved", Some(true)),
            job("new", None),
        ],
    );
    let observed = Observation::read(
        Some(&first),
        &brief,
        &response(&mixed),
        Some("fixture-request".into()),
    )
    .unwrap();
    assert_eq!(
        observed.repeats(),
        &[
            Repeat {
                position: 0,
                source: RepeatSource::OriginalMatch,
                index: 0
            },
            Repeat {
                position: 2,
                source: RepeatSource::OriginalUnresolved,
                index: 0
            },
            Repeat {
                position: 3,
                source: RepeatSource::CurrentMatch,
                index: 0
            },
        ]
    );
    for ordinal in 2..=4 {
        let binding = binding(&brief, &header, ordinal, 2);
        let bytes = followup::encode(&binding, Some(&first), &observed).unwrap();
        assert_eq!(&bytes[..11], &[2, 3, 0, 0, 0, 2, 1, 0, 3, 2, 0]);
        assert!(
            !bytes
                .windows(b"original-match".len())
                .any(|part| part == b"original-match")
        );
        let reopened = followup::decode(&binding, Some(&first), &bytes).unwrap();
        assert_eq!(reopened.repeats(), observed.repeats());
        assert_eq!(first.leads[0].id(), "original-match");
        assert_eq!(first.unresolved_leads[0].lead.id(), "original-unresolved");
        assert_eq!(page(&reopened).leads[0].id(), "new");
        assert_eq!(page(&reopened).next_offset, Some(14));
        assert!(page(&reopened).next_page_url().is_none());
    }
    for (jobs, count) in [
        (
            vec![
                job("original-match", Some(true)),
                job("original-unresolved", None),
            ],
            2,
        ),
        (vec![], 0),
    ] {
        let wire = body(7, None, jobs);
        let binding = binding(&brief, &header, 2, 2);
        let observation = Observation::read(Some(&first), &brief, &response(&wire), None).unwrap();
        let recovered = followup::decode(
            &binding,
            Some(&first),
            &followup::encode(&binding, Some(&first), &observation).unwrap(),
        )
        .unwrap();
        assert_eq!(page(&recovered).loaded, count);
        assert!(page(&recovered).leads.is_empty());
        assert_eq!(recovered.repeats().len(), count);
    }
}

#[test]
fn repeat_positions_and_frame_preflight_refuse_corruption_and_impossible_current_owners() {
    let brief = brief();
    let header = json(&Header::from_brief(&brief)).unwrap();
    let first = first(vec![job("a", Some(true))]);
    let binding = binding(&brief, &header, 3, 2);
    let wire = body(
        7,
        None,
        vec![
            job("b", Some(true)),
            job("c", None),
            job("b", Some(true)),
            job("c", Some(true)),
            job("d", Some(true)),
        ],
    );
    let observed = Observation::read(Some(&first), &brief, &response(&wire), None).unwrap();
    let bytes = followup::encode(&binding, Some(&first), &observed).unwrap();
    assert_eq!(&bytes[..8], &[2, 2, 2, 2, 0, 3, 3, 0]);
    for (position, value) in [
        (0, 1),
        (1, 6),
        (2, 0),
        (3, 4),
        (4, 1),
        (5, 2),
        (5, 5),
        (7, 1),
    ] {
        let mut bad = bytes.clone();
        bad[position] = value;
        assert_refused(&binding, Some(&first), &bad);
    }
    for invalid in [
        bytes[..7].to_vec(),
        [bytes.clone(), vec![0]].concat(),
        vec![0; 65537],
    ] {
        assert_refused(&binding, Some(&first), &invalid);
    }
    let mut oversize_metadata = bytes.clone();
    oversize_metadata[11..13].copy_from_slice(&8193_u16.to_be_bytes());
    assert_refused(&binding, Some(&first), &oversize_metadata);
}

#[test]
fn original_identity_receipt_time_and_failures_remain_closed() {
    let brief = brief();
    let header = json(&Header::from_brief(&brief)).unwrap();
    let original = first(vec![job("a", Some(true))]);
    let crossed = first(vec![job("different-a", Some(true))]);
    let crossed_new = first(vec![job("b", Some(true))]);
    let binding = binding(&brief, &header, 2, 2);
    let wire = body(7, None, vec![job("a", Some(true)), job("b", Some(true))]);
    let observed = Observation::read(Some(&original), &brief, &response(&wire), None).unwrap();
    assert!(followup::encode(&binding, Some(&crossed), &observed).is_err());
    let bytes = followup::encode(&binding, Some(&original), &observed).unwrap();
    assert_refused(&binding, Some(&crossed_new), &bytes);

    let too_early = Binding {
        started: binding.started + 1,
        ..binding
    };
    assert_refused(&too_early, Some(&original), &bytes);
    let terminal = Observation::failure(
        Failure::Response {
            failure: ProviderFailure::AccessRefused,
            retry_at: None,
        },
        Some("fixture-request".into()),
    );
    let bytes = followup::encode(&binding, Some(&original), &terminal).unwrap();
    assert_eq!(&bytes[..2], &[2, 0]);
    let failure = followup::decode(&binding, Some(&original), &bytes).unwrap();
    assert!(matches!(
        failure.outcome,
        Outcome::Failure {
            failure: Failure::Response {
                failure: ProviderFailure::AccessRefused,
                retry_at: None
            },
            ..
        }
    ));
    let contradictory = [vec![2, 1, 0, 0, 0], bytes[2..].to_vec()].concat();
    assert_refused(&binding, Some(&original), &contradictory);
}
