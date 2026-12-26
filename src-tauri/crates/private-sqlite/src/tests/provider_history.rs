//! The general writer must not be a second way to initialize provider history.
use super::*;
use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;

const DIRECTORY: &str = "swiss-listing-access";
const MAIN: &str = "request-budget-v3.sqlite3";

struct Original {
    temporary: TempDir,
    root: File,
    directory: File,
    leaf: File,
}

impl Original {
    fn new() -> Self {
        let temporary = tempdir().unwrap();
        let root = temporary.path();
        fs::set_permissions(root, fs::Permissions::from_mode(0o700)).unwrap();
        let folder = root.join(DIRECTORY);
        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        for name in [MAIN.to_owned(), format!("{MAIN}-journal")] {
            OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(folder.join(name))
                .unwrap()
                .sync_all()
                .unwrap();
        }
        File::open(&folder).unwrap().sync_all().unwrap();
        File::open(root).unwrap().sync_all().unwrap();
        Self {
            root: metadata_handle(root),
            directory: metadata_handle(&folder),
            leaf: metadata_handle(&folder.join(MAIN)),
            temporary,
        }
    }

    fn pair<'a>(&'a self, journal: &'a File) -> PreparedPair<'a> {
        PreparedPair {
            main: PrivateStore {
                root_path: self.temporary.path(),
                root: self.root.as_fd(),
                directory_name: DIRECTORY,
                directory: self.directory.as_fd(),
                leaf_name: MAIN,
                leaf: self.leaf.as_fd(),
            },
            journal: journal.as_fd(),
        }
    }

    fn journal(&self, write: bool) -> File {
        OpenOptions::new()
            .read(true)
            .write(write)
            .open(
                self.temporary
                    .path()
                    .join(DIRECTORY)
                    .join(format!("{MAIN}-journal")),
            )
            .unwrap()
    }
}

struct Unrelated;
impl PreparedPairCustody for Unrelated {
    fn originals_current(&self, _: PreparedPairUse) -> bool {
        true
    }
}

#[test]
fn a_general_writer_cannot_initialize_the_reserved_pair() {
    let store = Original::new();
    let journal = store.journal(true);
    let exposed = Cell::new(false);
    let result = write_prepared_pair(store.pair(&journal), &Unrelated, |rows| {
        exposed.set(true);
        rows.execute("CREATE TABLE unrelated (value TEXT)", [])?;
        Ok(())
    });
    assert!(
        !exposed.get(),
        "the reserved pair was offered to the general writer"
    );
    assert_eq!(result, PreparedPairResult::CheckOriginal);
    assert_eq!(store.leaf.metadata().unwrap().len(), 0);
    assert_eq!(journal.metadata().unwrap().len(), 0);
}

use rusqlite::params;
use uuid::Uuid;
const BINDING: [u8; 32] = [41; 32];

#[derive(Default)]
struct Current {
    used: Cell<bool>,
    refuse_write: bool,
    refuse_close: bool,
}
impl PreparedPairCustody for Current {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        !(self.refuse_close && at == PreparedPairUse::AfterClose)
    }
    fn owns_empty_panta_history(&self) -> bool {
        !self.used.get()
    }
    fn admit_content_writes(&self) -> bool {
        !self.refuse_write && !self.used.replace(true)
    }
}

