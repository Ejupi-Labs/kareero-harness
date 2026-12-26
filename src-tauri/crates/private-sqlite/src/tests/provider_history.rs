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

use rusqlite::{OpenFlags, params};
use uuid::Uuid;
const BINDING: [u8; 32] = [41; 32];
const FIRST_OUTCOME: &str = "INSERT INTO retained_outcomes(consent,format,observed,outcome,digest) SELECT ?1,1,?2,?3,?4 WHERE EXISTS(SELECT 1 FROM attempts a JOIN collection_attempts l ON a.consent=l.consent WHERE a.consent=?1 AND a.state='in_flight' AND a.started<=?2 AND l.ordinal=1)";
const SETTLE: &str =
    "UPDATE attempts SET state=?1,retry_at=?2 WHERE consent=?3 AND state='in_flight'";
const ADVANCE: &str =
    "UPDATE provider SET last_clock=?1,hold_until=max(hold_until,?2) WHERE singleton=1";
const RESPONSE: &[u8] = b"synthetic outcome";
const RESPONSE_DIGEST: [u8; 32] = [42; 32];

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

fn record_first(
    rows: &PreparedRows<'_>,
    consent: Uuid,
    observed: i64,
) -> Result<usize, PrivateStoreUnavailable> {
    Ok(rows.execute(
        FIRST_OUTCOME,
        params![
            consent.to_string(),
            observed,
            RESPONSE,
            &RESPONSE_DIGEST[..]
        ],
    )?)
}

fn cold_outcome_count(store: &Original) -> Result<i64, PrivateStoreUnavailable> {
    read_panta_history(
        store.pair(&store.journal(false)),
        &Unrelated,
        &BINDING,
        |rows| {
            Ok(
                rows.query_row("SELECT count(*) FROM retained_outcomes", [], |row| {
                    row.get(0)
                })?,
            )
        },
    )
}

fn main_bytes(store: &Original) -> Vec<u8> {
    fs::read(store.temporary.path().join(DIRECTORY).join(MAIN)).unwrap()
}

fn edit_between_visits(store: &Original, edit: impl FnOnce(&Connection)) {
    let db = Connection::open(store.temporary.path().join(DIRECTORY).join(MAIN)).unwrap();
    db.execute_batch("PRAGMA journal_mode=PERSIST; PRAGMA foreign_keys=ON")
        .unwrap();
    edit(&db);
    db.close().unwrap();
}

fn alternate_attempt(db: &Connection, consent: Uuid, ordinal: Option<i64>, state: &str) {
    let (mut collection, mut brief): (String, String) = db
        .query_row(
            "SELECT collection,brief FROM retained_collections",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    if ordinal != Some(2) {
        brief = Uuid::new_v4().to_string();
    }
    if ordinal == Some(1) {
        collection = Uuid::new_v4().to_string();
        db.execute(
            "INSERT INTO retained_collections(collection,goal,brief,provider,header,created) VALUES (?1,?2,?3,'Panta',?4,31)",
            params![
                collection,
                Uuid::new_v4().to_string(),
                brief,
                &b"other review"[..]
            ],
        )
        .unwrap();
    }
    db.execute(
        "INSERT INTO attempts VALUES (?1,?2,?3,31,?4,0,3)",
        params![consent.to_string(), brief, &[6u8; 32][..], state],
    )
    .unwrap();
    if let Some(ordinal) = ordinal {
        db.execute(
            "INSERT INTO collection_attempts VALUES (?1,?2,?3,?4)",
            params![collection, consent.to_string(), ordinal, &[7u8; 32][..]],
        )
        .unwrap();
    }
}

fn raw_outcome(db: &Connection, consent: Uuid) {
    assert_eq!(
        db.execute(
            "INSERT INTO retained_outcomes VALUES (?1,1,31,?2,?3)",
            params![consent.to_string(), RESPONSE, &RESPONSE_DIGEST[..]]
        )
        .unwrap(),
        1
    );
}

fn require_original_pending(store: &Original, first: Uuid, before: &[u8]) {
    assert_eq!(main_bytes(store).as_slice(), before);
    assert_eq!(
        cold(store, &BINDING),
        Ok((first.to_string(), "in_flight".into()))
    );
    assert_eq!(cold_outcome_count(store), Ok(0));
}

#[test]
fn the_first_charge_survives_close_and_remains_bound_across_settlement() {
    let (store, first) = funded();
    assert_eq!(
        cold(&store, &BINDING),
        Ok((first.to_string(), "in_flight".into()))
    );
    assert!(cold(&store, &[0; 32]).is_err());
    assert_eq!(cold_outcome_count(&store), Ok(0));
    let owner = Current::default();
    let result = write_panta_history(store.pair(&store.journal(true)), &owner, &BINDING, |rows| {
        assert_eq!(record_first(rows, first, 31)?, 1);
        assert_eq!(
            rows.execute(SETTLE, params!["finished", 0, first.to_string()])?,
            1
        );
        assert_eq!(rows.execute(ADVANCE, params![31, 0])?, 1);
        Ok(())
    });
    assert_eq!(result, PreparedPairResult::CommittedCandidate(()));
    assert_eq!(
        cold(&store, &BINDING),
        Ok((first.to_string(), "finished".into()))
    );
    assert_eq!(cold_outcome_count(&store), Ok(1));
    assert_eq!(
        read_panta_history(
            store.pair(&store.journal(false)),
            &Unrelated,
            &BINDING,
            |rows| {
                Ok(rows.query_row(
                    "SELECT format,observed,outcome,digest FROM retained_outcomes WHERE consent=?1",
                    [first.to_string()],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, i64>(1)?,
                            row.get::<_, Vec<u8>>(2)?,
                            row.get::<_, Vec<u8>>(3)?,
                        ))
                    },
                )?)
            }
        ),
        Ok((1, 31, RESPONSE.to_vec(), RESPONSE_DIGEST.to_vec()))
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
fn a_linked_charge_cannot_finish_without_recording_its_own_outcome() {
    let (store, first) = funded();
    let before = main_bytes(&store);
    let result = write_panta_history(
        store.pair(&store.journal(true)),
        &Unrelated,
        &BINDING,
        |rows| {
            assert_eq!(
                rows.execute(SETTLE, params!["retryable", 37, first.to_string()])?,
                1
            );
            assert_eq!(rows.execute(ADVANCE, params![31, 37])?, 1);
            Ok(())
        },
    );
    assert_eq!(result, PreparedPairResult::RolledBack);
    require_original_pending(&store, first, &before);
}

