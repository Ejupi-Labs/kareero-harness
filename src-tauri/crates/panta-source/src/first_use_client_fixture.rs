//! Synthetic Linux history clients. Every profile belongs to this test's TempDir.
use super::*;
use rusqlite::{Connection, OpenFlags};
use std::{
    fs::{self, DirBuilder, OpenOptions},
    future::Future,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use tempfile::tempdir;

pub(super) const WHEN: i64 = 1_798_765_000;
const DIRECTORY: &str = "swiss-listing-access";
const LEGACY: &str = "request-budget.sqlite3";
const PROTECTED: &str = "request-budget-v3.sqlite3";
const JOURNAL: &str = "request-budget-v3.sqlite3-journal";
const HOLD_MS: i64 = (WHEN + 20) * 1000 + 1;
pub(super) type Cut = Box<dyn FnOnce() + Send>;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Member {
    name: String,
    device: u64,
    inode: u64,
    owner: u32,
    group: u32,
    mode: u32,
    links: u64,
    bytes: Vec<u8>,
}

pub(super) fn material(profile: &Path) -> Vec<Member> {
    fn original(name: String, path: &Path, directory: bool) -> Member {
        let meta = fs::symlink_metadata(path).unwrap();
        assert_eq!(meta.is_dir(), directory);
        assert!(directory || meta.is_file());
        assert!(meta.len() <= 256 * 1024);
        Member {
            name,
            device: meta.dev(),
            inode: meta.ino(),
            owner: meta.uid(),
            group: meta.gid(),
            mode: meta.mode(),
            links: meta.nlink(),
            bytes: if directory {
                Vec::new()
            } else {
                fs::read(path).unwrap()
            },
        }
    }
    let directory = profile.join(DIRECTORY);
    let mut members = vec![original(DIRECTORY.to_owned(), &directory, true)];
    for entry in fs::read_dir(&directory).unwrap() {
        let entry = entry.unwrap();
        members.push(original(
            entry.file_name().into_string().unwrap(),
            &entry.path(),
            false,
        ));
    }
    members.sort_by(|left, right| left.name.cmp(&right.name));
    members
}

fn names(members: &[Member]) -> Vec<&str> {
    members.iter().map(|member| member.name.as_str()).collect()
}

/// Test stand-in for the protected publisher. This does not qualify the v3 schema or writer.
fn publish_protected_fixture(profile: &Path) -> std::io::Result<()> {
    let directory = profile.join(DIRECTORY);
    DirBuilder::new().mode(0o700).create(&directory)?;
    for name in [PROTECTED, JOURNAL] {
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(directory.join(name))?;
    }
    let db =
        Connection::open_with_flags(directory.join(PROTECTED), OpenFlags::SQLITE_OPEN_READ_WRITE)
            .unwrap();
    assert_eq!(
        db.query_row("PRAGMA journal_mode=PERSIST", [], |row| row
            .get::<_, String>(0))
            .unwrap(),
        "persist"
    );
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    db.execute_batch(crate::budget::SCHEMA).unwrap();
    db.pragma_update(None, "application_id", 1263554132)
        .unwrap();
    db.pragma_update(None, "user_version", 3).unwrap();
    db.execute(
        "UPDATE provider SET hold_until=?1,last_clock=?2",
        [HOLD_MS, WHEN * 1000],
    )
    .unwrap();
    db.execute(
        "INSERT INTO attempts VALUES (?1,?2,?3,?4,'in_flight',0)",
        rusqlite::params![
            Uuid::from_u128(1).to_string(),
            Uuid::from_u128(2).to_string(),
            &[3u8; 32][..],
            WHEN * 1000
        ],
    )
    .unwrap();
    db.execute_batch("COMMIT").unwrap();
    drop(db);
    Ok(())
}

fn assert_accounting(
    profile: &Path,
    name: &str,
    version: i64,
    ids: (Uuid, Uuid),
    digest: &[u8],
    settled: (&str, i64),
) {
    let (consent, brief) = ids;
    let (state, retry_at) = settled;
    let before = material(profile);
    let db = Connection::open_with_flags(
        profile.join(DIRECTORY).join(name),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .unwrap();
    assert_eq!(
        db.query_row("PRAGMA application_id", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        1263554132
    );
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        version
    );
    assert_eq!(
        db.query_row(
            "SELECT singleton,hold_until,last_clock FROM provider",
            [],
            |row| Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?
            ))
        )
        .unwrap(),
        (1, HOLD_MS, WHEN * 1000)
    );
    let actual = db
        .query_row(
            "SELECT consent,brief,operation,started,state,retry_at FROM attempts",
            [],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        actual,
        (
            consent.to_string(),
            brief.to_string(),
            digest.to_vec(),
            WHEN * 1000,
            state.to_owned(),
            retry_at
        )
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM attempts", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    drop(db);
    assert_eq!(material(profile), before);
}

pub(super) async fn confirm_fixture_only(
    access: PantaAccess,
    seen: Arc<AtomicUsize>,
) -> Result<ReadReceipt, AccessError> {
    let operation =
        ReadOperation::first(ReviewedBrief::new("research", None, None, false).unwrap());
    let review = access.review(&operation, AttemptKind::Initial)?;
    access
        .confirm_with(
            review.consent_id,
            move |url| async move {
                assert_eq!(url, review.url);
                seen.fetch_add(1, Ordering::SeqCst);
                Ok(Reply {
                    status: 429,
                    content_type: Some("application/json".into()),
                    retry_after: Some("20".into()),
                    request_id: None,
                    received_at: OffsetDateTime::from_unix_timestamp(WHEN).unwrap(),
                    body: Vec::new(),
                    error_diagnostic: None,
                })
            },
            || OffsetDateTime::from_unix_timestamp(WHEN).unwrap(),
        )
        .await
}

/// The supplied historical client receives only a new test-owned profile.
pub(super) async fn compare_unmodified_client<F, Fut>(old: F)
where
    F: Fn(PathBuf, Arc<AtomicUsize>, Option<Cut>) -> Fut,
    Fut: Future<Output = Result<ReadReceipt, AccessError>>,
{
    let ordinary = tempdir().unwrap();
    let observed_absent = ordinary.path().join(DIRECTORY);
    assert!(!observed_absent.exists());
    let seen = Arc::new(AtomicUsize::new(0));
    let result = old(ordinary.path().to_owned(), Arc::clone(&seen), None)
        .await
        .unwrap();
    assert_eq!(seen.load(Ordering::SeqCst), 1);
    assert_eq!(
        result.outcome.unwrap_err(),
        ReadFailure::Source(ProviderFailure::RateLimited(RetryDelay::Seconds(20)))
    );
    let old_material = material(ordinary.path());
    assert_eq!(names(&old_material), [LEGACY, DIRECTORY]);
    assert_eq!(
        publish_protected_fixture(ordinary.path())
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(material(ordinary.path()), old_material);
    let brief = ReviewedBrief::new("research", None, None, false).unwrap();
    let key = Sha256::digest(brief.first_page_url().as_str().as_bytes());
    assert_accounting(
        ordinary.path(),
        LEGACY,
        1,
        (result.consent_id, result.brief_id),
        &key,
        ("retryable", HOLD_MS),
    );

    let protected = tempdir().unwrap();
    publish_protected_fixture(protected.path()).unwrap();
    let before = material(protected.path());
    assert_eq!(names(&before), [PROTECTED, JOURNAL, DIRECTORY]);
    let seen = Arc::new(AtomicUsize::new(0));
    assert!(matches!(
        old(protected.path().to_owned(), Arc::clone(&seen), None).await,
        Err(AccessError::LocalStateUnavailable)
    ));
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    assert_eq!(material(protected.path()), before);
    assert_accounting(
        protected.path(),
        PROTECTED,
        3,
        (Uuid::from_u128(1), Uuid::from_u128(2)),
        &[3; 32],
        ("in_flight", 0),
    );
}

pub(super) async fn compare_protected_publication_at_legacy_cut<F, Fut>(old: F)
where
    F: Fn(PathBuf, Arc<AtomicUsize>, Option<Cut>) -> Fut,
    Fut: Future<Output = Result<ReadReceipt, AccessError>>,
{
    let profile = tempdir().unwrap();
    let observed = Arc::new(Mutex::new(None));
    let cut = {
        let profile = profile.path().to_owned();
        let observed = Arc::clone(&observed);
        Box::new(move || {
            assert!(!profile.join(DIRECTORY).exists());
            publish_protected_fixture(&profile).unwrap();
            *observed.lock().unwrap() = Some(material(&profile));
        }) as Cut
    };
    let seen = Arc::new(AtomicUsize::new(0));
    assert!(matches!(
        old(profile.path().to_owned(), Arc::clone(&seen), Some(cut)).await,
        Err(AccessError::LocalStateUnavailable)
    ));
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    let before = observed
        .lock()
        .unwrap()
        .take()
        .expect("historical first-use cut was not reached");
    assert_eq!(material(profile.path()), before);
    assert_accounting(
        profile.path(),
        PROTECTED,
        3,
        (Uuid::from_u128(1), Uuid::from_u128(2)),
        &[3; 32],
        ("in_flight", 0),
    );
    assert!(matches!(
        old(profile.path().to_owned(), Arc::clone(&seen), None).await,
        Err(AccessError::LocalStateUnavailable)
    ));
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    assert_eq!(material(profile.path()), before);
}
