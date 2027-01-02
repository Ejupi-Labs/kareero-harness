//! Kareero stopped between the record of a change and the list of connections. A
//! second process makes the connection against a password store which is a
//! folder, is held at one step and killed, and the start of the desktop and of
//! the terminal helper follows. All values are invented.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use ordinary_store::pause::{self, Stop};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{
    connection_setup_tests::{Answer, Reply, gmail_input, google, typed},
    tests::TEST_GATE,
    *,
};
use crate::{
    unlisted_entries::{may_remain, name_before_saving, named, remove_at_start},
    vault::{SecretRef, StoreProblem},
};

const ROOT: &str = "STOPPED_SAVE_ROOT";
const STEP: &str = "STOPPED_SAVE_STEP";
const SERVICE: &str = "STOPPED_SAVE_SERVICE";
const LIST: &str = "provider-connections.sqlite3";

/// A password store which keeps each entry as a file, so that it stays when the
/// process which wrote it is killed.
#[derive(Default)]
struct FolderVault {
    folder: PathBuf,
    /// Where this process waits to be killed.
    held_at: String,
    signal: PathBuf,
    puts: AtomicUsize,
    locked: AtomicBool,
    unasked: AtomicUsize,
    unlocks: AtomicUsize,
}

impl FolderVault {
    fn in_profile(root: &Path) -> Self {
        let folder = root.join("password-store");
        fs::create_dir_all(&folder).unwrap();
        Self {
            folder,
            ..Default::default()
        }
    }

    fn entries(&self) -> usize {
        fs::read_dir(&self.folder).unwrap().count()
    }

    fn reached(&self, step: &str) {
        if self.held_at == step {
            fs::write(&self.signal, b"held").unwrap();
            loop {
                std::thread::sleep(Duration::from_secs(60));
            }
        }
    }
}

impl Vault for FolderVault {
    fn put(&self, id: &SecretRef, value: &[u8]) -> crate::Result<()> {
        let put = self.puts.fetch_add(1, Ordering::SeqCst) + 1;
        self.reached(&format!("before-save-{put}"));
        fs::write(self.folder.join(id.id()), value).unwrap();
        self.reached(&format!("after-save-{put}"));
        Ok(())
    }

    fn get(&self, id: &SecretRef) -> crate::Result<Zeroizing<Vec<u8>>> {
        fs::read(self.folder.join(id.id()))
            .map(Zeroizing::new)
            .map_err(|_| Failure::NotConfigured)
    }

    fn remove(&self, id: &SecretRef) -> crate::Result<()> {
        let _ = fs::remove_file(self.folder.join(id.id()));
        Ok(())
    }

    fn unlock(&self) -> Result<(), StoreProblem> {
        self.unlocks.fetch_add(1, Ordering::SeqCst);
        self.reached("recorded");
        Ok(())
    }

    fn check_store(&self) -> Result<(), StoreProblem> {
        Ok(())
    }

    fn remove_unasked(&self, id: &SecretRef) -> Result<(), StoreProblem> {
        self.unasked.fetch_add(1, Ordering::SeqCst);
        if self.locked.load(Ordering::SeqCst) {
            return Err(StoreProblem::Locked);
        }
        self.remove(id).map_err(|_| StoreProblem::Locked)
    }
}

async fn connect(catalog: &Path, service: &str, vault: FolderVault) -> ConnectionAction {
    let catalog = catalog.to_owned();
    if service == "openai" {
        let input = ConfigureInput {
            request_id: Uuid::new_v4().to_string(),
            route: ConfigureRoute::ApiKey {
                model: "synthetic-model".into(),
            },
        };
        configure_with(catalog, input, vault, typed("synthetic-key"), || ())
            .await
            .unwrap()
    } else {
        let (google, _) = google(Answer::Permission, Reply::default());
        let ask = typed("synthetic-secret");
        connect_gmail_with(catalog, gmail_input(true), vault, google, ask)
            .await
            .unwrap()
    }
}

