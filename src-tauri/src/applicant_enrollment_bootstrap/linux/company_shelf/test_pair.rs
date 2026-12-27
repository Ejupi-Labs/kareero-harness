use private_sqlite::{PreparedPair, PreparedPairCustody, PreparedPairUse, PrivateStore};
use std::{
    fs::{self, File, OpenOptions},
    os::{
        fd::AsFd,
        unix::fs::{OpenOptionsExt, PermissionsExt},
    },
};

pub(super) struct Pair {
    temp: tempfile::TempDir,
    root: File,
    shelf: File,
    main: File,
    journal: File,
    read_journal: File,
}

impl Pair {
    pub(super) fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let dir = temp.path().join("shelf");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        for name in ["draft.sqlite3", "draft.sqlite3-journal"] {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(dir.join(name))
                .unwrap();
        }
        let journal = OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join("draft.sqlite3-journal"))
            .unwrap();
        Self {
            root: File::open(temp.path()).unwrap(),
            shelf: File::open(&dir).unwrap(),
            main: OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
                .open(dir.join("draft.sqlite3"))
                .unwrap(),
            journal,
            read_journal: File::open(dir.join("draft.sqlite3-journal")).unwrap(),
            temp,
        }
    }

    /// Damage this fixture behind the guarded writer, without giving the
    /// production domain permission to drop schema objects.
    pub(super) fn damage_schema(&self, statements: &str) {
        let path = self.temp.path().join("shelf").join("draft.sqlite3");
        let connection = rusqlite::Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )
        .unwrap();
        connection
            .execute_batch("PRAGMA journal_mode=PERSIST")
            .unwrap();
        connection.execute_batch(statements).unwrap();
        connection.close().unwrap();
    }

    pub(super) fn passive(&self) -> PreparedPair<'_> {
        PreparedPair {
            journal: self.read_journal.as_fd(),
            ..self.prepared()
        }
    }

    pub(super) fn prepared(&self) -> PreparedPair<'_> {
        PreparedPair {
            main: PrivateStore {
                root_path: self.temp.path(),
                root: self.root.as_fd(),
                directory_name: "shelf",
                directory: self.shelf.as_fd(),
                leaf_name: "draft.sqlite3",
                leaf: self.main.as_fd(),
            },
            journal: self.journal.as_fd(),
        }
    }
}

impl PreparedPairCustody for Pair {
    fn originals_current(&self, _: PreparedPairUse) -> bool {
        true
    }
}
