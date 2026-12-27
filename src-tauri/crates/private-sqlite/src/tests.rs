use super::*;
use rusqlite::{ErrorCode, ffi};
use rustix::fs::{Mode, OFlags, open};
use std::{
    cell::Cell,
    ffi::CStr,
    fs::{self, File},
    os::{fd::AsFd, unix::fs::PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use tempfile::{TempDir, tempdir, tempdir_in};

const LEAF: &str = "ledger.sqlite3";

struct StoreFixture {
    temporary: TempDir,
    root: File,
    directory: File,
    leaf: File,
}
fn metadata_handle(path: &Path) -> File {
    open(
        path,
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .unwrap()
    .into()
}
impl StoreFixture {
    fn new() -> Self {
        let temporary = tempdir().unwrap();
        fs::set_permissions(temporary.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let directory_path = temporary.path().join("store");
        fs::create_dir(&directory_path).unwrap();
        fs::set_permissions(&directory_path, fs::Permissions::from_mode(0o700)).unwrap();
        let db_path = directory_path.join(LEAF);
        let db = Connection::open(&db_path).unwrap();
        db.execute_batch(
            "CREATE TABLE endpoint (value INTEGER NOT NULL); INSERT INTO endpoint VALUES (41)",
        )
        .unwrap();
        drop(db);
        fs::set_permissions(&db_path, fs::Permissions::from_mode(0o600)).unwrap();
        Self {
            root: metadata_handle(temporary.path()),
            directory: metadata_handle(&directory_path),
            leaf: metadata_handle(&db_path),
            temporary,
        }
    }
    fn path(&self) -> PathBuf {
        self.temporary.path().join("store").join(LEAF)
    }
    fn store(&self) -> PrivateStore<'_> {
        PrivateStore {
            root_path: self.temporary.path(),
            root: self.root.as_fd(),
            directory_name: "store",
            directory: self.directory.as_fd(),
            leaf_name: LEAF,
            leaf: self.leaf.as_fd(),
        }
    }
}
fn value(db: &Connection) -> Result<i64, PrivateStoreUnavailable> {
    Ok(db.query_row("SELECT value FROM endpoint", [], |row| row.get(0))?)
}
fn default_vfs() -> String {
    unsafe {
        CStr::from_ptr((*ffi::sqlite3_vfs_find(std::ptr::null())).zName)
            .to_str()
            .unwrap()
            .to_owned()
    }
}

#[test]
fn ordinary_build_reads_original_and_preserves_the_unrelated_default() {
    let store = StoreFixture::new();
    let before = fs::read(store.path()).unwrap();
    let default = default_vfs();
    assert_eq!(rusqlite::version(), "3.54.1");
    assert_eq!(default, "unix");
    let result = read_snapshot(
        store.store(),
        || true,
        |db| {
            assert_eq!(default_vfs(), default);
            value(db)
        },
    );
    assert_eq!(result, Ok(41));
    let unrelated = Connection::open(store.path()).unwrap();
    let diagnostics:(i64,i64)=unrelated.query_row("SELECT sqlite_compileoption_used('ENABLE_FILESTAT'),sqlite_compileoption_used('ENABLE_WALSTAT')",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
    assert_eq!(diagnostics, (0, 0));
    assert_eq!(before, fs::read(store.path()).unwrap());
    assert_eq!(default_vfs(), default);
    unrelated
        .execute("UPDATE endpoint SET value=42", [])
        .unwrap();
    assert_eq!(value(&unrelated), Ok(42));
}

#[test]
fn scoped_original_read_preserves_process_locks_until_release() {
    let store = StoreFixture::new();
    let child = |expected: &str| {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "tests::separate_writer_reports_its_real_exclusive_lock_result",
                "--nocapture",
            ])
            .env("SCOPED_SQLITE_TEST_DATABASE", store.path())
            .env("SCOPED_SQLITE_TEST_EXPECTATION", expected)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success() && stdout.contains("1 passed"),
            "{stdout} {}",
            String::from_utf8_lossy(&result.stderr)
        );
        println!("{}", stdout.trim());
    };
    assert_eq!(
        read_snapshot(
            store.store(),
            || true,
            |db| {
                let original = value(db)?;
                // A second scoped handle must not drop this process's original POSIX read lock on close.
                assert_eq!(read_snapshot(store.store(), || true, value), Ok(41));
                child("busy");
                Ok(original)
            }
        ),
        Ok::<_, PrivateStoreUnavailable>(41)
    );
    child("available");
}
#[test]
#[ignore = "runs as a fresh process from the scoped reader lock test"]
fn separate_writer_reports_its_real_exclusive_lock_result() {
    let path = std::env::var_os("SCOPED_SQLITE_TEST_DATABASE").unwrap();
    let db = Connection::open(path).unwrap();
    db.busy_timeout(Duration::ZERO).unwrap();
    match std::env::var("SCOPED_SQLITE_TEST_EXPECTATION")
        .unwrap()
        .as_str()
    {
        "busy" => assert_eq!(
            db.execute_batch("BEGIN EXCLUSIVE")
                .unwrap_err()
                .sqlite_error_code(),
            Some(ErrorCode::DatabaseBusy)
        ),
        "available" => db.execute_batch("BEGIN EXCLUSIVE; ROLLBACK").unwrap(),
        _ => panic!("invalid fixture expectation"),
    }
}

const MAIL_HISTORY: &str = "goal-agent.sqlite3";
const MAIL_CATALOG: &str = "provider-connections.sqlite3";

fn mail_fixture(directory_mode: u32, catalog_mode: u32) -> (TempDir, PathBuf) {
    let ambient = std::env::var_os("KAREERO_TEST_OWNER_DIRECTORY")
        .or_else(|| std::env::var_os("HOME"))
        .expect("a supported fixture parent");
    let envelope = tempdir_in(ambient).unwrap();
    fs::set_permissions(envelope.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let directory = envelope.path().join("mail authorities");
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(directory_mode)).unwrap();
    for (leaf, value, mode) in [(MAIL_HISTORY, 51, 0o600), (MAIL_CATALOG, 81, catalog_mode)] {
        let path = directory.join(leaf);
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE endpoint (value INTEGER NOT NULL)")
            .unwrap();
        db.execute("INSERT INTO endpoint VALUES (?)", [value])
            .unwrap();
        drop(db);
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }
    (envelope, directory)
}

#[test]
fn exact_sibling_readers_accept_all_four_legacy_modes_without_modifying_the_stores() {
    for (directory_mode, catalog_mode) in [
        (0o700, 0o600),
        (0o700, 0o644),
        (0o755, 0o600),
        (0o755, 0o644),
    ] {
        let (_envelope, directory) = mail_fixture(directory_mode, catalog_mode);
        let history = directory.join(MAIL_HISTORY);
        let catalog = directory.join(MAIL_CATALOG);
        let before = [fs::read(&history).unwrap(), fs::read(&catalog).unwrap()];
        let found = with_existing_mail_snapshots(&directory, |held| {
            held.verify()?;
            Ok::<_, PrivateStoreUnavailable>((value(held.history())?, value(held.catalog())?))
        });
        assert_eq!(found, Ok((51, 81)), "{directory_mode:o}/{catalog_mode:o}");
        assert_eq!(
            [fs::read(&history).unwrap(), fs::read(&catalog).unwrap()],
            before
        );
        assert_eq!(
            fs::metadata(&history).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&catalog).unwrap().permissions().mode() & 0o777,
            catalog_mode
        );
        assert_eq!(
            fs::metadata(&directory).unwrap().permissions().mode() & 0o777,
            directory_mode
        );
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 2);
    }
}

