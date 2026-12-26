use super::*;
use crate::{RetryDelay, budget::Settlement, budget_file};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    sync::{Arc, Barrier},
};
use tempfile::{TempDir, tempdir};

const START: i64 = 100_000;
fn brief() -> ReviewedBrief {
    ReviewedBrief::new(
        "software engineer",
        Some("ZH"),
        Some(SwissLocation::Physical),
        true,
    )
    .unwrap()
}
fn goal() -> Uuid {
    Uuid::new_v4()
}
fn db(profile: &Path) -> Connection {
    Connection::open_with_flags(
        budget_file::path(profile),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .unwrap()
}
fn scalar(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}
fn files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(path: &Path, root: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                out.push((path.strip_prefix(root).unwrap().to_owned(), vec![]));
                walk(&path, root, out);
            } else {
                out.push((
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read(path).unwrap(),
                ));
            }
        }
    }
    let mut out = vec![];
    walk(root, root, &mut out);
    out.sort();
    out
}
fn legacy() -> (TempDir, Uuid, Uuid) {
    let dir = tempdir().unwrap();
    let mut budget = Budget::open(dir.path()).unwrap();
    let consent = goal();
    let brief_id = goal();
    budget
        .reserve(consent, brief_id, &[3; 32], AttemptKind::Initial, START)
        .unwrap();
    budget
        .settle(
            consent,
            Settlement::Retry {
                delay: RetryDelay::Seconds(10),
                provider_wide: true,
            },
            START,
        )
        .unwrap();
    (dir, consent, brief_id)
}
fn opt_in(searches: &mut RetainedSearches, goal: Uuid, now: i64) -> ReviewedSearchStart {
    searches
        .review_start(goal, brief(), true, now)
        .unwrap()
        .unwrap()
}
// Commit a synthetic ledger fixture through the budget transaction used by
// the migration and capacity tests. Public retained confirmation stays held.
fn commit_fixture_start(
    budget: &mut Budget,
    review: ReviewedSearchStart,
    now: i64,
) -> Result<ReviewedSearchStart, AccessError> {
    let admission = RetainedAdmission {
        collection: review.collection,
        goal: review.goal,
        brief: review.brief.clone(),
    };
    budget.reserve_with_collection(
        review.consent,
        review.brief_id,
        &operation_key(&admission.brief),
        AttemptKind::Initial,
        now,
        Some(&admission),
    )?;
    Ok(review)
}