/// What the second process does. It runs only when its parent sets the
/// variables, and is killed while it is held.
#[tokio::test]
async fn second_process() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        return;
    };
    let step = std::env::var(STEP).unwrap();
    let service = std::env::var(SERVICE).unwrap();
    let signal = root.join("held");
    // The first save of the list is the trace of the change; the next one lists
    // the connection.
    // The record of changes is replaced once for the request and once for the
    // names, under this temporary name.
    let record = format!(
        "{}.new",
        marker_path(&root.join(LIST))
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
    );
    match step.as_str() {
        "trace-unwritten" => pause::arm_stop_after(0, LIST, Stop::JournalSynced, &signal),
        "trace-written" => pause::arm_stop_after(0, LIST, Stop::PagesWritten, &signal),
        "names-unwritten" => pause::arm_stop_after(1, &record, Stop::JournalSynced, &signal),
        "names-written" => pause::arm_stop_after(1, &record, Stop::PagesWritten, &signal),
        "list-unwritten" => pause::arm_stop_after(1, LIST, Stop::JournalSynced, &signal),
        "list-written" => pause::arm_stop_after(1, LIST, Stop::PagesWritten, &signal),
        _ => (),
    }
    let vault = FolderVault {
        held_at: step,
        signal,
        ..FolderVault::in_profile(&root)
    };
    connect(&root.join(LIST), &service, vault).await;
    panic!("the change was not held");
}

struct Held(std::process::Child);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Start a connection in a second process and wait until it is held at `step`.
fn held_connection(root: &Path, service: &str, step: &str) -> Held {
    let signal = root.join("held");
    let mut child = Held(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "actions::stopped_connection_tests::second_process",
                "--nocapture",
            ])
            .env(ROOT, root)
            .env(STEP, step)
            .env(SERVICE, service)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    while !signal.exists() {
        assert!(child.0.try_wait().unwrap().is_none(), "ended at {step}");
        assert!(Instant::now() < deadline, "never held at {step}");
        std::thread::sleep(Duration::from_millis(10));
    }
    fs::remove_file(signal).unwrap();
    child
}

/// What the desktop and the terminal helper do when they start.
fn start(root: &Path, vault: &FolderVault) {
    crate::end_stopped_saves(root);
    remove_at_start(&root.join(LIST), vault);
}

fn saved_connections(catalog: &Path) -> usize {
    ProviderStore::read_snapshot(catalog).unwrap().len()
}

/// The start removes nothing on macOS; the next change does.
async fn start_removes(root: &Path) {
    let vault = FolderVault::in_profile(root);
    start(root, &vault);
    if cfg!(target_os = "macos") {
        crate::unlisted_entries::remove_after_change(&root.join(LIST), &vault);
    }
    assert_eq!(vault.unlocks.load(Ordering::SeqCst), 0, "nothing is asked");
}

#[tokio::test]
async fn an_entry_of_a_stopped_connection_is_removed_at_the_next_start() {
    let _gate = TEST_GATE.lock().await;
    for (service, step, entries) in [
        ("openai", "recorded", 0),
        ("openai", "trace-unwritten", 0),
        ("openai", "trace-written", 0),
        ("openai", "names-unwritten", 0),
        ("openai", "names-written", 0),
        ("openai", "before-save-1", 0),
        ("openai", "after-save-1", 1),
        ("openai", "list-unwritten", 1),
        ("openai", "list-written", 1),
        ("gmail", "recorded", 0),
        ("gmail", "trace-unwritten", 0),
        ("gmail", "trace-written", 0),
        ("gmail", "names-unwritten", 0),
        ("gmail", "names-written", 0),
        ("gmail", "before-save-1", 0),
        ("gmail", "after-save-1", 1),
        ("gmail", "before-save-2", 1),
        ("gmail", "after-save-2", 2),
        ("gmail", "list-unwritten", 2),
        ("gmail", "list-written", 2),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let catalog = root.join(LIST);
        drop(ProviderStore::open(&catalog).unwrap());
        let child = held_connection(root, service, step);
        let vault = FolderVault::in_profile(root);
        assert_eq!(vault.entries(), entries, "{service} {step}");
        let planned =
            if step == "recorded" || step.starts_with("trace") || step.starts_with("names") {
                0
            } else if service == "gmail" {
                2
            } else {
                1
            };
        // While the change still runs, another program starting leaves it alone.
        start(root, &vault);
        assert!(!may_remain(&catalog), "{service} {step}");
        assert_eq!(vault.entries(), entries, "{service} {step}");
        assert_eq!(vault.unasked.load(Ordering::SeqCst), 0, "{service} {step}");
        drop(child);
        assert_eq!(named(&catalog).unwrap().len(), planned, "{service} {step}");
        start_removes(root).await;
        assert_eq!(vault.entries(), 0, "{service} {step}");
        assert!(named(&catalog).unwrap().is_empty(), "{service} {step}");
        assert_eq!(saved_connections(&catalog), 0, "{service} {step}");
        // The unfinished change is still there to be reviewed.
        assert!(marker_read(&catalog).unwrap().is_some(), "{service} {step}");
    }
}

/// A profile in which a connection was stopped after its secrets were saved.
fn stopped_after_saving(service: &str) -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let catalog = folder.path().join(LIST);
    let step = if service == "gmail" {
        "after-save-2"
    } else {
        "after-save-1"
    };
    drop(held_connection(folder.path(), service, step));
    (folder, catalog)
}