#[test]
fn mail_snapshots_hold_both_writers_after_an_unrelated_read_descriptor_closes() {
    let (_envelope, directory) = mail_fixture(0o755, 0o644);
    let paths = [directory.join(MAIL_HISTORY), directory.join(MAIL_CATALOG)];
    let attempt = |path: &Path, expected: &str| {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "tests::separate_writer_reports_its_real_exclusive_lock_result",
            ])
            .env("SCOPED_SQLITE_TEST_DATABASE", path)
            .env("SCOPED_SQLITE_TEST_EXPECTATION", expected)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{expected} for {path:?}: {:?}",
            result
        );
    };
    for path in &paths {
        let db = Connection::open(path).unwrap();
        db.execute_batch("BEGIN IMMEDIATE").unwrap();
        let never =
            with_existing_mail_snapshots(&directory, |_| -> Result<(), PrivateStoreUnavailable> {
                panic!("a preceding writer won admission");
            });
        assert_eq!(never, Err(PrivateStoreUnavailable));
        db.execute_batch("ROLLBACK").unwrap();
    }
    assert_eq!(
        with_existing_mail_snapshots(&directory, |held| {
            for path in &paths {
                drop(File::open(path).unwrap());
                attempt(path, "busy");
            }
            held.verify()
        }),
        Ok(())
    );
    for path in &paths {
        attempt(path, "available");
    }
}

