//! The command ends a save which a stopped process left unfinished, before it does its work.
#![cfg(target_os = "linux")]

use std::{
    fs,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    process::{Command, Stdio},
};

#[test]
fn the_command_ends_a_stopped_history_save_when_it_starts() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let profile = data.join("com.ejupilabs.kareero");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&profile)
        .unwrap();
    let history = profile.join("goal-agent.sqlite3");
    let journal = profile.join("goal-agent.sqlite3-journal");
    rusqlite::Connection::open(&history)
        .unwrap()
        .execute_batch(
            "PRAGMA application_id=0x4b474153;PRAGMA user_version=1;CREATE TABLE saved (value)",
        )
        .unwrap();
    // A journal which was never synced.
    fs::write(&journal, [0; 512]).unwrap();
    for file in [&history, &journal] {
        fs::set_permissions(file, fs::Permissions::from_mode(0o600)).unwrap();
    }
    Command::new(env!("CARGO_BIN_EXE_kareero-cli"))
        .args(["campaign", "status"])
        .env("XDG_DATA_HOME", &data)
        .env("HOME", home.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(!journal.exists());
}

#[test]
fn the_command_ends_stopped_page_saves_when_it_starts() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let profile = data.join("com.ejupilabs.kareero");
    let passwords = profile.join("portal-credentials");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&passwords)
        .unwrap();
    // A journal which was never synced, beside each of the three files.
    let journals = [
        (
            profile.join("application-followup.sqlite3"),
            "PRAGMA application_id=0x4b464f4c;PRAGMA user_version=1;",
        ),
        (
            passwords.join("credentials.sqlite3"),
            "PRAGMA user_version=2;",
        ),
        (
            profile.join("browser-listings.sqlite3"),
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
        let journal = std::path::PathBuf::from(journal);
        fs::write(&journal, [0; 512]).unwrap();
        for file in [&store, &journal] {
            fs::set_permissions(file, fs::Permissions::from_mode(0o600)).unwrap();
        }
        journal
    });
    Command::new(env!("CARGO_BIN_EXE_kareero-cli"))
        .args(["campaign", "status"])
        .env("XDG_DATA_HOME", &data)
        .env("HOME", home.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(journals.iter().all(|journal| !journal.exists()));
}
