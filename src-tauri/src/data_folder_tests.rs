//! The desktop's own start-up, in a session which lets the group write by default.
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};
use tauri::Manager;

use crate::{goal_store::GoalStore, goals::CreateGoalInput};

const VISIT: &str = "KAREERO_DATA_FOLDER_VISIT";
const APPLICATION: &str = "com.ejupilabs.kareero";
const GOAL: &str = "Synthetic start-up goal";
const HISTORY: &str = "goal-agent.sqlite3";
const JOURNAL: &str = "goal-agent.sqlite3-journal";
const CONNECTIONS_JOURNAL: &str = "provider-connections.sqlite3-journal";
static AT_THE_WINDOW: OnceLock<(u32, bool)> = OnceLock::new();

/// The umask and the directory variables belong to a process, so each visit has its own.
fn visit(home: &Path, then: &str) {
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "data_folder::tests::visit_in_own_process",
            "--nocapture",
        ])
        .env(VISIT, then)
        .env("HOME", home)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .status()
        .unwrap();
    assert!(status.success(), "the visit '{then}' failed");
}

#[test]
fn visit_in_own_process() {
    let Ok(then) = std::env::var(VISIT) else {
        return;
    };
    unsafe { libc::umask(0o002) };
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.config_mut().identifier = APPLICATION.into();
    let mut app = tauri::test::mock_builder()
        .plugin(
            tauri::plugin::Builder::<_, ()>::new("observe-the-window")
                .on_webview_ready(|window| {
                    let folder = window.app_handle().path().app_local_data_dir().unwrap();
                    let unfinished = [JOURNAL, CONNECTIONS_JOURNAL]
                        .iter()
                        .any(|journal| folder.join(journal).exists());
                    AT_THE_WINDOW.set((mode(&folder), unfinished)).unwrap();
                })
                .build(),
        )
        .build(context)
        .unwrap();
    // The window is built here, and building it creates the data folder.
    crate::set_up(&mut app).unwrap();
    // The folder was private, and no unfinished save was left, when the page could first ask.
    if then != "refused" {
        assert_eq!(AT_THE_WINDOW.get(), Some(&(0o700, false)));
    }
    let folder = app.path().app_local_data_dir().unwrap();
    assert!(folder.starts_with(std::env::var_os("HOME").unwrap()));
    let store = GoalStore::new(&folder);
    match then.as_str() {
        "create" => {
            store
                .create_goal(CreateGoalInput {
                    id: "10000000-0000-4000-8000-000000000001".into(),
                    title: GOAL.into(),
                    aim: None,
                })
                .unwrap();
        }
        // Today reads without the folder check, so the earlier-goals list is read too.
        "read" => {
            assert_eq!(store.get_today().unwrap().recent_goal.unwrap().title, GOAL);
            assert_eq!(store.list_saved_goals(None).unwrap().goals[0].title, GOAL);
        }
        "refused" => assert!(store.list_saved_goals(None).is_err()),
        other => panic!("unknown visit {other}"),
    }
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn home() -> (tempfile::TempDir, PathBuf) {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("data").join(APPLICATION);
    (home, folder)
}

#[test]
fn a_first_visit_creates_a_private_folder_and_finds_its_goal_again() {
    let (home, folder) = home();
    visit(home.path(), "create");
    visit(home.path(), "read");
    assert_eq!(mode(&folder), 0o700);
}

#[test]
fn a_folder_left_open_to_the_group_is_made_private_and_keeps_its_goal() {
    let (home, folder) = home();
    visit(home.path(), "create");
    set_mode(&folder, 0o775);
    visit(home.path(), "read");
    assert_eq!(mode(&folder), 0o700);
}

#[test]
fn start_up_ends_a_stopped_history_save_before_the_window_can_ask_for_it() {
    let (home, folder) = home();
    visit(home.path(), "create");
    // A journal which was never synced, beside the history it belongs to.
    let history = rusqlite::Connection::open(folder.join(HISTORY)).unwrap();
    history
        .execute_batch("PRAGMA application_id=0x4b474153;PRAGMA user_version=1;")
        .unwrap();
    drop(history);
    fs::write(folder.join(JOURNAL), [0; 512]).unwrap();
    for file in [HISTORY, JOURNAL] {
        set_mode(&folder.join(file), 0o600);
    }
    // The folder is prepared first, or the save could not be ended in it.
    set_mode(&folder, 0o775);
    visit(home.path(), "read");
    assert!(!folder.join(JOURNAL).exists());
}

#[test]
fn start_up_ends_a_stopped_save_of_the_saved_connections() {
    let (home, folder) = home();
    visit(home.path(), "create");
    // A journal which was never synced, beside an empty list of connections.
    let list = folder.join("provider-connections.sqlite3");
    rusqlite::Connection::open(&list)
        .unwrap()
        .execute_batch("PRAGMA application_id=1263551566;PRAGMA user_version=2;")
        .unwrap();
    let journal = folder.join("provider-connections.sqlite3-journal");
    fs::write(&journal, [0; 512]).unwrap();
    for file in [&list, &journal] {
        set_mode(file, 0o600);
    }
    // Reading the list ends nothing, so only the start can have removed it.
    visit(home.path(), "read");
    assert!(!journal.exists());
}

#[test]
fn start_up_ends_stopped_page_saves() {
    let (home, folder) = home();
    visit(home.path(), "create");
    let passwords = folder.join("portal-credentials");
    fs::create_dir(&passwords).unwrap();
    set_mode(&passwords, 0o700);
    // A journal which was never synced, beside each of the three files.
    let journals = [
        (
            folder.join("application-followup.sqlite3"),
            "PRAGMA application_id=1262899020;PRAGMA user_version=1;",
        ),
        (
            passwords.join("credentials.sqlite3"),
            "PRAGMA user_version=2;",
        ),
        (
            folder.join("browser-listings.sqlite3"),
            "PRAGMA application_id=1263095384;PRAGMA user_version=1;",
        ),
    ]
    .map(|(store, header)| {
        rusqlite::Connection::open(&store)
            .unwrap()
            .execute_batch(header)
            .unwrap();
        let mut journal = store.clone().into_os_string();
        journal.push("-journal");
        let journal = PathBuf::from(journal);
        fs::write(&journal, [0; 512]).unwrap();
        for file in [&store, &journal] {
            set_mode(file, 0o600);
        }
        journal
    });
    // Nothing else of a start opens them.
    visit(home.path(), "read");
    assert!(journals.iter().all(|journal| !journal.exists()));
}

#[test]
fn a_linked_data_folder_is_left_alone_and_still_refused() {
    let (home, folder) = home();
    let elsewhere = home.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    set_mode(&elsewhere, 0o775);
    fs::create_dir(home.path().join("data")).unwrap();
    symlink(&elsewhere, &folder).unwrap();
    visit(home.path(), "refused");
    assert_eq!(mode(&elsewhere), 0o775);
    assert!(fs::symlink_metadata(&folder).unwrap().is_symlink());
}
