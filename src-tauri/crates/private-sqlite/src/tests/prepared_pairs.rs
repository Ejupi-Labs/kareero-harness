use super::*;
use std::fs::OpenOptions;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};

const NAME: &str = "registry.sqlite3";
const JOURNAL: &str = "registry.sqlite3-journal";
const CHILD: &str = "tests::prepared_pairs::separate_process_uses_the_previously_recorded_pair";
const CREATE: &str = "CREATE TABLE preparation_control(marker TEXT NOT NULL)";
const COUNT: &str = "SELECT count(*) FROM preparation_control";
const ADD: &str = "INSERT INTO preparation_control VALUES ('selected')";

struct HeldPair {
    path: PathBuf,
    root: File,
    dir: File,
    main: File,
    journal: File,
}

impl HeldPair {
    fn open(path: &Path, write: bool) -> Self {
        let dir = path.join("workspace");
        Self {
            path: path.into(),
            root: metadata_handle(path),
            dir: metadata_handle(&dir),
            main: metadata_handle(&dir.join(NAME)),
            journal: OpenOptions::new()
                .read(true)
                .write(write)
                .open(dir.join(JOURNAL))
                .unwrap(),
        }
    }
    fn pair(&self) -> PreparedPair<'_> {
        PreparedPair {
            main: PrivateStore {
                root_path: &self.path,
                root: self.root.as_fd(),
                directory_name: "workspace",
                directory: self.dir.as_fd(),
                leaf_name: NAME,
                leaf: self.main.as_fd(),
            },
            journal: self.journal.as_fd(),
        }
    }
    fn identities(&self) -> String {
        [&self.root, &self.dir, &self.main, &self.journal]
            .map(|f| {
                let metadata = f.metadata().unwrap();
                format!("{}:{}", metadata.dev(), metadata.ino())
            })
            .join("/")
    }
    fn initialize(&self) {
        assert_eq!(
            write_prepared_pair(self.pair(), &Current, |rows| {
                rows.execute(CREATE, [])?;
                Ok(())
            }),
            PreparedPairResult::CommittedCandidate(())
        );
    }
}

struct Current;
impl PreparedPairCustody for Current {
    fn originals_current(&self, _: PreparedPairUse) -> bool {
        true
    }
}

fn pristine() -> (TempDir, HeldPair) {
    let dir = tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let workspace = dir.path().join("workspace");
    fs::create_dir(&workspace).unwrap();
    fs::set_permissions(&workspace, fs::Permissions::from_mode(0o700)).unwrap();
    for leaf in [NAME, JOURNAL] {
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(workspace.join(leaf))
            .unwrap()
            .sync_all()
            .unwrap();
    }
    File::open(&workspace).unwrap().sync_all().unwrap();
    let pair = HeldPair::open(dir.path(), true);
    (dir, pair)
}

