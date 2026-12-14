//! The shared borrowed SQLite main-file reader and application regression controls.

// Listing Inbox imports this module directly and does not depend on the provider crate.
#[path = "../crates/provider-connections/src/sqlite_header.rs"]
mod borrowed_header;
pub use borrowed_header::{HeaderRead, read_header};

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn reads_only_bounded_nonempty_sqlite_owned_files() {
        let temp = tempfile::tempdir().unwrap();
        let db = Connection::open(temp.path().join("header.sqlite3")).unwrap();
        assert!(read_header(&db, c"main", &mut []).is_err());
        let mut header = [0; 100];
        assert_eq!(
            read_header(&db, c"main", &mut header).unwrap(),
            HeaderRead::Empty
        );
        db.execute_batch("PRAGMA user_version=1").unwrap();
        assert_eq!(
            read_header(&db, c"main", &mut header).unwrap(),
            HeaderRead::Present
        );
        assert_eq!(&header[..16], b"SQLite format 3\0");
        assert!(read_header(&db, c"unknown", &mut header).is_err());
    }

    #[test]
    fn opening_and_reading_a_wal_header_never_creates_sidecars() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("wal.sqlite3");
        let setup = Connection::open(&path).unwrap();
        setup
            .execute_batch("CREATE TABLE fixture(value TEXT)")
            .unwrap();
        assert_eq!(
            setup
                .query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0))
                .unwrap()
                .to_lowercase(),
            "wal"
        );
        drop(setup);
        let before = std::fs::read(&path).unwrap();
        let no_sidecars = || {
            assert!(!temp.path().join("wal.sqlite3-wal").exists());
            assert!(!temp.path().join("wal.sqlite3-shm").exists());
        };
        no_sidecars();
        let db = Connection::open_with_flags(
            &path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .unwrap();
        no_sidecars();
        let mut header = [0; 20];
        assert_eq!(
            read_header(&db, c"main", &mut header).unwrap(),
            HeaderRead::Present
        );
        assert_eq!(&header[18..20], &[2, 2]);
        no_sidecars();
        drop(db);
        no_sidecars();
        assert_eq!(before, std::fs::read(path).unwrap());
    }
}