fn charge_fixture(searches: &mut RetainedSearches, goal: Uuid, now: i64) -> ReviewedSearchStart {
    let review = opt_in(searches, goal, now);
    let mut budget = Budget::open(searches.profile.as_path()).unwrap();
    commit_fixture_start(&mut budget, review, now).unwrap()
}
#[test]
fn start_next_retry_negative_selection_and_dismissal_preserve_pristine_and_legacy_bytes() {
    let pristine = tempdir().unwrap();
    let (old, _, _) = legacy();
    let selected = goal();
    for dir in [pristine.path(), old.path()] {
        let mut searches = RetainedSearches::new(dir);
        let before = files(dir);
        let active = opt_in(&mut searches, selected, START + 60_001);
        assert!(searches.dismiss(active.consent));
        assert!(!searches.dismiss(active.consent));
        let active = opt_in(&mut searches, selected, START + 60_001);
        assert!(
            searches
                .review_start(selected, brief(), false, START + 60_001)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            searches
                .reserve_start(active.consent, START + 60_001, |_| Ok(()))
                .unwrap_err(),
            AccessError::NoCurrentReview
        );
        for select in [
            CollectionSelection::Next {
                collection: goal(),
                original_read: goal(),
            },
            CollectionSelection::Retry {
                collection: goal(),
                original_read: goal(),
            },
        ] {
            assert!(matches!(
                searches.select_predecessor(selected, select),
                Err(AccessError::NoCurrentReview)
            ));
        }
        let active = opt_in(&mut searches, selected, START + 60_001);
        assert_eq!(
            searches
                .reserve_start(active.consent, START + 60_001, |_| Err::<(), _>(
                    AccessError::NoCurrentReview
                ))
                .unwrap_err(),
            AccessError::NoCurrentReview
        );
        assert!(searches.list(selected).unwrap().is_empty());
        assert_eq!(files(dir), before);
    }
    let mut searches = RetainedSearches::new(old.path());
    let before = files(old.path());
    assert!(matches!(
        searches.review_start(selected, brief(), true, START + 9999),
        Err(AccessError::WaitUntil(110001))
    ));
    assert_eq!(files(old.path()), before);
}
#[test]
fn public_retained_confirmation_leaves_legacy_and_previous_retained_ledgers_unchanged() {
    let (legacy, original, _) = legacy();
    let retained = tempdir().unwrap();
    let selected = goal();
    let mut seeded = RetainedSearches::new(retained.path());
    let committed = charge_fixture(&mut seeded, selected, START);
    Budget::open(retained.path())
        .unwrap()
        .settle(committed.consent, Settlement::Finished, START)
        .unwrap();

    let now = START + 60_001;
    for (root, expected) in [
        (legacy.path(), None),
        (retained.path(), Some(committed.consent)),
    ] {
        let expected: Vec<_> = expected.into_iter().collect();
        let before = files(root);
        let mut searches = RetainedSearches::new(root);
        searches
            .with_current_goal(
                selected,
                |actual_root, actual_goal| {
                    assert_eq!(actual_root, root);
                    assert_eq!(actual_goal, selected);
                    Ok(())
                },
                |current| {
                    assert_eq!(
                        current
                            .list()?
                            .iter()
                            .map(|row| row.start_consent)
                            .collect::<Vec<_>>(),
                        expected
                    );
                    let review = current.review_start(brief(), true, now)?.unwrap();
                    assert_eq!(
                        current.reserve_start(review.consent, now).unwrap_err(),
                        AccessError::LocalStateUnavailable
                    );
                    assert_eq!(
                        current.reserve_start(review.consent, now).unwrap_err(),
                        AccessError::NoCurrentReview
                    );
                    assert_eq!(
                        current
                            .list()?
                            .iter()
                            .map(|row| row.start_consent)
                            .collect::<Vec<_>>(),
                        expected
                    );
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(files(root), before);
    }
    let ledger = db(legacy.path());
    assert_eq!(scalar(&ledger, "PRAGMA user_version"), 1);
    assert_eq!(scalar(&ledger, "SELECT count(*) FROM attempts"), 1);
    assert_eq!(
        ledger
            .query_row("SELECT consent FROM attempts", [], |row| row
                .get::<_, String>(0))
            .unwrap(),
        original.to_string()
    );
}

#[test]
fn retained_budget_debit_migrates_exact_legacy_history_and_excludes_an_already_open_old_writer() {
    let (dir, old_consent, old_brief) = legacy();
    let selected = goal();
    let legacy_reader = db(dir.path());
    let history = |db: &Connection| {
        db.query_row(
            "SELECT brief,operation,started,state,retry_at FROM attempts WHERE consent=?1",
            [old_consent.to_string()],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Vec<u8>>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .unwrap()
    };
    let before = history(&legacy_reader);
    let mut searches = RetainedSearches::new(dir.path());
    let result = charge_fixture(&mut searches, selected, START + 60_001);
    let current = db(dir.path());
    assert_eq!(scalar(&current, "PRAGMA user_version"), 2);
    assert_eq!(history(&current), before);
    assert_eq!(before.0, old_brief.to_string());
    assert_eq!(scalar(&current, "SELECT hold_until FROM provider"), 110001);
    assert_eq!(
        scalar(&current, "SELECT last_clock FROM provider"),
        START + 60_001
    );
    assert_eq!(scalar(&current, "SELECT count(*) FROM attempts"), 2);
    assert_eq!(
        scalar(&current, "SELECT count(*) FROM collection_attempts"),
        1
    );
    assert_eq!(
        scalar(&current, "SELECT count(*) FROM retained_collections"),
        1
    );
    let shelf = searches.list(selected).unwrap();
    assert_eq!(shelf.len(), 1);
    assert_eq!(shelf[0].brief, brief());
    assert_eq!(shelf[0].start_consent, result.consent);
    assert_eq!(shelf[0].brief_id, result.brief_id);
    assert!(searches.list(goal()).unwrap().is_empty());
    let mut ordinary = Budget::open(dir.path()).unwrap();
    assert_eq!(
        ordinary.reserve(
            goal(),
            goal(),
            &[9; 32],
            AttemptKind::Initial,
            START + 90_000
        ),
        Err(AccessError::UnsettledAttempt)
    );
    ordinary
        .settle(result.consent, Settlement::Finished, START + 60_002)
        .unwrap();
    // Exact INSERT used by the legacy binary, even with its original connection still open.
    assert!(legacy_reader.execute("INSERT INTO attempts(consent,brief,operation,started,state,retry_at) VALUES (?1,?2,?3,?4,'in_flight',0)",params![goal().to_string(),goal().to_string(),&[9u8;32][..],START+90_000]).is_err());
    ordinary
        .reserve(
            goal(),
            goal(),
            &[9; 32],
            AttemptKind::Initial,
            START + 90_000,
        )
        .unwrap();
    assert_eq!(
        scalar(&current, "SELECT count(*) FROM collection_attempts"),
        1
    );
}
#[test]
fn a_failed_original_debit_rolls_back_migration_header_and_attempt_link() {
    let (dir, existing, _) = legacy();
    let before = files(dir.path());
    let selected = goal();
    let operation = brief();
    let key = operation_key(&operation);
    let admission = RetainedAdmission {
        collection: goal(),
        goal: selected,
        brief: operation,
    };
    let mut budget = Budget::open(dir.path()).unwrap();
    // Duplicate the original consent only at the actual attempt INSERT, after migration
    // and after the new header INSERT. The retained operation has a distinct brief.
    assert_eq!(
        budget.reserve_with_collection(
            existing,
            goal(),
            &key,
            AttemptKind::Initial,
            START + 60_001,
            Some(&admission)
        ),
        Err(UNAVAILABLE)
    );
    drop(budget);
    assert_eq!(files(dir.path()), before);
    assert_eq!(scalar(&db(dir.path()), "PRAGMA user_version"), 1);
}
#[test]
fn stale_or_malformed_budget_storage_never_becomes_a_new_search() {
    let dir = tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let review = opt_in(&mut searches, goal(), START);
    let mut ordinary = Budget::open(dir.path()).unwrap();
    let previous = goal();
    ordinary
        .reserve(previous, goal(), &[2; 32], AttemptKind::Initial, START)
        .unwrap();
    ordinary
        .settle(
            previous,
            Settlement::Retry {
                delay: RetryDelay::Seconds(60),
                provider_wide: true,
            },
            START,
        )
        .unwrap();
    let before = files(dir.path());
    assert_eq!(
        searches
            .reserve_start(review.consent, START + 1, |_| Ok(()))
            .unwrap_err(),
        AccessError::LocalStateUnavailable
    );
    assert_eq!(
        commit_fixture_start(&mut ordinary, review, START + 1).unwrap_err(),
        AccessError::WaitUntil(160001)
    );
    assert_eq!(files(dir.path()), before);
    let conn = db(dir.path());
    conn.pragma_update(None, "user_version", 99).unwrap();
    let before = files(dir.path());
    assert!(matches!(
        searches.list(goal()),
        Err(AccessError::LocalStateUnavailable)
    ));
    assert!(
        searches
            .review_start(goal(), brief(), true, START + 90000)
            .is_err()
    );
    assert_eq!(files(dir.path()), before);
    conn.pragma_update(None, "user_version", 1).unwrap();
    let rv = opt_in(&mut searches, goal(), START + 90000);
    conn.execute("UPDATE attempts SET consent='not-a-uuid'", [])
        .unwrap();
    let before = files(dir.path());
    assert_eq!(
        searches
            .reserve_start(rv.consent, START + 90000, |_| Ok(()))
            .unwrap_err(),
        UNAVAILABLE
    );
    assert_eq!(
        commit_fixture_start(&mut ordinary, rv, START + 90000).unwrap_err(),
        AccessError::LocalStateUnavailable
    );
    assert_eq!(files(dir.path()), before);
}
#[test]
fn capacity_is_shared_by_live_and_unsettled_searches_and_concurrent_last_slot_admissions() {
    let dir = tempdir().unwrap();
    let goals = [goal(), goal(), goal(), goal(), goal()];
    let mut searches = RetainedSearches::new(dir.path());
    let mut now = START;
    for (group, g) in goals.iter().take(4).enumerate() {
        for _ in 0..if group == 3 { 15 } else { 16 } {
            let charged = charge_fixture(&mut searches, *g, now);
            Budget::open(dir.path())
                .unwrap()
                .settle(charged.consent, Settlement::Finished, now)
                .unwrap();
            now += 60_001;
        }
    }
    assert!(matches!(
        searches.review_start(goals[0], brief(), true, now),
        Err(AccessError::CollectionCapacity)
    ));
    let barrier = Arc::new(Barrier::new(2));
    let threads: Vec<_> = [goals[3], goals[4]]
        .into_iter()
        .map(|g| {
            let barrier = barrier.clone();
            let root = dir.path().to_owned();
            std::thread::spawn(move || {
                let mut s = RetainedSearches::new(&root);
                let review = opt_in(&mut s, g, now);
                let mut budget = Budget::open(&root).unwrap();
                barrier.wait();
                commit_fixture_start(&mut budget, review, now)
            })
        })
        .collect();
    let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    let winning = results.into_iter().find_map(Result::ok).unwrap();
    let conn = db(dir.path());
    assert_eq!(scalar(&conn, "SELECT count(*) FROM attempts"), 64);
    assert_eq!(
        scalar(&conn, "SELECT count(*) FROM retained_collections"),
        64
    );
    Budget::open(dir.path())
        .unwrap()
        .settle(winning.consent, Settlement::Finished, now)
        .unwrap();
    assert!(matches!(
        searches.review_start(goals[4], brief(), true, now + 60_001),
        Err(AccessError::CollectionCapacity)
    ));
    assert_eq!(searches.list(goals[0]).unwrap().len(), 16);
    assert_eq!(scalar(&conn, "SELECT count(*) FROM attempts"), 64);
}
#[test]
fn stored_sizes_and_original_scope_are_checked_before_a_header_can_be_used() {
    let dir = tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let g = goal();
    let charged = charge_fixture(&mut searches, g, START);
    let original = searches.list(g).unwrap();
    assert_eq!(original.len(), 1);
    assert_eq!(original[0].goal, g);
    assert_eq!(original[0].start_consent, charged.consent);
    let conn = db(dir.path());
    let other = goal();
    conn.execute(
        "UPDATE retained_collections SET goal=?1",
        [other.to_string()],
    )
    .unwrap();
    assert!(matches!(
        searches.list(other),
        Err(AccessError::LocalStateUnavailable)
    ));
    conn.execute("UPDATE retained_collections SET goal=?1", [g.to_string()])
        .unwrap();
    conn.execute_batch("PRAGMA ignore_check_constraints=ON; UPDATE retained_collections SET header=zeroblob(4097);").unwrap();
    assert!(matches!(
        searches.list(g),
        Err(AccessError::LocalStateUnavailable)
    ));
    assert_eq!(scalar(&conn, "SELECT count(*) FROM attempts"), 1);
    assert_eq!(charged.goal, g);
}
#[test]
fn copied_ledger_and_replaced_or_missing_private_paths_fail_closed() {
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let g = goal();
    let mut original = RetainedSearches::new(a.path());
    charge_fixture(&mut original, g, START);
    let copied = RetainedSearches::new(b.path());
    drop(Budget::open(b.path()).unwrap());
    fs::copy(budget_file::path(a.path()), budget_file::path(b.path())).unwrap();
    let before = files(b.path());
    assert!(matches!(
        copied.list(g),
        Err(AccessError::LocalStateUnavailable)
    ));
    assert_eq!(files(b.path()), before);
    fs::remove_file(budget_file::path(b.path())).unwrap();
    assert!(matches!(
        copied.list(g),
        Err(AccessError::LocalStateUnavailable)
    ));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(budget_file::path(a.path()), budget_file::path(b.path()))
            .unwrap();
        assert!(matches!(
            copied.list(g),
            Err(AccessError::LocalStateUnavailable)
        ));
        fs::remove_file(budget_file::path(b.path())).unwrap();
        fs::hard_link(budget_file::path(a.path()), budget_file::path(b.path())).unwrap();
        assert!(matches!(
            original.list(g),
            Err(AccessError::LocalStateUnavailable)
        ));
    }
}

#[test]
fn the_current_native_goal_guard_covers_passive_access_and_the_protected_first_debit() {
    struct Witness<'a> {
        profile: &'a Path,
        consent: Uuid,
    }
    impl Drop for Witness<'_> {
        fn drop(&mut self) {
            let seen = protected_reader(self.profile).unwrap().unwrap().read(|rows| {
                Ok(rows.query_row(
                    "SELECT EXISTS(SELECT 1 FROM attempts a JOIN collection_attempts x ON a.consent=x.consent WHERE a.consent=?1 AND a.state='in_flight')",
                    [self.consent.to_string()], |row| row.get::<_, bool>(0),
                )?)
            }).unwrap();
            assert!(
                seen,
                "scope released before the original debit and link committed"
            );
        }
    }
    let dir = tempdir().unwrap();
    let selected = goal();
    let foreign = goal();
    let mut searches = RetainedSearches::new(dir.path());
    let preview = searches
        .with_current_goal(
            selected,
            |root, g| {
                assert_eq!(root, dir.path());
                assert_eq!(g, selected);
                Ok(())
            },
            |current| current.review_start(brief(), true, START),
        )
        .unwrap()
        .unwrap();
    let privacy = |_: &Path, _: Uuid| Err::<(), _>(AccessError::NoCurrentReview);
    assert_eq!(
        searches.with_current_goal(selected, privacy, |_| -> Result<(), AccessError> {
            panic!("unauthorized passive read ran")
        }),
        Err(AccessError::NoCurrentReview)
    );
    assert!(matches!(
        searches.with_current_goal(
            selected,
            |_, _| Ok(()),
            |current| current.reserve_start(preview.consent, START)
        ),
        Err(AccessError::NoCurrentReview)
    ));
    let retired = searches
        .with_current_goal(
            selected,
            |_, _| Ok(()),
            |current| current.review_start(brief(), true, START),
        )
        .unwrap()
        .unwrap();
    assert!(
        searches
            .with_current_goal(foreign, |_, _| Ok(()), |current| current.list())
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        searches.with_current_goal(
            selected,
            |_, _| Ok(()),
            |current| current.reserve_start(retired.consent, START)
        ),
        Err(AccessError::NoCurrentReview)
    ));
    let changed = searches
        .with_current_goal(
            selected,
            |_, _| Ok(()),
            |current| current.review_start(brief(), true, START),
        )
        .unwrap()
        .unwrap();
    let revised = ReviewedBrief::new(
        "software engineer",
        Some("ZH"),
        Some(SwissLocation::RemoteEligible),
        true,
    )
    .unwrap();
    let fresh = searches
        .with_current_goal(
            selected,
            |_, _| Ok(()),
            |current| current.review_start(revised, true, START),
        )
        .unwrap()
        .unwrap();
    assert_eq!(changed.url, fresh.url);
    assert!(matches!(
        searches.with_current_goal(
            selected,
            |_, _| Ok(()),
            |current| current.reserve_start(changed.consent, START)
        ),
        Err(AccessError::NoCurrentReview)
    ));
    assert!(files(dir.path()).is_empty());
    // The superseding native review remains the only first-write authority.
    let charged = searches
        .with_current_goal(
            selected,
            |_, _| {
                Ok(Witness {
                    profile: dir.path(),
                    consent: fresh.consent,
                })
            },
            |current| {
                assert_eq!(current.goal, fresh.goal);
                current.reserve_start(fresh.consent, START)
            },
        )
        .unwrap();
    assert_eq!(
        charged.charge.operation.reviewed_identity(),
        (fresh.brief_id, &fresh.url)
    );
    let prior = files(dir.path());
    let held = searches.with_current_goal(
        foreign,
        |_, _| Ok(()),
        |current| {
            current.select_predecessor(CollectionSelection::Next {
                collection: fresh.collection,
                original_read: fresh.consent,
            })
        },
    );
    assert!(matches!(held, Err(AccessError::NoCurrentReview)));
    assert_eq!(files(dir.path()), prior);
}