fn count(pair: &HeldPair) -> Result<i64, PrivateStoreUnavailable> {
    read_prepared_pair(pair.pair(), &Current, |rows| {
        Ok(rows.query_row(COUNT, [], |r| r.get(0))?)
    })
}
fn child(original: &HeldPair, action: &str, expected: i32) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", CHILD, "--nocapture"])
        .env("PREPARED_PAIR_FIXTURE", &original.path)
        .env("PREPARED_PAIR_ORIGINALS", original.identities())
        .env("PREPARED_PAIR_USE", action)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{:?} {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    if expected == 0 {
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    }
}
#[test]
#[ignore = "runs as a separate process of the prepared pair comparisons"]
fn separate_process_uses_the_previously_recorded_pair() {
    let action = std::env::var("PREPARED_PAIR_USE").unwrap();
    let write = action.starts_with("end-at-");
    let pair = HeldPair::open(
        Path::new(&std::env::var_os("PREPARED_PAIR_FIXTURE").unwrap()),
        write,
    );
    assert_eq!(
        pair.identities(),
        std::env::var("PREPARED_PAIR_ORIGINALS").unwrap()
    );
    if write {
        struct StopAt(PreparedPairUse, i32);
        impl PreparedPairCustody for StopAt {
            fn originals_current(&self, at: PreparedPairUse) -> bool {
                if self.0 == at {
                    std::process::exit(self.1);
                }
                true
            }
        }
        let guard = match action.as_str() {
            "end-at-invalidation" => StopAt(PreparedPairUse::BeforeHeaderInvalidation, 42),
            "end-at-sync" => StopAt(PreparedPairUse::AfterHeaderSync, 43),
            _ => panic!("unsupported child action"),
        };
        let _ = write_prepared_pair(pair.pair(), &guard, |rows| Ok(rows.execute(ADD, [])?));
        panic!("child did not reach the actual pager boundary");
    }
    match action.as_str() {
        "competing-reader" | "competing-writer" => {
            let competing_writer = action == "competing-writer";
            let access = if competing_writer {
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
            } else {
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            };
            let db = Connection::open_with_flags(pair.path.join("workspace").join(NAME), access)
                .unwrap();
            db.busy_timeout(Duration::ZERO).unwrap();
            let error = if competing_writer {
                db.execute_batch("BEGIN EXCLUSIVE").unwrap_err()
            } else {
                db.query_row(COUNT, [], |r| r.get::<_, i64>(0)).unwrap_err()
            };
            assert_eq!(error.sqlite_error_code(), Some(ErrorCode::DatabaseBusy));
        }
        "cold-empty" => assert_eq!(count(&pair), Ok(0)),
        "cold-one" => assert_eq!(count(&pair), Ok(1)),
        "cold-original-follow" => original_index_is_readable(&pair),
        "cold-held" => assert_eq!(count(&pair), Err(PrivateStoreUnavailable)),
        _ => panic!("unsupported child action"),
    }
}

const FOLLOW_TABLE: &str = "CREATE TABLE followed_company_follow_outcomes (association BLOB NOT NULL, outcome TEXT NOT NULL) STRICT";
const SAVE_FOLLOW: &str = "INSERT INTO followed_company_follow_outcomes VALUES (X'01','saved')";
const REBUILD_FOLLOWS: &str = "REINDEX main.followed_company_one_original_save";

fn maintenance_denied(rows: &PreparedRows<'_>) {
    assert_eq!(
        rows.execute(REBUILD_FOLLOWS, [])
            .unwrap_err()
            .sqlite_error_code(),
        Some(ErrorCode::AuthorizationForStatementDenied),
    );
}

fn original_index_is_readable(pair: &HeldPair) {
    read_prepared_pair(pair.pair(), &Current, |rows| {
        assert!(rows.create_original_follow_index().is_err());
        maintenance_denied(rows);
        let definition: String = rows.query_row(
            "SELECT sql FROM sqlite_schema WHERE type='index' AND name='followed_company_one_original_save'",
            [], |row| row.get(0),
        )?;
        assert_eq!(definition, "CREATE UNIQUE INDEX followed_company_one_original_save ON followed_company_follow_outcomes (association) WHERE outcome = 'saved'");
        let counts: (u32, u32) = rows.query_row(
            "SELECT count(*),sum(outcome='saved') FROM followed_company_follow_outcomes",
            [], |row| Ok((row.get(0)?,row.get(1)?)),
        )?;
        assert_eq!(counts, (2,1));
        assert!(rows.execute(SAVE_FOLLOW, []).is_err());
        Ok(())
    }).unwrap();
}

