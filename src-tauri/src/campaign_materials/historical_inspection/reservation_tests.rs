use super::reserved_byte_held;
use rusqlite::Connection;
use std::{
    fs,
    os::unix::{fs::MetadataExt, io::AsRawFd},
    process::Command,
};

#[test]
fn original_reservation_identifies_the_live_sqlite_owner() {
    const CHILD: &str = "KAREERO_TEST_FOREIGN_RESERVATION";
    if let Some(path) = std::env::var_os(CHILD) {
        let file = fs::File::open(path).unwrap();
        let meta = file.metadata().unwrap();
        assert!(!reserved_byte_held((meta.dev(), meta.ino())));
        println!("foreign reservation refused");
        return;
    }

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("original.sqlite3");
    let mut db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE sample(id INTEGER PRIMARY KEY)")
        .unwrap();
    let meta = fs::metadata(&path).unwrap();
    let identity = (meta.dev(), meta.ino());
    assert!(!reserved_byte_held(identity));
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    assert!(reserved_byte_held(identity));
    assert!(!reserved_byte_held((u64::MAX, meta.ino())));
    assert!(!reserved_byte_held((meta.dev(), u64::MAX)));

    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "campaign_materials::historical_inspection::original::reservation_tests::original_reservation_identifies_the_live_sqlite_owner", "--nocapture"])
        .env(CHILD, &path)
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&child.stdout);
    assert!(
        child.status.success() && output.contains("foreign reservation refused"),
        "{output}"
    );
    assert!(reserved_byte_held(identity));
    assert_eq!(tx.total_changes(), 0);
    tx.rollback().unwrap();
    assert!(!reserved_byte_held(identity));
    assert!(!directory.path().join("original.sqlite3-journal").exists());
}

#[test]
fn original_reservation_refuses_other_lock_types_and_ranges() {
    // These private fixture files never contain an SQLite database.
    let byte = 1_073_741_825;
    for (command, kind, start, length) in [
        (libc::F_SETLK, libc::F_RDLCK, byte, 1),
        (libc::F_SETLK, libc::F_WRLCK, byte + 1, 1),
        (libc::F_SETLK, libc::F_WRLCK, byte - 1, 3),
        (libc::F_SETLK, libc::F_WRLCK, byte, 0),
        (libc::F_OFD_SETLK, libc::F_WRLCK, byte, 1),
    ] {
        let file = tempfile::NamedTempFile::new().unwrap();
        let meta = file.as_file().metadata().unwrap();
        // A zeroed Linux flock is a plain integer record with an initially zero PID.
        let mut lock: libc::flock = unsafe { std::mem::zeroed() };
        lock.l_type = kind as _;
        lock.l_whence = libc::SEEK_SET as _;
        lock.l_start = start;
        lock.l_len = length;
        // The test owns this handle and the record lives for the whole call.
        assert_eq!(unsafe { libc::fcntl(file.as_raw_fd(), command, &lock) }, 0);
        assert!(!reserved_byte_held((meta.dev(), meta.ino())));
    }
}
