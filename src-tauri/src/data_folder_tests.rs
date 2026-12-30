//! The desktop's own start-up, in a session which lets the group write by default.
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
};
use tauri::Manager;

use crate::{goal_store::GoalStore, goals::CreateGoalInput};

const VISIT: &str = "KAREERO_DATA_FOLDER_VISIT";
const APPLICATION: &str = "com.ejupilabs.kareero";
const GOAL: &str = "Synthetic start-up goal";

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
    let mut app = tauri::test::mock_builder().build(context).unwrap();
    // The window is built here, and building it creates the data folder.
    crate::set_up(&mut app).unwrap();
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