#[test]
fn the_original_follow_constraint_is_created_only_by_its_guarded_writer() {
    let (_temp, original) = pristine();
    assert_eq!(
        write_prepared_pair(original.pair(), &Current, |rows| {
            rows.execute(FOLLOW_TABLE, [])?;
            Ok(())
        }),
        PreparedPairResult::CommittedCandidate(())
    );
    let rollback = write_prepared_pair(original.pair(), &Current, |rows| {
        // Calling the ordinary SQL interface with the identical text cannot
        // supply the scoped internal index-fill authorization.
        assert_eq!(
            rows.execute(PreparedRows::ORIGINAL_FOLLOW_INDEX, [])
                .unwrap_err()
                .sqlite_error_code(),
            Some(ErrorCode::AuthorizationForStatementDenied)
        );
        rows.create_original_follow_index()?;
        maintenance_denied(rows);
        rows.execute(SAVE_FOLLOW, [])?;
        Err::<(), _>(PrivateStoreUnavailable)
    });
    assert_eq!(rollback, PreparedPairResult::RolledBack);
    let committed = write_prepared_pair(original.pair(), &Current, |rows| {
        let objects: u32 =
            rows.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
        assert_eq!(objects, 1);
        rows.create_original_follow_index()?;
        maintenance_denied(rows);
        assert!(rows.create_original_follow_index().is_err());
        maintenance_denied(rows);
        rows.execute(SAVE_FOLLOW, [])?;
        assert_eq!(
            rows.execute(SAVE_FOLLOW, [])
                .unwrap_err()
                .sqlite_error_code(),
            Some(ErrorCode::ConstraintViolation)
        );
        rows.execute(
            "INSERT INTO followed_company_follow_outcomes VALUES (X'01','already_followed')",
            [],
        )?;
        Ok(())
    });
    assert_eq!(committed, PreparedPairResult::CommittedCandidate(()));
    child(&original, "cold-original-follow", 0);
    let again = write_prepared_pair(original.pair(), &Current, |rows| {
        maintenance_denied(rows);
        assert!(rows.create_original_follow_index().is_err());
        maintenance_denied(rows);
        Err::<(), _>(PrivateStoreUnavailable)
    });
    assert!(!matches!(again, PreparedPairResult::CommittedCandidate(())));
    child(&original, "cold-original-follow", 0);
}

#[test]
fn initialized_empty_registry_and_later_changed_rows_survive_separate_cold_reads() {
    let (_temp, original) = pristine();
    child(&original, "cold-held", 0);
    original.initialize();
    child(&original, "cold-empty", 0);
    assert_eq!(
        write_prepared_pair(original.pair(), &Current, |rows| Ok(rows.execute(ADD, [])?)),
        PreparedPairResult::CommittedCandidate(1)
    );
    child(&original, "cold-one", 0);
    let mut inactive = [1; 28];
    original.journal.read_exact_at(&mut inactive, 0).unwrap();
    assert_eq!(inactive, [0; 28]);
}

#[test]
fn rejected_first_employer_choices_leave_the_same_pair_available_for_a_deliberate_retry() {
    let (_temp, original) = pristine();
    let identity = original.identities();
    for write_rows in [false, true] {
        let entered = Cell::new(false);
        let result = write_first_employer_pair(original.pair(), &Current, |rows| {
            entered.set(true);
            if write_rows {
                rows.execute(CREATE, [])?;
                rows.execute(ADD, [])?;
            }
            Err::<(), _>(PrivateStoreUnavailable)
        });
        assert!(entered.get());
        assert_eq!(result, PreparedPairResult::RolledBack);
        let reopened = HeldPair::open(&original.path, false);
        assert_eq!(reopened.identities(), identity);
        assert_eq!(reopened.main.metadata().unwrap().len(), 0);
        assert_eq!(reopened.journal.metadata().unwrap().len(), 0);
        child(&original, "cold-held", 0);
    }
    assert_eq!(
        write_first_employer_pair(original.pair(), &Current, |rows| {
            rows.execute(CREATE, [])?;
            Ok(rows.execute(ADD, [])?)
        }),
        PreparedPairResult::CommittedCandidate(1)
    );
    child(&original, "cold-one", 0);
    assert_eq!(original.identities(), identity);
    assert_eq!(
        write_first_employer_pair::<()>(original.pair(), &Current, |_| panic!(
            "already initialized"
        )),
        PreparedPairResult::CheckOriginal
    );
    assert_eq!(
        write_prepared_pair(original.pair(), &Current, |rows| {
            rows.execute(ADD, [])?;
            Err::<(), _>(PrivateStoreUnavailable)
        }),
        PreparedPairResult::RolledBack
    );
    let mut inactive = [1; 28];
    original.journal.read_exact_at(&mut inactive, 0).unwrap();
    assert_eq!(inactive, [0; 28]);
    child(&original, "cold-one", 0);
    assert_eq!(
        write_prepared_pair(original.pair(), &Current, |rows| Ok(rows.execute(ADD, [])?)),
        PreparedPairResult::CommittedCandidate(1)
    );
    assert_eq!(count(&HeldPair::open(&original.path, false)).unwrap(), 2);
}