#[test]
fn a_terminal_link_without_its_own_outcome_never_reaches_a_cold_or_writable_view() {
    let (store, first) = funded();
    edit_between_visits(&store, |db| {
        assert_eq!(
            db.execute(SETTLE, params!["finished", 0, first.to_string()])
                .unwrap(),
            1
        );
        assert_eq!(db.execute(ADVANCE, params![31, 0]).unwrap(), 1);
        let other = Uuid::new_v4();
        alternate_attempt(db, other, Some(1), "finished");
        raw_outcome(db, other);
    });
    let before = main_bytes(&store);
    let read = Cell::new(false);
    let changed = Cell::new(false);
    let result = read_panta_history(
        store.pair(&store.journal(false)),
        &Unrelated,
        &BINDING,
        |_| {
            read.set(true);
            Ok(())
        },
    );
    let write = write_panta_history(
        store.pair(&store.journal(true)),
        &Unrelated,
        &BINDING,
        |_| {
            changed.set(true);
            Ok(())
        },
    );
    assert_eq!(main_bytes(&store), before);
    assert!(
        result.is_err() && !read.get(),
        "torn terminal history reached a cold reader"
    );
    assert_eq!(write, PreparedPairResult::RolledBack);
    assert!(
        !changed.get(),
        "torn terminal history reached an application write"
    );
}

#[test]
fn no_outcome_is_admitted_before_the_first_debit() {
    let store = Original::new();
    let first = Uuid::new_v4();
    let result = initialize_panta_history(
        store.pair(&store.journal(true)),
        &Current::default(),
        &BINDING,
        &first,
        |rows| {
            assert_eq!(
                rows.query_row("SELECT count(*) FROM attempts", [], |row| row
                    .get::<_, i64>(0))?,
                0
            );
            assert!(!record_first(rows, first, 31).is_ok_and(|count| count != 0));
            Ok(())
        },
    );
    assert_eq!(result, PreparedPairResult::RolledBack);
    assert_eq!(store.leaf.metadata().unwrap().len(), 0);
    assert!(cold_outcome_count(&store).is_err());
}

