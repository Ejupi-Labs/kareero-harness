//! The first save of a store: each stop, which a killed process makes, and each
//! shape made by hand. The stores are invented.

use ordinary_store::{
    first_save::{CreateError, Created, Found, OrdinaryStore},
    pause::{self, Stop},
    save_durably,
    stopped_save::Refusal,
};
use rusqlite::{Connection, TransactionBehavior};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const LEAF: &str = "sample-store.sqlite3";
const JOURNAL: &str = "sample-store.sqlite3-journal";
const TEMPORARY: &str = ".sample-store-init-*";
const OWN_ID: i64 = 0x5a4d_0001;
const SYNCED_JOURNAL: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];

/// A store with an id of its own, one without, and one which others may read.
const KINDS: [&str; 3] = ["with-id", "without-id", "readable"];

fn store(kind: &str) -> OrdinaryStore<'static> {
    let own = OrdinaryStore {
        folder: "",
        file_name: LEAF,
        application_id: OWN_ID,
        versions: &[1, 2],
        owner_only: true,
    };
    match kind {
        "with-id" => own,
        "without-id" => OrdinaryStore {
            application_id: 0,
            versions: &[1],
            ..own
        },
        "readable" => OrdinaryStore {
            owner_only: false,
            ..own
        },
        other => panic!("unknown kind {other}"),
    }
}

fn tables(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE entries(value TEXT NOT NULL); INSERT INTO entries VALUES('first');",
    )
}

fn entries(root: &Path) -> Vec<String> {
    let db = Connection::open(root.join(LEAF)).unwrap();
    let mut read = db
        .prepare("SELECT value FROM entries ORDER BY rowid")
        .unwrap();
    let rows = read.query_map([], |row| row.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

/// Every file of the store with its bytes; temporary files are left out.
fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter_map(|entry| {
            let name = entry.file_name().into_string().unwrap();
            name.starts_with(LEAF)
                .then(|| (name, fs::read(entry.path()).unwrap()))
        })
        .collect()
}

fn names(root: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// A file which only its owner may read and write, as Kareero creates them.
fn private_file(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).unwrap();
    mode(path, 0o600);
}

fn mode(path: &Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
}

/// The header of a journal which SQLite synced, for a save which started from a
/// store of `pages` pages and kept none of them.
fn synced_journal(pages: u32) -> Vec<u8> {
    let mut bytes = vec![0; 512];
    bytes[..8].copy_from_slice(&SYNCED_JOURNAL);
    bytes[16..20].copy_from_slice(&pages.to_be_bytes());
    bytes[20..24].copy_from_slice(&512_u32.to_be_bytes());
    bytes[24..28].copy_from_slice(&4096_u32.to_be_bytes());
    bytes
}

/// The bytes of a complete store with these two numbers in its header, made by
/// one save as a first save makes it.
fn store_bytes(application_id: i64, version: i64) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("made");
    let db = Connection::open(&path).unwrap();
    db.execute_batch("BEGIN").unwrap();
    tables(&db).unwrap();
    db.pragma_update(None, "application_id", application_id)
        .unwrap();
    db.pragma_update(None, "user_version", version).unwrap();
    db.execute_batch("COMMIT").unwrap();
    drop(db);
    fs::read(path).unwrap()
}

/// The same store after one more save.
fn saved_again(bytes: &[u8]) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("made");
    fs::write(&path, bytes).unwrap();
    let db = Connection::open(&path).unwrap();
    db.execute_batch("INSERT INTO entries VALUES('later')")
        .unwrap();
    drop(db);
    fs::read(path).unwrap()
}

/// A first save far larger than the page cache of SQLite.
fn many_tables(db: &Connection) -> rusqlite::Result<()> {
    tables(db)?;
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 700) \
         INSERT INTO entries SELECT hex(zeroblob(2500)) FROM n;",
    )
}

const ROOT: &str = "ORDINARY_STORE_ROOT";
const KIND: &str = "ORDINARY_STORE_KIND";
const ACTION: &str = "ORDINARY_STORE_ACTION";
const STOP: &str = "ORDINARY_STORE_STOP";
const SIGNAL: &str = "ORDINARY_STORE_SIGNAL";
const REFUSE: &str = "ORDINARY_STORE_REFUSE_RENAME";