#[test]
fn an_unproven_first_employer_rollback_never_confirms_no_effect() {
    struct LostClose;
    impl PreparedPairCustody for LostClose {
        fn originals_current(&self, at: PreparedPairUse) -> bool {
            at != PreparedPairUse::AfterClose
        }
    }
    let (_temp, original) = pristine();
    let entered = Cell::new(false);
    assert_eq!(
        write_first_employer_pair(original.pair(), &LostClose, |_| {
            entered.set(true);
            Err::<(), _>(PrivateStoreUnavailable)
        }),
        PreparedPairResult::CheckOriginal
    );
    assert!(entered.get());
    for bytes in [&[0; 28][..], &[1; 8][..]] {
        let (_temp, partial) = pristine();
        partial.journal.write_all_at(bytes, 0).unwrap();
        assert_eq!(
            write_first_employer_pair::<()>(partial.pair(), &Current, |_| panic!("partial pair")),
            PreparedPairResult::CheckOriginal
        );
        let mut after = vec![0; bytes.len()];
        partial.journal.read_exact_at(&mut after, 0).unwrap();
        assert_eq!(after, bytes);
        assert_eq!(partial.main.metadata().unwrap().len(), 0);
    }
}

#[test]
fn explicit_rollback_preserves_the_original_initialized_empty_registry() {
    let (_temp, original) = pristine();
    original.initialize();
    let result = write_prepared_pair(original.pair(), &Current, |rows| {
        rows.execute(ADD, [])?;
        Err::<(), _>(PrivateStoreUnavailable)
    });
    assert_eq!(result, PreparedPairResult::RolledBack);
    child(&original, "cold-empty", 0);
}

#[test]
fn passive_read_of_an_older_stock_persist_database_preserves_both_original_files() {
    let (_temp, original) = pristine();
    let path = original.path.join("workspace").join(NAME);
    let db = Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA journal_mode=PERSIST; PRAGMA synchronous=FULL; BEGIN")
        .unwrap();
    db.execute(CREATE, []).unwrap();
    db.execute(ADD, []).unwrap();
    db.execute_batch("COMMIT").unwrap();
    db.close().unwrap();
    let journal = path.with_file_name(JOURNAL);
    let original_bytes = (fs::read(&path).unwrap(), fs::read(&journal).unwrap());
    child(&original, "cold-one", 0);
    let held = HeldPair::open(&original.path, false);
    let result = read_prepared_pair(held.pair(), &Current, |rows| {
        assert!(rows.execute(ADD, []).is_err());
        assert!(rows.execute("COMMIT", []).is_err());
        assert!(
            rows.query_row("PRAGMA journal_mode=DELETE", [], |row| row
                .get::<_, String>(0))
                .is_err()
        );
        Ok(rows.query_row(COUNT, [], |row| row.get::<_, i64>(0))?)
    });
    assert_eq!(result, Ok(1));
    assert_eq!(
        original_bytes,
        (fs::read(&path).unwrap(), fs::read(&journal).unwrap())
    );
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 2);
}

#[test]
fn interruption_before_invalidation_holds_the_original_without_cold_replay() {
    let (_temp, original) = pristine();
    original.initialize();
    child(&original, "end-at-invalidation", 42);
    let path = original.path.join("workspace");
    let before = (
        fs::read(path.join(NAME)).unwrap(),
        fs::read(path.join(JOURNAL)).unwrap(),
    );
    child(&original, "cold-held", 0);
    assert_eq!(
        before,
        (
            fs::read(path.join(NAME)).unwrap(),
            fs::read(path.join(JOURNAL)).unwrap()
        )
    );
}

#[test]
fn interruption_after_actual_header_sync_allows_the_exact_cold_result() {
    let (_temp, original) = pristine();
    original.initialize();
    child(&original, "end-at-sync", 43);
    child(&original, "cold-one", 0);
}

#[test]
fn loss_of_result_custody_after_sync_returns_check_for_the_committed_original() {
    struct WithdrawAt(PreparedPairUse);
    impl PreparedPairCustody for WithdrawAt {
        fn originals_current(&self, at: PreparedPairUse) -> bool {
            at != self.0
        }
    }
    for at in [
        PreparedPairUse::AfterHeaderSync,
        PreparedPairUse::AfterClose,
    ] {
        let (_temp, original) = pristine();
        original.initialize();
        assert_eq!(
            write_prepared_pair(original.pair(), &WithdrawAt(at), |rows| Ok(
                rows.execute(ADD, [])?
            )),
            PreparedPairResult::CheckOriginal
        );
        child(&original, "cold-one", 0);
    }
}