#[test]
fn mail_snapshots_refuse_absence_aliases_recovery_and_directory_replacement() {
    let (envelope, directory) = mail_fixture(0o755, 0o644);
    let refuse = |path: &Path| {
        assert_eq!(
            with_existing_mail_snapshots(path, |_| -> Result<(), PrivateStoreUnavailable> {
                panic!("an unproved store reached the callback");
            }),
            Err(PrivateStoreUnavailable)
        );
    };
    let catalog = directory.join(MAIL_CATALOG);
    let original = directory.join("saved catalog");
    fs::rename(&catalog, &original).unwrap();
    refuse(&directory);
    assert!(!catalog.exists());
    std::os::unix::fs::symlink(&original, &catalog).unwrap();
    refuse(&directory);
    fs::remove_file(&catalog).unwrap();
    fs::hard_link(&original, &catalog).unwrap();
    refuse(&directory);
    fs::remove_file(&catalog).unwrap();
    fs::rename(&original, &catalog).unwrap();

    let sidecar = directory.join(format!("{MAIL_CATALOG}-journal"));
    fs::write(&sidecar, b"retained original").unwrap();
    refuse(&directory);
    assert_eq!(fs::read(&sidecar).unwrap(), b"retained original");
    fs::remove_file(&sidecar).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o775)).unwrap();
    refuse(&directory);
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
    let moved = envelope.path().join("moved authority");
    assert_eq!(
        with_existing_mail_snapshots(&directory, |held| {
            fs::rename(&directory, &moved).unwrap();
            fs::rename(&moved, &directory).unwrap();
            assert_eq!(held.verify(), Err(PrivateStoreUnavailable));
            Ok::<_, PrivateStoreUnavailable>(())
        }),
        Err(PrivateStoreUnavailable)
    );
}

#[test]
fn mail_snapshots_withhold_an_ancestry_with_an_extended_acl() {
    use rustix::fs::{XattrFlags, removexattr, setxattr};
    use std::os::unix::fs::MetadataExt;

    let (_envelope, directory) = mail_fixture(0o755, 0o644);
    let uid = fs::metadata(&directory).unwrap().uid();
    let mut acl = 2u32.to_le_bytes().to_vec();
    for (tag, mode, id) in [
        (1u16, 7u16, u32::MAX), // Owner.
        (2, 0, uid),            // Named entry with no additional effective access.
        (4, 5, u32::MAX),       // Group.
        (16, 5, u32::MAX),      // Mask.
        (32, 5, u32::MAX),      // Other.
    ] {
        acl.extend_from_slice(&tag.to_le_bytes());
        acl.extend_from_slice(&mode.to_le_bytes());
        acl.extend_from_slice(&id.to_le_bytes());
    }
    let attribute = "system.posix_acl_access";
    setxattr(&directory, attribute, &acl, XattrFlags::empty()).unwrap();
    assert_eq!(
        with_existing_mail_snapshots(&directory, |_| -> Result<(), PrivateStoreUnavailable> {
            panic!("the unknown effective ACL must hold admission");
        }),
        Err(PrivateStoreUnavailable)
    );
    removexattr(&directory, attribute).unwrap();
    assert_eq!(
        with_existing_mail_snapshots(&directory, |held| held.verify()),
        Ok(())
    );
}

#[test]
fn original_mail_store_bindings_reject_equal_byte_sibling_replacements() {
    let (_envelope, directory) = mail_fixture(0o755, 0o644);
    let original =
        with_existing_mail_snapshots(&directory, |held| held.retain_original_stores()).unwrap();
    for leaf in [MAIL_HISTORY, MAIL_CATALOG] {
        let current = directory.join(leaf);
        let previous = directory.join("original copy");
        fs::rename(&current, &previous).unwrap();
        fs::copy(&previous, &current).unwrap();
        assert_eq!(fs::read(&previous).unwrap(), fs::read(&current).unwrap());
        assert_eq!(
            with_existing_mail_snapshots(&directory, |held| held
                .matches_original_stores(&original)),
            Ok(false)
        );
        fs::rename(&previous, &current).unwrap();
        assert_eq!(
            with_existing_mail_snapshots(&directory, |held| held
                .matches_original_stores(&original)),
            Ok(true)
        );
    }
}