fn first_rows(
    rows: &PreparedRows<'_>,
    consent: Uuid,
    matching: bool,
) -> Result<(), PrivateStoreUnavailable> {
    let brief = Uuid::new_v4().to_string();
    let collection = Uuid::new_v4().to_string();
    let goal = Uuid::new_v4().to_string();
    let linked = if matching {
        brief.clone()
    } else {
        Uuid::new_v4().to_string()
    };
    rows.execute("INSERT INTO retained_collections(collection,goal,brief,provider,header,created) VALUES (?1,?2,?3,'Panta',?4,?5)",
        params![collection,goal,linked,&b"review"[..],29])?;
    rows.execute(
        "INSERT INTO attempts(consent,brief,operation,started,state,retry_at,admission_version)
        VALUES (?1,?2,?3,?4,'in_flight',0,3)",
        params![consent.to_string(), brief, &[4u8; 32][..], 29],
    )?;
    rows.execute("UPDATE provider SET last_clock=?1 WHERE singleton=1", [29])?;
    rows.execute(
        "INSERT INTO collection_attempts(collection,consent,ordinal,origin) VALUES (?1,?2,1,?3)",
        params![collection, consent.to_string(), &[5u8; 32][..]],
    )?;
    Ok(())
}

fn funded() -> (Original, Uuid) {
    let store = Original::new();
    let first = Uuid::new_v4();
    let owner = Current::default();
    let result = initialize_panta_history(
        store.pair(&store.journal(true)),
        &owner,
        &BINDING,
        &first,
        |rows| first_rows(rows, first, true),
    );
    assert_eq!(result, PreparedPairResult::CommittedCandidate(()));
    assert!(owner.used.get());
    (store, first)
}

fn cold(store: &Original, binding: &[u8; 32]) -> Result<(String, String), PrivateStoreUnavailable> {
    read_panta_history(
        store.pair(&store.journal(false)),
        &Unrelated,
        binding,
        |rows| {
            assert!(
                rows.execute("UPDATE provider SET last_clock=?1 WHERE singleton=1", [31])
                    .is_err()
            );
            Ok(
                rows.query_row("SELECT consent,state FROM attempts", [], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?,
            )
        },
    )
}

#[test]
fn the_first_charge_survives_close_and_remains_bound_across_settlement() {
    let (store, first) = funded();
    assert_eq!(
        cold(&store, &BINDING),
        Ok((first.to_string(), "in_flight".into()))
    );
    assert!(cold(&store, &[0; 32]).is_err());
    let owner = Current::default();
    let result = write_panta_history(store.pair(&store.journal(true)), &owner, &BINDING, |rows| {
        assert_eq!(
            rows.execute(
                "UPDATE attempts SET state=?1,retry_at=?2 WHERE consent=?3 AND state='in_flight'",
                params!["finished", 0, first.to_string()]
            )?,
            1
        );
        rows.execute(
            "UPDATE provider SET last_clock=?1,hold_until=max(hold_until,?2) WHERE singleton=1",
            params![31, 0],
        )?;
        Ok(())
    });
    assert_eq!(result, PreparedPairResult::CommittedCandidate(()));
    assert_eq!(
        cold(&store, &BINDING),
        Ok((first.to_string(), "finished".into()))
    );
    assert_eq!(
        write_panta_history(
            store.pair(&store.journal(true)),
            &Unrelated,
            &[0; 32],
            |_| -> Result<(), _> { panic!("foreign binding reached application rows") }
        ),
        PreparedPairResult::RolledBack
    );
    assert_eq!(
        initialize_panta_history(
            store.pair(&store.journal(true)),
            &Current::default(),
            &BINDING,
            &Uuid::new_v4(),
            |_| -> Result<(), _> { panic!("reopened history initialized twice") }
        ),
        PreparedPairResult::CheckOriginal
    );
}

#[test]
fn missing_creation_witness_or_wrong_name_never_reaches_a_writer() {
    let store = Original::new();
    let first = Uuid::new_v4();
    let journal = store.journal(true);
    let refuse = |_: &PreparedRows<'_>| -> Result<(), PrivateStoreUnavailable> {
        panic!("unexpected writer")
    };
    assert_eq!(
        initialize_panta_history(store.pair(&journal), &Unrelated, &BINDING, &first, refuse),
        PreparedPairResult::CheckOriginal
    );
    let guard = Current::default();
    let mut renamed = store.pair(&journal);
    renamed.main.leaf_name = "request-budget.sqlite3";
    assert_eq!(
        initialize_panta_history(renamed, &guard, &BINDING, &first, refuse),
        PreparedPairResult::CheckOriginal
    );
    assert!(!guard.used.get());
    assert_eq!(store.leaf.metadata().unwrap().len(), 0);
    assert_eq!(journal.metadata().unwrap().len(), 0);
}

