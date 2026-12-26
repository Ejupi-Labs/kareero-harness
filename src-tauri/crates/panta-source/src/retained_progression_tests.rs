use super::super::{
    Header,
    retained_outcome::{Binding, Failure, Outcome, encode},
    retained_progression::{CompletedRead, Continuation, History, IssuedRead, Receipt},
};
use super::{context, job, page, projection};
use crate::{ProviderFailure, ReadFailure, Response, RetryDelay};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

fn start(binding: Binding<'_>, next: Option<u16>) -> Outcome {
    Outcome::Page {
        page: page(
            binding.brief,
            vec![job("already", "physical_ch")],
            "synthetic role",
            next,
        ),
        request_id: None,
    }
}

fn first_failure() -> Failure {
    Failure::Dispatched {
        failure: ReadFailure::Timeout,
        retry_at: Some(12_001),
    }
}

fn history<'a>(binding: Binding<'a>, outcome: Outcome) -> History<'a> {
    let sealed = encode(&binding, &outcome).unwrap();
    History::open(binding, &sealed.bytes, sealed.digest).unwrap()
}

fn step(chain: &mut History<'_>, next: Continuation, at: i64, data: CompletedRead) {
    let sealed = chain.seal(&next, at, &data).unwrap();
    let receipt = Receipt {
        format: 2,
        observed: at,
        bytes: &sealed.bytes,
        digest: sealed.digest,
    };
    chain.reopen(&next, receipt).unwrap();
}

fn issued(chain: &History<'_>, charge: Continuation) -> IssuedRead {
    let pending = chain.admit(&charge).unwrap();
    let polled = pending.poll(chain, &charge).unwrap();
    let (owner, url) = polled.operation().reviewed_identity();
    assert!(!owner.is_nil());
    assert_eq!(operation_digest(url), charge.operation);
    polled
}

fn operation_digest(url: &url::Url) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(url.as_str().as_bytes()).into()
}

fn reply(chain: &History<'_>, charge: Continuation, at: i64, offset: u16) -> CompletedRead {
    reply_with_id(chain, charge, at, offset, "already")
}

fn response_at(at: i64, status: u16, body: &[u8]) -> Response<'_> {
    Response {
        status,
        content_type: Some("application/json"),
        retry_after: None,
        received_at: OffsetDateTime::from_unix_timestamp_nanos(i128::from(at) * 1_000_000).unwrap(),
        body,
    }
}

fn reply_with_id(
    chain: &History<'_>,
    charge: Continuation,
    at: i64,
    offset: u16,
    id: &str,
) -> CompletedRead {
    let body = serde_json::to_vec(&json!({
        "count": null, "page_count": 1, "limit": 5, "offset": offset,
        "has_more": true, "next_offset": offset + 7, "snapshot_at": "2026-12-01T00:00:00Z",
        "query": "synthetic role", "interpreted_terms": ["synthetic", "role"],
        "query_truncated": false, "jobs": [job(id, "physical_ch")],
    }))
    .unwrap();
    issued(chain, charge)
        .response(&response_at(at, 200, &body), None)
        .unwrap()
}

#[test]
fn each_retry_uses_the_previous_failure_and_the_same_successful_page() {
    let brief = projection();
    let header = serde_json::to_vec(&Header::from_brief(&brief)).unwrap();
    let original = context(&brief, &header);
    let mut chain = history(
        original,
        Outcome::Failure {
            failure: first_failure(),
            request_id: None,
        },
    );
    let consent = Uuid::new_v4();
    assert!(chain.derive(consent, 12_000).is_err());
    let retry = chain.derive(consent, 12_001).unwrap();
    assert_eq!(
        (retry.page, retry.offset, retry.ordinal, retry.retry),
        (1, 0, 2, true)
    );
    assert_eq!(retry.operation, original.operation);
    assert_eq!(retry.predecessor, original.consent);
    let observed = reply(&chain, retry, 13_000, 0);
    step(&mut chain, retry, 13_000, observed);
    assert!(chain.derive(Uuid::new_v4(), 12_999).is_err());
    let later = chain.derive(Uuid::new_v4(), 13_000).unwrap();
    assert_eq!(
        (later.page, later.offset, later.ordinal, later.retry),
        (2, 7, 3, false)
    );
    assert_ne!(later.operation, original.operation);
    assert_eq!(later.predecessor, consent);
    let failed = issued(&chain, later)
        .response(&response_at(14_000, 503, &[]), Some("attempt-3".into()))
        .unwrap();
    step(&mut chain, later, 14_000, failed);
    assert!(chain.derive(consent, 24_001).is_err());
    assert!(chain.derive(Uuid::new_v4(), 24_000).is_err());
    let last = chain.derive(Uuid::new_v4(), 24_001).unwrap();
    assert_eq!(
        (last.page, last.offset, last.ordinal, last.retry),
        (2, 7, 4, true)
    );
    assert_eq!(last.operation, later.operation);
    assert_eq!(last.predecessor, later.consent);
    assert_ne!(last.predecessor_digest, later.predecessor_digest);
    let final_page = reply(&chain, last, 25_000, 7);
    step(&mut chain, last, 25_000, final_page);
    let first = chain.first_page().unwrap();
    assert_eq!(first.leads[0].id(), "already");
    assert_eq!(first.received_at.unix_timestamp(), 13);
    let (page, repeats) = chain.second_page().unwrap();
    assert!(page.leads.is_empty());
    assert_eq!(
        (page.duplicates, repeats.len(), page.next_offset),
        (1, 1, Some(14))
    );
    assert!(chain.derive(Uuid::new_v4(), 100_000).is_err());
}