/// What a second process does. It runs only when the variables of its parent
/// are set.
#[test]
fn second_process() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        return;
    };
    let signal = PathBuf::from(std::env::var_os(SIGNAL).unwrap());
    let store = store(&std::env::var(KIND).unwrap());
    let refuse = std::env::var_os(REFUSE).is_some();
    if refuse {
        pause::refuse_exclusive_rename();
    }
    let stop = std::env::var(STOP).ok().map(|name| {
        Stop::ALL
            .into_iter()
            .find(|stop| stop.name() == name)
            .unwrap()
    });
    let action = std::env::var(ACTION).unwrap();
    // A first save is built under a temporary name, unless it is made in place.
    let in_place = refuse || action == "save" || root.join(LEAF).exists();
    if let Some(stop) = stop {
        let temporary = !in_place && !matches!(stop, Stop::BeforePublication | Stop::Published);
        pause::arm_stop(if temporary { TEMPORARY } else { LEAF }, stop, &signal);
    }
    match action.as_str() {
        "create" => {
            // Wait for the others, so that all of them create at once.
            if stop.is_none() {
                fs::write(&signal, b"ready").unwrap();
                wait_for(&root.join("go"));
            }
            let created = loop {
                match store.create(&root, tables) {
                    Err(CreateError::Busy) => (),
                    other => break other.unwrap(),
                }
            };
            fs::write(signal.with_extension("result"), format!("{created:?}")).unwrap();
        }
        // A large first save, held before it commits under the store's own name.
        "create-large" => {
            let held = |db: &Connection| {
                many_tables(db)?;
                // Without the rename, the store is first built under another name.
                if !db.path().is_some_and(|path| path.ends_with(LEAF)) {
                    return Ok(());
                }
                fs::write(&signal, b"paused").unwrap();
                loop {
                    std::thread::sleep(Duration::from_secs(60));
                }
            };
            panic!("not held: {:?}", store.create(&root, held));
        }
        // A later save of a store which is already there.
        "save" => {
            let mut db = Connection::open(root.join(LEAF)).unwrap();
            save_durably(&db, "main").unwrap();
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            tx.execute("INSERT INTO entries VALUES('later')", [])
                .unwrap();
            tx.commit().unwrap();
            panic!("the save finished without reaching its stop");
        }
        other => panic!("unknown action {other}"),
    }
}

