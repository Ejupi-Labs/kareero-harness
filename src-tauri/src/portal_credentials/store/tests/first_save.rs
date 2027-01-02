//! A stop during the first save of the password catalog, which a killed process
//! makes, and what a new catalog holds. All values are invented.

use super::*;
use crate::portal_credentials::{InventoryRequest, Vault};
use crate::stopped_save::tests::first_stop::{
    Way, as_child, first_save_stops, kill_first_save, record_save_stops,
};
use ordinary_store::pause::Stop;
use std::{collections::BTreeMap, path::PathBuf};

const TEMPORARY: &str = ".credentials-init-";

fn folder(profile: &Path) -> PathBuf {
    profile.join("portal-credentials")
}

fn entry(account: &str) -> Entry {
    Entry {
        id: fresh(),
        identity: Identity {
            origin: "https://careers.example.test".into(),
            realm: Realm::Single,
            account: account.into(),
        },
        revision: 1,
        enabled: true,
        policy: Policy::uniform(Decision::Manual),
        registration: RegistrationStatus::None,
        attempt_ref: None,
        slot: Some(fresh()),
        pending_slot: None,
        retired_slot: None,
        removed: false,
    }
}

/// The first save of earlier versions: the file under its own name, then one
/// save for each format.
fn earlier_first_save(profile: &Path) {
    let root = folder(profile);
    #[cfg(not(unix))]
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    };
    builder.create(&root).unwrap();
    let path = root.join(DATABASE);
    drop(new_file(&path).unwrap());
    let database = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    for (tables, version) in [(CREDENTIAL_TABLES, 1), (ATTEMPT_TABLES, 2)] {
        database
            .execute_batch(&format!(
                "BEGIN IMMEDIATE;{tables}PRAGMA user_version={version};COMMIT;"
            ))
            .unwrap();
    }
}

#[test]
fn first_save_child() {
    let Some((profile, way)) = as_child(DATABASE, TEMPORARY) else {
        return;
    };
    match way {
        Way::Earlier | Way::EarlierSecondSave => earlier_first_save(&profile),
        Way::Published | Way::InPlace => drop(Store::open(&profile, true).unwrap()),
        Way::Record(_) => add_as_the_app_does(&profile),
    }
    panic!("the save finished without reaching its stop");
}

/// The three saves which add a first sign-in: the taken prompt, the entry which
/// waits for the password store, and the entry which has its password.
fn add_as_the_app_does(profile: &Path) {
    let mut row = entry("Candidate-first");
    let slot = row.slot.take();
    row.pending_slot = slot.clone();
    let mut store = Store::open(profile, true).unwrap().unwrap();
    store.take_prompt(&fresh()).unwrap();
    store.save(&row, None).unwrap();
    row.slot = slot;
    row.pending_slot = None;
    store.save(&row, None).unwrap();
}

/// The catalog's file and side files with their bytes.
fn files(profile: &Path) -> BTreeMap<String, Vec<u8>> {
    // A stop before the folder was made leaves none.
    let Ok(entries) = fs::read_dir(folder(profile)) else {
        return BTreeMap::new();
    };
    entries
        .map(|entry| entry.unwrap())
        .filter_map(|entry| {
            let name = entry.file_name().into_string().unwrap();
            name.starts_with(DATABASE)
                .then(|| (name, fs::read(entry.path()).unwrap()))
        })
        .collect()
}

/// What the page lists, and whether it can offer to add a sign-in.
fn listed(profile: &Path) -> Result<usize> {
    let vault = Vault::new(profile.to_owned())?;
    let page = vault.inventory(InventoryRequest::default())?;
    assert_eq!(page.native_entry, cfg!(windows));
    assert_eq!(page.terminal_entry, cfg!(unix));
    Ok(page.entries.len())
}

fn add(profile: &Path, account: &str) -> Result<String> {
    let row = entry(account);
    let mut store = Store::open(profile, true)?.ok_or(Failure::Unavailable)?;
    store.save(&row, Some(&fresh()))?;
    Ok(row.id)
}

#[test]
fn after_a_stopped_first_save_the_password_list_is_empty_and_takes_one() {
    for (way, stop) in first_save_stops() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        kill_first_save(module_path!(), profile, way, stop);
        let left = files(profile);
        assert!(listed(profile) == Ok(0), "{way:?} {stop:?}: not empty");
        assert!(files(profile) == left, "{way:?} {stop:?}: a read wrote");

        let added = add(profile, "Candidate");
        assert!(added.is_ok(), "{way:?} {stop:?}: {:?}", added.err());
        assert!(listed(profile) == Ok(1), "{way:?} {stop:?}: not listed");
        assert_eq!(
            files(profile).keys().collect::<Vec<_>>(),
            [DATABASE],
            "{way:?} {stop:?}"
        );
    }
}