/// Only the trace can later say that an entry is unused, so a secret is never
/// saved without it.
#[tokio::test]
async fn nothing_is_saved_when_the_trace_cannot_be_written() {
    let _gate = TEST_GATE.lock().await;
    for service in ["openai", "gmail"] {
        let folder = tempfile::tempdir().unwrap();
        let catalog = folder.path().join(LIST);
        drop(ProviderStore::open(&catalog).unwrap());
        rusqlite::Connection::open(&catalog)
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER refuse_the_trace BEFORE INSERT ON used_generations
                 WHEN NEW.kind='expected' BEGIN SELECT RAISE(ABORT,'refused'); END",
            )
            .unwrap();
        let vault = || FolderVault::in_profile(folder.path());
        let result = connect(&catalog, service, vault()).await;
        assert_eq!(result.outcome, "unavailable", "{service}");
        assert_eq!(vault().entries(), 0, "{service}");
        assert_eq!(saved_connections(&catalog), 0, "{service}");
        assert!(named(&catalog).unwrap().is_empty(), "{service}");
    }
}

#[tokio::test]
async fn a_locked_store_keeps_the_name_until_a_later_change() {
    let _gate = TEST_GATE.lock().await;
    let (folder, catalog) = stopped_after_saving("gmail");
    let vault = FolderVault::in_profile(folder.path());
    vault.locked.store(true, Ordering::SeqCst);
    start(folder.path(), &vault);
    assert_eq!(vault.entries(), 2);
    assert_eq!(vault.unlocks.load(Ordering::SeqCst), 0, "nothing is asked");
    assert_eq!(named(&catalog).unwrap().len(), 2);
    assert!(may_remain(&catalog));

    // The person reviews the unfinished change, then makes another one.
    let request = marker_read(&catalog).unwrap().unwrap().to_string();
    let input = ReadInput {
        request_id: Some(request),
    };
    assert_eq!(acknowledge_action(&catalog, input).unwrap().state, "none");
    let input = ConfigureInput {
        request_id: Uuid::new_v4().to_string(),
        route: ConfigureRoute::LocalServer {
            port: 4321,
            model: "synthetic-model".into(),
        },
    };
    let next = FolderVault::in_profile(folder.path());
    let result = configure_with(catalog.clone(), input, next, |_| panic!("asked"), || ())
        .await
        .unwrap();
    assert_eq!(result.outcome, "configured");
    assert_eq!(vault.entries(), 0);
    assert!(named(&catalog).unwrap().is_empty());
    assert!(!may_remain(&catalog));
}