#[test]
fn original_mail_directory_cannot_be_substituted_even_when_both_original_leaves_are_moved_into_it()
{
    let (_envelope, directory) = mail_fixture(0o755, 0o644);
    let original =
        with_existing_mail_snapshots(&directory, |held| held.retain_original_stores()).unwrap();
    let retired = directory.with_file_name("original-mail-directory");
    fs::rename(&directory, &retired).unwrap();
    fs::create_dir(&directory).unwrap();
    for leaf in [MAIL_HISTORY, MAIL_CATALOG] {
        fs::rename(retired.join(leaf), directory.join(leaf)).unwrap();
    }
    assert_eq!(
        with_existing_mail_snapshots(&directory, |held| held.matches_original_stores(&original)),
        Ok(false)
    );
    assert_eq!(
        with_original_mail_history(
            &directory,
            &original,
            |_, _| -> Result<(), PrivateStoreUnavailable> {
                panic!("a new directory with the original leaves reached the callback")
            }
        ),
        Err(PrivateStoreUnavailable)
    );
}

fn independent_mail_history_access(path: &Path, write: bool, result: &str) {
    let probe = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "tests::separate_mail_history_reports_actual_contention",
        ])
        .env("SCOPED_SQLITE_TEST_DATABASE", path)
        .env(
            "SCOPED_SQLITE_TEST_OPERATION",
            if write { "write" } else { "read" },
        )
        .env("SCOPED_SQLITE_TEST_EXPECTATION", result)
        .output()
        .unwrap();
    assert!(probe.status.success(), "{result} on {path:?}: {probe:?}");
}

#[test]
#[ignore = "executes under a separate process as an ordinary SQLite peer"]
fn separate_mail_history_reports_actual_contention() {
    let path = std::env::var_os("SCOPED_SQLITE_TEST_DATABASE").unwrap();
    let connection = Connection::open(path).unwrap();
    connection.busy_timeout(std::time::Duration::ZERO).unwrap();
    let available = if std::env::var("SCOPED_SQLITE_TEST_OPERATION").unwrap() == "write" {
        connection.execute_batch("BEGIN IMMEDIATE; ROLLBACK")
    } else {
        connection
            .query_row("SELECT value FROM endpoint", [], |row| row.get::<_, i64>(0))
            .map(|found| assert_eq!(found, 51))
    };
    if std::env::var("SCOPED_SQLITE_TEST_EXPECTATION").unwrap() == "busy" {
        assert_eq!(
            available.unwrap_err().sqlite_error_code(),
            Some(rusqlite::ErrorCode::DatabaseBusy)
        );
    } else {
        available.unwrap();
    }
}

#[test]
fn exclusive_history_owner_survives_raw_close_until_sqlite_closes_its_actual_main() {
    let (_envelope, directory) = mail_fixture(0o755, 0o644);
    let original =
        with_existing_mail_snapshots(&directory, |held| held.retain_original_stores()).unwrap();
    let history = directory.join(MAIL_HISTORY);
    let before = fs::read(&history).unwrap();
    assert_eq!(
        with_original_mail_history(&directory, &original, |writer, current| {
            independent_mail_history_access(&history, false, "busy");
            drop(File::open(&history).unwrap());
            independent_mail_history_access(&history, true, "busy");
            let peer = Connection::open(&history).unwrap();
            peer.busy_timeout(std::time::Duration::ZERO).unwrap();
            let failed = peer
                .query_row("SELECT value FROM endpoint", [], |row| row.get::<_, i64>(0))
                .unwrap_err();
            assert_eq!(
                failed.sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseBusy)
            );
            drop(peer);
            assert_eq!(value(writer).unwrap(), 51);
            let tx = writer.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            assert_eq!(value(&tx).unwrap(), 51);
            assert!(tx.execute("UPDATE endpoint SET value=52", []).is_err());
            if !tx.is_autocommit() {
                tx.rollback()?;
            }
            assert!(current());
            independent_mail_history_access(&history, false, "busy");
            Ok(())
        }),
        Ok(())
    );
    independent_mail_history_access(&history, true, "available");
    assert_eq!(fs::read(&history).unwrap(), before);
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 2);
}