#[test]
fn a_stop_while_the_first_sign_in_is_added_is_ended_when_kareero_starts() {
    for (way, stop) in record_save_stops(3) {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        kill_first_save(module_path!(), profile, way, stop);
        // The page reads only, and beside a synced journal a read fails.
        assert_eq!(
            listed(profile).is_err(),
            stop != Stop::JournalUnsynced,
            "{way:?} {stop:?}: before the start"
        );

        crate::recover_stopped_page_saves(profile);
        // The entry which waits for its password stays once it was saved.
        let kept = usize::from(way == Way::Record(2));
        assert!(
            listed(profile) == Ok(kept),
            "{way:?} {stop:?}: not as saved"
        );
        let added = add(profile, "Candidate");
        assert!(added.is_ok(), "{way:?} {stop:?}: {:?}", added.err());
        assert!(listed(profile) == Ok(kept + 1), "{way:?} {stop:?}");
        assert_eq!(
            files(profile).keys().collect::<Vec<_>>(),
            [DATABASE],
            "{way:?} {stop:?}"
        );
    }
}

#[test]
fn an_upgrade_which_an_earlier_version_left_unfinished_is_ended_when_kareero_starts() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path();
    kill_first_save(
        module_path!(),
        profile,
        Way::EarlierSecondSave,
        Stop::PagesWritten,
    );
    assert!(listed(profile).is_err());
    crate::recover_stopped_page_saves(profile);
    assert!(listed(profile) == Ok(0));
    assert!(add(profile, "Candidate").is_ok());
    assert!(listed(profile) == Ok(1));
}

#[test]
fn an_upgrade_which_an_earlier_version_left_unfinished_is_ended_by_the_next_save() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path();
    kill_first_save(
        module_path!(),
        profile,
        Way::EarlierSecondSave,
        Stop::PagesWritten,
    );
    let left = files(profile);
    assert!(listed(profile).is_err());
    assert!(files(profile) == left, "a read wrote");
    assert!(add(profile, "Candidate").is_ok());
    assert!(listed(profile) == Ok(1));
}

#[test]
fn a_new_catalog_is_published_at_format_two_and_saves_durably() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path(), true).unwrap().unwrap();
    for (setting, expected) in [("synchronous", 3), ("fullfsync", 1), ("secure_delete", 1)] {
        let found: i64 = store
            .database
            .pragma_query_value(None, setting, |r| r.get(0))
            .unwrap();
        assert_eq!(found, expected, "{setting}");
    }
    drop(store);
    let bytes = fs::read(folder(dir.path()).join(DATABASE)).unwrap();
    let number = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    // One save made it, and it holds format 2.
    assert_eq!((number(24), number(60)), (1, 2));
}

/// A process which starts holds a copy of the lock until its own program
/// begins, so a busy lock is tried again for a short time.
#[test]
fn a_lock_which_is_held_for_a_moment_is_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path();
    add(profile, "Candidate").unwrap();
    let lock = || {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(folder(profile).join(LEASE))
            .unwrap();
        file.lock().unwrap();
        file
    };
    let held = lock();
    let released = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        drop(held);
    });
    assert!(Store::open(profile, true).is_ok(), "not waited for");
    released.join().unwrap();

    // One which stays held is refused, and nothing is changed.
    let _held = lock();
    let left = files(profile);
    assert!(matches!(
        Store::open(profile, true),
        Err(Failure::Unavailable)
    ));
    assert!(files(profile) == left, "a refused opening wrote");
}

#[test]
fn a_removed_password_leaves_no_bytes_in_the_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path();
    let account = "Synthetic-account-to-remove";
    add(profile, "Candidate-who-stays").unwrap();
    let reference = add(profile, account).unwrap();
    let holds = || {
        files(profile).values().any(|bytes| {
            bytes
                .windows(account.len())
                .any(|part| part == account.as_bytes())
        })
    };
    assert!(holds());
    let mut store = Store::open(profile, true).unwrap().unwrap();
    store.remove(&reference).unwrap();
    drop(store);
    assert!(!holds());
    assert!(listed(profile) == Ok(1));
}

#[test]
fn a_catalog_of_an_unknown_format_stays_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path();
    add(profile, "Candidate").unwrap();
    for version in [0, 3] {
        let path = folder(profile).join(DATABASE);
        let database = Connection::open(&path).unwrap();
        database
            .pragma_update(None, "user_version", version)
            .unwrap();
        drop(database);
        let before = fs::read(&path).unwrap();
        assert!(Store::open(profile, true).is_err(), "{version}");
        assert!(Store::open(profile, false).is_err(), "{version}");
        assert!(fs::read(&path).unwrap() == before, "{version}");
    }
}