#[test]
fn later_observations_cannot_change_charge_or_link_and_cannot_replay() {
    let brief = projection();
    let header = serde_json::to_vec(&Header::from_brief(&brief)).unwrap();
    let binding = context(&brief, &header);
    let mut chain = history(binding, start(binding, Some(7)));
    assert!(chain.derive(binding.consent, 2_000).is_err());
    assert!(chain.derive(Uuid::nil(), 2_000).is_err());
    let next = chain.derive(Uuid::new_v4(), 2_000).unwrap();
    let data = reply(&chain, next, 3_000, 7);
    assert!(chain.seal(&next, 1_999, &data).is_err());
    assert!(chain.seal(&next, 3_001, &data).is_err());
    let encoded = chain.seal(&next, 3_000, &data).unwrap();
    let receipt = Receipt {
        format: 2,
        observed: 3_000,
        bytes: &encoded.bytes,
        digest: encoded.digest,
    };
    for changed in [
        Continuation { page: 1, ..next },
        Continuation { offset: 14, ..next },
        Continuation { offset: 8, ..next },
        Continuation {
            retry: true,
            ..next
        },
        Continuation { ordinal: 3, ..next },
        Continuation {
            consent: Uuid::new_v4(),
            ..next
        },
        Continuation {
            predecessor: Uuid::new_v4(),
            ..next
        },
        Continuation {
            predecessor_digest: [0; 32],
            ..next
        },
        Continuation {
            origin: [0; 32],
            ..next
        },
        Continuation {
            operation: [0; 32],
            ..next
        },
        Continuation {
            started: 2_001,
            ..next
        },
    ] {
        assert!(chain.admit(&changed).is_err());
        assert!(chain.admit(&next).unwrap().poll(&chain, &changed).is_err());
        assert!(!data.matches(&binding.store, &changed));
        assert!(chain.reopen(&changed, receipt).is_err());
        assert!(chain.seal(&changed, 3_000, &data).is_err());
    }
    let mut altered = encoded.bytes.clone();
    altered[2] ^= 1;
    for changed in [
        Receipt {
            format: 1,
            ..receipt
        },
        Receipt {
            observed: 3_001,
            ..receipt
        },
        Receipt {
            bytes: &altered,
            ..receipt
        },
        Receipt {
            digest: [0; 32],
            ..receipt
        },
        Receipt {
            bytes: &[],
            ..receipt
        },
    ] {
        assert!(chain.reopen(&next, changed).is_err());
        assert!(chain.second_page().is_none());
    }
    let mut other = history(
        Binding {
            store: [3; 32],
            ..binding
        },
        start(binding, Some(7)),
    );
    let different = other.derive(next.consent, next.started).unwrap();
    assert_ne!(next.origin, different.origin);
    assert!(
        chain
            .admit(&next)
            .unwrap()
            .poll(&other, &different)
            .is_err()
    );
    assert!(chain.admit(&next).unwrap().poll(&other, &next).is_err());
    assert!(
        other
            .admit(&different)
            .unwrap()
            .poll(&chain, &next)
            .is_err()
    );
    assert!(other.reopen(&different, receipt).is_err());
    // Equal text, cursor and provider IDs do not authorize reuse of a worker's
    // response on a different physical history, even when no row repeated.
    for sample in [
        reply(&chain, next, 3_000, 7),
        reply_with_id(&chain, next, 3_000, 7, "another"),
        issued(&chain, next)
            .dispatched(3_000, ReadFailure::Timeout)
            .unwrap(),
        issued(&chain, next)
            .response(&response_at(3_000, 429, &[]), Some("limited".into()))
            .unwrap(),
    ] {
        assert!(sample.matches(&binding.store, &next));
        assert!(!sample.matches(&[3; 32], &next));
        assert!(!sample.matches(&[3; 32], &different));
        assert!(chain.seal(&next, 3_000, &sample).is_ok());
        assert!(other.seal(&different, 3_000, &sample).is_err());
    }
    // Equal context and cursor, different identity at the referenced row.
    let other_source = Outcome::Page {
        page: page(
            &brief,
            vec![job("different", "physical_ch")],
            "synthetic role",
            Some(7),
        ),
        request_id: None,
    };
    let mut switched = history(binding, other_source);
    let sibling = switched.derive(next.consent, next.started).unwrap();
    assert_ne!(sibling.predecessor_digest, next.predecessor_digest);
    assert!(switched.reopen(&sibling, receipt).is_err());
    assert!(switched.seal(&sibling, 3_000, &data).is_err());
    assert!(switched.second_page().is_none());
    chain.reopen(&next, receipt).unwrap();
    assert!(chain.reopen(&next, receipt).is_err());
    assert!(chain.derive(Uuid::new_v4(), 4_000).is_err());
}

