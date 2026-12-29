use super::*;
use serde_json::json;
#[cfg(any(target_os = "linux", windows))]
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::tempdir;
use tokio::sync::oneshot;

const NOW: i64 = 1_798_765_000;
#[cfg(any(target_os = "linux", windows))]
const PROVIDER: &str = "swiss-listing-access";

#[cfg(any(target_os = "linux", windows))]
fn assert_no_provider_history(profile: &Path) {
    assert_eq!(
        profile
            .join(PROVIDER)
            .symlink_metadata()
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound
    );
}

#[cfg(any(target_os = "linux", windows))]
fn create_private_provider_directory(profile: &Path) {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .recursive(false)
        .create(profile.join(PROVIDER))
        .unwrap();
}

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

#[cfg(any(target_os = "linux", windows))]
#[tokio::test]
async fn replacing_dismissing_and_dropping_an_ordinary_preview_leave_no_provider_history() {
    let profile = tempdir().unwrap();
    let access = PantaAccess::for_review(profile.path()).unwrap();
    let other = PantaAccess::for_review(profile.path()).unwrap();
    let old = access
        .review(&search("research"), AttemptKind::Initial)
        .unwrap();
    let current = access
        .review(&search("chemistry"), AttemptKind::Initial)
        .unwrap();
    assert_no_provider_history(profile.path());
    assert_eq!(
        blocked(&access, old.consent_id, NOW).await,
        AccessError::NoCurrentReview
    );
    assert_eq!(
        blocked(&other, current.consent_id, NOW).await,
        AccessError::NoCurrentReview
    );
    assert!(!access.dismiss(old.consent_id).unwrap());
    assert!(access.dismiss(current.consent_id).unwrap());
    assert_eq!(
        blocked(&access, current.consent_id, NOW).await,
        AccessError::NoCurrentReview
    );
    let abandoned = other
        .review(&search("biology"), AttemptKind::Initial)
        .unwrap();
    drop(other);
    drop(access);
    let reopened = PantaAccess::for_review(profile.path()).unwrap();
    assert_eq!(
        blocked(&reopened, abandoned.consent_id, NOW).await,
        AccessError::NoCurrentReview
    );
    assert_no_provider_history(profile.path());

    drop(PantaAccess::open(profile.path()).unwrap());
    assert!(crate::budget_file::path(profile.path()).is_file());
}

