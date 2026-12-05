use super::*;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::tempdir;
use tokio::sync::oneshot;

const NOW: i64 = 1_798_765_000;

#[cfg(feature = "fixture-responses")]
#[tokio::test]
async fn desktop_fixture_uses_the_same_nonce_decoder_and_shared_hold() {
    let profile = tempdir().unwrap();
    let access = PantaAccess::open(profile.path()).unwrap();
    let op = search("research");
    let preview = access.review(&op, AttemptKind::Initial).unwrap();
    let receipt = access
        .confirm_fixture(preview.consent_id, 429, None, Some("20"), vec![])
        .await
        .unwrap();
    assert_eq!(receipt.consent_id, preview.consent_id);
    assert_eq!(
        receipt.outcome.unwrap_err(),
        ReadFailure::Source(ProviderFailure::RateLimited(RetryDelay::Seconds(20)))
    );
    assert_eq!(
        access
            .confirm_fixture(preview.consent_id, 200, None, None, vec![])
            .await
            .unwrap_err(),
        AccessError::NoCurrentReview
    );
    let second = access
        .review(&search("chemistry"), AttemptKind::Initial)
        .unwrap();
    assert!(matches!(
        access
            .confirm_fixture(second.consent_id, 200, None, None, vec![])
            .await,
        Err(AccessError::WaitUntil(_))
    ));
}

fn at(seconds: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(seconds).unwrap()
}
fn search(terms: &str) -> ReadOperation {
    ReadOperation::first(ReviewedBrief::new(terms, None, None, false).unwrap())
}
fn reply(status: u16, wait: Option<&str>, now: i64) -> Reply {
    Reply {
        status,
        content_type: Some("application/json".into()),
        retry_after: wait.map(str::to_owned),
        request_id: Some("fixture-response".into()),
        received_at: at(now),
        body: vec![],
        error_diagnostic: None,
    }
}
fn first_page(now: i64) -> Reply {
    let mut r = reply(200, None, now);
    r.body=serde_json::to_vec(&json!({
        "page_count":1,"count":null,"limit":5,"offset":0,"has_more":true,"next_offset":5,
        "snapshot_at":"2026-11-30T12:15:12Z","query":"research","interpreted_terms":["research"],"query_truncated":false,
        "jobs":[{"id":"job-1","title":"Research","company":"Synthetic lab","location_class":"physical_ch",
                 "source_id":"lab-board","source_kind":"employer","source_enabled":true,"source_freshness":"stale",
                 "source_status":"ok","source_tier":"current","matched_posting_id":"lab-record","source_url":"https://careers.example.org/1"}]})).unwrap();
    r
}
async fn attempt(
    access: &PantaAccess,
    op: &ReadOperation,
    kind: AttemptKind,
    now: i64,
    response: Result<Reply, ReadFailure>,
) -> Result<ReadReceipt, AccessError> {
    let preview = access.review(op, kind).unwrap();
    let expected = preview.url.clone();
    access
        .confirm_with(
            preview.consent_id,
            move |url| async move {
                assert_eq!(url, expected);
                response
            },
            move || at(now),
        )
        .await
}
async fn blocked(access: &PantaAccess, token: Uuid, now: i64) -> AccessError {
    access
        .confirm_with(
            token,
            |_| async { panic!("an ineligible read reached the provider") },
            move || at(now),
        )
        .await
        .unwrap_err()
}

#[tokio::test]
async fn stale_dismissed_replayed_and_foreign_session_reviews_never_dispatch() {
    let dir = tempdir().unwrap();
    let access = PantaAccess::open(dir.path()).unwrap();
    let newcomer = PantaAccess::open(dir.path()).unwrap();
    let variants = ["research", "service delivery", "environmental"];
    for term in variants {
        let op = search(term);
        let old = access.review(&op, AttemptKind::Initial).unwrap();
        let replacement = access.review(&op, AttemptKind::Initial).unwrap();
        assert_eq!(
            blocked(&access, old.consent_id, NOW).await,
            AccessError::NoCurrentReview
        );
        assert!(!access.dismiss(old.consent_id).unwrap());
        assert_eq!(
            blocked(&newcomer, replacement.consent_id, NOW).await,
            AccessError::NoCurrentReview
        );
        assert!(access.dismiss(replacement.consent_id).unwrap());
        assert_eq!(
            blocked(&access, replacement.consent_id, NOW).await,
            AccessError::NoCurrentReview
        );
        assert_eq!(
            blocked(&access, Uuid::new_v4(), NOW).await,
            AccessError::NoCurrentReview
        );
    }
    let op = search("research");
    let preview = access.review(&op, AttemptKind::Initial).unwrap();
    let token = preview.consent_id;
    let receipt = access
        .confirm_with(
            token,
            move |url| async move {
                assert_eq!(url, preview.url);
                Ok(first_page(NOW))
            },
            || at(NOW),
        )
        .await
        .unwrap();
    assert_eq!(receipt.consent_id, token);
    assert_eq!(receipt.brief_id, op.brief);
    assert_eq!(
        receipt.provider_request_id.as_deref(),
        Some("fixture-response")
    );
    assert!(matches!(receipt.outcome, Ok(ReadData::Page(_))));
    assert_eq!(
        blocked(&access, token, NOW).await,
        AccessError::NoCurrentReview
    );
    assert_eq!(
        blocked(
            &access,
            access.review(&op, AttemptKind::Initial).unwrap().consent_id,
            NOW
        )
        .await,
        AccessError::AlreadyAttempted
    );
}