#[test]
fn exclusive_history_open_preserves_an_ordinary_owner_and_rejects_stale_stock_bookkeeping() {
    let (_envelope, directory) = mail_fixture(0o755, 0o644);
    let history = directory.join(MAIL_HISTORY);
    let original =
        with_existing_mail_snapshots(&directory, |held| held.retain_original_stores()).unwrap();
    let connection = Connection::open(&history).unwrap();
    let refuse = || {
        assert_eq!(
            with_original_mail_history(
                &directory,
                &original,
                |_, _| -> Result<(), PrivateStoreUnavailable> {
                    panic!("a stock logical owner reached the new exclusive callback")
                }
            ),
            Err(PrivateStoreUnavailable)
        );
    };
    connection.execute_batch("BEGIN EXCLUSIVE").unwrap();
    refuse();
    independent_mail_history_access(&history, false, "busy");
    connection.execute_batch("ROLLBACK; BEGIN").unwrap();
    assert_eq!(value(&connection).unwrap(), 51);
    drop(File::open(&history).unwrap());
    independent_mail_history_access(&history, true, "available");
    refuse();
    connection.execute_batch("ROLLBACK").unwrap();
    drop(connection);
    assert_eq!(
        with_original_mail_history(&directory, &original, |writer, _| value(writer)),
        Ok(51)
    );
}

#[test]
fn original_catalogue_excludes_ordinary_writers_while_history_is_tentative() {
    let (_envelope, directory) = mail_fixture(0o755, 0o644);
    let original =
        with_existing_mail_snapshots(&directory, |held| held.retain_original_stores()).unwrap();
    let mut history = Connection::open(directory.join(MAIL_HISTORY)).unwrap();
    let transaction = history
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    transaction
        .execute("UPDATE endpoint SET value=52", [])
        .unwrap();

    let catalogue = directory.join(MAIL_CATALOG);
    let compare_independent_writer = |expected| {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "tests::separate_writer_reports_its_real_exclusive_lock_result",
            ])
            .env("SCOPED_SQLITE_TEST_DATABASE", &catalogue)
            .env("SCOPED_SQLITE_TEST_EXPECTATION", expected)
            .output()
            .unwrap();
        assert!(result.status.success(), "{expected}: {result:?}");
    };
    assert_eq!(
        with_original_mail_catalog(&directory, &original, |reader, current| {
            compare_independent_writer("busy");
            assert!(current());
            value(reader)
        }),
        Ok(81)
    );
    compare_independent_writer("available");

    let retired = directory.join("original-provider-catalogue");
    fs::rename(&catalogue, &retired).unwrap();
    fs::copy(&retired, &catalogue).unwrap();
    assert_eq!(fs::read(&retired).unwrap(), fs::read(&catalogue).unwrap());
    assert_eq!(
        with_original_mail_catalog(
            &directory,
            &original,
            |_, _| -> Result<(), PrivateStoreUnavailable> {
                panic!("a distinct catalogue reached the admission callback")
            }
        ),
        Err(PrivateStoreUnavailable)
    );
    transaction.rollback().unwrap();
    assert_eq!(value(&history).unwrap(), 51);
}