#[test]
fn initial_schema_cannot_commit_without_a_complete_matching_first_charge() {
    for defect in ["empty", "rollback", "brief", "consent", "missing-link"] {
        let store = Original::new();
        let guard = Current::default();
        let first = Uuid::new_v4();
        let result = initialize_panta_history(
            store.pair(&store.journal(true)),
            &guard,
            &BINDING,
            &first,
            |rows| match defect {
                "empty" => Ok(()),
                "rollback" => {
                    first_rows(rows, first, true)?;
                    Err(PrivateStoreUnavailable)
                }
                "brief" => first_rows(rows, first, false),
                "consent" => first_rows(rows, Uuid::new_v4(), true),
                "missing-link" => {
                    rows.execute("INSERT INTO attempts(consent,brief,operation,started,state,retry_at,admission_version) VALUES (?1,?2,?3,?4,'in_flight',0,3)",params![first.to_string(),Uuid::new_v4().to_string(),&[7u8;32][..],0])?;
                    Ok(())
                }
                _ => unreachable!(),
            },
        );
        assert_eq!(result, PreparedPairResult::RolledBack, "{defect}");
        assert!(guard.used.get());
        assert!(cold(&store, &BINDING).is_err());
        assert_eq!(
            initialize_panta_history(
                store.pair(&store.journal(true)),
                &guard,
                &BINDING,
                &first,
                |rows| first_rows(rows, first, true)
            ),
            PreparedPairResult::CheckOriginal
        );
    }
}

#[test]
fn disallowed_page_write_and_uncertain_close_do_not_release_the_candidate() {
    for at_close in [false, true] {
        let store = Original::new();
        let guard = Current {
            refuse_write: !at_close,
            refuse_close: at_close,
            ..Current::default()
        };
        let first = Uuid::new_v4();
        let result = initialize_panta_history(
            store.pair(&store.journal(true)),
            &guard,
            &BINDING,
            &first,
            |rows| first_rows(rows, first, true),
        );
        assert!(!matches!(result, PreparedPairResult::CommittedCandidate(_)));
        if at_close {
            assert_eq!(result, PreparedPairResult::CheckOriginal);
            assert_eq!(
                cold(&store, &BINDING),
                Ok((first.to_string(), "in_flight".into()))
            );
        } else {
            assert!(cold(&store, &BINDING).is_err());
        }
    }
}

#[test]
fn application_rows_cannot_replace_accounting_or_control_the_pager() {
    let (store, first) = funded();
    let result = write_panta_history(
        store.pair(&store.journal(true)),
        &Unrelated,
        &BINDING,
        |rows| {
            for sql in [
                "BEGIN",
                "COMMIT",
                "ATTACH ':memory:' AS other",
                "PRAGMA main.application_id=1",
                "PRAGMA writable_schema=ON",
                "PRAGMA main.journal_mode=DELETE",
                "DROP INDEX one_in_flight",
                "REINDEX brief_operations",
                "DELETE FROM attempts",
                "INSERT OR REPLACE INTO provider VALUES (1,0,0)",
                "UPDATE retention_store SET binding=zeroblob(32)",
                "CREATE TABLE other (id INTEGER)",
                "UPDATE attempts SET state='finished' RETURNING started",
            ] {
                assert!(rows.execute(sql, []).is_err(), "{sql}");
                assert!(rows.query_row(sql, [], |_| Ok(())).is_err(), "{sql}");
            }
            rows.execute("UPDATE provider SET last_clock=?1 WHERE singleton=1", [28])?;
            Ok(())
        },
    );
    assert_eq!(result, PreparedPairResult::RolledBack);
    assert_eq!(
        cold(&store, &BINDING),
        Ok((first.to_string(), "in_flight".into()))
    );
}