#[tokio::test]
async fn global_retry_after_survives_different_brief_and_restart() {
    let dir = tempdir().unwrap();
    let op = search("research");
    let other = search("internship");
    {
        let access = PantaAccess::open(dir.path()).unwrap();
        let receipt = attempt(
            &access,
            &op,
            AttemptKind::Initial,
            NOW,
            Ok(reply(429, Some("95"), NOW)),
        )
        .await
        .unwrap();
        assert!(matches!(
            receipt.outcome,
            Err(ReadFailure::Source(ProviderFailure::RateLimited(
                RetryDelay::Seconds(95)
            )))
        ));
    }
    let reopened = PantaAccess::open(dir.path()).unwrap();
    for (req, kind) in [(&op, AttemptKind::Retry), (&other, AttemptKind::Initial)] {
        let nonce = reopened.review(req, kind).unwrap().consent_id;
        assert!(
            matches!(blocked(&reopened,nonce,NOW+94).await,AccessError::WaitUntil(t) if t >= (NOW+95)*1000)
        );
    }
    let receipt = attempt(
        &reopened,
        &op,
        AttemptKind::Retry,
        NOW + 96,
        Ok(first_page(NOW + 96)),
    )
    .await
    .unwrap();
    assert!(receipt.outcome.is_ok());
    let nonce = reopened.review(&op, AttemptKind::Retry).unwrap().consent_id;
    assert_eq!(
        blocked(&reopened, nonce, NOW + 97).await,
        AccessError::RetryNotEligible
    );
}

#[tokio::test]
async fn two_reads_share_four_attempt_budget_and_only_one_explicit_retry_each() {
    let dir = tempdir().unwrap();
    let access = PantaAccess::open(dir.path()).unwrap();
    let first = search("research");
    attempt(
        &access,
        &first,
        AttemptKind::Initial,
        NOW,
        Err(ReadFailure::Timeout),
    )
    .await
    .unwrap();
    let premature = access
        .review(&first, AttemptKind::Retry)
        .unwrap()
        .consent_id;
    assert!(matches!(
        blocked(&access, premature, NOW + 9).await,
        AccessError::WaitUntil(_)
    ));
    let result = attempt(
        &access,
        &first,
        AttemptKind::Retry,
        NOW + 11,
        Ok(first_page(NOW + 11)),
    )
    .await
    .unwrap();
    let Ok(ReadData::Page(page)) = result.outcome else {
        panic!("missing page")
    };
    let next = page.next().unwrap();
    let detail = page.detail("job-1").unwrap();
    assert!(page.detail("unreturned-id").is_none());
    assert_eq!(next.brief, detail.brief);
    assert_eq!(next.brief, first.brief);
    attempt(
        &access,
        &next,
        AttemptKind::Initial,
        NOW + 12,
        Ok(reply(503, None, NOW + 12)),
    )
    .await
    .unwrap();
    assert!(matches!(
        blocked(
            &access,
            access
                .review(&detail, AttemptKind::Initial)
                .unwrap()
                .consent_id,
            NOW + 14
        )
        .await,
        AccessError::WaitUntil(_)
    ));
    assert_eq!(
        blocked(
            &access,
            access
                .review(&detail, AttemptKind::Initial)
                .unwrap()
                .consent_id,
            NOW + 23
        )
        .await,
        AccessError::BriefBudgetExhausted
    );
    attempt(
        &access,
        &next,
        AttemptKind::Retry,
        NOW + 23,
        Ok(reply(503, None, NOW + 23)),
    )
    .await
    .unwrap();
    assert_eq!(
        blocked(
            &access,
            access.review(&next, AttemptKind::Retry).unwrap().consent_id,
            NOW + 35
        )
        .await,
        AccessError::BriefBudgetExhausted
    );
}