#[test]
fn stock_delete_admission_observes_last_rollback_and_actual_directory_sync() {
    use MailAdmissionClock::{Expired, Open};
    use MailAdmissionCommit::{FinalizedWithoutTimelyProof, RolledBackAtCutoff, Timely};
    use MailAdmissionPhase::{AfterDirectorySync, AfterJournalUnlink, BeforeFinalization};

    for stop in [
        None,
        Some(BeforeFinalization),
        Some(AfterJournalUnlink),
        Some(AfterDirectorySync),
    ] {
        let (_envelope, directory) = mail_fixture(0o755, 0o644);
        let history = directory.join(MAIL_HISTORY);
        let old = fs::read(&history).unwrap();
        let original =
            with_existing_mail_snapshots(&directory, |held| held.retain_original_stores()).unwrap();
        let mut writer = Connection::open_with_flags(
            &history,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW
                | rusqlite::OpenFlags::SQLITE_OPEN_FULL_MUTEX,
        )
        .unwrap();
        writer.pragma_update(None, "synchronous", "EXTRA").unwrap();
        let tx = writer
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        tx.execute("UPDATE endpoint SET value=52", []).unwrap();
        let mut seen = Vec::new();
        let outcome = commit_mail_admission(tx, &directory, &original, |phase| {
            let journal = directory.join(format!("{MAIL_HISTORY}-journal"));
            assert_eq!(journal.exists(), phase == BeforeFinalization);
            seen.push(phase);
            if seen.iter().any(|seen| Some(*seen) == stop) {
                Expired
            } else {
                Open
            }
        });
        drop(writer);
        let saved = match (stop, outcome) {
            (None, Timely(binding)) => {
                assert_eq!(
                    with_existing_mail_snapshots(&directory, |held| held.matches_history(&binding)),
                    Ok(true)
                );
                "52"
            }
            (Some(BeforeFinalization), RolledBackAtCutoff(binding)) => {
                assert_eq!(
                    with_existing_mail_snapshots(&directory, |held| held.matches_history(&binding)),
                    Ok(true)
                );
                "51"
            }
            (Some(AfterJournalUnlink | AfterDirectorySync), FinalizedWithoutTimelyProof) => "52",
            (cut, other) => panic!("{cut:?} did not match {other:?}; phases: {seen:?}"),
        };
        if stop == Some(BeforeFinalization) {
            assert_eq!(seen, [BeforeFinalization]);
            assert_eq!(fs::read(&history).unwrap(), old);
        } else {
            assert_eq!(
                seen,
                [BeforeFinalization, AfterJournalUnlink, AfterDirectorySync]
            );
        }
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "tests::cold_mail_admission_reads_the_original_history_leaf",
            ])
            .env("KAREERO_TEST_ORIGINAL_MAIL_HISTORY", &history)
            .env("KAREERO_TEST_ORIGINAL_MAIL_VALUE", saved)
            .output()
            .unwrap();
        assert!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
            "{result:?}"
        );
    }
}

