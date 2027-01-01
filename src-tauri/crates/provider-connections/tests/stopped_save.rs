//! Saves of the list of saved connections and of the action marker which were
//! stopped. A second process holds a save as an earlier version made it and is
//! killed. All values are invented.

use ordinary_store::pause::{self, Stop};
use provider_connections::{
    actions::{self, ConfigureInput, ConfigureRoute, ReadInput},
    config::{ProviderConnection, ProviderRoute, ProviderStore},
    end_stopped_saves,
};
use rusqlite::Connection;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use uuid::Uuid;

const LIST: &str = "provider-connections.sqlite3";
const MARKER: &str = "provider-connection-action-marker.sqlite3";
const EARLIER: &str = "7b0c2f3e-91d4-4f7a-8d2b-5a6c1e0f9b31";
const ROOT: &str = "STOPPED_CONNECTION_ROOT";
const LEAF: &str = "STOPPED_CONNECTION_LEAF";
const STOP: &str = "STOPPED_CONNECTION_STOP";

/// The record of running changes is one for a whole process, so only one test
/// changes connections or acknowledges at a time.
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The two stops of a later save: before and after the store's pages.
const LATER: [Stop; 2] = [Stop::JournalUnsynced, Stop::PagesWritten];
/// The stops of a first save which leave a journal.
const FIRST: [Stop; 3] = [
    Stop::JournalUnsynced,
    Stop::JournalSynced,
    Stop::PagesWritten,
];

fn connection() -> ProviderConnection {
    ProviderConnection {
        id: Uuid::new_v4(),
        generation: Uuid::new_v4(),
        route: ProviderRoute::LocalServer {
            port: 4321,
            model: "local-test".into(),
        },
    }
}

/// The first save of either file as earlier versions made it: under its own
/// name, readable by other users.
fn earlier_first_save(path: &Path) {
    let tables = if path.file_name().unwrap() == LIST {
        "CREATE TABLE provider_connections (id TEXT PRIMARY KEY NOT NULL, generation TEXT NOT NULL, active INTEGER NOT NULL CHECK(active IN (0,1)), config TEXT NOT NULL) STRICT;
         CREATE TABLE gmail_connections (id TEXT PRIMARY KEY NOT NULL, generation TEXT NOT NULL, active INTEGER NOT NULL CHECK(active IN (0,1)), config TEXT NOT NULL, revocation TEXT NOT NULL DEFAULT 'none' CHECK(revocation IN ('none','unconfirmed','confirmed'))) STRICT;
         CREATE TABLE used_generations (kind TEXT NOT NULL, id TEXT NOT NULL, generation TEXT NOT NULL, PRIMARY KEY(kind,id,generation)) STRICT;
         PRAGMA application_id=1263551566; PRAGMA user_version=2;"
            .to_owned()
    } else {
        format!(
            "CREATE TABLE marker(singleton INTEGER PRIMARY KEY CHECK(singleton=1),request_id TEXT NOT NULL) STRICT;
             CREATE TABLE used_ids(request_id TEXT PRIMARY KEY NOT NULL) STRICT;
             INSERT INTO marker VALUES(1,'{EARLIER}'); INSERT INTO used_ids VALUES('{EARLIER}');
             PRAGMA application_id=1263551567; PRAGMA user_version=1;"
        )
    };
    let db = Connection::open(path).unwrap();
    db.execute_batch(&format!("BEGIN IMMEDIATE; {tables} COMMIT;"))
        .unwrap();
}

/// What the second process does. It runs only when its parent sets the
/// variables, and is killed while the save is held.
#[test]
fn second_process() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        return;
    };
    let leaf = std::env::var(LEAF).unwrap();
    let stop = std::env::var(STOP).unwrap();
    let stop = Stop::ALL.into_iter().find(|at| at.name() == stop).unwrap();
    let path = root.join(&leaf);
    let later = path.exists();
    pause::arm_stop(&leaf, stop, &root.join("held"));
    if !later {
        earlier_first_save(&path);
    } else if leaf == LIST {
        let mut list = ProviderStore::open(&path).unwrap();
        list.save(&connection(), None).unwrap();
    } else {
        // Earlier versions wrote the marker in place.
        Connection::open(&path)
            .unwrap()
            .execute(
                "UPDATE marker SET request_id=?1",
                [Uuid::new_v4().to_string()],
            )
            .unwrap();
    }
    panic!("the save was not held");
}