fn wait_for(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while !path.exists() {
        assert!(
            Instant::now() < deadline,
            "no signal from the other process"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct Second {
    child: Child,
    signals: tempfile::TempDir,
}

impl Second {
    /// Start a process and wait until it says that it is there.
    fn start(root: &Path, kind: &str, action: &str, stop: Option<Stop>, refuse: bool) -> Self {
        let signals = tempfile::tempdir().unwrap();
        let signal = signals.path().join("here");
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "second_process", "--nocapture"])
            .env(ROOT, root)
            .env(KIND, kind)
            .env(ACTION, action)
            .env(SIGNAL, &signal)
            .stdout(Stdio::null());
        if let Some(stop) = stop {
            command.env(STOP, stop.name());
        }
        if refuse {
            command.env(REFUSE, "yes");
        }
        let mut second = Self {
            child: command.spawn().unwrap(),
            signals,
        };
        let deadline = Instant::now() + Duration::from_secs(120);
        while !signal.exists() {
            assert!(
                second.child.try_wait().unwrap().is_none(),
                "the second process ended before {stop:?}"
            );
            assert!(Instant::now() < deadline, "no pause at {stop:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
        second
    }

    fn kill(mut self) {
        self.child.kill().unwrap();
        assert!(!self.child.wait().unwrap().success());
    }

    /// What its `create` answered, after it ran to its end.
    fn result(mut self) -> String {
        fs::write(self.signals.path().join("here.go"), b"go").unwrap();
        assert!(self.child.wait().unwrap().success());
        fs::read_to_string(self.signals.path().join("here.result")).unwrap()
    }
}

impl Drop for Second {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Kill a first save at `stop`, then use the store again: end what was left, as
/// at a start, or create at once, as a person's next save does.
fn stopped_first_save(kind: &str, stop: Stop, refuse: bool, empty_before: bool, start_up: bool) {
    let case = format!("{kind}, {stop:?}, refused {refuse}, empty {empty_before}, {start_up}");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let store = store(kind);
    if empty_before {
        private_file(&root.join(LEAF), b"");
    }
    let in_place = refuse || empty_before;
    // What a reader is told while the save is alive and after it was killed.
    let found = match stop {
        Stop::Published if !in_place => Found::Store,
        _ if in_place && stop != Stop::BeforePublication => Found::UnfinishedFirstSave,
        _ => Found::Nothing,
    };
    let second = Second::start(root, kind, "create", Some(stop), refuse);
    assert_eq!(store.look(root), found, "while alive: {case}");
    // Under the writer lock of a save in place, another creator is told to ask again.
    let locked = in_place
        && matches!(
            stop,
            Stop::JournalUnsynced | Stop::JournalSynced | Stop::PagesWritten
        );
    if locked {
        assert_eq!(store.create(root, tables), Err(CreateError::Busy), "{case}");
    }
    second.kill();
    assert_eq!(store.look(root), found, "after the kill: {case}");

    if start_up {
        assert_eq!(store.end_stopped_save(root), Ok(()), "{case}");
        assert!(!root.join(JOURNAL).exists(), "{case}");
        let left = match found {
            Found::UnfinishedFirstSave => {
                assert_eq!(fs::metadata(root.join(LEAF)).unwrap().len(), 0, "{case}");
                Found::UnfinishedFirstSave
            }
            other => other,
        };
        assert_eq!(store.look(root), left, "{case}");
    }
    let created = if found == Found::Store {
        Created::AlreadyThere
    } else {
        Created::New
    };
    assert_eq!(store.create(root, tables), Ok(created), "{case}");
    assert_eq!(store.look(root), Found::Store, "{case}");
    assert_eq!(entries(root), ["first"], "{case}");
    assert_eq!(files(root).len(), 1, "{case}");
}

#[test]
fn a_stop_under_the_temporary_name_leaves_nothing_saved_and_the_next_save_working() {
    for kind in KINDS {
        for stop in Stop::ALL {
            for start_up in [false, true] {
                stopped_first_save(kind, stop, false, false, start_up);
            }
        }
    }
}

#[test]
fn a_stop_while_filling_an_empty_file_is_repaired() {
    for kind in KINDS {
        for stop in [
            Stop::Created,
            Stop::JournalUnsynced,
            Stop::JournalSynced,
            Stop::PagesWritten,
        ] {
            for start_up in [false, true] {
                stopped_first_save(kind, stop, false, true, start_up);
            }
        }
    }
}

#[test]
fn without_an_exclusive_rename_a_first_save_works_and_a_stop_is_repaired() {
    for kind in KINDS {
        for stop in [
            Stop::Created,
            Stop::JournalUnsynced,
            Stop::JournalSynced,
            Stop::PagesWritten,
            Stop::BeforePublication,
        ] {
            for start_up in [false, true] {
                stopped_first_save(kind, stop, true, false, start_up);
            }
        }
    }
}

#[test]
fn a_stop_inside_a_large_first_save_in_place_is_repaired() {
    for kind in KINDS {
        for (refuse, start_up) in [(false, false), (false, true), (true, false), (true, true)] {
            let case = format!("{kind}, refused {refuse}, {start_up}");
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let store = store(kind);
            if !refuse {
                private_file(&root.join(LEAF), b"");
            }
            Second::start(root, kind, "create-large", None, refuse).kill();
            assert_eq!(store.look(root), Found::UnfinishedFirstSave, "{case}");
            if start_up {
                assert_eq!(store.end_stopped_save(root), Ok(()), "{case}");
                assert!(!root.join(JOURNAL).exists(), "{case}");
            }
            assert_eq!(store.create(root, many_tables), Ok(Created::New), "{case}");
            assert_eq!(entries(root).len(), 701, "{case}");
        }
    }
}

#[test]
fn a_first_save_leaves_one_complete_file_with_its_id_and_version() {
    for (kind, refuse) in KINDS.into_iter().flat_map(|k| [(k, false), (k, true)]) {
        std::thread::spawn(move || {
            if refuse {
                pause::refuse_exclusive_rename();
            }
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let store = store(kind);
            assert_eq!(store.look(root), Found::Nothing);
            assert_eq!(store.create(root, tables), Ok(Created::New));
            assert_eq!(names(root), [LEAF], "{kind}");
            let db = Connection::open(root.join(LEAF)).unwrap();
            let number = |name: &str| -> i64 {
                db.pragma_query_value(None, name, |row| row.get(0)).unwrap()
            };
            assert_eq!(number("application_id"), store.application_id);
            assert_eq!(number("user_version"), *store.versions.last().unwrap());
            drop(db);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let found = fs::metadata(root.join(LEAF)).unwrap().permissions();
                assert_eq!(found.mode() & 0o777, 0o600, "{kind}");
            }
            let before = files(root);
            assert_eq!(store.create(root, tables), Ok(Created::AlreadyThere));
            assert!(files(root) == before, "a file changed: {kind}");
        })
        .join()
        .unwrap();
    }
}

#[test]
fn a_store_in_its_own_folder_needs_that_folder() {
    let dir = tempfile::tempdir().unwrap();
    let store = OrdinaryStore {
        folder: "sample-folder",
        ..store("with-id")
    };
    assert_eq!(store.look(dir.path()), Found::Nothing);
    assert_eq!(store.create(dir.path(), tables), Err(CreateError::Failed));
    assert!(names(dir.path()).is_empty());
    let folder = dir.path().join("sample-folder");
    fs::create_dir(&folder).unwrap();
    mode(&folder, 0o700);
    assert_eq!(store.create(dir.path(), tables), Ok(Created::New));
    assert_eq!(names(&folder), [LEAF]);
}

#[test]
fn a_first_save_which_fails_saves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let store = store("with-id");
    let failing = |db: &Connection| db.execute_batch("CREATE TABLE entries(value); nonsense");
    assert_eq!(store.create(root, failing), Err(CreateError::Failed));
    assert!(names(root).is_empty());
    private_file(&root.join(LEAF), b"");
    assert_eq!(store.create(root, failing), Err(CreateError::Failed));
    assert_eq!(store.look(root), Found::UnfinishedFirstSave);
    assert_eq!(store.create(root, tables), Ok(Created::New));
}

#[test]
fn another_process_which_finishes_first_is_the_only_winner() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let second = Second::start(
        root,
        "with-id",
        "create",
        Some(Stop::BeforePublication),
        false,
    );
    assert_eq!(store("with-id").create(root, tables), Ok(Created::New));
    let saved = files(root);
    assert_eq!(second.result(), "AlreadyThere");
    assert!(files(root) == saved, "the other process changed a file");
    assert_eq!(names(root), [LEAF]);
}

#[test]
fn processes_which_create_at_once_leave_one_winner() {
    for (refuse, empty_before) in [(false, false), (true, false), (false, true)] {
        for _ in 0..3 {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            if empty_before {
                private_file(&root.join(LEAF), b"");
            }
            let others: Vec<_> = (0..4)
                .map(|_| Second::start(root, "with-id", "create", None, refuse))
                .collect();
            fs::write(root.join("go"), b"go").unwrap();
            let mut results: Vec<_> = others.into_iter().map(Second::result).collect();
            results.sort();
            let case = format!("refused {refuse}, empty {empty_before}");
            assert_eq!(
                results,
                ["AlreadyThere", "AlreadyThere", "AlreadyThere", "New"],
                "{case}"
            );
            assert_eq!(entries(root), ["first"], "{case}");
            assert_eq!(names(root), ["go", LEAF], "{case}");
        }
    }
}

/// Make the files by hand, then look.
fn shape(store_file: Option<&[u8]>, journal: Option<&[u8]>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    if let Some(bytes) = store_file {
        private_file(&dir.path().join(LEAF), bytes);
    }
    if let Some(bytes) = journal {
        private_file(&dir.path().join(JOURNAL), bytes);
    }
    dir
}

/// A name, the bytes of the store and those of its journal.
type Shape<'a> = (&'a str, &'a [u8], Option<Vec<u8>>);

#[test]
fn every_shape_of_an_unfinished_first_save_reads_as_one_and_is_filled() {
    for kind in KINDS {
        let store = store(kind);
        let partly = store_bytes(store.application_id, *store.versions.last().unwrap());
        let shapes: [Shape; 6] = [
            ("empty", b"", None),
            ("empty with an empty journal", b"", Some(Vec::new())),
            ("empty with a journal never synced", b"", Some(vec![0; 512])),
            ("empty with a short journal", b"", Some(vec![0; 3])),
            ("empty with a synced journal", b"", Some(synced_journal(0))),
            ("partly written", &partly, Some(synced_journal(0))),
        ];
        for (name, bytes, journal) in shapes {
            let dir = shape(Some(bytes), journal.as_deref());
            let root = dir.path();
            let before = files(root);
            assert_eq!(
                store.look(root),
                Found::UnfinishedFirstSave,
                "{kind}: {name}"
            );
            assert!(files(root) == before, "a file changed: {kind}: {name}");
            assert_eq!(
                store.create(root, tables),
                Ok(Created::New),
                "{kind}: {name}"
            );
            assert_eq!(entries(root), ["first"], "{kind}: {name}");
            assert_eq!(files(root).len(), 1, "{kind}: {name}");

            let dir = shape(Some(bytes), journal.as_deref());
            let root = dir.path();
            assert_eq!(store.end_stopped_save(root), Ok(()), "{kind}: {name}");
            assert!(!root.join(JOURNAL).exists(), "{kind}: {name}");
            assert_eq!(
                store.look(root),
                Found::UnfinishedFirstSave,
                "{kind}: {name}"
            );
        }
    }
}

/// Nothing may be written, by any of the three, and `ending` is the answer of
/// the start-up recovery.
fn refused(store: OrdinaryStore, root: &Path, ending: Result<(), Refusal>, case: &str) {
    let before = files(root);
    assert_eq!(store.look(root), Found::Store, "{case}");
    assert_eq!(
        store.create(root, tables),
        Ok(Created::AlreadyThere),
        "{case}"
    );
    assert_eq!(store.end_stopped_save(root), ending, "{case}");
    assert!(files(root) == before, "a file changed: {case}");
}

#[test]
fn everything_else_is_left_to_the_store_and_stays_byte_for_byte() {
    let no = Err(Refusal::Unrecognized);
    for kind in KINDS {
        let store = store(kind);
        let id = store.application_id;
        let version = *store.versions.last().unwrap();
        let own = store_bytes(id, version);
        let case = |name: &str| format!("{kind}: {name}");

        for (name, bytes, journal, ending) in [
            ("a complete store", own.clone(), None, Ok(())),
            (
                "another id",
                store_bytes(0x1234_5678, version),
                Some(synced_journal(0)),
                no,
            ),
            (
                "a store with a later save",
                saved_again(&own),
                Some(synced_journal(0)),
                no,
            ),
            (
                "an unknown version",
                store_bytes(id, 7),
                Some(synced_journal(0)),
                no,
            ),
            (
                "not a database",
                vec![b'x'; 4096],
                Some(synced_journal(0)),
                no,
            ),
            ("one byte", b"x".to_vec(), None, Ok(())),
            (
                "one byte beside a journal",
                b"x".to_vec(),
                Some(synced_journal(0)),
                no,
            ),
            (
                "an unknown journal",
                Vec::new(),
                Some(b"unresolved".to_vec()),
                no,
            ),
        ] {
            let dir = shape(Some(&bytes), journal.as_deref());
            refused(store, dir.path(), ending, &case(name));
        }

        let dir = shape(None, Some(&[0; 512]));
        assert_eq!(store.look(dir.path()), Found::Store, "{kind}: lone journal");
        assert_eq!(store.create(dir.path(), tables), Ok(Created::AlreadyThere));
        assert_eq!(names(dir.path()), [JOURNAL]);

        for suffix in ["-wal", "-shm"] {
            let dir = shape(Some(b""), Some(&[0; 512]));
            private_file(&dir.path().join(format!("{LEAF}{suffix}")), b"");
            refused(store, dir.path(), no, &case(suffix));
        }
        let mut wal = own.clone();
        wal[18..20].copy_from_slice(&[2, 2]);
        let dir = shape(Some(&wal), Some(&synced_journal(0)));
        refused(store, dir.path(), no, &case("a WAL store"));

        for linked in [LEAF, JOURNAL] {
            let dir = shape(Some(b""), Some(&[0; 512]));
            fs::hard_link(dir.path().join(linked), dir.path().join("second-name")).unwrap();
            refused(store, dir.path(), no, &case("two links"));
        }
    }
    // Without an id, another page size may be a file of another program.
    let store = store("without-id");
    let mut other = store_bytes(0, 1);
    other[16..18].copy_from_slice(&8192_u16.to_be_bytes());
    let dir = shape(Some(&other), Some(&synced_journal(0)));
    refused(store, dir.path(), no, "another page size");
}

/// A journal which promises an earlier store is SQLite's to roll back, not a
/// first save. SQLite records the pages before it syncs the journal, and until
/// then the first 12 bytes are zero.
#[test]
fn an_empty_file_beside_the_journal_of_a_later_save_is_not_a_first_save() {
    let synced = synced_journal(3);
    let mut unsynced = synced.clone();
    unsynced[..12].fill(0);
    for kind in KINDS {
        for journal in [&synced, &unsynced] {
            let dir = shape(Some(b""), Some(journal));
            refused(store(kind), dir.path(), Err(Refusal::Unrecognized), kind);
        }
    }
}

/// Another process can end a leftover while a look reads it.
#[test]
fn a_leftover_rolled_back_during_a_look_is_not_taken_for_a_store() {
    for kind in KINDS {
        let store = store(kind);
        let partly = store_bytes(store.application_id, *store.versions.last().unwrap());
        for creates in [false, true] {
            let dir = shape(Some(&partly), Some(&synced_journal(0)));
            let root = dir.path().to_owned();
            pause::during_the_next_look(move || {
                assert_eq!(store.end_stopped_save(&root), Ok(()));
                assert_eq!(fs::metadata(root.join(LEAF)).unwrap().len(), 0);
            });
            if creates {
                assert_eq!(store.create(dir.path(), tables), Ok(Created::New), "{kind}");
                assert_eq!(entries(dir.path()), ["first"], "{kind}");
            } else {
                assert_eq!(store.look(dir.path()), Found::UnfinishedFirstSave, "{kind}");
            }
        }
    }
}

/// Another process ending the leftover of an empty store makes a journal and
/// removes it again, so the files are the same before and after.
#[test]
fn a_journal_which_comes_and_goes_beside_an_empty_file_does_not_make_a_store() {
    for kind in KINDS {
        let store = store(kind);
        for recovers in [true, false] {
            // A look meets the journal where there was none, a recovery another one.
            let dir = shape(Some(b""), recovers.then_some(&[0; 512][..]));
            let journal = dir.path().join(JOURNAL);
            let appears = journal.clone();
            pause::during_the_next_look(move || private_file(&appears, b"unresolved"));
            pause::after_the_next_look(move || fs::remove_file(journal).unwrap());
            if recovers {
                assert_eq!(store.end_stopped_save(dir.path()), Ok(()), "{kind}");
            } else {
                assert_eq!(store.look(dir.path()), Found::UnfinishedFirstSave, "{kind}");
            }
            assert_eq!(store.create(dir.path(), tables), Ok(Created::New), "{kind}");
            assert_eq!(entries(dir.path()), ["first"], "{kind}");
        }
    }
}

/// A journal with another page size was not left by this store, so neither a
/// reader, a creator nor a recovery takes the store beside it for a first save.
#[test]
fn a_journal_with_another_page_size_leaves_a_first_save_to_the_store() {
    for kind in KINDS {
        let store = store(kind);
        let complete = store_bytes(store.application_id, *store.versions.last().unwrap());
        let mut other = synced_journal(0);
        other[24..28].copy_from_slice(&8192_u32.to_be_bytes());
        let mut no_size = synced_journal(0);
        no_size[24..28].fill(0);
        let short = synced_journal(0)[..20].to_vec();
        for (name, journal) in [
            ("another page size", other),
            ("no page size", no_size),
            ("a journal of 20 bytes", short),
        ] {
            let dir = shape(Some(&complete), Some(&journal));
            let case = format!("{kind}: {name}");
            refused(store, dir.path(), Err(Refusal::Unrecognized), &case);
        }
    }
}

#[cfg(unix)]
#[test]
fn a_file_or_journal_with_another_mode_or_behind_a_link_is_refused() {
    use std::os::unix::fs::symlink;
    let no = Err(Refusal::Unrecognized);
    for (kind, allowed, forbidden) in [
        ("with-id", 0o600, &[0o640, 0o604, 0o620, 0o602][..]),
        ("readable", 0o644, &[0o664, 0o646, 0o622][..]),
    ] {
        let store = store(kind);
        for target in [LEAF, JOURNAL] {
            let dir = shape(Some(b""), Some(&[0; 512]));
            let path = dir.path().join(target);
            for bits in forbidden {
                mode(&path, *bits);
                refused(store, dir.path(), no, &format!("{kind}: {target} {bits:o}"));
            }
            mode(&path, allowed);
            assert_eq!(store.look(dir.path()), Found::UnfinishedFirstSave, "{kind}");

            let moved = dir.path().join("moved");
            fs::rename(&path, &moved).unwrap();
            symlink(&moved, &path).unwrap();
            refused(store, dir.path(), no, &format!("{kind}: linked {target}"));
        }
    }
}

/// A later save of a store, stopped on either side of its pages, is ended by the
/// store's own rule; a file of another kind is not rolled back.
#[test]
fn a_stopped_later_save_is_ended_by_the_stores_own_rule() {
    for kind in KINDS {
        for stop in [Stop::JournalUnsynced, Stop::PagesWritten] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let store = store(kind);
            assert_eq!(store.create(root, tables), Ok(Created::New));
            // SQLite gives the journal the mode of its store.
            if !store.owner_only {
                mode(&root.join(LEAF), 0o644);
            }
            let second = Second::start(root, kind, "save", Some(stop), false);
            assert_eq!(store.look(root), Found::Store, "{kind}");
            assert_eq!(store.end_stopped_save(root), Err(Refusal::Busy), "{kind}");
            second.kill();

            let left = files(root);
            let version = *store.versions.last().unwrap();
            let stranger = OrdinaryStore {
                application_id: OWN_ID + 1,
                ..store
            };
            let newer = OrdinaryStore {
                versions: &[9],
                ..store
            };
            for other in [stranger, newer] {
                assert_eq!(
                    other.end_stopped_save(root),
                    Err(Refusal::Unrecognized),
                    "{kind}, {stop:?}, version {version}"
                );
                assert!(files(root) == left, "a file changed: {kind}, {stop:?}");
            }
            assert_eq!(store.end_stopped_save(root), Ok(()), "{kind}, {stop:?}");
            assert_eq!(entries(root), ["first"], "{kind}, {stop:?}");
            assert_eq!(files(root).len(), 1, "{kind}, {stop:?}");
        }
    }
}