#[test]
fn a_replaced_index_or_unexpected_table_cannot_authorize_existing_rows() {
    for change in [
        "DROP INDEX one_in_flight; CREATE INDEX one_in_flight ON attempts(state)",
        "CREATE TABLE extra(v INTEGER)",
        "PRAGMA user_version=1",
        "PRAGMA foreign_keys=OFF; DELETE FROM attempts",
    ] {
        let (store, _) = funded();
        let path = store.temporary.path().join(DIRECTORY);
        // Model a separately altered disk image before any new admission.
        let db = Connection::open(path.join(MAIN)).unwrap();
        db.execute_batch("PRAGMA journal_mode=PERSIST").unwrap();
        db.execute_batch(change).unwrap();
        db.close().unwrap();
        assert!(cold(&store, &BINDING).is_err(), "{change}");
        let result = write_panta_history(
            store.pair(&store.journal(true)),
            &Unrelated,
            &BINDING,
            |_| -> Result<(), _> { panic!("unrecognized schema reached write callback") },
        );
        assert!(!matches!(result, PreparedPairResult::CommittedCandidate(_)));
    }
}

#[test]
fn a_truncated_original_journal_never_allows_settlement_or_read() {
    let (store, first) = funded();
    let folder = store.temporary.path().join(DIRECTORY);
    let unchanged = fs::read(folder.join(MAIN)).unwrap();
    let journal = store.journal(true);
    assert!(journal.metadata().unwrap().len() >= 28);
    journal.set_len(0).unwrap();
    journal.sync_all().unwrap();
    assert!(cold(&store, &BINDING).is_err());
    let called = Cell::new(false);
    let result = write_panta_history(store.pair(&journal), &Unrelated, &BINDING, |rows| {
        called.set(true);
        rows.execute(
            "UPDATE attempts SET state=?1,retry_at=?2 WHERE consent=?3 AND state='in_flight'",
            params!["finished", 0, first.to_string()],
        )?;
        Ok(())
    });
    assert!(
        !called.get(),
        "an empty journal reached the settlement callback"
    );
    assert_eq!(result, PreparedPairResult::CheckOriginal);
    assert_eq!(journal.metadata().unwrap().len(), 0);
    assert_eq!(fs::read(folder.join(MAIN)).unwrap(), unchanged);
}

#[test]
fn journal_loss_between_the_verified_snapshot_and_the_first_settlement_write_is_final() {
    let (store, first) = funded();
    let folder = store.temporary.path().join(DIRECTORY);
    let unchanged = fs::read(folder.join(MAIN)).unwrap();
    let journal = store.journal(true);
    let reached = Cell::new(false);
    let result = write_panta_history(store.pair(&journal), &Unrelated, &BINDING, |rows| {
        assert!(journal.metadata().unwrap().len() >= 28);
        reached.set(true);
        journal.set_len(0).unwrap();
        journal.sync_all().unwrap();
        rows.execute(
            "UPDATE attempts SET state=?1,retry_at=?2 WHERE consent=?3 AND state='in_flight'",
            params!["finished", 0, first.to_string()],
        )?;
        Ok(())
    });
    assert!(reached.get());
    assert!(!matches!(result, PreparedPairResult::CommittedCandidate(_)));
    assert_eq!(journal.metadata().unwrap().len(), 0);
    assert_eq!(fs::read(folder.join(MAIN)).unwrap(), unchanged);
    assert!(cold(&store, &BINDING).is_err());
}

