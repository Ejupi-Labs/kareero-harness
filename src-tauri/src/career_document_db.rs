//! Profile and leaf custody for the document-owned SQLite stores.
use crate::{
    store_file::{StoreFile, directory_exists},
    vacancies::VacancyError,
};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::Path,
    sync::{Mutex, MutexGuard},
};

static DOCUMENT_LOCK: Mutex<()> = Mutex::new(());
static HISTORY_LOCK: Mutex<()> = Mutex::new(());
static PACKET_LOCK: Mutex<()> = Mutex::new(());
static MATERIALS_LOCK: Mutex<()> = Mutex::new(());
pub(crate) enum StoreKind {
    Documents,
    History,
    Packet,
    Materials,
}
pub(crate) struct BoundDatabase {
    pub db: Connection,
    pub witness: StoreFile,
    pub root: std::path::PathBuf,
    pub leaf: &'static str,
    _lock: MutexGuard<'static, ()>,
}
impl BoundDatabase {
    pub fn recheck(&self) -> Result<(), VacancyError> {
        check_binding(&self.witness, &self.root, self.leaf)?;
        match fs::symlink_metadata(self.root.join(format!("{}-journal", self.leaf))) {
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            _ => return Err(VacancyError::store()),
        }
        check_binding(&self.witness, &self.root, self.leaf)
    }
}
pub(crate) fn check_binding(
    witness: &StoreFile,
    root: &Path,
    leaf: &str,
) -> Result<(), VacancyError> {
    witness.recheck().map_err(|_| VacancyError::store())?;
    for suffix in ["-wal", "-shm"] {
        match fs::symlink_metadata(root.join(format!("{leaf}{suffix}"))) {
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            _ => return Err(VacancyError::store()),
        }
    }
    witness.recheck().map_err(|_| VacancyError::store())
}

/// Open an already initialized rollback-mode database without recovery or creation.
pub(crate) fn open_initialized_read(
    root: &Path,
    leaf: &str,
) -> Result<(Connection, StoreFile), VacancyError> {
    let witness = StoreFile::bind(root, leaf, true).map_err(|_| VacancyError::store())?;
    let db = open_bound_initialized_read(&witness, root, leaf)?;
    Ok((db, witness))
}