#[cfg(windows)]
#[tokio::test]
async fn windows_review_refuses_the_original_profile_under_a_recreated_parent() {
    let fixture = tempdir().unwrap();
    let parent = fixture.path().join("parent");
    let retired = fixture.path().join("original-parent");
    let parked_profile = fixture.path().join("parked-profile");
    let profile = parent.join("profile");
    fs::create_dir_all(&profile).unwrap();
    let access = PantaAccess::for_review(&profile).unwrap();
    let original_parent = crate::budget_file::profile_identity(&parent).unwrap();
    let original = crate::budget_file::profile_identity(&profile).unwrap();
    let move_profile = || {
        // The review witnesses allow direct moves of an original directory.
        // Move the witnessed child first so its open handle does not stop the parent move.
        fs::rename(&profile, &parked_profile).unwrap();
        fs::rename(&parent, &retired).unwrap();
        fs::create_dir(&parent).unwrap();
        fs::rename(&parked_profile, &profile).unwrap();
        assert_ne!(
            crate::budget_file::profile_identity(&parent).unwrap(),
            original_parent
        );
        assert_eq!(
            crate::budget_file::profile_identity(&profile).unwrap(),
            original
        );
    };
    let restore_profile = || {
        fs::rename(&profile, &parked_profile).unwrap();
        fs::remove_dir(&parent).unwrap();
        fs::rename(&retired, &parent).unwrap();
        fs::rename(&parked_profile, &profile).unwrap();
        assert_eq!(
            crate::budget_file::profile_identity(&parent).unwrap(),
            original_parent
        );
        assert_eq!(
            crate::budget_file::profile_identity(&profile).unwrap(),
            original
        );
        assert_no_provider_history(&profile);
    };

    let original_review = access
        .review(&search("research"), AttemptKind::Initial)
        .unwrap();
    move_profile();
    assert!(matches!(
        access.review(&search("chemistry"), AttemptKind::Initial),
        Err(AccessError::LocalStateUnavailable)
    ));
    assert_no_provider_history(&profile);
    restore_profile();
    assert!(access.dismiss(original_review.consent_id).unwrap());

    let exact = access
        .review(&search("research"), AttemptKind::Initial)
        .unwrap();
    move_profile();
    assert_eq!(
        blocked(&access, exact.consent_id, NOW).await,
        AccessError::LocalStateUnavailable
    );
    assert_no_provider_history(&profile);
    restore_profile();
    assert_eq!(
        blocked(&access, exact.consent_id, NOW).await,
        AccessError::NoCurrentReview
    );
    assert_no_provider_history(&profile);
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn ordinary_preview_refuses_missing_partial_and_damaged_storage() {
    let root = tempdir().unwrap();
    let missing = root.path().join("missing-profile");
    assert!(matches!(
        PantaAccess::for_review(&missing),
        Err(AccessError::LocalStateUnavailable)
    ));
    assert!(!missing.exists());

    let partial = tempdir().unwrap();
    create_private_provider_directory(partial.path());
    assert!(matches!(
        PantaAccess::for_review(partial.path()),
        Err(AccessError::LocalStateUnavailable)
    ));
    assert_eq!(
        fs::read_dir(partial.path().join(PROVIDER)).unwrap().count(),
        0
    );

    let damaged = tempdir().unwrap();
    drop(PantaAccess::open(damaged.path()).unwrap());
    let ledger = crate::budget_file::path(damaged.path());
    let evidence = b"synthetic damaged provider history";
    fs::write(&ledger, evidence).unwrap();
    assert!(matches!(
        PantaAccess::for_review(damaged.path()),
        Err(AccessError::LocalStateUnavailable)
    ));
    assert_eq!(fs::read(ledger).unwrap(), evidence);
    assert_eq!(
        fs::read_dir(damaged.path().join(PROVIDER)).unwrap().count(),
        1
    );
}

#[cfg(any(target_os = "linux", windows))]
fn debits(profile: &Path) -> i64 {
    rusqlite::Connection::open_with_flags(
        crate::budget_file::path(profile),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap()
    .query_row("SELECT count(*) FROM attempts", [], |row| row.get(0))
    .unwrap()
}

/// Confirm one review and count whether it reached the transport.
#[cfg(any(target_os = "linux", windows))]
async fn counted(
    access: &PantaAccess,
    consent: Uuid,
    handoffs: &Arc<AtomicUsize>,
) -> Result<ReadReceipt, AccessError> {
    let handoffs = Arc::clone(handoffs);
    access
        .confirm_with(
            consent,
            move |_| async move {
                handoffs.fetch_add(1, Ordering::SeqCst);
                Err(ReadFailure::Timeout)
            },
            || at(NOW),
        )
        .await
}

#[cfg(any(target_os = "linux", windows))]
#[tokio::test]
async fn a_history_held_elsewhere_refuses_one_decision_and_a_later_one_charges_once() {
    let profile = tempdir().unwrap();
    let access = PantaAccess::for_review(profile.path()).unwrap();
    let operation = search("research");
    let handoffs = Arc::new(AtomicUsize::new(0));
    let consent = access
        .review(&operation, AttemptKind::Initial)
        .unwrap()
        .consent_id;
    drop(PantaAccess::open(profile.path()).unwrap());
    let writer = rusqlite::Connection::open(crate::budget_file::path(profile.path())).unwrap();
    writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert_eq!(
        counted(&access, consent, &handoffs).await.unwrap_err(),
        AccessError::LocalStateUnavailable
    );
    writer.execute_batch("ROLLBACK").unwrap();
    drop(writer);
    assert!(access.refused_before_charge(consent));
    assert_eq!(
        counted(&access, consent, &handoffs).await.unwrap_err(),
        AccessError::NoCurrentReview
    );
    assert_eq!(debits(profile.path()), 0);
    assert_eq!(handoffs.load(Ordering::SeqCst), 0);

    let later = access
        .review(&operation, AttemptKind::Initial)
        .unwrap()
        .consent_id;
    let receipt = counted(&access, later, &handoffs).await.unwrap();
    assert_eq!(receipt.outcome.unwrap_err(), ReadFailure::Timeout);
    assert!(!access.refused_before_charge(later));
    // An opened history held at the charge itself is as certain.
    let held = access
        .review(&search("another"), AttemptKind::Initial)
        .unwrap()
        .consent_id;
    let writer = rusqlite::Connection::open(crate::budget_file::path(profile.path())).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(
        counted(&access, held, &handoffs).await.unwrap_err(),
        AccessError::LocalStateUnavailable
    );
    writer.execute_batch("ROLLBACK").unwrap();
    drop(writer);
    assert!(access.refused_before_charge(held));
    assert_eq!(
        counted(&access, later, &handoffs).await.unwrap_err(),
        AccessError::NoCurrentReview
    );
    // The uncertain request is not repeated by a new first confirmation either.
    let again = access
        .review(&operation, AttemptKind::Initial)
        .unwrap()
        .consent_id;
    assert_eq!(
        counted(&access, again, &handoffs).await.unwrap_err(),
        AccessError::AlreadyAttempted
    );
    assert_eq!(debits(profile.path()), 1);
    assert_eq!(handoffs.load(Ordering::SeqCst), 1);
}

#[cfg(any(target_os = "linux", windows))]
#[tokio::test]
async fn a_failed_charge_commit_does_not_claim_the_allowance_was_unused() {
    let profile = tempdir().unwrap();
    let access = PantaAccess::for_review(profile.path()).unwrap();
    let handoffs = Arc::new(AtomicUsize::new(0));
    let consent = access
        .review(&search("research"), AttemptKind::Initial)
        .unwrap()
        .consent_id;
    drop(PantaAccess::open(profile.path()).unwrap());
    // An open read lets the charge be written but stops its commit.
    let reader = rusqlite::Connection::open(crate::budget_file::path(profile.path())).unwrap();
    reader
        .execute_batch("BEGIN; SELECT count(*) FROM attempts")
        .unwrap();
    assert_eq!(
        counted(&access, consent, &handoffs).await.unwrap_err(),
        AccessError::LocalStateUnavailable
    );
    reader.execute_batch("ROLLBACK").unwrap();
    assert!(!access.refused_before_charge(consent));
    assert_eq!(handoffs.load(Ordering::SeqCst), 0);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_temporary_failure_before_the_first_history_allows_a_later_confirmation() {
    use std::os::unix::fs::PermissionsExt;
    let profile = tempdir().unwrap();
    let path = profile.path().to_owned();
    let permit = |mode| fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    permit(0o700);
    let mut access = PantaAccess::for_review(&path).unwrap();
    let operation = search("research");
    let handoffs = Arc::new(AtomicUsize::new(0));
    let consent = access
        .review(&operation, AttemptKind::Initial)
        .unwrap()
        .consent_id;
    let read_only = path.clone();
    access.before_first_budget_open(move || {
        fs::set_permissions(&read_only, fs::Permissions::from_mode(0o500)).unwrap();
    });
    assert_eq!(
        counted(&access, consent, &handoffs).await.unwrap_err(),
        AccessError::LocalStateUnavailable
    );
    permit(0o700);
    assert_no_provider_history(&path);
    assert_eq!(handoffs.load(Ordering::SeqCst), 0);
    let later = access
        .review(&operation, AttemptKind::Initial)
        .unwrap()
        .consent_id;
    assert!(counted(&access, later, &handoffs).await.is_ok());
    assert_eq!(debits(&path), 1);
    assert_eq!(handoffs.load(Ordering::SeqCst), 1);
}

#[cfg(any(target_os = "linux", windows))]
#[tokio::test]
async fn a_partial_history_keeps_refusing_and_is_never_replaced_by_this_connection() {
    let profile = tempdir().unwrap();
    let access = PantaAccess::for_review(profile.path()).unwrap();
    let operation = search("research");
    let consent = access
        .review(&operation, AttemptKind::Initial)
        .unwrap()
        .consent_id;
    assert_no_provider_history(profile.path());
    create_private_provider_directory(profile.path());
    assert_eq!(
        blocked(&access, Uuid::new_v4(), NOW).await,
        AccessError::NoCurrentReview
    );
    assert_eq!(
        blocked(&access, consent, NOW).await,
        AccessError::LocalStateUnavailable
    );
    assert_eq!(
        blocked(&access, consent, NOW).await,
        AccessError::NoCurrentReview
    );
    let still_partial = access
        .review(&operation, AttemptKind::Initial)
        .unwrap()
        .consent_id;
    assert_eq!(
        blocked(&access, still_partial, NOW).await,
        AccessError::LocalStateUnavailable
    );
    assert_eq!(
        fs::read_dir(profile.path().join(PROVIDER)).unwrap().count(),
        0
    );

    fs::remove_dir(profile.path().join(PROVIDER)).unwrap();
    let removed = access
        .review(&operation, AttemptKind::Initial)
        .unwrap()
        .consent_id;
    assert_eq!(
        blocked(&access, removed, NOW).await,
        AccessError::LocalStateUnavailable
    );
    assert_no_provider_history(profile.path());

    // A complete history written by another opener is honored.
    drop(PantaAccess::open(profile.path()).unwrap());
    let handoffs = Arc::new(AtomicUsize::new(0));
    let repaired = access
        .review(&operation, AttemptKind::Initial)
        .unwrap()
        .consent_id;
    assert!(counted(&access, repaired, &handoffs).await.is_ok());
    assert_eq!(debits(profile.path()), 1);
    assert_eq!(handoffs.load(Ordering::SeqCst), 1);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn reviewing_existing_history_does_not_adopt_an_independent_ledger_in_the_same_profile() {
    let profile = tempdir().unwrap();
    let spare = tempdir().unwrap();
    drop(PantaAccess::open(profile.path()).unwrap());
    drop(PantaAccess::open(spare.path()).unwrap());
    let access = PantaAccess::for_review(profile.path()).unwrap();
    let consent = access
        .review(&search("research"), AttemptKind::Initial)
        .unwrap()
        .consent_id;
    let directory = profile.path().join(PROVIDER);
    let original = profile.path().join("original");
    let before = fs::read(crate::budget_file::path(spare.path())).unwrap();
    fs::rename(&directory, &original).unwrap();
    fs::rename(spare.path().join(PROVIDER), &directory).unwrap();
    assert_eq!(
        blocked(&access, consent, NOW).await,
        AccessError::LocalStateUnavailable
    );
    assert_eq!(
        blocked(&access, consent, NOW).await,
        AccessError::NoCurrentReview
    );
    assert_eq!(
        fs::read(crate::budget_file::path(profile.path())).unwrap(),
        before
    );
    assert_eq!(fs::read_dir(directory).unwrap().count(), 1);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn replacing_a_reviewed_profile_never_creates_or_charges_the_substitute() {
    for existing in [false, true] {
        let parent = tempdir().unwrap();
        let profile = parent.path().join("profile");
        let original = parent.path().join("original");
        fs::create_dir(&profile).unwrap();
        let access = PantaAccess::for_review(&profile).unwrap();
        let consent = access
            .review(&search("research"), AttemptKind::Initial)
            .unwrap()
            .consent_id;
        fs::rename(&profile, &original).unwrap();
        fs::create_dir(&profile).unwrap();
        let ledger = crate::budget_file::path(&profile);
        let before = existing.then(|| {
            drop(PantaAccess::open(&profile).unwrap());
            fs::read(&ledger).unwrap()
        });
        assert_eq!(
            blocked(&access, consent, NOW).await,
            AccessError::LocalStateUnavailable
        );
        assert_eq!(
            blocked(&access, consent, NOW).await,
            AccessError::NoCurrentReview
        );
        if let Some(before) = before {
            assert_eq!(fs::read(ledger).unwrap(), before);
            assert_eq!(fs::read_dir(profile.join(PROVIDER)).unwrap().count(), 1);
        } else {
            assert_no_provider_history(&profile);
        }
    }
}

#[cfg(target_os = "linux")]
struct ProfileAncestry {
    _root: tempfile::TempDir,
    parent: std::path::PathBuf,
    retired: std::path::PathBuf,
    profile: std::path::PathBuf,
}

#[cfg(target_os = "linux")]
impl ProfileAncestry {
    fn new() -> Self {
        let root = tempdir().unwrap();
        let parent = root.path().join("parent");
        let retired = root.path().join("retired");
        let profile = parent.join("profile");
        fs::create_dir_all(&profile).unwrap();
        Self {
            _root: root,
            parent,
            retired,
            profile,
        }
    }

    fn exchange(&self, link: bool) {
        fs::rename(&self.parent, &self.retired).unwrap();
        if link {
            std::os::unix::fs::symlink(&self.retired, &self.parent).unwrap();
        } else {
            fs::create_dir(&self.parent).unwrap();
            fs::rename(self.retired.join("profile"), &self.profile).unwrap();
        }
    }

    fn restore(&self, link: bool) {
        if link {
            fs::remove_file(&self.parent).unwrap();
        } else {
            fs::rename(&self.profile, self.retired.join("profile")).unwrap();
            fs::remove_dir(&self.parent).unwrap();
        }
        fs::rename(&self.retired, &self.parent).unwrap();
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn review_and_first_confirmation_refuse_a_different_parent_even_with_the_original_profile() {
    for link in [false, true] {
        let fixture = ProfileAncestry::new();
        let access = PantaAccess::for_review(&fixture.profile).unwrap();
        let operation = search("research");
        let consent = access
            .review(&operation, AttemptKind::Initial)
            .unwrap()
            .consent_id;
        let original = crate::budget_file::profile_identity(&fixture.profile).unwrap();
        fixture.exchange(link);
        assert_eq!(
            crate::budget_file::profile_identity(&fixture.profile).unwrap(),
            original
        );
        if link {
            assert!(matches!(
                PantaAccess::for_review(&fixture.profile),
                Err(AccessError::LocalStateUnavailable)
            ));
        }
        assert!(matches!(
            access.review(&operation, AttemptKind::Initial),
            Err(AccessError::LocalStateUnavailable)
        ));
        assert_eq!(
            blocked(&access, consent, NOW).await,
            AccessError::LocalStateUnavailable
        );
        assert_eq!(
            blocked(&access, consent, NOW).await,
            AccessError::NoCurrentReview
        );
        assert_no_provider_history(&fixture.profile);
        fixture.restore(link);
        assert_no_provider_history(&fixture.profile);
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_ready_connection_refuses_a_later_charge_through_an_exchanged_parent() {
    let fixture = ProfileAncestry::new();
    let access = PantaAccess::for_review(&fixture.profile).unwrap();
    let receipt = attempt(
        &access,
        &search("research"),
        AttemptKind::Initial,
        NOW,
        Ok(first_page(NOW)),
    )
    .await
    .unwrap();
    let Ok(ReadData::Page(page)) = receipt.outcome else {
        panic!("expected a first page")
    };
    let consent = access
        .review(&page.next().unwrap(), AttemptKind::Initial)
        .unwrap()
        .consent_id;
    let ledger = crate::budget_file::path(&fixture.profile);
    let before = fs::read(&ledger).unwrap();
    fixture.exchange(false);
    assert_eq!(
        blocked(&access, consent, NOW + 1).await,
        AccessError::LocalStateUnavailable
    );
    assert_eq!(
        blocked(&access, consent, NOW + 1).await,
        AccessError::NoCurrentReview
    );
    assert_eq!(fs::read(ledger).unwrap(), before);
    fixture.restore(false);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_parent_exchange_during_transport_withholds_settlement_and_preserves_the_original_debit()
{
    let fixture = ProfileAncestry::new();
    let access = Arc::new(PantaAccess::for_review(&fixture.profile).unwrap());
    let consent = access
        .review(&search("research"), AttemptKind::Initial)
        .unwrap()
        .consent_id;
    let (handoff, handed_off) = oneshot::channel();
    let (release, reply_ready) = oneshot::channel();
    let checked = Arc::clone(&access);
    let result = tokio::spawn(async move {
        access
            .confirm_with(
                consent,
                move |_| async move {
                    handoff.send(()).unwrap();
                    reply_ready.await.unwrap();
                    Ok(first_page(NOW))
                },
                || at(NOW),
            )
            .await
    });
    handed_off.await.unwrap();
    fixture.exchange(true);
    release.send(()).unwrap();
    assert_eq!(
        result.await.unwrap().unwrap_err(),
        AccessError::LocalStateUnavailable
    );
    // The request left the device, so this failure never claims otherwise.
    assert!(!checked.refused_before_charge(consent));
    fixture.restore(true);
    let reopened = PantaAccess::for_review(&fixture.profile).unwrap();
    let next = reopened
        .review(&search("another"), AttemptKind::Initial)
        .unwrap()
        .consent_id;
    assert_eq!(
        blocked(&reopened, next, NOW + 1).await,
        AccessError::UnsettledAttempt
    );
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn exchanging_the_provider_at_reservation_commit_withholds_both_debit_and_transport() {
    fn exchange(db: &rusqlite::Connection) {
        let named = Path::new(db.path().unwrap()).parent().unwrap();
        let provider = named.canonicalize().unwrap();
        let profile = provider.parent().unwrap();
        fs::rename(&provider, profile.join("original-provider")).unwrap();
        fs::rename(profile.join("standby-provider"), provider).unwrap();
    }

    let profile = tempdir().unwrap();
    let standby = tempdir().unwrap();
    drop(Budget::open(profile.path()).unwrap());
    drop(Budget::open(standby.path()).unwrap());
    let before = fs::read(crate::budget_file::path(standby.path())).unwrap();
    fs::rename(
        standby.path().join(PROVIDER),
        profile.path().join("standby-provider"),
    )
    .unwrap();
    let access = PantaAccess::for_review(profile.path()).unwrap();
    access
        .budget
        .lock()
        .unwrap()
        .ready()
        .unwrap()
        .before_reservation_commit = Some(exchange);
    let consent = access
        .review(&search("research"), AttemptKind::Initial)
        .unwrap()
        .consent_id;
    assert_eq!(
        blocked(&access, consent, NOW).await,
        AccessError::LocalStateUnavailable
    );
    // The check right after the exchange stopped the charge before its commit.
    assert!(access.refused_before_charge(consent));
    assert_eq!(
        blocked(&access, consent, NOW).await,
        AccessError::NoCurrentReview
    );
    assert_eq!(
        fs::read(crate::budget_file::path(profile.path())).unwrap(),
        before
    );
    drop(access);
    let original = profile
        .path()
        .join("original-provider/request-budget.sqlite3");
    let db =
        rusqlite::Connection::open_with_flags(original, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let count: i64 = db
        .query_row("SELECT count(*) FROM attempts", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn substitution_after_the_final_path_check_cannot_open_the_new_root() {
    for existing in [false, true] {
        let parent = tempdir().unwrap();
        let profile = parent.path().join("profile");
        let original = parent.path().join("original");
        let standby = parent.path().join("standby");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&standby).unwrap();
        let before = existing.then(|| {
            drop(PantaAccess::open(&standby).unwrap());
            fs::read(crate::budget_file::path(&standby)).unwrap()
        });
        let mut access = PantaAccess::for_review(&profile).unwrap();
        let consent = access
            .review(&search("research"), AttemptKind::Initial)
            .unwrap()
            .consent_id;
        let moved = profile.clone();
        let held_original = original.clone();
        access.before_first_budget_open(move || {
            fs::rename(&moved, &held_original).unwrap();
            fs::rename(&standby, &moved).unwrap();
        });
        assert_eq!(
            blocked(&access, consent, NOW).await,
            AccessError::LocalStateUnavailable
        );
        assert_eq!(
            blocked(&access, consent, NOW).await,
            AccessError::NoCurrentReview
        );
        assert!(!parent.path().join("standby").exists());
        if let Some(before) = before {
            assert_eq!(
                fs::read(crate::budget_file::path(&profile)).unwrap(),
                before
            );
            assert_eq!(fs::read_dir(profile.join(PROVIDER)).unwrap().count(), 1);
        } else {
            assert_no_provider_history(&profile);
        }
        fs::rename(&profile, parent.path().join("checked-substitute")).unwrap();
        fs::rename(original, &profile).unwrap();
        assert_no_provider_history(&profile);
        let cold = PantaAccess::for_review(&profile).unwrap();
        assert!(
            attempt(
                &cold,
                &search("research"),
                AttemptKind::Initial,
                NOW,
                Ok(first_page(NOW))
            )
            .await
            .unwrap()
            .outcome
            .is_ok()
        );
    }
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn overlapping_confirmations_serialize_the_first_open_on_one_connection() {
    use std::{sync::mpsc, time::Duration};
    use tokio::sync::watch;

    let profile = tempdir().unwrap();
    let mut access = PantaAccess::for_review(profile.path()).unwrap();
    let first = access
        .review(&search("research"), AttemptKind::Initial)
        .unwrap();
    let (opening, at_open) = oneshot::channel();
    let (allow_open, may_open) = mpsc::channel();
    let may_open = Mutex::new(may_open);
    let timeout = Duration::from_secs(5);
    access.before_first_budget_open(move || {
        opening.send(()).unwrap();
        may_open
            .into_inner()
            .unwrap()
            .recv_timeout(timeout)
            .unwrap();
    });
    let access = Arc::new(access);
    let handoffs = Arc::new(AtomicUsize::new(0));
    let (settle, pending_reply) = watch::channel(false);
    let (finished, mut completed) = tokio::sync::mpsc::channel(2);

    let confirm = |consent_id| {
        let access = Arc::clone(&access);
        let handoffs = Arc::clone(&handoffs);
        let mut pending_reply = pending_reply.clone();
        let finished = finished.clone();
        tokio::spawn(async move {
            let result = access
                .confirm_with(
                    consent_id,
                    move |_| async move {
                        handoffs.fetch_add(1, Ordering::SeqCst);
                        pending_reply
                            .wait_for(|may_settle| *may_settle)
                            .await
                            .unwrap();
                        Ok(first_page(NOW))
                    },
                    || at(NOW),
                )
                .await;
            finished.send((consent_id, result)).await.unwrap();
        })
    };

    let first_task = confirm(first.consent_id);
    tokio::time::timeout(timeout, at_open)
        .await
        .unwrap()
        .unwrap();
    assert_no_provider_history(profile.path());
    let second = access
        .review(&search("chemistry"), AttemptKind::Initial)
        .unwrap();
    let second_task = confirm(second.consent_id);
    allow_open.send(()).unwrap();

    let (loser, result) = tokio::time::timeout(timeout, completed.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.unwrap_err(), AccessError::UnsettledAttempt);
    assert_eq!(
        blocked(&access, loser, NOW).await,
        AccessError::NoCurrentReview
    );
    settle.send(true).unwrap();
    let (winner, result) = tokio::time::timeout(timeout, completed.recv())
        .await
        .unwrap()
        .unwrap();
    assert_ne!(winner, loser);
    assert_eq!(result.unwrap().consent_id, winner);
    assert_eq!(handoffs.load(Ordering::SeqCst), 1);
    first_task.await.unwrap();
    second_task.await.unwrap();
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn independent_first_confirmations_share_one_published_budget() {
    use std::{sync::Barrier, time::Duration};
    use tokio::sync::{mpsc, watch};

    let profile = tempdir().unwrap();
    let gate = Arc::new(Barrier::new(2));
    let handoffs = Arc::new(AtomicUsize::new(0));
    let (release, response) = watch::channel(false);
    let (finished, mut results) = mpsc::channel(2);
    let mut tasks = Vec::new();
    for query in ["research", "chemistry"] {
        let mut access = PantaAccess::for_review(profile.path()).unwrap();
        let gate = Arc::clone(&gate);
        let handoffs = Arc::clone(&handoffs);
        let response = response.clone();
        let finished = finished.clone();
        access.before_first_budget_open(move || {
            gate.wait();
        });
        let consent = access
            .review(&search(query), AttemptKind::Initial)
            .unwrap()
            .consent_id;
        tasks.push((access, consent, handoffs, response, finished));
    }
    assert_no_provider_history(profile.path());
    let tasks: Vec<_> = tasks
        .into_iter()
        .map(|(access, consent, handoffs, mut response, finished)| {
            tokio::spawn(async move {
                let result = access
                    .confirm_with(
                        consent,
                        move |_| async move {
                            handoffs.fetch_add(1, Ordering::SeqCst);
                            response.wait_for(|ready| *ready).await.unwrap();
                            Ok(first_page(NOW))
                        },
                        || at(NOW),
                    )
                    .await;
                finished.send(result).await.unwrap();
            })
        })
        .collect();
    let timeout = Duration::from_secs(5);
    let refused = tokio::time::timeout(timeout, results.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        refused,
        Err(AccessError::UnsettledAttempt | AccessError::LocalStateUnavailable)
    ));
    release.send(true).unwrap();
    let received = tokio::time::timeout(timeout, results.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(received.unwrap().outcome.is_ok());
    assert_eq!(handoffs.load(Ordering::SeqCst), 1);
    for task in tasks {
        task.await.unwrap();
    }
    let db = rusqlite::Connection::open_with_flags(
        crate::budget_file::path(profile.path()),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let total: (i64, i64) = db
        .query_row(
            "SELECT count(*),sum(state='finished') FROM attempts",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(total, (1, 1));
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
    let access = Arc::new(PantaAccess::for_review(dir.path()).unwrap());
    let second = PantaAccess::for_review(dir.path()).unwrap();
    let (started_tx, started_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let pending = access
        .review(&search("research"), AttemptKind::Initial)
        .unwrap();
    let another = search("another");
    let competing = second.review(&another, AttemptKind::Initial).unwrap();
    #[cfg(any(target_os = "linux", windows))]
    assert_no_provider_history(dir.path());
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
    assert_eq!(
        blocked(&second, competing.consent_id, NOW).await,
        AccessError::UnsettledAttempt
    );
    assert_eq!(
        blocked(&second, competing.consent_id, NOW).await,
        AccessError::NoCurrentReview
    );
    let same_connection = access.review(&another, AttemptKind::Initial).unwrap();
    assert_eq!(
        blocked(&access, same_connection.consent_id, NOW).await,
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
    let held = PantaAccess::for_review(dir.path()).unwrap();
    let before_expiry = held.review(&another, AttemptKind::Initial).unwrap();
    assert!(matches!(
        blocked(&held, before_expiry.consent_id, NOW + 59).await,
        AccessError::WaitUntil(_)
    ));
    assert!(
        attempt(
            &second,
            &another,
            AttemptKind::Initial,
            NOW + 61,
            Ok(first_page(NOW + 61))
        )
        .await
        .unwrap()
        .outcome
        .is_ok()
    );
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