#[test]
fn an_empty_creation_witness_withdrawn_before_the_pager_write_is_final() {
    struct Withdrawn {
        checked: Cell<bool>,
        entered: Cell<bool>,
    }
    impl PreparedPairCustody for Withdrawn {
        fn originals_current(&self, _: PreparedPairUse) -> bool {
            true
        }
        fn owns_empty_panta_history(&self) -> bool {
            !self.checked.replace(true)
        }
        fn admit_content_writes(&self) -> bool {
            self.entered.set(true);
            true
        }
    }
    let store = Original::new();
    let journal = store.journal(true);
    let first = Uuid::new_v4();
    let called = Cell::new(false);
    let guard = Withdrawn {
        checked: Cell::new(false),
        entered: Cell::new(false),
    };
    let result = initialize_panta_history(store.pair(&journal), &guard, &BINDING, &first, |rows| {
        called.set(true);
        first_rows(rows, first, true)
    });
    assert!(guard.checked.get());
    assert!(!guard.entered.get());
    assert!(!called.get());
    assert!(!matches!(result, PreparedPairResult::CommittedCandidate(_)));
    assert_eq!(store.leaf.metadata().unwrap().len(), 0);
    assert_eq!(journal.metadata().unwrap().len(), 0);
}

#[test]
fn malformed_identifiers_must_not_fund_a_collection() {
    let store = Original::new();
    let first = Uuid::new_v4();
    let result = initialize_panta_history(
        store.pair(&store.journal(true)),
        &Current::default(),
        &BINDING,
        &first,
        |rows| {
            let collection = Uuid::new_v4().to_string();
            let brief = "x".repeat(36);
            rows.execute("INSERT INTO retained_collections(collection,goal,brief,provider,header,created) VALUES (?1,?2,?3,'Panta',?4,?5)",
                params![collection,Uuid::new_v4().to_string(),brief,&b"review"[..],0])?;
            rows.execute("INSERT INTO attempts(consent,brief,operation,started,state,retry_at,admission_version) VALUES (?1,?2,?3,?4,'in_flight',0,3)",
                params![first.to_string(),brief,&[4u8;32][..],0])?;
            rows.execute("INSERT INTO collection_attempts(collection,consent,ordinal,origin) VALUES (?1,?2,1,?3)",
                params![collection,first.to_string(),&[5u8;32][..]])?;
            Ok(())
        },
    );
    assert_eq!(result, PreparedPairResult::RolledBack);
    assert!(cold(&store, &BINDING).is_err());
}

#[test]
fn unsupported_attempt_counts_and_identifiers_are_withheld_on_cold_read_and_before_a_change() {
    for fault in ["identifier", "per-operation", "distinct", "per-brief"] {
        let (store, _) = funded();
        let db = Connection::open(store.temporary.path().join(DIRECTORY).join(MAIN)).unwrap();
        db.execute_batch("PRAGMA journal_mode=PERSIST").unwrap();
        if fault == "identifier" {
            db.execute("UPDATE retained_collections SET goal=?1", ["0".repeat(36)])
                .unwrap();
        } else {
            let brief: String = db
                .query_row("SELECT brief FROM attempts", [], |row| row.get(0))
                .unwrap();
            let keys: &[u8] = match fault {
                "per-operation" => &[4, 4],
                "distinct" => &[5, 6],
                "per-brief" => &[4, 5, 5, 6],
                _ => unreachable!(),
            };
            for key in keys {
                db.execute(
                    "INSERT INTO attempts VALUES (?1,?2,?3,29,'finished',0,3)",
                    params![Uuid::new_v4().to_string(), brief, &[*key; 32][..]],
                )
                .unwrap();
            }
        }
        db.close().unwrap();
        assert!(
            cold(&store, &BINDING).is_err(),
            "{fault} reached a cold reader"
        );
        let accessed = Cell::new(false);
        let result = write_panta_history(
            store.pair(&store.journal(true)),
            &Unrelated,
            &BINDING,
            |_| {
                accessed.set(true);
                Ok(())
            },
        );
        assert!(!accessed.get(), "{fault} exposed rows before mutation");
        assert!(!matches!(result, PreparedPairResult::CommittedCandidate(_)));
    }
}