/// Save the file `leaf` in a second process and kill that process at `stop`.
fn killed_save(root: &Path, leaf: &str, stop: Stop) {
    let signal = root.join("held");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "second_process", "--nocapture"])
        .env(ROOT, root)
        .env(LEAF, leaf)
        .env(STOP, stop.name())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !signal.exists() {
        assert!(child.try_wait().unwrap().is_none(), "the save ended early");
        assert!(Instant::now() < deadline, "the save was never held");
        std::thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    fs::remove_file(signal).unwrap();
    assert!(journal(root, leaf).exists(), "a journal is left");
}

fn journal(root: &Path, leaf: &str) -> PathBuf {
    root.join(format!("{leaf}-journal"))
}

fn marked(list: &Path) -> Option<String> {
    let input = ReadInput { request_id: None };
    actions::read_action(list, input).unwrap().request_id
}

fn acknowledged(list: &Path, request_id: String) -> bool {
    let input = ReadInput {
        request_id: Some(request_id),
    };
    actions::acknowledge_action(list, input).unwrap().state == "none"
}

/// A connection change starts, is shown and can be acknowledged.
async fn change(list: &Path) {
    let input = ConfigureInput {
        request_id: Uuid::new_v4().to_string(),
        route: ConfigureRoute::LocalServer {
            port: 4321,
            model: "local-test".into(),
        },
    };
    let request_id = input.request_id.clone();
    let result = actions::configure(list.to_owned(), input, |_| panic!("no secret is asked"))
        .await
        .unwrap();
    assert_eq!(result.outcome, "configured");
    assert_eq!(marked(list).as_deref(), Some(request_id.as_str()));
    assert!(acknowledged(list, request_id));
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[tokio::test]
async fn a_stopped_later_save_is_ended_and_the_earlier_state_is_read() {
    let _one = ONE.lock().await;
    for stop in LATER {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let list = root.join(LIST);
        let kept = connection();
        earlier_first_save(&list);
        ProviderStore::open(&list)
            .unwrap()
            .save(&kept, None)
            .unwrap();
        earlier_first_save(&root.join(MARKER));
        killed_save(root, LIST, stop);
        killed_save(root, MARKER, stop);

        end_stopped_saves(root);
        assert!(!journal(root, LIST).exists() && !journal(root, MARKER).exists());
        let connections = ProviderStore::read_snapshot(&list).unwrap();
        assert_eq!(connections.len(), 1, "{}", stop.name());
        assert_eq!(connections[0].id, kept.id);
        assert_eq!(marked(&list).as_deref(), Some(EARLIER));
        assert!(acknowledged(&list, EARLIER.to_owned()));
        change(&list).await;
    }
}

#[tokio::test]
async fn a_stopped_first_save_is_read_as_nothing_and_a_change_starts() {
    let _one = ONE.lock().await;
    for stop in FIRST {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let list = root.join(LIST);
        killed_save(root, LIST, stop);
        killed_save(root, MARKER, stop);
        // The list reads as empty also before anything ends its save.
        assert!(
            ProviderStore::read_snapshot(&list).unwrap().is_empty(),
            "{}",
            stop.name()
        );

        end_stopped_saves(root);
        assert_eq!(marked(&list), None, "{}", stop.name());
        assert!(ProviderStore::read_snapshot(&list).unwrap().is_empty());
        change(&list).await;
        assert_eq!(ProviderStore::read_snapshot(&list).unwrap().len(), 1);
    }
}

#[tokio::test]
async fn an_empty_marker_with_a_journal_allows_a_change_after_it_was_replaced() {
    let _one = ONE.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let list = root.join(LIST);
    killed_save(root, MARKER, Stop::JournalSynced);
    // An earlier version replaced the empty marker and left the journal there.
    let left = fs::read(journal(root, MARKER)).unwrap();
    fs::remove_file(journal(root, MARKER)).unwrap();
    change(&list).await;
    let request = Uuid::new_v4().to_string();
    Connection::open(root.join("made"))
        .unwrap()
        .execute_batch(&format!(
            "BEGIN; CREATE TABLE marker(singleton INTEGER PRIMARY KEY CHECK(singleton=1),request_id TEXT NOT NULL) STRICT;
             CREATE TABLE used_ids(request_id TEXT PRIMARY KEY NOT NULL) STRICT;
             INSERT INTO marker VALUES(1,'{request}'); PRAGMA application_id=1263551567; PRAGMA user_version=1; COMMIT;"
        ))
        .unwrap();
    fs::rename(root.join("made"), root.join(MARKER)).unwrap();
    fs::write(journal(root, MARKER), left).unwrap();
    #[cfg(unix)]
    set_mode(&journal(root, MARKER), 0o644);
    let input = ReadInput { request_id: None };
    assert!(actions::read_action(&list, input).is_err());

    end_stopped_saves(root);
    assert!(!journal(root, MARKER).exists());
    assert_eq!(marked(&list), None);
    change(&list).await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_new_list_and_marker_are_readable_only_by_their_owner() {
    let _one = ONE.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let list = dir.path().join(LIST);
    change(&list).await;
    assert_eq!(mode(&list), 0o600);
    assert_eq!(mode(&dir.path().join(MARKER)), 0o600);
}

#[cfg(unix)]
#[test]
fn a_file_which_is_not_provably_kareeros_stays_unchanged() {
    // An empty list which others can write.
    let dir = tempfile::tempdir().unwrap();
    let list = dir.path().join(LIST);
    fs::write(&list, b"").unwrap();
    set_mode(&list, 0o666);
    assert!(ProviderStore::read_snapshot(&list).is_err());
    assert!(ProviderStore::open(&list).is_err());
    end_stopped_saves(dir.path());
    assert_eq!(fs::metadata(&list).unwrap().len(), 0);
    assert_eq!(mode(&list), 0o666);

    // An empty list with two names.
    set_mode(&list, 0o644);
    fs::hard_link(&list, dir.path().join("second-name")).unwrap();
    assert!(ProviderStore::read_snapshot(&list).is_err());
    assert!(ProviderStore::open(&list).is_err());
    assert_eq!(fs::metadata(&list).unwrap().len(), 0);

    // Another application's file under each name, with and without a journal.
    for leaf in [LIST, MARKER] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(leaf);
        Connection::open(&path)
            .unwrap()
            .execute_batch("PRAGMA application_id=7; PRAGMA user_version=2")
            .unwrap();
        let before = fs::read(&path).unwrap();
        if leaf == LIST {
            assert!(ProviderStore::open(&path).is_err());
        }
        fs::write(journal(dir.path(), leaf), b"\0not a journal").unwrap();
        end_stopped_saves(dir.path());
        assert!(fs::read(&path).unwrap() == before);
        assert!(journal(dir.path(), leaf).exists());
    }
}

/// The terminal helper ends what a stopped save left before it reads.
#[test]
fn the_terminal_helper_ends_a_stopped_save_before_it_reads() {
    for stop in LATER {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        earlier_first_save(&root.join(LIST));
        earlier_first_save(&root.join(MARKER));
        killed_save(root, LIST, stop);
        killed_save(root, MARKER, stop);
        let run = Command::new(env!("CARGO_BIN_EXE_kareero-connection-secret"))
            .arg("status")
            .arg("--store")
            .arg(root.join(LIST))
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", stop.name());
        assert!(String::from_utf8_lossy(&run.stdout).contains(EARLIER));
        assert!(!journal(root, LIST).exists() && !journal(root, MARKER).exists());
    }
}