pub(crate) fn open_bound_initialized_read(
    witness: &StoreFile,
    root: &Path,
    leaf: &str,
) -> Result<Connection, VacancyError> {
    check_read_snapshot(witness, root, leaf)?;
    #[cfg(not(unix))]
    witness
        .rollback_header(false)
        .map_err(|_| VacancyError::store())?;
    let db = Connection::open_with_flags(
        root.join(leaf),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    #[cfg(unix)]
    witness
        .rollback_header(&db, false)
        .map_err(|_| VacancyError::store())?;
    db.busy_timeout(std::time::Duration::from_millis(500))?;
    db.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;")?;
    let mode: String = db.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    if !mode.eq_ignore_ascii_case("delete") {
        return Err(VacancyError::store());
    }
    check_read_snapshot(witness, root, leaf)?;
    Ok(db)
}

pub(crate) fn check_read_snapshot(
    witness: &StoreFile,
    root: &Path,
    leaf: &str,
) -> Result<(), VacancyError> {
    if !matches!(fs::symlink_metadata(root.join(format!("{leaf}-journal"))),
        Err(error) if error.kind() == ErrorKind::NotFound)
    {
        return Err(VacancyError::store());
    }
    check_binding(witness, root, leaf)
}
pub(crate) fn open(
    root: &Path,
    leaf: &'static str,
    create: bool,
    kind: StoreKind,
) -> Result<Option<BoundDatabase>, VacancyError> {
    let guard = match kind {
        StoreKind::Documents => DOCUMENT_LOCK.lock(),
        StoreKind::History => HISTORY_LOCK.lock(),
        StoreKind::Packet => PACKET_LOCK.lock(),
        StoreKind::Materials => MATERIALS_LOCK.lock(),
    }
    .map_err(|_| VacancyError::store())?;
    if !directory_exists(root).map_err(|_| VacancyError::store())? {
        return if create {
            Err(VacancyError::store())
        } else {
            Ok(None)
        };
    }
    for suffix in ["-wal", "-shm", "-journal"] {
        match fs::symlink_metadata(root.join(format!("{leaf}{suffix}"))) {
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            _ => return Err(VacancyError::store()),
        }
    }
    let path = root.join(leaf);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_file() => (),
        Err(error) if error.kind() == ErrorKind::NotFound && !create => return Ok(None),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&path) {
                Ok(file) => drop(file),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
                Err(_) => return Err(VacancyError::store()),
            }
        }
        _ => return Err(VacancyError::store()),
    }
    let witness = StoreFile::bind(root, leaf, true).map_err(|_| VacancyError::store())?;
    #[cfg(not(unix))]
    witness
        .rollback_header(create)
        .map_err(|_| VacancyError::store())?;
    let flags = if create {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(&path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    #[cfg(unix)]
    witness
        .rollback_header(&db, create)
        .map_err(|_| VacancyError::store())?;
    witness.recheck().map_err(|_| VacancyError::store())?;
    db.busy_timeout(std::time::Duration::from_millis(500))?;
    let journal: String = db.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    if !journal.eq_ignore_ascii_case("delete") {
        return Err(VacancyError::store());
    }
    if create {
        db.pragma_update(None, "synchronous", "EXTRA")?;
    } else {
        db.pragma_update(None, "query_only", "ON")?;
    }
    Ok(Some(BoundDatabase {
        db,
        witness,
        root: root.to_owned(),
        leaf,
        _lock: guard,
    }))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{process::Command, time::Duration};

    // The child is a separate process: POSIX record locks belong to processes,
    // so two SQLite connections in this test process cannot demonstrate this.
    #[test]
    fn custody_checks_preserve_sqlite_write_lock_across_processes() {
        const CHILD_PATH: &str = "KAREERO_DOCUMENT_LOCK_TEST_PATH";
        const CHILD_EXPECT: &str = "KAREERO_DOCUMENT_LOCK_TEST_EXPECT";
        if let Some(path) = std::env::var_os(CHILD_PATH) {
            let db = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )
            .unwrap();
            db.busy_timeout(Duration::ZERO).unwrap();
            let result = db.execute_batch("BEGIN IMMEDIATE; ROLLBACK;");
            match std::env::var(CHILD_EXPECT).unwrap().as_str() {
                "blocked" => assert!(
                    matches!(result, Err(rusqlite::Error::SqliteFailure(ref e, _)) if e.code == rusqlite::ErrorCode::DatabaseBusy)
                ),
                "released" => result.unwrap(),
                _ => panic!("invalid child expectation"),
            }
            return;
        }

        let run_child = |path: &Path, expect: &str| {
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "career_document_db::tests::custody_checks_preserve_sqlite_write_lock_across_processes",
                    "--nocapture",
                ])
                .env(CHILD_PATH, path)
                .env(CHILD_EXPECT, expect)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "child test failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("1 passed"),
                "child test did not run"
            );
        };
        for (leaf, kind) in [
            ("career-documents.sqlite3", StoreKind::Documents),
            ("history-mapping-drafts.sqlite3", StoreKind::History),
            ("campaign-document-packets.sqlite3", StoreKind::Packet),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let bound = open(dir.path(), leaf, true, kind).unwrap().unwrap();
            bound
                .db
                .execute_batch("CREATE TABLE fixture(value INTEGER)")
                .unwrap();
            bound
                .db
                .execute_batch("BEGIN IMMEDIATE; INSERT INTO fixture VALUES (1)")
                .unwrap();
            for _ in 0..3 {
                check_binding(&bound.witness, &bound.root, bound.leaf).unwrap();
                StoreFile::bind(dir.path(), leaf, true)
                    .unwrap()
                    .recheck()
                    .unwrap();
            }
            run_child(&dir.path().join(leaf), "blocked");
            bound.db.execute_batch("ROLLBACK").unwrap();
            bound.recheck().unwrap();
            run_child(&dir.path().join(leaf), "released");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn independent_close_is_a_lock_loss_negative_control() {
        // The child's failed acquisition verifies that this exact SQLite VFS
        // uses process-scoped advisory locks before demonstrating the hazard.
        let dir = tempfile::tempdir().unwrap();
        let leaf = "career-documents.sqlite3";
        let bound = open(dir.path(), leaf, true, StoreKind::Documents)
            .unwrap()
            .unwrap();
        bound
            .db
            .execute_batch("CREATE TABLE fixture(value INTEGER)")
            .unwrap();
        bound.db.execute_batch("BEGIN IMMEDIATE").unwrap();
        // Run the same child probe used by the positive test. Its own test
        // assertion ensures an accidentally filtered child cannot pass.
        let probe = |expect: &str| {
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "career_document_db::tests::custody_checks_preserve_sqlite_write_lock_across_processes",
                    "--nocapture",
                ])
                .env("KAREERO_DOCUMENT_LOCK_TEST_PATH", dir.path().join(leaf))
                .env("KAREERO_DOCUMENT_LOCK_TEST_EXPECT", expect)
                .output()
                .unwrap();
            assert!(output.status.success());
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        };
        probe("blocked");
        drop(std::fs::File::open(dir.path().join(leaf)).unwrap());
        probe("released");
        bound.db.execute_batch("ROLLBACK").unwrap();
    }
}