#[test]
fn a_replaced_reviewed_profile_or_legacy_file_cannot_receive_the_delayed_charge() {
    let root = tempdir().unwrap();
    let profile = root.path().join("active");
    fs::create_dir(&profile).unwrap();
    let mut searches = RetainedSearches::new(&profile);
    let review = opt_in(&mut searches, goal(), START);
    fs::rename(&profile, root.path().join("earlier")).unwrap();
    fs::create_dir(&profile).unwrap();
    assert_eq!(
        searches
            .reserve_start(review.consent, START, |_| Ok(()))
            .unwrap_err(),
        UNAVAILABLE
    );
    assert!(files(&profile).is_empty());
    let (old, _, _) = legacy();
    let mut searches = RetainedSearches::new(old.path());
    let review = opt_in(&mut searches, goal(), START + 60_001);
    let ledger = budget_file::path(old.path());
    let previous = old.path().join("old.sqlite3");
    fs::rename(&ledger, &previous).unwrap();
    fs::copy(&previous, &ledger).unwrap();
    let before = files(old.path());
    assert_eq!(
        searches
            .reserve_start(review.consent, START + 60_001, |_| Ok(()))
            .unwrap_err(),
        UNAVAILABLE
    );
    assert_eq!(files(old.path()), before);
}

#[test]
fn locked_or_unrecognized_schema_and_pristine_invalid_clock_refuse_without_writes() {
    let (old, _, _) = legacy();
    let selected = goal();
    let mut searches = RetainedSearches::new(old.path());
    let conn = db(old.path());
    conn.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let before = files(old.path());
    assert!(matches!(
        searches.list(selected),
        Err(AccessError::LocalStateUnavailable)
    ));
    assert!(matches!(
        searches.review_start(selected, brief(), true, START + 60_001),
        Err(AccessError::LocalStateUnavailable)
    ));
    assert_eq!(files(old.path()), before);
    conn.execute_batch("ROLLBACK").unwrap();
    conn.execute_batch("CREATE TRIGGER unexpected BEFORE INSERT ON attempts BEGIN SELECT RAISE(FAIL,'unexpected'); END").unwrap();
    let before = files(old.path());
    assert!(matches!(
        searches.review_start(selected, brief(), true, START + 60_001),
        Err(AccessError::LocalStateUnavailable)
    ));
    assert_eq!(files(old.path()), before);
    let fresh = tempdir().unwrap();
    let mut searches = RetainedSearches::new(fresh.path());
    assert!(matches!(
        searches.review_start(selected, brief(), true, -1),
        Err(AccessError::ClockChanged)
    ));
    let review = opt_in(&mut searches, selected, START);
    assert_eq!(
        searches
            .reserve_start(review.consent, -1, |_| Ok(()))
            .unwrap_err(),
        AccessError::LocalStateUnavailable
    );
    let admission = Connection::open_in_memory().unwrap();
    admission.execute_batch(budget::SCHEMA).unwrap();
    assert_eq!(
        Budget::check_admission(
            &admission,
            review.brief_id,
            &operation_key(&review.brief),
            AttemptKind::Initial,
            -1,
        ),
        Err(AccessError::ClockChanged)
    );
    assert!(files(fresh.path()).is_empty());
}