#[test]
#[ignore = "executes in a new process after the original DELETE writer closes"]
fn cold_mail_admission_reads_the_original_history_leaf() {
    let history = PathBuf::from(std::env::var_os("KAREERO_TEST_ORIGINAL_MAIL_HISTORY").unwrap());
    let expected = std::env::var("KAREERO_TEST_ORIGINAL_MAIL_VALUE")
        .unwrap()
        .parse::<i64>()
        .unwrap();
    assert!(
        !history
            .with_file_name(format!("{MAIL_HISTORY}-journal"))
            .exists()
    );
    let db =
        Connection::open_with_flags(&history, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(value(&db), Ok(expected));
}

#[test]
fn crossed_original_and_preexisting_recovery_objects_are_withheld_before_the_callback() {
    let store = StoreFixture::new();
    let other = StoreFixture::new();
    let original = fs::read(store.path()).unwrap();
    let called = Cell::new(0);
    let read = |_: &Connection| -> Result<i64, PrivateStoreUnavailable> {
        called.set(called.get() + 1);
        Ok(41)
    };
    let mut crossed = store.store();
    crossed.leaf = other.leaf.as_fd();
    assert_eq!(
        read_snapshot(crossed, || true, read),
        Err(PrivateStoreUnavailable)
    );
    let mut crossed = store.store();
    crossed.directory = other.directory.as_fd();
    assert_eq!(
        read_snapshot(crossed, || true, read),
        Err(PrivateStoreUnavailable)
    );
    for suffix in ["-journal", "-wal", "-shm"] {
        let path = store.path().with_file_name(format!("{LEAF}{suffix}"));
        fs::write(&path, b"preexisting private fixture").unwrap();
        assert_eq!(
            read_snapshot(store.store(), || true, read),
            Err(PrivateStoreUnavailable)
        );
        assert_eq!(fs::read(&path).unwrap(), b"preexisting private fixture");
        fs::remove_file(path).unwrap();
    }
    assert_eq!(called.get(), 0);
    assert_eq!(fs::read(store.path()).unwrap(), original);
    assert_eq!(fs::read(other.path()).unwrap(), original);
}

#[test]
fn ephemeral_main_and_journal_name_changes_withhold_previously_computed_results() {
    for which in ["main", "journal"] {
        let store = StoreFixture::new();
        let path = store.path();
        let temporary = path.with_file_name("original-held");
        let fixture = path.with_file_name("other-held");
        let journal = path.with_file_name(format!("{LEAF}-journal"));
        let original = fs::read(&path).unwrap();
        fs::write(&fixture, &original).unwrap();
        let computed = Cell::new(false);
        let result = read_snapshot(
            store.store(),
            || true,
            |db| {
                let count = value(db)?;
                computed.set(true);
                if which == "main" {
                    fs::rename(&path, &temporary).unwrap();
                    fs::rename(&fixture, &path).unwrap();
                    fs::rename(&path, &fixture).unwrap();
                    fs::rename(&temporary, &path).unwrap();
                } else {
                    fs::rename(&fixture, &journal).unwrap();
                    fs::rename(&journal, &fixture).unwrap();
                }
                Ok(count)
            },
        );
        assert!(computed.get());
        assert_eq!(result, Err(PrivateStoreUnavailable));
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(fs::read(&fixture).unwrap(), original);
        assert!(!journal.exists());
    }
}

#[test]
fn expired_domain_authority_withholds_a_completed_native_read() {
    let store = StoreFixture::new();
    let live = Cell::new(true);
    let result = read_snapshot(
        store.store(),
        || live.get(),
        |db| {
            let result = value(db)?;
            live.set(false);
            Ok(result)
        },
    );
    assert!(!live.get());
    assert_eq!(result, Err(PrivateStoreUnavailable));
    assert_eq!(
        read_snapshot(store.store(), || false, value),
        Err(PrivateStoreUnavailable)
    );
}

#[test]
fn scoped_read_rejects_sql_writes_attachments_and_missing_private_files() {
    let store = StoreFixture::new();
    let before = fs::read(store.path()).unwrap();
    let other = store.path().with_file_name("attachment");
    assert_eq!(
        read_snapshot(
            store.store(),
            || true,
            |db| {
                assert_eq!(
                    db.execute("INSERT INTO endpoint VALUES (77)", [])
                        .unwrap_err()
                        .sqlite_error_code(),
                    Some(ErrorCode::AuthorizationForStatementDenied)
                );
                assert!(
                    db.execute(
                        "ATTACH DATABASE ? AS unrelated",
                        [other.as_os_str().to_str().unwrap()]
                    )
                    .is_err()
                );
                assert!(db.pragma_update(None, "journal_mode", "WAL").is_err());
                value(db)
            }
        ),
        Ok(41)
    );
    assert!(!other.exists());
    assert_eq!(before, fs::read(store.path()).unwrap());
    let mut missing = store.store();
    missing.leaf_name = "missing.db";
    assert_eq!(
        read_snapshot(missing, || true, value),
        Err(PrivateStoreUnavailable)
    );
    assert!(!store.path().with_file_name("missing.db").exists());
    assert_eq!(
        fs::read_dir(store.path().parent().unwrap())
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn scope_requires_private_leaf_permissions_one_link_and_a_metadata_only_original() {
    let store = StoreFixture::new();
    let path = store.path();
    let extra = path.with_file_name("second-name");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    assert_eq!(
        read_snapshot(store.store(), || true, value),
        Err(PrivateStoreUnavailable)
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    fs::hard_link(&path, &extra).unwrap();
    assert_eq!(
        read_snapshot(store.store(), || true, value),
        Err(PrivateStoreUnavailable)
    );
    fs::remove_file(&extra).unwrap();
    let readable = File::open(&path).unwrap();
    let mut invalid = store.store();
    invalid.leaf = readable.as_fd();
    assert_eq!(
        read_snapshot(invalid, || true, value),
        Err(PrivateStoreUnavailable)
    );
    drop(readable);
    assert_eq!(read_snapshot(store.store(), || true, value), Ok(41));
}

#[test]
fn an_existing_wal_format_is_held_without_creating_recovery_sidecars() {
    let store = StoreFixture::new();
    let db = Connection::open(store.path()).unwrap();
    let mode: String = db
        .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    db.execute("UPDATE endpoint SET value=42", []).unwrap();
    drop(db);
    let path = store.path();
    let original = fs::read(&path).unwrap();
    let parent = path.parent().unwrap();
    assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
    let called = Cell::new(false);
    assert_eq!(
        read_snapshot(
            store.store(),
            || true,
            |db| {
                called.set(true);
                value(db)
            }
        ),
        Err(PrivateStoreUnavailable)
    );
    assert!(!called.get());
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
}

mod assessment_receipts;
mod owned_application_history;
mod packet_history;
mod prepared_pairs;
mod provider_history;
mod stored_byte_lengths;
mod vacancy_history;