#[test]
fn an_unknown_ordinary_or_later_consent_cannot_receive_a_first_response() {
    for (known, ordinal) in [(false, None), (true, None), (true, Some(2))] {
        let (store, first) = funded();
        let other = Uuid::new_v4();
        edit_between_visits(&store, |db| {
            raw_outcome(db, first);
            assert_eq!(
                db.execute(SETTLE, params!["finished", 0, first.to_string()])
                    .unwrap(),
                1
            );
            assert_eq!(db.execute(ADVANCE, params![31, 0]).unwrap(), 1);
            if known {
                alternate_attempt(db, other, ordinal, "in_flight");
            }
        });
        let before = main_bytes(&store);
        assert_eq!(cold_outcome_count(&store), Ok(1));
        let reached = Cell::new(false);
        let result = write_panta_history(
            store.pair(&store.journal(true)),
            &Unrelated,
            &BINDING,
            |rows| {
                reached.set(true);
                assert!(!record_first(rows, other, 32).is_ok_and(|count| count != 0));
                assert_eq!(
                    rows.query_row("SELECT count(*) FROM retained_outcomes", [], |row| row
                        .get::<_, i64>(0))?,
                    1
                );
                Err(PrivateStoreUnavailable)
            },
        );
        assert!(
            reached.get(),
            "valid original refused before the crossed insert"
        );
        assert_eq!(result, PreparedPairResult::<()>::RolledBack);
        assert_eq!(main_bytes(&store), before);
        assert_eq!(cold_outcome_count(&store), Ok(1));
        if known && ordinal.is_none() {
            let ordinary = write_panta_history(
                store.pair(&store.journal(true)),
                &Unrelated,
                &BINDING,
                |rows| {
                    assert_eq!(
                        rows.execute(SETTLE, params!["finished", 0, other.to_string()])?,
                        1
                    );
                    assert_eq!(rows.execute(ADVANCE, params![32, 0])?, 1);
                    Ok(())
                },
            );
            assert_eq!(ordinary, PreparedPairResult::CommittedCandidate(()));
            assert_eq!(cold_outcome_count(&store), Ok(1));
        }
    }
}

#[test]
fn a_cold_outcome_for_the_wrong_ordinal_is_refused_even_when_terminal() {
    let (store, first) = funded();
    edit_between_visits(&store, |db| {
        raw_outcome(db, first);
        assert_eq!(
            db.execute(SETTLE, params!["finished", 0, first.to_string()])
                .unwrap(),
            1
        );
        let later = Uuid::new_v4();
        alternate_attempt(db, later, Some(2), "finished");
        raw_outcome(db, later);
        assert_eq!(db.execute(ADVANCE, params![31, 0]).unwrap(), 1);
    });
    let before = main_bytes(&store);
    assert!(cold_outcome_count(&store).is_err());
    assert_eq!(main_bytes(&store), before);
}

#[test]
fn an_outcome_cannot_commit_without_the_exact_attempt_and_provider_updates() {
    for stop in [
        "after-insert",
        "wrong-attempt",
        "before-clock",
        "stale-clock",
    ] {
        let (store, first) = funded();
        let before = main_bytes(&store);
        let inserted = Cell::new(false);
        let result = write_panta_history(
            store.pair(&store.journal(true)),
            &Unrelated,
            &BINDING,
            |rows| {
                assert_eq!(record_first(rows, first, 31)?, 1);
                inserted.set(true);
                if stop == "after-insert" {
                    return Ok(()); // The linked attempt is still in flight.
                }
                if stop == "wrong-attempt" {
                    assert_eq!(
                        rows.execute(SETTLE, params!["finished", 0, Uuid::new_v4().to_string()])?,
                        0
                    );
                    return Err(PrivateStoreUnavailable);
                }
                assert_eq!(
                    rows.execute(SETTLE, params!["finished", 0, first.to_string()])?,
                    1
                );
                if stop == "stale-clock" {
                    assert_eq!(rows.execute(ADVANCE, params![30, 0])?, 1);
                }
                Ok(())
            },
        );
        assert!(
            inserted.get(),
            "the original slot was never filled before {stop}"
        );
        assert_eq!(result, PreparedPairResult::RolledBack, "{stop}");
        require_original_pending(&store, first, &before);
    }
}