#[test]
fn no_cursor_terminal_failures_and_exhausted_retries_cannot_offer_a_read() {
    let brief = projection();
    let header = serde_json::to_vec(&Header::from_brief(&brief)).unwrap();
    let binding = context(&brief, &header);
    let first = start(binding, None);
    let sealed = encode(&binding, &first).unwrap();
    assert!(History::open(binding, &sealed.bytes, [0; 32]).is_err());
    assert!(
        history(binding, first)
            .derive(Uuid::new_v4(), 3_000)
            .is_err()
    );
    for failure in [
        Failure::Withdrawn,
        Failure::Response {
            failure: ProviderFailure::InvalidResponse,
            retry_at: None,
        },
        Failure::Response {
            failure: ProviderFailure::RateLimited(RetryDelay::Indefinite),
            retry_at: Some(i64::MAX),
        },
        Failure::Response {
            failure: ProviderFailure::Unavailable(RetryDelay::Seconds(u64::MAX)),
            retry_at: Some(i64::MAX),
        },
    ] {
        let chain = history(
            binding,
            Outcome::Failure {
                failure,
                request_id: None,
            },
        );
        assert!(chain.derive(Uuid::new_v4(), i64::MAX).is_err());
    }
    let mut chain = history(
        binding,
        Outcome::Failure {
            failure: first_failure(),
            request_id: None,
        },
    );
    let retry = chain.derive(Uuid::new_v4(), 12_001).unwrap();
    let timeout = issued(&chain, retry)
        .dispatched(13_000, ReadFailure::Timeout)
        .unwrap();
    step(&mut chain, retry, 13_000, timeout);
    assert!(chain.derive(Uuid::new_v4(), 25_000).is_err());
}

#[test]
fn original_second_page_retry_never_becomes_a_third_operation() {
    let brief = projection();
    let header = serde_json::to_vec(&Header::from_brief(&brief)).unwrap();
    let binding = context(&brief, &header);
    let mut chain = history(binding, start(binding, Some(7)));
    let next = chain.derive(Uuid::new_v4(), 2_100).unwrap();
    let timeout = issued(&chain, next)
        .dispatched(3_000, ReadFailure::Timeout)
        .unwrap();
    step(&mut chain, next, 3_000, timeout);
    let retry = chain.derive(Uuid::new_v4(), 13_001).unwrap();
    assert_eq!(
        (retry.page, retry.offset, retry.ordinal, retry.retry),
        (2, 7, 3, true)
    );
    assert_eq!(retry.operation, next.operation);
    let page = reply(&chain, retry, 14_000, 7);
    step(&mut chain, retry, 14_000, page);
    assert!(chain.derive(Uuid::new_v4(), 15_000).is_err());
}

#[test]
fn the_worker_owns_the_pre_poll_decision_and_the_original_provider_clock() {
    let brief = projection();
    let header = serde_json::to_vec(&Header::from_brief(&brief)).unwrap();
    let first = context(&brief, &header);
    let mut chain = history(first, start(first, Some(7)));
    let next = chain.derive(Uuid::new_v4(), 2_500).unwrap();
    let other = chain.derive(Uuid::new_v4(), 2_500).unwrap();
    assert!(chain.admit(&next).unwrap().poll(&chain, &other).is_err());
    assert_eq!(
        issued(&chain, next).operation().reviewed_identity().0,
        first.brief_id
    );
    assert!(chain.admit(&next).unwrap().withdraw(2_499).is_err());
    assert!(
        issued(&chain, next)
            .response(&response_at(2_499, 429, &[]), None)
            .is_err()
    );
    assert!(
        issued(&chain, next)
            .dispatched(2_499, ReadFailure::Timeout)
            .is_err()
    );
    for wrong in [
        ReadFailure::InvalidRequest,
        ReadFailure::Source(ProviderFailure::InvalidResponse),
    ] {
        assert!(issued(&chain, next).dispatched(3_000, wrong).is_err());
    }
    let limited = issued(&chain, next)
        .response(&response_at(3_000, 429, &[]), None)
        .unwrap();
    assert!(chain.seal(&other, 3_000, &limited).is_err());
    let withdrawn = chain.admit(&next).unwrap().withdraw(3_000).unwrap();
    assert!(chain.seal(&other, 3_000, &withdrawn).is_err());
    let mut withdrawn_chain = history(first, start(first, Some(7)));
    step(&mut withdrawn_chain, next, 3_000, withdrawn);
    assert!(withdrawn_chain.derive(Uuid::new_v4(), i64::MAX).is_err());
    step(&mut chain, next, 3_000, limited);
    assert!(chain.derive(Uuid::new_v4(), 63_000).is_err());
    assert!(chain.derive(Uuid::new_v4(), 63_001).unwrap().retry);
}