#[tokio::test]
async fn an_entry_which_the_list_has_had_is_never_touched() {
    let _gate = TEST_GATE.lock().await;
    for service in ["openai", "gmail"] {
        let folder = tempfile::tempdir().unwrap();
        let catalog = folder.path().join(LIST);
        let vault = || FolderVault::in_profile(folder.path());
        let result = connect(&catalog, service, vault()).await;
        let saved = vault().entries();
        assert!(
            saved > 0 && named(&catalog).unwrap().is_empty(),
            "{service}"
        );
        assert!(!may_remain(&catalog), "{service}");
        // Stopped after the list was saved and before the names were forgotten.
        let names: Vec<_> = fs::read_dir(folder.path().join("password-store"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .map(|name| SecretRef::parse(&name).unwrap())
            .collect();
        let again = || name_before_saving(&catalog, &names.iter().collect::<Vec<_>>()).unwrap();
        again();
        assert!(!may_remain(&catalog), "{service}");
        let started = vault();
        start(folder.path(), &started);
        assert_eq!(started.unasked.load(Ordering::SeqCst), 0, "{service}");
        assert_eq!(started.entries(), saved, "{service}");
        assert!(named(&catalog).unwrap().is_empty(), "{service}");
        // Nor when the connection is no longer shown.
        assert!(result.connection.is_some(), "{service}");
        let db = rusqlite::Connection::open(&catalog).unwrap();
        db.execute_batch(
            "UPDATE provider_connections SET active=0; UPDATE gmail_connections SET active=0;",
        )
        .unwrap();
        drop(db);
        again();
        start(folder.path(), &vault());
        assert_eq!(vault().entries(), saved, "{service}");
    }
}

#[tokio::test]
async fn a_list_which_cannot_be_read_keeps_the_name_and_the_entry() {
    let _gate = TEST_GATE.lock().await;
    let (folder, catalog) = stopped_after_saving("openai");
    let list = fs::read(&catalog).unwrap();
    fs::write(&catalog, [b'x'; 8192]).unwrap();
    let vault = FolderVault::in_profile(folder.path());
    start(folder.path(), &vault);
    assert_eq!((vault.entries(), named(&catalog).unwrap().len()), (1, 1));
    assert_eq!(vault.unasked.load(Ordering::SeqCst), 0);
    assert!(!may_remain(&catalog));
    fs::write(&catalog, list).unwrap();
    start_removes(folder.path()).await;
    assert_eq!(vault.entries(), 0);
}

/// A list which was moved away, begun again or restored from a copy made before
/// the change cannot say that the entry is unused.
#[tokio::test]
async fn a_list_without_the_trace_of_the_change_removes_nothing() {
    let _gate = TEST_GATE.lock().await;
    for service in ["openai", "gmail"] {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let catalog = root.join(LIST);
        drop(ProviderStore::open(&catalog).unwrap());
        let older = fs::read(&catalog).unwrap();
        connect(&catalog, service, FolderVault::in_profile(root)).await;
        let saved = FolderVault::in_profile(root).entries();
        // Stopped after the list was saved and before the names were forgotten.
        let names: Vec<_> = fs::read_dir(root.join("password-store"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .map(|name| SecretRef::parse(&name).unwrap())
            .collect();
        name_before_saving(&catalog, &names.iter().collect::<Vec<_>>()).unwrap();
        let list = fs::read(&catalog).unwrap();

        for state in ["missing", "older copy", "begun again"] {
            let _ = fs::remove_file(&catalog);
            match state {
                "older copy" => fs::write(&catalog, &older).unwrap(),
                "begun again" => drop(ProviderStore::open(&catalog).unwrap()),
                _ => (),
            }
            let vault = FolderVault::in_profile(root);
            start(root, &vault);
            crate::unlisted_entries::remove_after_change(&catalog, &vault);
            assert_eq!(vault.entries(), saved, "{service} {state}");
            assert_eq!(named(&catalog).unwrap().len(), saved, "{service} {state}");
            assert!(!may_remain(&catalog), "{service} {state}");
        }

        fs::write(&catalog, &list).unwrap();
        start(root, &FolderVault::in_profile(root));
        assert_eq!(FolderVault::in_profile(root).entries(), saved, "{service}");
        assert!(named(&catalog).unwrap().is_empty(), "{service}");
    }
}

/// The page asks about unused entries while it acknowledges the change which
/// has just ended.
#[tokio::test]
async fn asking_about_unused_entries_refuses_no_acknowledgement() {
    let _gate = TEST_GATE.lock().await;
    let (_folder, catalog) = stopped_after_saving("openai");
    let done = AtomicBool::new(false);
    let asked = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::SeqCst) {
                may_remain(&catalog);
                asked.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_micros(100));
            }
        });
        let mut states = Vec::new();
        for _ in 0..40 {
            let id = marker_read(&catalog).unwrap().unwrap();
            let before = asked.load(Ordering::SeqCst);
            while asked.load(Ordering::SeqCst) == before {
                std::hint::spin_loop();
            }
            std::thread::sleep(Duration::from_micros(300));
            let input = ReadInput {
                request_id: Some(id.to_string()),
            };
            states.push(acknowledge_action(&catalog, input).map(|status| status.state));
            marker_write(&catalog, Uuid::new_v4()).unwrap();
        }
        done.store(true, Ordering::SeqCst);
        assert_eq!(states, [Ok("none"); 40]);
    });
}

/// An earlier version writes the marker and reads nothing else of its file.
#[tokio::test]
async fn an_earlier_version_keeps_the_names_and_a_record_without_them_removes_nothing() {
    let _gate = TEST_GATE.lock().await;
    let (folder, catalog) = stopped_after_saving("openai");
    // What it does with the marker: read it, clear it, write the next one.
    assert!(marker_read(&catalog).unwrap().is_some());
    replace_marker(&catalog, |tx| {
        tx.execute("DELETE FROM marker", []).map(drop).unwrap();
        Ok(())
    })
    .unwrap();
    marker_write(&catalog, Uuid::new_v4()).unwrap();
    assert_eq!(named(&catalog).unwrap().len(), 1);
    // A record which never had the names.
    let db = rusqlite::Connection::open(marker_path(&catalog).unwrap()).unwrap();
    db.execute_batch("DROP TABLE entries_being_saved").unwrap();
    drop(db);
    let vault = FolderVault::in_profile(folder.path());
    start(folder.path(), &vault);
    assert_eq!(
        (vault.entries(), vault.unasked.load(Ordering::SeqCst)),
        (1, 0)
    );
    assert!(!may_remain(&catalog));
}
