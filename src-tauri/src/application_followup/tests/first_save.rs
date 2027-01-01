//! A stop during the first save of the follow-up, which a killed process makes.
//! All values are invented.

use super::*;
use crate::stopped_save::tests::first_stop::{
    Way, as_child, first_save_stops, kill_first_save, record_save_stops,
};
use ordinary_store::pause::Stop;
use std::{collections::BTreeMap, path::Path};

const ATTEMPT: &str = "5b0f6d1e-2a34-4c59-9d0b-7c8e1f2a3b4c";
const PREVIEW: &str = "9a1c2d3e-4f50-4a6b-8c7d-0e1f2a3b4c5d";

fn owner() -> OriginalApplication<'static> {
    OriginalApplication {
        attempt_id: ATTEMPT,
        preview_id: PREVIEW,
    }
}

fn reply() -> FollowupRequest {
    request(
        ATTEMPT,
        FollowupChange::RecordResponse {
            response: ResponseKind::Reply,
            note: "They asked about my availability.".into(),
        },
    )
}

/// The first save of earlier versions, which created the file under its own name.
fn earlier_first_save(root: &Path) {
    let path = root.join(FILE);
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    drop(options.open(&path).unwrap());
    let mut db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    tx.execute_batch(OPERATIONS).unwrap();
    tx.execute_batch(BY_ATTEMPT).unwrap();
    tx.pragma_update(None, "application_id", APPLICATION_ID)
        .unwrap();
    tx.pragma_update(None, "user_version", 1).unwrap();
    tx.commit().unwrap();
}

#[test]
fn first_save_child() {
    let Some((root, way)) = as_child(FILE, ".application-followup-init-") else {
        return;
    };
    if way == Way::Earlier {
        earlier_first_save(&root);
    } else {
        FollowupStore::new(&root).apply(&owner(), &reply()).unwrap();
    }
    panic!("the save finished without reaching its stop");
}

/// The store's file and side files with their bytes.
fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter_map(|entry| {
            let name = entry.file_name().into_string().unwrap();
            name.starts_with(FILE)
                .then(|| (name, fs::read(entry.path()).unwrap()))
        })
        .collect()
}

#[test]
fn after_a_stopped_first_save_the_follow_up_is_empty_and_saves_a_reply() {
    for (way, stop) in first_save_stops() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        kill_first_save(module_path!(), root, way, stop);
        let left = files(root);
        let store = FollowupStore::new(root);
        assert!(
            store.read(&owner()) == Ok(ApplicationFollowup::default()),
            "{way:?} {stop:?}: not empty"
        );
        assert!(
            store.reminders([owner()]) == Ok(BTreeMap::new()),
            "{way:?} {stop:?}: reminders"
        );
        assert!(
            store.check(&owner(), &reply()) == Ok(None),
            "{way:?} {stop:?}: check"
        );
        assert!(files(root) == left, "{way:?} {stop:?}: a read wrote");

        let reply = reply();
        let saved = store.apply(&owner(), &reply);
        assert!(saved.is_ok(), "{way:?} {stop:?}: {:?}", saved.err());
        assert_eq!(
            store.read(&owner()).unwrap().responses.len(),
            1,
            "{way:?} {stop:?}"
        );
        assert_eq!(
            files(root).keys().collect::<Vec<_>>(),
            [FILE],
            "{way:?} {stop:?}"
        );
    }
}

#[test]
fn a_stop_while_the_first_reply_is_saved_is_ended_when_kareero_starts() {
    for (way, stop) in record_save_stops(1) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        kill_first_save(module_path!(), root, way, stop);
        let store = FollowupStore::new(root);
        // The page reads only, and beside a synced journal a read fails.
        assert_eq!(
            store.read(&owner()).is_err(),
            stop != Stop::JournalUnsynced,
            "{way:?} {stop:?}: before the start"
        );

        crate::recover_stopped_follow_up_and_password_saves(root);
        assert!(
            store.read(&owner()) == Ok(ApplicationFollowup::default()),
            "{way:?} {stop:?}: not empty"
        );
        assert!(
            store.reminders([owner()]) == Ok(BTreeMap::new()),
            "{way:?} {stop:?}: reminders"
        );
        let saved = store.apply(&owner(), &reply());
        assert!(saved.is_ok(), "{way:?} {stop:?}: {:?}", saved.err());
        assert_eq!(
            store.read(&owner()).unwrap().responses.len(),
            1,
            "{way:?} {stop:?}"
        );
        assert_eq!(
            files(root).keys().collect::<Vec<_>>(),
            [FILE],
            "{way:?} {stop:?}"
        );
    }
}

#[test]
fn a_writing_follow_up_saves_durably() {
    let dir = tempfile::tempdir().unwrap();
    let (db, _file) = FollowupStore::new(dir.path()).open(true).unwrap().unwrap();
    for (setting, expected) in [("synchronous", 3), ("fullfsync", 1)] {
        let found: i64 = db.pragma_query_value(None, setting, |r| r.get(0)).unwrap();
        assert_eq!(found, expected, "{setting}");
    }
}