#[test]
fn abrupt_exit_before_retained_migration_commit_reopens_the_original_ledger() {
    const CHILD: &str = "KAREERO_TEST_RETENTION_MIGRATION_CHILD";
    if let Some(path) = std::env::var_os(CHILD) {
        let dir = Path::new(&path);
        assert!(dir.join("migration-child-fixture").is_file());
        let mut budget = Budget::open(dir).unwrap();
        budget.before_reservation_commit = Some(|db| {
            db.cache_flush().unwrap();
            std::process::exit(86);
        });
        let terms = brief();
        let key = operation_key(&terms);
        let collection = RetainedAdmission {
            collection: goal(),
            goal: goal(),
            brief: terms,
        };
        budget
            .reserve_with_collection(
                goal(),
                goal(),
                &key,
                AttemptKind::Initial,
                START + 60_001,
                Some(&collection),
            )
            .unwrap();
        panic!("child passed the pre-commit interruption");
    }
    let (dir, old, _) = legacy();
    fs::write(dir.path().join("migration-child-fixture"), b"synthetic").unwrap();
    let before = files(dir.path());
    let module = module_path!().split_once("::").unwrap().1;
    let case = format!(
        "{module}::abrupt_exit_before_retained_migration_commit_reopens_the_original_ledger"
    );
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &case])
        .env(CHILD, dir.path())
        .output()
        .unwrap();
    assert_eq!(child.status.code(), Some(86), "{:?}", child);
    // Inspect the hot journal before the deliberate writable opener recovers it.
    assert!(
        dir.path()
            .join("swiss-listing-access/request-budget.sqlite3-journal")
            .is_file()
    );
    let after_crash = files(dir.path());
    let searches = RetainedSearches::new(dir.path());
    let _ = searches.list(goal());
    assert_eq!(files(dir.path()), after_crash);
    drop(Budget::open(dir.path()).unwrap());
    assert_eq!(files(dir.path()), before);
    let recovered = db(dir.path());
    assert_eq!(scalar(&recovered, "PRAGMA user_version"), 1);
    assert_eq!(scalar(&recovered, "SELECT count(*) FROM attempts"), 1);
    let consent: String = recovered
        .query_row("SELECT consent FROM attempts", [], |row| row.get(0))
        .unwrap();
    assert_eq!(consent, old.to_string());
}

#[test]
fn concurrent_legacy_migrators_share_all_existing_attempt_states_and_one_new_debit() {
    let (dir, _, _) = legacy();
    let mut original = Budget::open(dir.path()).unwrap();
    let at = START + 60_001;
    let closed = goal();
    let open = goal();
    original
        .reserve(closed, goal(), &[2; 32], AttemptKind::Initial, at)
        .unwrap();
    original.settle(closed, Settlement::Finished, at).unwrap();
    original
        .reserve(open, goal(), &[4; 32], AttemptKind::Initial, at)
        .unwrap();
    let mut previewer = RetainedSearches::new(dir.path());
    let before = files(dir.path());
    assert!(matches!(
        previewer.review_start(goal(), brief(), true, at),
        Err(AccessError::UnsettledAttempt)
    ));
    assert_eq!(files(dir.path()), before);
    original.settle(open, Settlement::Finished, at).unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let threads: Vec<_> = (0..2)
        .map(|_| {
            let dir = dir.path().to_owned();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let mut searches = RetainedSearches::new(&dir);
                let preview = opt_in(&mut searches, goal(), at);
                let mut budget = Budget::open(&dir).unwrap();
                barrier.wait();
                commit_fixture_start(&mut budget, preview, at)
            })
        })
        .collect();
    let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(AccessError::UnsettledAttempt)))
            .count(),
        1
    );
    let db = db(dir.path());
    assert_eq!(scalar(&db, "PRAGMA user_version"), 2);
    assert_eq!(scalar(&db, "SELECT count(*) FROM retained_collections"), 1);
    assert_eq!(scalar(&db, "SELECT count(*) FROM collection_attempts"), 1);
    assert_eq!(scalar(&db, "SELECT count(*) FROM attempts"), 4);
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM attempts WHERE state='finished'"),
        2
    );
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM attempts WHERE state='retryable'"),
        1
    );
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM attempts WHERE state='in_flight'"),
        1
    );
    assert_eq!(scalar(&db, "SELECT hold_until FROM provider"), 110001);
}

#[cfg(target_os = "linux")]
#[test]
fn guarded_legacy_preview_uses_the_original_budget_without_charging_or_migrating() {
    use std::cell::Cell;
    struct CurrentGoal<'a>(&'a Cell<bool>);
    impl Drop for CurrentGoal<'_> {
        fn drop(&mut self) {
            self.0.set(false);
        }
    }
    let (profile, _, _) = legacy();
    let before = files(profile.path());
    let owner = goal();
    let live = Cell::new(false);
    let mut searches = RetainedSearches::new(profile.path());
    let review = searches
        .with_current_goal(
            owner,
            |root, selected| {
                assert_eq!(root, profile.path());
                assert_eq!(selected, owner);
                live.set(true);
                Ok(CurrentGoal(&live))
            },
            |current| {
                assert!(live.get());
                assert!(current.list()?.is_empty());
                assert!(matches!(
                    current.review_start(brief(), true, START + 1),
                    Err(AccessError::WaitUntil(_))
                ));
                let review = current
                    .review_start(brief(), true, START + 60_001)?
                    .unwrap();
                assert!(live.get());
                Ok(review)
            },
        )
        .unwrap();
    assert!(!live.get());
    assert_eq!(review.goal, owner);
    assert_eq!(
        review.root_identity,
        budget_file::profile_identity(profile.path()).unwrap()
    );
    assert_eq!(
        review.ledger_binding,
        budget_file::binding(profile.path()).unwrap()
    );
    let denied = searches.with_current_goal(
        owner,
        |_, _| Err::<(), _>(AccessError::NoCurrentReview),
        |_| -> Result<(), AccessError> { panic!("a refused caller reached the budget") },
    );
    assert_eq!(denied, Err(AccessError::NoCurrentReview));
    assert_eq!(files(profile.path()), before);
}

#[cfg(target_os = "linux")]
#[test]
fn a_legacy_snapshot_requires_the_same_reviewed_file_and_withholds_a_disputed_read() {
    use std::cell::Cell;
    let (profile, _, _) = legacy();
    let before = files(profile.path());
    let original = budget_file::path(profile.path());
    let old_name = profile.path().join("held-original");
    let other_name = profile.path().join("equal-byte-copy");
    fs::copy(&original, &other_name).unwrap();
    let origin = budget::ReadOrigin::capture(profile.path()).unwrap();
    fs::rename(&original, &old_name).unwrap();
    fs::rename(&other_name, &original).unwrap();
    let foreign = origin.snapshot(profile.path(), |_, _| -> Result<(), AccessError> {
        panic!("a copied budget reached the original review")
    });
    assert_eq!(foreign, Err(AccessError::LocalStateUnavailable));
    fs::rename(&original, &other_name).unwrap();
    fs::rename(&old_name, &original).unwrap();
    let computed = Cell::new(false);
    let result = origin.snapshot(profile.path(), |db, version| {
        assert_eq!(version, 1);
        let count: i64 = db.query_row("SELECT count(*) FROM attempts", [], |row| row.get(0))?;
        assert_eq!(count, 1);
        computed.set(true);
        fs::rename(&original, &old_name).unwrap();
        fs::rename(&other_name, &original).unwrap();
        fs::rename(&original, &other_name).unwrap();
        fs::rename(&old_name, &original).unwrap();
        Ok(count)
    });
    assert!(computed.get());
    assert_eq!(result, Err(AccessError::LocalStateUnavailable));
    assert_eq!(fs::read(&other_name).unwrap(), fs::read(&original).unwrap());
    fs::remove_file(other_name).unwrap();
    assert_eq!(files(profile.path()), before);
}