#[test]
fn unavailable_initial_custody_and_a_withdrawn_header_cut_never_return_a_candidate() {
    struct Until(PreparedPairUse);
    impl PreparedPairCustody for Until {
        fn originals_current(&self, at: PreparedPairUse) -> bool {
            at != self.0
        }
    }
    let (_temp, original) = pristine();
    assert_eq!(
        write_prepared_pair(
            original.pair(),
            &Until(PreparedPairUse::OriginalObjects),
            |_| -> Result<(), PrivateStoreUnavailable> {
                panic!("SQL was admitted without original custody")
            }
        ),
        PreparedPairResult::CheckOriginal
    );
    assert_eq!(original.main.metadata().unwrap().len(), 0);
    assert_eq!(original.journal.metadata().unwrap().len(), 0);
    original.initialize();
    assert_eq!(
        write_prepared_pair(
            original.pair(),
            &Until(PreparedPairUse::BeforeHeaderInvalidation),
            |rows| Ok(rows.execute(ADD, [])?)
        ),
        PreparedPairResult::CheckOriginal
    );
    child(&original, "cold-held", 0);
}

#[test]
fn a_read_only_transaction_has_no_changed_page_commit_candidate() {
    let (_temp, original) = pristine();
    original.initialize();
    assert_eq!(
        write_prepared_pair(original.pair(), &Current, |rows| Ok(rows.query_row(
            COUNT,
            [],
            |r| r.get::<_, i64>(0)
        )?)),
        PreparedPairResult::CheckOriginal
    );
    child(&original, "cold-empty", 0);
}

#[test]
fn original_content_admission_occurs_once_before_the_first_pager_mutation() {
    struct FirstMutation<'a> {
        pair: &'a HeldPair,
        admitted: bool,
        cuts: Cell<usize>,
        closed: Cell<bool>,
    }
    impl PreparedPairCustody for FirstMutation<'_> {
        fn originals_current(&self, at: PreparedPairUse) -> bool {
            if at == PreparedPairUse::AfterClose {
                self.closed.set(true);
            }
            true
        }

        fn admit_content_writes(&self) -> bool {
            assert_eq!(self.cuts.replace(self.cuts.get() + 1), 0);
            assert_eq!(self.pair.main.metadata().unwrap().len(), 0);
            assert_eq!(self.pair.journal.metadata().unwrap().len(), 0);
            self.admitted
        }
    }

    for admitted in [false, true] {
        let (_temp, pair) = pristine();
        let custody = FirstMutation {
            pair: &pair,
            admitted,
            cuts: Cell::new(0),
            closed: Cell::new(false),
        };
        let result = write_prepared_pair(pair.pair(), &custody, |rows| {
            rows.execute(CREATE, [])?;
            rows.execute(ADD, [])?;
            Ok(())
        });
        assert_eq!(custody.cuts.get(), 1);
        if admitted {
            assert_eq!(result, PreparedPairResult::CommittedCandidate(()));
            assert!(custody.closed.get());
            child(&pair, "cold-one", 0);
        } else {
            assert_eq!(result, PreparedPairResult::CheckOriginal);
            assert!(!custody.closed.get());
            assert_eq!(pair.main.metadata().unwrap().len(), 0);
            assert_eq!(pair.journal.metadata().unwrap().len(), 0);
        }
    }
}