/// Two processes which end the same leftover can each hold what the other
/// needs, so a busy answer is not the last one: the other goes away here after
/// the first try.
#[test]
fn a_busy_end_of_a_stopped_save_is_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let store = store(KINDS[0]);
    assert_eq!(store.create(root, tables), Ok(Created::New));
    if !store.owner_only {
        mode(&root.join(LEAF), 0o644);
    }
    let second = Second::start(root, KINDS[0], "save", Some(Stop::PagesWritten), false);
    ordinary_store::pause::after_the_next_look(move || second.kill());
    assert_eq!(store.end_stopped_save(root), Ok(()));
    assert_eq!(files(root).len(), 1);
}

/// The time which the first try takes, such as for a slow process to end, is not
/// taken from the tries after it.
#[test]
fn a_busy_end_is_tried_again_after_a_slow_first_try() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let store = store(KINDS[0]);
    assert_eq!(store.create(root, tables), Ok(Created::New));
    if !store.owner_only {
        mode(&root.join(LEAF), 0o644);
    }
    let second = Second::start(root, KINDS[0], "save", Some(Stop::PagesWritten), false);
    ordinary_store::pause::after_the_next_look(move || {
        second.kill();
        // Longer than all the tries after it take together.
        std::thread::sleep(Duration::from_millis(700));
    });
    assert_eq!(store.end_stopped_save(root), Ok(()));
    assert_eq!(files(root).len(), 1);
}

#[test]
fn the_save_setting_is_extra_with_a_full_sync() {
    let dir = tempfile::tempdir().unwrap();
    let db = Connection::open(dir.path().join(LEAF)).unwrap();
    save_durably(&db, "main").unwrap();
    let number =
        |name: &str| -> i64 { db.pragma_query_value(None, name, |row| row.get(0)).unwrap() };
    assert_eq!(number("synchronous"), 3);
    assert_eq!(number("fullfsync"), 1);
    // Inside a save the setting cannot change, and that is told.
    db.execute_batch("PRAGMA synchronous=OFF; BEGIN; CREATE TABLE held(value);")
        .unwrap();
    assert!(save_durably(&db, "main").is_err());
}