#[test]
fn original_first_outcome_survives_reopen_without_another_admission() {
    let dir = tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let selected = goal();
    let review = opt_in(&mut searches, selected, START);
    let charged = searches
        .reserve_start(review.consent, START, |_| Ok(()))
        .unwrap();
    let check = |searches: &mut RetainedSearches, goal| {
        searches.with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                let origin = current.pin_shelf()?;
                current.with_original_first_result(&origin, review.collection, review.consent, Ok)
            },
        )
    };
    let charged_bytes = files(dir.path());
    assert!(matches!(
        check(&mut searches, selected).unwrap(),
        RetainedFirstResult::InFlight
    ));
    assert_eq!(files(dir.path()), charged_bytes);

    let body = br#"{"count":null,"page_count":0,"limit":5,"offset":0,"has_more":false,"next_offset":null,"snapshot_at":"2026-12-01T00:00:00Z","query":"software engineer","interpreted_terms":["software","engineer"],"query_truncated":false,"jobs":[]}"#;
    let page = review
        .brief
        .read_first_page(&crate::Response {
            status: 200,
            content_type: Some("application/json"),
            retry_after: None,
            received_at: time::OffsetDateTime::from_unix_timestamp(101).unwrap(),
            body,
        })
        .unwrap();
    let mut early = page.clone();
    early.received_at = time::OffsetDateTime::from_unix_timestamp(99).unwrap();
    let early = charged.charge.operation.fixture_first_page(early);
    assert!(
        charged
            .settle_first(
                FirstSettlement::Page {
                    page: early,
                    request_id: None
                },
                START + 1000
            )
            .is_err()
    );
    let other_operation = ReadOperation::first(review.brief.clone());
    let crossed_page = other_operation.fixture_first_page(page.clone());
    assert!(
        charged
            .settle_first(
                FirstSettlement::Page {
                    page: crossed_page,
                    request_id: None
                },
                START + 1000
            )
            .is_err()
    );
    let page = charged.charge.operation.fixture_first_page(page);
    let mut crossed = charged.clone();
    crossed.collection = goal();
    assert!(
        crossed
            .settle_first(
                FirstSettlement::Page {
                    page: page.clone(),
                    request_id: None
                },
                START + 1000
            )
            .is_err()
    );
    assert_eq!(files(dir.path()), charged_bytes);
    let ordinary = protected_reader(dir.path()).unwrap().unwrap();
    assert!(
        ordinary
            .verify_before_transport(
                review.consent,
                review.brief_id,
                &operation_key(&review.brief)
            )
            .is_err()
    );

    charged
        .settle_first(
            FirstSettlement::Page {
                page,
                request_id: Some("receipt-1".into()),
            },
            START + 1000,
        )
        .unwrap();
    drop(charged);
    drop(searches);
    let settled = files(dir.path());
    let mut reopened = RetainedSearches::new(dir.path());
    let RetainedFirstResult::Settled {
        observed,
        outcome: RetainedFirstOutcome::Page { page, request_id },
    } = check(&mut reopened, selected).unwrap()
    else {
        panic!("recorded page required")
    };
    assert_eq!(observed, START + 1000);
    assert_eq!(page.disposition(), crate::PageDisposition::Empty);
    assert_eq!(request_id.as_deref(), Some("receipt-1"));
    assert!(check(&mut reopened, goal()).is_err());
    assert_eq!(files(dir.path()), settled);
}

#[test]
fn first_failure_and_ordinary_attempts_share_the_original_hold() {
    let dir = tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let selected = goal();
    let review = opt_in(&mut searches, selected, START);
    let charge = searches
        .reserve_start(review.consent, START, |_| Ok(()))
        .unwrap();
    charge
        .settle_first(
            FirstSettlement::ResponseFailure {
                failure: crate::ProviderFailure::RateLimited(RetryDelay::Seconds(10)),
                request_id: None,
            },
            START + 1,
        )
        .unwrap();
    let original = files(dir.path());
    assert!(
        charge
            .settle_first(FirstSettlement::WithdrawnBeforeHandoff, START + 2)
            .is_err()
    );
    assert_eq!(files(dir.path()), original);
    let (root, _) = ReviewRoot::pin_protected_review(dir.path()).unwrap();
    let ordinary = ProtectedBudget::open(dir.path(), Arc::new(root), true).unwrap();
    assert_eq!(
        ordinary.reserve(
            goal(),
            goal(),
            &[6; 32],
            AttemptKind::Initial,
            START + 10_001
        ),
        Err(AccessError::WaitUntil(START + 10_002))
    );
    let consent = goal();
    ordinary
        .reserve(
            consent,
            goal(),
            &[6; 32],
            AttemptKind::Initial,
            START + 10_002,
        )
        .unwrap();
    ordinary
        .settle(consent, Settlement::Finished, START + 10_003)
        .unwrap();

    let result = searches
        .with_current_goal(
            selected,
            |_, _| Ok(()),
            |current| {
                let origin = current.pin_shelf()?;
                current.with_original_first_result(&origin, review.collection, review.consent, Ok)
            },
        )
        .unwrap();
    assert!(matches!(result, RetainedFirstResult::Settled {
        outcome: RetainedFirstOutcome::Failure { failure: RetainedFirstFailure::Response {
            failure: crate::ProviderFailure::RateLimited(RetryDelay::Seconds(10)), retry_at: Some(deadline)
        }, .. }, ..
    } if deadline == START + 10_002));
}

#[test]
fn first_withdrawal_and_unretainable_page_are_distinct_closed_outcomes() {
    for withdraw in [false, true] {
        let dir = tempdir().unwrap();
        let mut searches = RetainedSearches::new(dir.path());
        let selected = goal();
        let review = opt_in(&mut searches, selected, START);
        let charge = searches
            .reserve_start(review.consent, START, |_| Ok(()))
            .unwrap();
        drop(searches);
        let prior = files(dir.path());
        assert!(
            charge
                .settle_first(
                    FirstSettlement::DispatchedFailure(crate::ReadFailure::InvalidRequest),
                    START + 1
                )
                .is_err()
        );
        assert_eq!(files(dir.path()), prior);

        let evidence = if withdraw {
            FirstSettlement::WithdrawnBeforeHandoff
        } else {
            let body = br#"{"count":null,"page_count":0,"limit":5,"offset":0,"has_more":false,"next_offset":null,"snapshot_at":"2026-12-01T00:00:00Z","query":"software engineer","interpreted_terms":["software","engineer"],"query_truncated":false,"jobs":[]}"#;
            let mut page = review
                .brief
                .read_first_page(&crate::Response {
                    status: 200,
                    content_type: Some("application/json"),
                    retry_after: None,
                    received_at: time::OffsetDateTime::from_unix_timestamp(101).unwrap(),
                    body,
                })
                .unwrap();
            page.interpreted_terms.push("x".repeat(201));
            FirstSettlement::Page {
                page: charge.charge.operation.fixture_first_page(page),
                request_id: None,
            }
        };
        charge.settle_first(evidence, START + 1000).unwrap();
        let mut reopened = RetainedSearches::new(dir.path());
        let result = reopened
            .with_current_goal(
                selected,
                |_, _| Ok(()),
                |current| {
                    let origin = current.pin_shelf()?;
                    current.with_original_first_result(
                        &origin,
                        review.collection,
                        review.consent,
                        Ok,
                    )
                },
            )
            .unwrap();
        let RetainedFirstResult::Settled {
            outcome:
                RetainedFirstOutcome::Failure {
                    failure,
                    request_id: None,
                },
            ..
        } = result
        else {
            panic!("closed failure required")
        };
        assert_eq!(
            failure,
            if withdraw {
                RetainedFirstFailure::Withdrawn
            } else {
                RetainedFirstFailure::Response {
                    failure: crate::ProviderFailure::InvalidResponse,
                    retry_at: None,
                }
            }
        );
    }
}

#[test]
fn first_settlement_rejects_an_earlier_clock_and_rejoins_exact_committed_evidence() {
    use super::retained_settlement::{FirstCommit, verify_first_settled};

    let dir = tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let selected = goal();
    let review = opt_in(&mut searches, selected, START);
    let charged = searches
        .reserve_start(review.consent, START, |_| Ok(()))
        .unwrap();
    {
        let db = Connection::open(
            dir.path()
                .join("swiss-listing-access/request-budget-v3.sqlite3"),
        )
        .unwrap();
        let mode: String = db
            .query_row("PRAGMA journal_mode=PERSIST", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "persist");
        assert_eq!(
            db.execute(
                "UPDATE provider SET last_clock=?1 WHERE singleton=1",
                [START + 1]
            )
            .unwrap(),
            1
        );
    }
    let before = files(dir.path());
    assert!(
        charged
            .settle_first(FirstSettlement::WithdrawnBeforeHandoff, START)
            .is_err()
    );
    assert_eq!(files(dir.path()), before);
    charged
        .settle_first(FirstSettlement::WithdrawnBeforeHandoff, START + 1)
        .unwrap();

    let original = protected_reader(dir.path()).unwrap().unwrap();
    original
        .read(|rows| {
            let expected = rows.query_row(
                "SELECT observed,digest FROM retained_outcomes WHERE consent=?1",
                [review.consent.to_string()],
                |row| {
                    Ok(FirstCommit {
                        observed: row.get(0)?,
                        digest: row.get::<_, Vec<u8>>(1)?.try_into().unwrap(),
                    })
                },
            )?;
            verify_first_settled(rows, original.binding(), &charged.charge, expected)?;
            assert!(
                verify_first_settled(
                    rows,
                    original.binding(),
                    &charged.charge,
                    FirstCommit {
                        observed: expected.observed + 1,
                        ..expected
                    }
                )
                .is_err()
            );
            let mut wrong = expected.digest;
            wrong[0] ^= 1;
            assert!(
                verify_first_settled(
                    rows,
                    original.binding(),
                    &charged.charge,
                    FirstCommit {
                        digest: wrong,
                        ..expected
                    }
                )
                .is_err()
            );
            Ok(())
        })
        .unwrap();
}

