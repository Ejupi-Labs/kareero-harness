#[path = "../src/saved_cv_inspection/contract.rs"]
mod shared_contract;

#[cfg(not(unix))]
#[path = "../src/saved_cv_inspection/contract/reading.rs"]
mod reading;

mod contract {
    #[cfg(not(unix))]
    pub use super::reading::*;
    pub use super::shared_contract::*;
}
#[path = "../src/saved_cv_inspection/tests/contract.rs"]
mod contract_tests;
#[path = "../src/saved_cv_inspection/tests/fault_controls.rs"]
mod fault_controls;
#[path = "../src/saved_cv_inspection/ordered_content.rs"]
mod ordered_content;
#[path = "../src/saved_cv_inspection/saved_file.rs"]
mod saved_file;
#[path = "../src/saved_cv_inspection/tests/saved_file.rs"]
mod saved_file_tests;
#[path = "../src/saved_cv_inspection/state.rs"]
mod state;
#[path = "../src/store_file.rs"]
mod store_file;

// Keep the standalone inspection harness on the same initial read policy
// as the application before it accepts an existing SQLite file.
#[test]
fn inspection_store_accepts_only_the_existing_rollback_header_without_sidecars() {
    use std::fs;
    let profile = tempfile::tempdir().unwrap();
    let leaf = "inspection.sqlite3";
    let database = profile.path().join(leaf);
    let db = rusqlite::Connection::open(&database).unwrap();
    db.execute_batch("PRAGMA journal_mode=DELETE; CREATE TABLE reading (value INTEGER);")
        .unwrap();
    drop(db);
    let held = store_file::StoreFile::bind(profile.path(), leaf, false).unwrap();
    let original = fs::read(&database).unwrap();
    held.rollback_header(false).unwrap();
    for suffix in ["-wal", "-shm"] {
        let sidecar = profile.path().join(format!("{leaf}{suffix}"));
        fs::write(&sidecar, b"unexpected sidecar").unwrap();
        assert!(held.rollback_header(false).is_err());
        assert_eq!(fs::read(&sidecar).unwrap(), b"unexpected sidecar");
        fs::remove_file(sidecar).unwrap();
    }
    assert_eq!(fs::read(&database).unwrap(), original);
    held.rollback_header(false).unwrap();
}
