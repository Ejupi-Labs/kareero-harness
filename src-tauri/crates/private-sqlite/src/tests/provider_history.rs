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