#[test]
fn damaged_foreign_outcome_does_not_poison_a_shelf_or_authorize_accounting() {
    let dir = tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let foreign = goal();
    let selected = goal();
    let review = opt_in(&mut searches, foreign, START);
    let charge = searches
        .reserve_start(review.consent, START, |_| Ok(()))
        .unwrap();
    charge
        .settle_first(FirstSettlement::WithdrawnBeforeHandoff, START)
        .unwrap();
    let local = opt_in(&mut searches, selected, START + 1);
    let local_charge = searches
        .reserve_start(local.consent, START + 1, |_| Ok(()))
        .unwrap();
    drop(local_charge);
    drop(charge);
    drop(searches);
    {
        // Modify only the synthetic payload and keep the original PERSIST pair and schema.
        let db = Connection::open(
            dir.path()
                .join("swiss-listing-access/request-budget-v3.sqlite3"),
        )
        .unwrap();
        let mode: String = db
            .query_row("PRAGMA journal_mode=PERSIST", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "persist");
        assert_eq!(
            db.execute(
                "UPDATE retained_outcomes SET outcome=x'00' WHERE consent=?1",
                [review.consent.to_string()]
            )
            .unwrap(),
            1
        );
    }
    let before = files(dir.path());
    let mut cold = RetainedSearches::new(dir.path());
    cold.with_current_goal(
        selected,
        |_, _| Ok(()),
        |current| {
            let origin = current.pin_shelf()?;
            assert_eq!(current.with_original_list(&origin, Ok)?.len(), 1);
            assert!(matches!(
                current.with_original_first_result(&origin, local.collection, local.consent, Ok)?,
                RetainedFirstResult::InFlight
            ));
            for (collection, consent) in [
                (review.collection, review.consent),
                (local.collection, review.consent),
                (review.collection, local.consent),
            ] {
                assert!(matches!(
                    current.with_original_first_result(&origin, collection, consent, Ok),
                    Err(AccessError::NoCurrentReview)
                ));
            }
            Ok(())
        },
    )
    .unwrap();
    cold.with_current_goal(
        foreign,
        |_, _| Ok(()),
        |current| {
            let origin = current.pin_shelf()?;
            assert!(matches!(
                current.with_original_first_result(&origin, review.collection, review.consent, Ok),
                Err(AccessError::LocalStateUnavailable)
            ));
            Ok(())
        },
    )
    .unwrap();
    let (root, _) = ReviewRoot::pin_protected_review(dir.path()).unwrap();
    let ordinary = ProtectedBudget::open(dir.path(), Arc::new(root), true).unwrap();
    assert_eq!(
        ordinary.reserve(goal(), goal(), &[7; 32], AttemptKind::Initial, START + 2),
        Err(UNAVAILABLE)
    );
    assert_eq!(files(dir.path()), before);
}

#[test]
fn cloned_charge_has_only_one_durable_terminal_transition() {
    let dir = tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let selected = goal();
    let review = opt_in(&mut searches, selected, START);
    let charged = searches
        .reserve_start(review.consent, START, |_| Ok(()))
        .unwrap();
    let duplicate = charged.clone();
    let start = Barrier::new(2);
    let (a, b) = std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            start.wait();
            charged.settle_first(FirstSettlement::WithdrawnBeforeHandoff, START)
        });
        start.wait();
        let other = duplicate.settle_first(FirstSettlement::WithdrawnBeforeHandoff, START);
        (worker.join().unwrap(), other)
    });
    assert!(!(a.is_ok() && b.is_ok()));
    let result = searches
        .with_current_goal(
            selected,
            |_, _| Ok(()),
            |current| {
                let origin = current.pin_shelf()?;
                current.with_original_first_result(&origin, review.collection, review.consent, Ok)
            },
        )
        .unwrap();
    assert!(matches!(
        result,
        RetainedFirstResult::Settled {
            observed: START,
            outcome: RetainedFirstOutcome::Failure {
                failure: RetainedFirstFailure::Withdrawn,
                request_id: None
            },
        }
    ));
}

#[test]
fn legacy_confirmation_cannot_charge_a_stamped_review() {
    for protected in [false, true] {
        let dir = tempdir().unwrap();
        let selected = goal();
        let mut searches = RetainedSearches::new(dir.path());
        if protected {
            let review = opt_in(&mut searches, selected, START);
            let earlier = searches
                .reserve_start(review.consent, START, |_| Ok(()))
                .unwrap();
            earlier
                .settle_first(FirstSettlement::WithdrawnBeforeHandoff, START)
                .unwrap();
        }
        let stamp = RetainedEntryStamp::issue();
        searches
            .with_current_goal(
                selected,
                |_, _| Ok(()),
                |current| {
                    let review = current
                        .review_start_for_entry(brief(), true, START + 1, &stamp)?
                        .unwrap();
                    let before = files(dir.path());
                    assert!(matches!(
                        current.reserve_start(goal(), START + 1),
                        Err(AccessError::NoCurrentReview)
                    ));
                    assert_eq!(files(dir.path()), before);
                    assert!(matches!(
                        current.reserve_start(review.consent, START + 1),
                        Err(AccessError::NoCurrentReview)
                    ));
                    assert_eq!(files(dir.path()), before);
                    assert!(matches!(
                        current.reserve_start_for_entry(review.consent, START + 1, &stamp),
                        Err(AccessError::NoCurrentReview)
                    ));
                    assert_eq!(files(dir.path()), before);
                    Ok(())
                },
            )
            .unwrap();
    }
}

#[test]
fn stale_entry_consent_keeps_the_current_review_but_wrong_stamp_retires_its_own() {
    let dir = tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let selected = goal();
    let stamp = RetainedEntryStamp::issue();
    let wrong = RetainedEntryStamp::issue();
    searches
        .with_current_goal(
            selected,
            |_, _| Ok(()),
            |current| {
                let older = current
                    .review_start_for_entry(brief(), true, START, &stamp)?
                    .unwrap();
                let latest = current
                    .review_start_for_entry(brief(), true, START, &stamp)?
                    .unwrap();
                let before = files(dir.path());
                assert!(matches!(
                    current.reserve_start_for_entry(older.consent, START, &wrong),
                    Err(AccessError::NoCurrentReview)
                ));
                assert_eq!(files(dir.path()), before);
                assert!(current.dismiss(latest.consent));

                let latest = current
                    .review_start_for_entry(brief(), true, START, &stamp)?
                    .unwrap();
                assert!(matches!(
                    current.reserve_start_for_entry(latest.consent, START, &wrong),
                    Err(AccessError::NoCurrentReview)
                ));
                assert!(!current.dismiss(latest.consent));
                assert_eq!(files(dir.path()), before);
                Ok(())
            },
        )
        .unwrap();
}

