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
#[path = "../src/saved_cv_inspection/plain_content.rs"]
mod plain_content;
#[path = "../src/saved_cv_inspection/role_evidence.rs"]
mod role_evidence;
#[path = "../src/saved_cv_inspection/saved_file.rs"]
mod saved_file;
#[path = "../src/saved_cv_inspection/tests/saved_file.rs"]
mod saved_file_tests;
#[path = "../src/saved_cv_inspection/state.rs"]
mod state;
#[path = "../crates/ordinary-store/src/store_file.rs"]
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

#[cfg(windows)]
#[test]
fn materials_rechecks_the_original_profile_even_when_a_second_profile_has_identical_bytes() {
    use std::fs;
    use store_file::{ProfileLifecycle, StoreFile};

    let original = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let leaf = "inspection.sqlite3";
    let path = original.path().join(leaf);
    let same_name = other.path().join(leaf);
    let database = rusqlite::Connection::open(&path).unwrap();
    database
        .execute_batch("PRAGMA journal_mode=DELETE; CREATE TABLE reading (value INTEGER);")
        .unwrap();
    drop(database);
    let bytes = fs::read(&path).unwrap();
    fs::write(&same_name, &bytes).unwrap();

    let first = StoreFile::bind(original.path(), leaf, false).unwrap();
    let second = StoreFile::bind(other.path(), leaf, false).unwrap();
    let held = ProfileLifecycle::for_materials(original.path()).unwrap();
    let expected = first.witness().unwrap().0;
    let unrelated = second.witness().unwrap().0;
    assert_ne!(expected, unrelated);
    held.recheck(expected).unwrap();
    assert!(held.recheck(unrelated).is_err());
    held.recheck(first.witness().unwrap().0).unwrap();
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert_eq!(fs::read(same_name).unwrap(), bytes);
}