#[test]
fn the_original_slot_refuses_duplicate_replacement_and_query_writes() {
    let (store, first) = funded();
    let before = main_bytes(&store);
    let inserted = Cell::new(false);
    let result = write_panta_history(
        store.pair(&store.journal(true)),
        &Unrelated,
        &BINDING,
        |rows| {
            let consent = first.to_string();
            assert!(
                rows.query_row(
                    FIRST_OUTCOME,
                    params![consent, 31, RESPONSE, &RESPONSE_DIGEST[..]],
                    |_| Ok(())
                )
                .is_err()
            );
            assert!(
                rows.query_row(
                    &format!("{FIRST_OUTCOME} RETURNING observed"),
                    params![consent, 31, RESPONSE, &RESPONSE_DIGEST[..]],
                    |_| Ok(())
                )
                .is_err()
            );
            assert!(
                rows.execute(
                    &FIRST_OUTCOME.replacen("SELECT ?1,1", "SELECT ?1,2", 1),
                    params![consent, 31, RESPONSE, &RESPONSE_DIGEST[..]]
                )
                .is_err()
            );
            assert!(!record_first(rows, first, 28).is_ok_and(|count| count != 0));
            assert_eq!(
                rows.query_row("SELECT count(*) FROM retained_outcomes", [], |row| row
                    .get::<_, i64>(0))?,
                0
            );
            assert_eq!(record_first(rows, first, 31)?, 1);
            inserted.set(true);
            assert!(record_first(rows, first, 32).is_err());
            assert!(
                rows.execute(
                    &FIRST_OUTCOME.replacen("INSERT INTO", "INSERT OR REPLACE INTO", 1),
                    params![consent, 32, RESPONSE, &RESPONSE_DIGEST[..]]
                )
                .is_err()
            );
            assert!(
                rows.execute(
                    "UPDATE retained_outcomes SET observed=?2 WHERE consent=?1",
                    params![consent, 32]
                )
                .is_err()
            );
            assert_eq!(
                rows.query_row("SELECT observed FROM retained_outcomes", [], |row| row
                    .get::<_, i64>(0))?,
                31
            );
            Err(PrivateStoreUnavailable)
        },
    );
    assert!(
        inserted.get(),
        "the original insert must reach the duplicate controls"
    );
    assert_eq!(result, PreparedPairResult::<()>::RolledBack);
    assert_eq!(
        write_prepared_pair(
            store.pair(&store.journal(true)),
            &Unrelated,
            |_| -> Result<(), _> { panic!("the generic writer reached provider rows") }
        ),
        PreparedPairResult::CheckOriginal
    );
    require_original_pending(&store, first, &before);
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

fn first_removal(store: &Original, consent: Uuid) -> PantaForget {
    let first = read_panta_history(
        store.pair(&store.journal(false)),
        &Unrelated,
        &BINDING,
        |rows| {
            assert!(rows.panta_has_removal_index());
            let (goal, collection, brief): (String, String, String) = rows.query_row(
                "SELECT goal,collection,brief FROM retained_collections",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            Ok(PantaFirstIdentity {
                goal: Uuid::parse_str(&goal).unwrap(),
                collection: Uuid::parse_str(&collection).unwrap(),
                brief: Uuid::parse_str(&brief).unwrap(),
                consent,
                started: 29,
                operation: [4; 32],
                origin: [5; 32],
            })
        },
    )
    .unwrap();
    let mut marker = [42; 53];
    marker[..5].copy_from_slice(b"\0KRF\x01");
    marker[5..21].copy_from_slice(Uuid::new_v4().as_bytes());
    PantaForget {
        first,
        header: b"review".to_vec(),
        outcome: None,
        marker,
    }
}

fn removal_state(store: &Original) -> (i64, Vec<u8>, i64, i64, i64, String, i64) {
    read_panta_history(store.pair(&store.journal(false)), &Unrelated, &BINDING, |rows| Ok(rows.query_row(
        "SELECT c.removed,c.header,(SELECT count(*) FROM retained_outcomes),p.last_clock,p.hold_until,a.state,a.retry_at
         FROM retention_store s JOIN attempts a ON a.consent=s.first_consent
         JOIN collection_attempts l ON l.consent=a.consent JOIN retained_collections c ON c.collection=l.collection
         JOIN provider p ON p.singleton=1", [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?)),
    )?)).unwrap()
}

#[test]
fn removal_is_atomic_and_preserves_original_terminal_accounting() {
    let (store, consent) = funded();
    let mut request = first_removal(&store, consent);
    assert_eq!(
        write_panta_history(
            store.pair(&store.journal(true)),
            &Current::default(),
            &BINDING,
            |rows| {
                assert_eq!(record_first(rows, consent, 31)?, 1);
                assert_eq!(
                    rows.execute(SETTLE, params!["retryable", 120, consent.to_string()])?,
                    1
                );
                assert_eq!(rows.execute(ADVANCE, params![31, 120])?, 1);
                Ok(())
            }
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    request.outcome = Some(PantaOutcomeWitness {
        observed: 31,
        digest: RESPONSE_DIGEST,
    });
    let old = removal_state(&store);
    for failure in ["stale", "stale-header", "malformed", "after"] {
        let mut candidate = request.clone();
        if failure == "stale" {
            candidate.outcome.as_mut().unwrap().digest = [1; 32];
        } else if failure == "stale-header" {
            candidate.header = b"other review".to_vec();
        } else if failure == "malformed" {
            candidate.marker[5..21].fill(0);
        }
        let after = Cell::new(false);
        assert_eq!(
            forget_panta_first(
                store.pair(&store.journal(true)),
                &Current::default(),
                &BINDING,
                |_| Ok(candidate),
                |rows| {
                    after.set(true);
                    assert_eq!(
                        rows.query_row("SELECT count(*) FROM retained_outcomes", [], |row| row
                            .get::<_, i64>(0))?,
                        0
                    );
                    assert_eq!(
                        rows.query_row("SELECT removed FROM retained_collections", [], |row| row
                            .get::<_, i64>(
                            0
                        ))?,
                        1
                    );
                    Err::<(), _>(PrivateStoreUnavailable)
                }
            ),
            PreparedPairResult::RolledBack
        );
        assert_eq!(after.get(), failure == "after");
        assert_eq!(removal_state(&store), old);
    }
    let marker = request.marker;
    assert_eq!(
        forget_panta_first(
            store.pair(&store.journal(true)),
            &Current::default(),
            &BINDING,
            |rows| {
                assert!(rows.execute("DELETE FROM retained_outcomes", []).is_err());
                Ok(request)
            },
            |rows| {
                assert!(
                    rows.execute("UPDATE retained_collections SET removed=0", [])
                        .is_err()
                );
                Ok(())
            }
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    assert_eq!(
        removal_state(&store),
        (1, marker.to_vec(), 0, 31, 120, "retryable".into(), 120)
    );
}

#[test]
fn removed_first_charge_can_settle_only_via_its_dedicated_exact_binding() {
    let (store, consent) = funded();
    let request = first_removal(&store, consent);
    let first = request.first.clone();
    let marker = request.marker;
    assert_eq!(
        forget_panta_first(
            store.pair(&store.journal(true)),
            &Current::default(),
            &BINDING,
            |_| Ok(request),
            |_| Ok(())
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    let original_bytes = main_bytes(&store);
    let original_state = removal_state(&store);
    let probed = Cell::new(false);
    let ordinary_result = write_panta_history(
        store.pair(&store.journal(true)),
        &Current::default(),
        &BINDING,
        |rows| {
            assert_eq!(record_first(rows, consent, 31)?, 0);
            assert_eq!(
                rows.execute(SETTLE, params!["finished", 0, consent.to_string()])?,
                0
            );
            assert!(rows.execute("DELETE FROM retained_outcomes", []).is_err());
            assert!(
                rows.execute("UPDATE retained_collections SET removed=0", [])
                    .is_err()
            );
            probed.set(true);
            // Zero affected rows cannot establish the durable transition
            // required for a committed candidate on this prepared pair.
            Err::<(), _>(PrivateStoreUnavailable)
        },
    );
    assert!(
        probed.get(),
        "the original writer never executed all four refusal probes"
    );
    assert_eq!(main_bytes(&store), original_bytes);
    assert_eq!(removal_state(&store), original_state);
    assert_eq!(ordinary_result, PreparedPairResult::RolledBack);
    let payload = PantaRemovedSettlement {
        first,
        marker,
        observed: 31,
        accounting: PantaRemovedAccounting::Retryable {
            retry_at: i64::MAX,
            hold_until: i64::MAX,
        },
    };
    let old = removal_state(&store);
    for fault in ["marker", "operation", "clock", "hold", "after"] {
        let mut candidate = payload.clone();
        match fault {
            "marker" => candidate.marker[52] ^= 1,
            "operation" => candidate.first.operation[0] ^= 1,
            "clock" => candidate.observed = 28,
            "hold" => {
                candidate.accounting = PantaRemovedAccounting::Retryable {
                    retry_at: 120,
                    hold_until: 119,
                }
            }
            "after" => {}
            _ => unreachable!(),
        }
        let after = Cell::new(false);
        assert_eq!(
            settle_removed_panta_first(
                store.pair(&store.journal(true)),
                &Current::default(),
                &BINDING,
                |_| Ok(candidate),
                |_| {
                    after.set(true);
                    Err::<(), _>(PrivateStoreUnavailable)
                }
            ),
            PreparedPairResult::RolledBack
        );
        assert_eq!(after.get(), fault == "after");
        assert_eq!(removal_state(&store), old);
    }
    for expected in [
        PreparedPairResult::CommittedCandidate(()),
        PreparedPairResult::RolledBack,
    ] {
        assert_eq!(
            settle_removed_panta_first(
                store.pair(&store.journal(true)),
                &Current::default(),
                &BINDING,
                |_| Ok(payload.clone()),
                |_| Ok(())
            ),
            expected
        );
    }
    assert_eq!(
        removal_state(&store),
        (
            1,
            marker.to_vec(),
            0,
            31,
            i64::MAX,
            "retryable".into(),
            i64::MAX
        )
    );
}

#[test]
fn an_indexed_table_without_its_exact_partial_index_is_not_prior_version_three() {
    let (store, _) = funded();
    let db = Connection::open(store.temporary.path().join(DIRECTORY).join(MAIN)).unwrap();
    db.execute_batch("PRAGMA journal_mode=PERSIST; DROP INDEX active_collections_by_goal")
        .unwrap();
    db.close().unwrap();
    assert!(cold(&store, &BINDING).is_err());
    let called = Cell::new(false);
    let result = write_panta_history(
        store.pair(&store.journal(true)),
        &Current::default(),
        &BINDING,
        |_| {
            called.set(true);
            Ok(())
        },
    );
    assert!(!called.get());
    assert!(!matches!(result, PreparedPairResult::CommittedCandidate(_)));
}

#[test]
fn the_exact_prior_v3_is_still_readable_and_settleable_without_forget() {
    let store = Original::new();
    let first = Uuid::new_v4();
    assert_eq!(
        crate::linux::initialize_prior_panta_history_fixture(
            store.pair(&store.journal(true)),
            &Current::default(),
            &BINDING,
            &first,
            |rows| {
                assert!(!rows.panta_has_removal_index());
                first_rows(rows, first, true)
            }
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    assert_eq!(
        cold(&store, &BINDING),
        Ok((first.to_string(), "in_flight".into()))
    );
    let called = Cell::new(false);
    assert_eq!(
        forget_panta_first(
            store.pair(&store.journal(true)),
            &Current::default(),
            &BINDING,
            |_| {
                called.set(true);
                Err(PrivateStoreUnavailable)
            },
            |_| Ok(())
        ),
        PreparedPairResult::RolledBack
    );
    assert!(!called.get());
    assert_eq!(
        write_panta_history(
            store.pair(&store.journal(true)),
            &Current::default(),
            &BINDING,
            |rows| {
                assert!(!rows.panta_has_removal_index());
                assert_eq!(record_first(rows, first, 31)?, 1);
                assert_eq!(
                    rows.execute(SETTLE, params!["finished", 0, first.to_string()])?,
                    1
                );
                assert_eq!(rows.execute(ADVANCE, params![31, 0])?, 1);
                Ok(())
            }
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    assert_eq!(cold_outcome_count(&store), Ok(1));
}

#[test]
fn the_original_first_consent_cannot_lose_its_link() {
    let (store, consent) = funded();
    edit_between_visits(&store, |db| {
        db.execute(
            "DELETE FROM collection_attempts WHERE consent=?1",
            [consent.to_string()],
        )
        .unwrap();
        db.execute("DELETE FROM retained_collections", []).unwrap();
    });
    let called = Cell::new(false);
    let read = read_panta_history(
        store.pair(&store.journal(false)),
        &Unrelated,
        &BINDING,
        |_| {
            called.set(true);
            Ok(())
        },
    );
    assert!(read.is_err());
    let write = write_panta_history(
        store.pair(&store.journal(true)),
        &Current::default(),
        &BINDING,
        |_| {
            called.set(true);
            Ok(())
        },
    );
    assert!(!matches!(write, PreparedPairResult::CommittedCandidate(_)));
    assert!(!called.get());
}

fn funded_followup_fixture() -> (Original, Uuid) {
    let store = Original::new();
    let first = Uuid::new_v4();
    let owner = Current::default();
    assert_eq!(
        crate::linux::initialize_followup_panta_history_fixture(
            store.pair(&store.journal(true)),
            &owner,
            &BINDING,
            &first,
            |rows| first_rows(rows, first, true),
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    assert!(owner.used.get());
    (store, first)
}

fn read_followup_fixture<T>(
    store: &Original,
    read: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> Result<T, PrivateStoreUnavailable> {
    crate::linux::read_followup_panta_history_fixture(
        store.pair(&store.journal(false)),
        &Unrelated,
        &BINDING,
        read,
    )
}

fn original_pair_bytes(store: &Original) -> (Vec<u8>, Vec<u8>) {
    let journal = store
        .temporary
        .path()
        .join(DIRECTORY)
        .join(format!("{MAIN}-journal"));
    (main_bytes(store), fs::read(journal).unwrap())
}

fn schema(store: &Original) -> Vec<(String, String, String, Option<String>)> {
    let db = Connection::open_with_flags(
        store.temporary.path().join(DIRECTORY).join(MAIN),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .unwrap();
    let mut query = db
        .prepare("SELECT type,name,tbl_name,sql FROM main.sqlite_schema ORDER BY name")
        .unwrap();
    query
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

fn original_pair_members(store: &Original) -> Vec<(String, u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let mut members = fs::read_dir(store.temporary.path().join(DIRECTORY))
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let stat = fs::symlink_metadata(entry.path()).unwrap();
            assert!(stat.is_file());
            (
                entry.file_name().into_string().unwrap(),
                stat.dev(),
                stat.ino(),
            )
        })
        .collect::<Vec<_>>();
    members.sort_unstable();
    members
}

fn require_original_v3_refuses(store: &Original) {
    let before = original_pair_bytes(store);
    let members = original_pair_members(store);
    assert_eq!(
        members
            .iter()
            .map(|(name, _, _)| name.as_str())
            .collect::<Vec<_>>(),
        [MAIN, "request-budget-v3.sqlite3-journal"]
    );
    assert!(cold(store, &BINDING).is_err());
    let owner = Current::default();
    let called = Cell::new(false);
    assert!(!matches!(
        write_panta_history(store.pair(&store.journal(true)), &owner, &BINDING, |_| {
            called.set(true);
            Ok(())
        }),
        PreparedPairResult::CommittedCandidate(_)
    ));
    assert!(!called.get());
    assert!(!owner.used.get());
    assert_eq!(original_pair_bytes(store), before);
    assert_eq!(original_pair_members(store), members);
}

#[test]
fn the_followup_fixture_extends_only_the_exact_indexed_schema_and_cold_accounting() {
    let (store, consent) = funded_followup_fixture();
    let (indexed, _) = funded();
    let mut extended = schema(&store);
    let additional: Vec<_> = extended
        .extract_if(.., |(_, _, table, _)| {
            matches!(
                table.as_str(),
                "retained_followups" | "retained_followup_outcomes"
            )
        })
        .collect();
    assert_eq!(extended, schema(&indexed));
    assert_eq!(
        additional
            .iter()
            .map(|(kind, name, table, sql)| (
                kind.as_str(),
                name.as_str(),
                table.as_str(),
                sql.is_some()
            ))
            .collect::<Vec<_>>(),
        [
            (
                "table",
                "retained_followup_outcomes",
                "retained_followup_outcomes",
                true
            ),
            ("table", "retained_followups", "retained_followups", true),
            (
                "index",
                "sqlite_autoindex_retained_followup_outcomes_1",
                "retained_followup_outcomes",
                false
            ),
            (
                "index",
                "sqlite_autoindex_retained_followups_1",
                "retained_followups",
                false
            ),
        ]
    );
    let before = original_pair_bytes(&store);
    assert_eq!(
        read_followup_fixture(&store, |rows| {
            assert!(rows.panta_has_removal_index());
            assert!(rows.execute("DELETE FROM retained_followups", []).is_err());
            let version: i64 = rows.query_row("PRAGMA main.user_version", [], |row| row.get(0))?;
            let ledgers: (i64, i64, i64, i64, i64, i64, i64) = rows.query_row(
                "SELECT (SELECT count(*) FROM attempts WHERE consent=?1 AND admission_version=3
                    AND state='in_flight' AND started=29),
                    (SELECT count(*) FROM retained_collections),
                    (SELECT count(*) FROM collection_attempts WHERE consent=?1 AND ordinal=1),
                    (SELECT count(*) FROM retained_followups),
                    (SELECT count(*) FROM retained_followup_outcomes), last_clock, hold_until
             FROM provider WHERE singleton=1",
                [consent.to_string()],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )?;
            Ok((version, ledgers))
        }),
        Ok((4, (1, 1, 1, 0, 0, 29, 0)))
    );
    assert_eq!(original_pair_bytes(&store), before);
    require_original_v3_refuses(&store);
    assert!(cold(&indexed, &BINDING).is_ok());
}

#[test]
fn followup_fixture_initialization_requires_the_original_atomic_first_charge() {
    for fault in [
        "prewrite",
        "empty",
        "wrong-link",
        "aborted",
        "arbitrary-sql",
    ] {
        let store = Original::new();
        let first = Uuid::new_v4();
        let owner = Current {
            refuse_write: fault == "prewrite",
            ..Current::default()
        };
        let called = Cell::new(false);
        let result = crate::linux::initialize_followup_panta_history_fixture(
            store.pair(&store.journal(true)),
            &owner,
            &BINDING,
            &first,
            |rows| {
                called.set(true);
                if fault == "empty" {
                    return Ok(());
                }
                first_rows(rows, first, fault != "wrong-link")?;
                if fault == "aborted" {
                    return Err(PrivateStoreUnavailable);
                }
                if fault == "arbitrary-sql" {
                    rows.execute("CREATE TABLE unrelated (value TEXT)", [])?;
                }
                Ok(())
            },
        );
        assert!(
            !matches!(result, PreparedPairResult::CommittedCandidate(_)),
            "{fault}"
        );
        assert_eq!(called.get(), fault != "prewrite", "{fault}");
        assert!(
            read_followup_fixture(&store, |_| Ok(())).is_err(),
            "{fault}"
        );
        assert!(main_bytes(&store).is_empty(), "{fault}");
    }
}

#[test]
fn the_followup_reader_refuses_inflight_second_links_and_mixed_definitions() {
    for fault in [
        "later-link",
        "missing-table",
        "extra-index",
        "wrong-version",
        "partial-header",
        "extra-followup",
        "extra-outcome",
    ] {
        let (store, first) = funded_followup_fixture();
        edit_between_visits(&store, |db| match fault {
            "later-link" => {
                db.execute(
                    "UPDATE attempts SET state='finished' WHERE consent=?1",
                    [first.to_string()],
                )
                .unwrap();
                db.execute("UPDATE provider SET last_clock=31", []).unwrap();
                raw_outcome(db, first);
                alternate_attempt(db, Uuid::new_v4(), Some(2), "in_flight");
            }
            "missing-table" => db
                .execute_batch("DROP TABLE retained_followup_outcomes")
                .unwrap(),
            "extra-index" => db
                .execute_batch("CREATE INDEX extra_followup ON retained_followups(page)")
                .unwrap(),
            "wrong-version" => db.execute_batch("PRAGMA user_version=3").unwrap(),
            "partial-header" => {
                db.execute_batch("PRAGMA foreign_keys=OFF; DELETE FROM retained_collections")
                    .unwrap();
            }
            "extra-followup" => {
                db.execute(
                    "INSERT INTO retained_followups VALUES (?1,?1,?2,2,7,0)",
                    params![first.to_string(), &RESPONSE_DIGEST[..]],
                )
                .unwrap();
            }
            "extra-outcome" => {
                db.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
                db.execute(
                    "INSERT INTO retained_followup_outcomes VALUES (?1,2,31,?2,?3)",
                    params![first.to_string(), RESPONSE, &RESPONSE_DIGEST[..]],
                )
                .unwrap();
            }
            _ => unreachable!(),
        });
        let before = original_pair_bytes(&store);
        let called = Cell::new(false);
        assert!(
            read_followup_fixture(&store, |_| {
                called.set(true);
                Ok(())
            })
            .is_err(),
            "{fault}"
        );
        assert!(!called.get(), "{fault}");
        assert_eq!(original_pair_bytes(&store), before, "{fault}");
        require_original_v3_refuses(&store);
    }
}

#[test]
fn the_followup_fixture_refuses_indeterminate_and_active_original_journals() {
    use std::os::unix::fs::FileExt;
    for active_header in [false, true] {
        let (store, _) = funded_followup_fixture();
        let journal = store.journal(true);
        assert!(journal.metadata().unwrap().len() >= 28);
        if active_header {
            journal
                .write_all_at(&[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7], 0)
                .unwrap();
        } else {
            journal.set_len(27).unwrap();
        }
        journal.sync_all().unwrap();
        let before = original_pair_bytes(&store);
        let called = Cell::new(false);
        assert!(
            read_followup_fixture(&store, |_| {
                called.set(true);
                Ok(())
            })
            .is_err()
        );
        assert!(!called.get());
        assert_eq!(original_pair_bytes(&store), before);
        require_original_v3_refuses(&store);
    }
}

mod followup;
mod removal;