#[test]
fn the_original_writer_and_cold_reader_retain_their_sqlite_locks_until_close() {
    struct DuringClose<'a>(&'a HeldPair, &'static str, Cell<bool>);
    impl PreparedPairCustody for DuringClose<'_> {
        fn originals_current(&self, at: PreparedPairUse) -> bool {
            if at == PreparedPairUse::BeforeClose {
                child(self.0, self.1, 0);
                self.2.set(true);
            }
            true
        }
    }
    let (_temp, original) = pristine();
    let writer = DuringClose(&original, "competing-reader", Cell::new(false));
    assert_eq!(
        write_prepared_pair(original.pair(), &writer, |rows| Ok(
            rows.execute(CREATE, [])?
        )),
        PreparedPairResult::CommittedCandidate(0)
    );
    assert!(writer.2.get());
    let read = HeldPair::open(&original.path, false);
    let reader = DuringClose(&read, "competing-writer", Cell::new(false));
    assert_eq!(
        read_prepared_pair(read.pair(), &reader, |rows| Ok(rows.query_row(
            COUNT,
            [],
            |r| r.get::<_, i64>(0)
        )?)),
        Ok(0)
    );
    assert!(reader.2.get());
}

#[test]
fn joined_original_read_owners_supply_physical_witnesses_inside_the_prepared_writer() {
    struct JoinedOwners<'a> {
        goal: &'a dyn Fn() -> Result<(), PrivateStoreUnavailable>,
        campaign: &'a dyn Fn() -> Result<(), PrivateStoreUnavailable>,
        moved: Option<PathBuf>,
        writes: &'a Cell<usize>,
    }
    impl PreparedPairCustody for JoinedOwners<'_> {
        fn originals_current(&self, _: PreparedPairUse) -> bool {
            (self.goal)().is_ok() && (self.campaign)().is_ok()
        }
        fn admit_content_writes(&self) -> bool {
            self.writes.set(self.writes.get() + 1);
            if let Some(path) = &self.moved {
                let other = path.with_file_name("original-temporarily-moved");
                fs::rename(path, &other).unwrap();
                fs::rename(other, path).unwrap();
            }
            self.originals_current(PreparedPairUse::OriginalObjects)
        }
    }
    for disputed in [None, Some("goal"), Some("campaign")] {
        let goal = StoreFixture::new();
        let campaign = StoreFixture::new();
        let goal_bytes = fs::read(goal.path()).unwrap();
        let campaign_bytes = fs::read(campaign.path()).unwrap();
        let (_temp, report) = pristine();
        let writes = Cell::new(0);
        let result = read_snapshot_with_held_witness(
            goal.store(),
            || true,
            |db, full_goal, held_goal| {
                assert_eq!(value(db)?, 41);
                full_goal()?;
                held_goal()?;
                read_snapshot_with_campaign_held_witness(
                    campaign.store(),
                    || true,
                    |db, full_campaign, held_campaign, _| {
                        assert_eq!(value(db)?, 41);
                        full_campaign()?;
                        held_campaign()?;
                        let custodian = JoinedOwners {
                            goal: held_goal,
                            campaign: held_campaign,
                            moved: match disputed {
                                Some("goal") => Some(goal.path()),
                                Some("campaign") => Some(campaign.path()),
                                _ => None,
                            },
                            writes: &writes,
                        };
                        let saved = write_prepared_pair(report.pair(), &custodian, |rows| {
                            rows.execute(CREATE, [])?;
                            rows.execute(ADD, [])?;
                            Ok(())
                        });
                        if disputed.is_none() {
                            assert_eq!(saved, PreparedPairResult::CommittedCandidate(()));
                            held_goal()?;
                            held_campaign()?;
                            full_campaign()?;
                            full_goal()?;
                        } else {
                            assert_eq!(saved, PreparedPairResult::CheckOriginal);
                            // Restoring the original name must not restore its witness.
                            assert!(if disputed == Some("goal") {
                                held_goal().is_err()
                            } else {
                                held_campaign().is_err()
                            });
                        }
                        Ok(())
                    },
                )
            },
        );
        assert_eq!(writes.get(), 1);
        if disputed.is_none() {
            assert_eq!(result, Ok::<(), PrivateStoreUnavailable>(()));
            let reader = HeldPair::open(&report.path, false);
            assert_eq!(count(&reader), Ok(1));
        } else {
            assert_eq!(result, Err(PrivateStoreUnavailable));
            assert_eq!(report.main.metadata().unwrap().len(), 0);
            assert_eq!(report.journal.metadata().unwrap().len(), 0);
        }
        assert!(fs::read(goal.path()).unwrap() == goal_bytes);
        assert!(fs::read(campaign.path()).unwrap() == campaign_bytes);
    }
}