#[test]
fn forgetting_the_exact_first_result_keeps_accounting_in_both_settlement_orders() {
    for settle_first in [false, true] {
        let dir = tempdir().unwrap();
        let mut searches = RetainedSearches::new(dir.path());
        let target = goal();
        let review = opt_in(&mut searches, target, START);
        let charge = searches
            .reserve_start(review.consent, START, |_| Ok(()))
            .unwrap();
        let settle = || {
            charge.settle_first(
                FirstSettlement::ResponseFailure {
                    failure: crate::ProviderFailure::RateLimited(RetryDelay::Seconds(10)),
                    request_id: None,
                },
                START + 1,
            )
        };
        let (origin, removal) = searches
            .with_current_goal(
                target,
                |_, _| Ok(()),
                |current| {
                    let origin = current.pin_shelf()?;
                    let witness = current.with_original_first_selection(
                        &origin,
                        review.collection,
                        review.consent,
                        |_, _, witness| Ok(witness),
                    )?;
                    let removal = current.review_forget(&origin, &witness)?;
                    Ok((origin, removal))
                },
            )
            .unwrap();
        let id = removal.operation();
        if settle_first {
            settle().unwrap();
            assert!(
                searches
                    .with_current_goal(
                        target,
                        |_, _| Ok(()),
                        |current| { current.confirm_forget(&origin, removal) }
                    )
                    .is_err()
            );
        } else {
            assert_eq!(
                searches
                    .with_current_goal(
                        target,
                        |_, _| Ok(()),
                        |current| { current.confirm_forget(&origin, removal) }
                    )
                    .unwrap(),
                RetainedForgetStatus::Confirmed
            );
            assert!(matches!(
                charge.history.with_retained_send_read(
                    &charge.charge,
                    || Ok(START + 1),
                    |decision| {
                        assert!(matches!(
                            decision,
                            super::retained_settlement::FirstSendRead::RemovedBeforePoll(_)
                        ));
                        Ok(())
                    }
                ),
                Ok(super::retained_settlement::FirstSendRead::RemovedBeforePoll(_))
            ));
            settle().unwrap();
        }
        let mut reopened = RetainedSearches::new(dir.path());
        reopened
            .with_current_goal(
                target,
                |_, _| Ok(()),
                |current| {
                    let fresh = current.pin_shelf()?;
                    if settle_first {
                        let witness = current.with_original_first_selection(
                            &fresh,
                            review.collection,
                            review.consent,
                            |_, _, witness| Ok(witness),
                        )?;
                        let replacement = current.review_forget(&fresh, &witness)?;
                        assert_ne!(replacement.operation(), id);
                        assert_eq!(
                            current.check_forget(&fresh, review.collection, review.consent, id)?,
                            RetainedForgetStatus::Uncertain
                        );
                        let operation = replacement.operation();
                        assert_eq!(
                            current.confirm_forget(&fresh, replacement)?,
                            RetainedForgetStatus::Confirmed
                        );
                        assert_eq!(
                            current.check_forget(
                                &fresh,
                                review.collection,
                                review.consent,
                                operation
                            )?,
                            RetainedForgetStatus::Confirmed
                        );
                    } else {
                        assert_eq!(
                            current.check_forget(&fresh, review.collection, review.consent, id)?,
                            RetainedForgetStatus::Confirmed
                        );
                    }
                    assert_eq!(
                        current.check_forget(
                            &fresh,
                            review.collection,
                            review.consent,
                            Uuid::new_v4()
                        )?,
                        RetainedForgetStatus::Uncertain
                    );
                    assert!(current.list()?.is_empty());
                    assert!(
                        current
                            .with_original_first_result(
                                &fresh,
                                review.collection,
                                review.consent,
                                Ok
                            )
                            .is_err()
                    );
                    Ok(())
                },
            )
            .unwrap();
        assert!(settle().is_err());
        let (root, _) = ReviewRoot::pin_protected_review(dir.path()).unwrap();
        let ordinary = ProtectedBudget::open(dir.path(), Arc::new(root), true).unwrap();
        assert_eq!(
            ordinary.reserve(
                goal(),
                goal(),
                &[6; 32],
                AttemptKind::Initial,
                START + 10_001
            ),
            Err(AccessError::WaitUntil(START + 10_002)),
        );
        assert_eq!(
            ordinary
                .read(|rows| {
                    rows.query_row("SELECT count(*) FROM attempts", [], |row| {
                        row.get::<_, i64>(0)
                    })
                    .map_err(Into::into)
                })
                .unwrap(),
            1
        );
    }
}

#[test]
fn the_indexed_shelf_reuses_live_slots_without_erasing_prior_debits() {
    let dir = tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let goals = [goal(), goal(), goal(), goal(), goal()];
    let make_brief = |index| {
        ReviewedBrief::new(&format!("research project {index}"), None, None, false).unwrap()
    };
    let mut original = Vec::new();
    for index in 0..64 {
        let target = goals[index / 16];
        let now = START + index as i64 * 60_001;
        let review = searches
            .review_start(target, make_brief(index), true, now)
            .unwrap()
            .unwrap();
        let charge = searches
            .reserve_start(review.consent, now, |_| Ok(()))
            .unwrap();
        charge
            .settle_first(FirstSettlement::WithdrawnBeforeHandoff, now)
            .unwrap();
        if index < 8 {
            original.push((review.collection, review.consent));
        }
    }
    let now = START + 64 * 60_001;
    for target in [goals[0], goals[4]] {
        assert!(matches!(
            searches.review_start(target, make_brief(64), true, now),
            Err(AccessError::CollectionCapacity)
        ));
    }
    let target = goals[0];
    let receipts = searches
        .with_current_goal(
            target,
            |_, _| Ok(()),
            |current| {
                let origin = current.pin_shelf()?;
                let mut receipts = Vec::new();
                for (collection, consent) in original {
                    let witness = current.with_original_first_selection(
                        &origin,
                        collection,
                        consent,
                        |_, _, witness| Ok(witness),
                    )?;
                    let review = current.review_forget(&origin, &witness)?;
                    let operation = review.operation();
                    assert_eq!(
                        current.confirm_forget(&origin, review)?,
                        RetainedForgetStatus::Confirmed
                    );
                    receipts.push((collection, consent, operation));
                }
                Ok(receipts)
            },
        )
        .unwrap();
    assert_eq!(searches.list(target).unwrap().len(), 8);
    for index in 64..72 {
        let now = START + index as i64 * 60_001;
        let review = searches
            .review_start(target, make_brief(index), true, now)
            .unwrap()
            .unwrap();
        let charge = searches
            .reserve_start(review.consent, now, |_| Ok(()))
            .unwrap();
        charge
            .settle_first(FirstSettlement::WithdrawnBeforeHandoff, now)
            .unwrap();
    }
    let mut reopened = RetainedSearches::new(dir.path());
    reopened
        .with_current_goal(
            target,
            |_, _| Ok(()),
            |current| {
                let origin = current.pin_shelf()?;
                assert_eq!(current.list()?.len(), 16);
                for (collection, consent, operation) in receipts {
                    assert_eq!(
                        current.check_forget(&origin, collection, consent, operation)?,
                        RetainedForgetStatus::Confirmed
                    );
                }
                Ok(())
            },
        )
        .unwrap();
    let history = protected_reader(dir.path()).unwrap().unwrap();
    let counts = history
        .read(|rows| {
            Ok((
                rows.query_row("SELECT count(*) FROM attempts", [], |row| {
                    row.get::<_, i64>(0)
                })?,
                rows.query_row(
                    "SELECT count(*) FROM retained_collections WHERE removed=0",
                    [],
                    |row| row.get::<_, i64>(0),
                )?,
                rows.query_row("SELECT count(*) FROM retained_outcomes", [], |row| {
                    row.get::<_, i64>(0)
                })?,
            ))
        })
        .unwrap();
    assert_eq!(counts, (72, 64, 64));
}