#[tokio::test]
async fn rolling_minute_enforced_across_independent_briefs_and_process_opens() {
    let dir = tempdir().unwrap();
    for index in 0..6 {
        let access = PantaAccess::open(dir.path()).unwrap();
        let r = attempt(
            &access,
            &search(&format!("role {index}")),
            AttemptKind::Initial,
            NOW + index,
            Ok(reply(403, None, NOW + index)),
        )
        .await
        .unwrap();
        assert!(matches!(
            r.outcome,
            Err(ReadFailure::Source(ProviderFailure::AccessRefused))
        ));
    }
    let access = PantaAccess::open(dir.path()).unwrap();
    let op = search("another");
    assert!(matches!(
        blocked(
            &access,
            access.review(&op, AttemptKind::Initial).unwrap().consent_id,
            NOW + 59
        )
        .await,
        AccessError::WaitUntil(_)
    ));
    assert!(
        attempt(
            &access,
            &op,
            AttemptKind::Initial,
            NOW + 61,
            Ok(reply(401, None, NOW + 61))
        )
        .await
        .is_ok()
    );
    assert_eq!(
        blocked(
            &access,
            access.review(&op, AttemptKind::Retry).unwrap().consent_id,
            NOW + 62
        )
        .await,
        AccessError::RetryNotEligible
    );
}

#[tokio::test]
async fn dropped_waiter_does_not_cancel_settlement_or_allow_parallel_provider_operations() {
    let dir = tempdir().unwrap();
    let access = Arc::new(PantaAccess::open(dir.path()).unwrap());
    let second = PantaAccess::open(dir.path()).unwrap();
    let (started_tx, started_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let pending = access
        .review(&search("research"), AttemptKind::Initial)
        .unwrap();
    let ongoing = access.clone();
    let wait = tokio::spawn(async move {
        ongoing
            .confirm_with(
                pending.consent_id,
                move |_| async move {
                    started_tx.send(()).unwrap();
                    release_rx.await.unwrap();
                    Ok(reply(429, None, NOW))
                },
                || at(NOW),
            )
            .await
    });
    started_rx.await.unwrap();
    let another = search("another");
    let token = second
        .review(&another, AttemptKind::Initial)
        .unwrap()
        .consent_id;
    assert_eq!(
        blocked(&second, token, NOW).await,
        AccessError::UnsettledAttempt
    );
    wait.abort();
    assert!(wait.await.unwrap_err().is_cancelled());
    release_tx.send(()).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let token = second
                .review(&another, AttemptKind::Initial)
                .unwrap()
                .consent_id;
            match blocked(&second, token, NOW).await {
                AccessError::UnsettledAttempt => tokio::task::yield_now().await,
                AccessError::WaitUntil(t) if t >= (NOW + 60) * 1000 => break,
                other => panic!("unexpected {other:?}"),
            }
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn unsettled_crash_and_missing_hold_database_fail_closed() {
    let dir = tempdir().unwrap();
    let brief = Uuid::new_v4();
    {
        let mut b = Budget::open(dir.path()).unwrap();
        b.reserve(
            Uuid::new_v4(),
            brief,
            &[4; 32],
            AttemptKind::Initial,
            NOW * 1000,
        )
        .unwrap();
    }
    let access = PantaAccess::open(dir.path()).unwrap();
    let token = access
        .review(&search("new brief"), AttemptKind::Initial)
        .unwrap()
        .consent_id;
    assert_eq!(
        blocked(&access, token, NOW + 86400).await,
        AccessError::UnsettledAttempt
    );
    drop(access);
    std::fs::remove_file(
        dir.path()
            .join("swiss-listing-access/request-budget.sqlite3"),
    )
    .unwrap();
    assert!(matches!(
        PantaAccess::open(dir.path()),
        Err(AccessError::LocalStateUnavailable)
    ));
}

#[tokio::test]
async fn successful_page_can_only_supply_its_own_detail_and_continuation() {
    let dir = tempdir().unwrap();
    let access = PantaAccess::open(dir.path()).unwrap();
    let first = search("research");
    let receipt = attempt(
        &access,
        &first,
        AttemptKind::Initial,
        NOW,
        Ok(first_page(NOW)),
    )
    .await
    .unwrap();
    let Ok(ReadData::Page(page)) = receipt.outcome else {
        panic!("missing page")
    };
    assert_eq!(page.page().loaded, 1);
    let next = page.next().unwrap();
    let detail = page.detail("job-1").unwrap();
    let preview = access.review(&next, AttemptKind::Initial).unwrap();
    assert_eq!(preview.operation, OperationKind::NextPage);
    assert!(preview.url.as_str().ends_with("offset=5"));
    let chosen = access.review(&detail, AttemptKind::Initial).unwrap();
    assert_eq!(chosen.operation, OperationKind::Detail);
    assert_eq!(
        chosen.url.as_str(),
        "https://withpanta.com/api/v1/jobs/job-1"
    );
    assert_eq!(
        blocked(&access, preview.consent_id, NOW).await,
        AccessError::NoCurrentReview
    );
    let hits = Arc::new(AtomicUsize::new(0));
    let requests = hits.clone();
    let result = access
        .confirm_with(
            chosen.consent_id,
            move |url| async move {
                requests.fetch_add(1, Ordering::SeqCst);
                assert_eq!(url, chosen.url);
                Ok(reply(404, None, NOW))
            },
            || at(NOW),
        )
        .await
        .unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert!(matches!(
        result.outcome,
        Err(ReadFailure::Source(ProviderFailure::MissingDetail))
    ));
}