#[test]
fn damage_to_a_fixed_removal_receipt_cannot_prove_a_removal_or_dispatch_a_charge() {
    let dir = tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let target = goal();
    let review = opt_in(&mut searches, target, START);
    let charge = searches
        .reserve_start(review.consent, START, |_| Ok(()))
        .unwrap();
    let operation = searches
        .with_current_goal(
            target,
            |_, _| Ok(()),
            |current| {
                let origin = current.pin_shelf()?;
                let witness = current.with_original_first_selection(
                    &origin,
                    review.collection,
                    review.consent,
                    |_, _, witness| Ok(witness),
                )?;
                let removal = current.review_forget(&origin, &witness)?;
                let operation = removal.operation();
                assert_eq!(
                    current.confirm_forget(&origin, removal)?,
                    RetainedForgetStatus::Confirmed
                );
                Ok(operation)
            },
        )
        .unwrap();
    {
        let db = Connection::open(
            dir.path()
                .join("swiss-listing-access/request-budget-v3.sqlite3"),
        )
        .unwrap();
        let _: String = db
            .query_row("PRAGMA journal_mode=PERSIST", [], |row| row.get(0))
            .unwrap();
        let mut marker: Vec<u8> = db
            .query_row(
                "SELECT header FROM retained_collections WHERE collection=?1",
                [review.collection.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        marker[52] ^= 1;
        db.execute(
            "UPDATE retained_collections SET header=?1 WHERE collection=?2",
            rusqlite::params![marker, review.collection.to_string()],
        )
        .unwrap();
    }
    let before = files(dir.path());
    let mut cold = RetainedSearches::new(dir.path());
    let exact = cold.with_current_goal(
        target,
        |_, _| Ok(()),
        |current| {
            let origin = current.pin_shelf()?;
            current.check_forget(&origin, review.collection, review.consent, operation)
        },
    );
    assert!(exact.is_err());
    assert!(
        charge
            .history
            .with_retained_send_read(
                &charge.charge,
                || Ok(START + 1),
                |_| { panic!("damaged removal cannot start transport") }
            )
            .is_err()
    );
    assert!(
        charge
            .settle_first(FirstSettlement::WithdrawnBeforeHandoff, START + 1)
            .is_err()
    );
    assert_eq!(files(dir.path()), before);
}

fn next_request_reply(offset: u16, next: Option<u16>) -> crate::transport::Reply {
    use serde_json::json;

    let listing = |id: &str, location: &str| {
        json!({
            "id": id, "title": "Synthetic engineer", "source_enabled": true,
            "location_class": location, "employment_type": "Internship",
            "source_id": "example-board", "matched_posting_id": id,
            "source_url": "https://careers.example.org/opening",
            "matched_location": {"canton": "ZH", "basis": "observation",
                "source_id": "example-board", "source_job_id": id,
                "source_url": "https://careers.example.org/opening"}
        })
    };
    let mut unresolved = listing("U", "physical_ch");
    unresolved
        .as_object_mut()
        .unwrap()
        .remove("matched_location");
    let mut rows = vec![listing("A", "physical_ch"), unresolved];
    if offset != 0 {
        rows.extend([
            listing("B", "physical_ch"),
            listing("X", "remote_ch_eligible"),
        ]);
    }
    let body = json!({
        "page_count": rows.len(), "count": null, "limit": 5, "offset": offset,
        "has_more": next.is_some(), "next_offset": next,
        "snapshot_at": if offset == 0 {"2026-10-10T10:00:00Z"} else {"2026-10-10T11:00:00Z"},
        "query": "software engineer", "interpreted_terms": ["software", "engineer"],
        "query_truncated": false, "jobs": rows
    });
    crate::transport::Reply {
        status: 200,
        content_type: Some("application/json".into()),
        retry_after: None,
        request_id: None,
        received_at: time::OffsetDateTime::from_unix_timestamp(if offset == 0 { 101 } else { 102 })
            .unwrap(),
        body: serde_json::to_vec(&body).unwrap(),
        error_diagnostic: None,
    }
}

#[test]
fn cold_next_request_uses_the_verified_first_page_and_original_filters() {
    let dir = tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let selected = goal();
    let review = opt_in(&mut searches, selected, START);
    let charged = searches
        .reserve_start(review.consent, START, |_| Ok(()))
        .unwrap();
    let page = review
        .brief
        .read_first_page(&next_request_reply(0, Some(7)).response())
        .unwrap();
    assert_eq!(page.leads[0].id(), "A");
    assert_eq!(page.unresolved_leads[0].lead.id(), "U");
    charged
        .settle_first(
            FirstSettlement::Page {
                page: charged.charge.operation.fixture_first_page(page),
                request_id: Some("first-fixture".into()),
            },
            START + 1000,
        )
        .unwrap();
    drop(charged);
    drop(searches);

    let settled = files(dir.path());
    let mut reopened = RetainedSearches::new(dir.path());
    let pending = opt_in(&mut reopened, selected, START + 1001);
    reopened.with_current_goal(selected, |_, _| Ok(()), |current| {
        let origin = current.pin_shelf()?;
        let witness = current.with_original_first_selection(
            &origin, review.collection, review.consent, |_, _, witness| Ok(witness),
        )?;
        let next = current.derive_original_next(&origin, review.collection, review.consent, &witness)?
            .unwrap();
        assert_eq!(next.brief_id(), review.brief_id);
        assert_eq!(next.offset(), 7);
        assert_eq!(next.url().as_str(),
            "https://withpanta.com/api/v1/jobs?q=software+engineer&limit=5&region=ZH&engagement=internship&offset=7");
        assert!(current.derive_original_next(&origin, review.collection, review.consent, &witness)?
            .is_some_and(|again| again == next));
        assert!(current.derive_original_next(&origin, goal(), review.consent, &witness).is_err());
        assert!(current.derive_original_next(&origin, review.collection, goal(), &witness).is_err());
        let next_page = current.decode_original_next_fixture(
            &origin, review.collection, review.consent, &witness, &next_request_reply(7, Some(14)),
        )?;
        assert_eq!(next_page.offset, 7);
        assert_eq!(next_page.next_offset, Some(14));
        assert!(next_page.has_more());
        assert!(next_page.next_page_url().is_none());
        assert_eq!(next_page.snapshot_at.as_deref(), Some("2026-10-10T11:00:00Z"));
        assert_eq!(next_page.leads.iter().map(crate::JobLead::id).collect::<Vec<_>>(), ["B"]);
        assert_eq!(next_page.duplicates, 2);
        assert_eq!(next_page.excluded, 1);
        Ok(())
    }).unwrap();
    assert!(reopened.dismiss(pending.consent));
    assert_eq!(files(dir.path()), settled);
}

#[test]
fn next_request_refuses_changed_unsettled_failed_removed_and_corrupt_evidence() {
    for case in ["terminal", "failure", "removed", "corrupt", "missing"] {
        let dir = tempdir().unwrap();
        let mut searches = RetainedSearches::new(dir.path());
        let selected = goal();
        let review = opt_in(&mut searches, selected, START);
        let charged = searches
            .reserve_start(review.consent, START, |_| Ok(()))
            .unwrap();
        let capture = |searches: &mut RetainedSearches| {
            searches.with_current_goal(
                selected,
                |_, _| Ok(()),
                |current| {
                    let origin = current.pin_shelf()?;
                    let witness = current.with_original_first_selection(
                        &origin,
                        review.collection,
                        review.consent,
                        |_, _, witness| Ok(witness),
                    )?;
                    Ok((origin, witness))
                },
            )
        };
        let (origin, in_flight) = capture(&mut searches).unwrap();
        let derive = |searches: &mut RetainedSearches, witness: &RetainedFirstWitness| {
            searches.with_current_goal(
                selected,
                |_, _| Ok(()),
                |current| {
                    current.derive_original_next(
                        &origin,
                        review.collection,
                        review.consent,
                        witness,
                    )
                },
            )
        };
        let before = files(dir.path());
        assert!(derive(&mut searches, &in_flight).is_err(), "{case}");
        assert_eq!(files(dir.path()), before);
        let settlement = if case == "failure" {
            FirstSettlement::WithdrawnBeforeHandoff
        } else {
            let reply = next_request_reply(0, (case != "terminal").then_some(7));
            let page = review.brief.read_first_page(&reply.response()).unwrap();
            FirstSettlement::Page {
                page: charged.charge.operation.fixture_first_page(page),
                request_id: None,
            }
        };
        charged.settle_first(settlement, START + 1000).unwrap();
        drop(charged);
        let (_, settled) = capture(&mut searches).unwrap();
        assert!(derive(&mut searches, &in_flight).is_err(), "{case}");
        if case == "removed" {
            searches
                .with_current_goal(
                    selected,
                    |_, _| Ok(()),
                    |current| {
                        let proposal = current.review_forget(&origin, &settled)?;
                        assert_eq!(
                            current.confirm_forget(&origin, proposal)?,
                            RetainedForgetStatus::Confirmed
                        );
                        Ok(())
                    },
                )
                .unwrap();
        }
        if case == "corrupt" || case == "missing" {
            let db = Connection::open_with_flags(
                dir.path()
                    .join("swiss-listing-access/request-budget-v3.sqlite3"),
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )
            .unwrap();
            let mode: String = db
                .query_row("PRAGMA journal_mode=PERSIST", [], |row| row.get(0))
                .unwrap();
            assert_eq!(mode, "persist");
            assert_eq!(
                db.execute(
                    if case == "corrupt" {
                        "UPDATE retained_outcomes SET outcome=x'00'"
                    } else {
                        "DELETE FROM retained_outcomes"
                    },
                    [],
                )
                .unwrap(),
                1
            );
        }
        let before = files(dir.path());
        match case {
            "terminal" => assert!(derive(&mut searches, &settled).unwrap().is_none()),
            _ => assert!(derive(&mut searches, &settled).is_err(), "{case}"),
        }
        assert_eq!(files(dir.path()), before);
    }
}
