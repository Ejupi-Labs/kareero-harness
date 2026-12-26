mod forget;
mod row_actions;

use super::*;
use crate::{goal_store::GoalStore, goals::CreateGoalInput};
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

struct Fixture {
    _temp: tempfile::TempDir,
    caller: Caller,
    first: Uuid,
    other: Uuid,
    collection: Uuid,
    consent: Uuid,
    brief: Uuid,
}

fn check_session(root: &Path, goal: Uuid) -> Result<(), Unavailable> {
    crate::goal_agent::original_person_session(root, &goal.to_string())
        .map(|_| ())
        .map_err(|_| Unavailable)
}

fn original_files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    for item in fs::read_dir(root).unwrap() {
        let path = item.unwrap().path();
        if path.is_dir() {
            files.extend(original_files(&path));
        } else {
            files.push((path.clone(), fs::read(path).unwrap()));
        }
    }
    files.sort();
    files
}

fn create_fixture_ledger(
    profile: &Path,
    first: Uuid,
    collection: Uuid,
    consent: Uuid,
    brief: Uuid,
) {
    let directory = profile.join("swiss-listing-access");
    let ledger = directory.join("request-budget.sqlite3");
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&ledger)
        .unwrap();
    let mut binding = Sha256::new();
    for path in [profile, directory.as_path(), ledger.as_path()] {
        let metadata = fs::symlink_metadata(path).unwrap();
        binding.update(metadata.dev().to_be_bytes());
        binding.update(metadata.ino().to_be_bytes());
    }
    let db = Connection::open(&ledger).unwrap();
    for definition in panta_source::fixture_budget_schemas() {
        db.execute_batch(definition).unwrap();
    }
    db.pragma_update(None, "application_id", 0x4b504e54_i64)
        .unwrap();
    db.pragma_update(None, "user_version", 2).unwrap();
    db.execute(
        "INSERT INTO retention_store VALUES (1,?1)",
        [&binding.finalize()[..]],
    )
    .unwrap();
    let created = 100_000_i64;
    let json = br#"{"terms":"research","canton":null,"location":null,"internship_only":false}"#;
    let query = panta_source::ReviewedBrief::new("research", None, None, false).unwrap();
    let operation = Sha256::digest(query.first_page_url().as_str().as_bytes());
    let origin = Sha256::new()
        .chain_update(b"Panta retained start v1")
        .chain_update(collection.as_bytes())
        .chain_update(first.as_bytes())
        .chain_update(brief.as_bytes())
        .chain_update(consent.as_bytes())
        .chain_update(created.to_be_bytes())
        .chain_update(json)
        .finalize();
    db.execute(
        "INSERT INTO attempts VALUES (?1,?2,?3,?4,'finished',0,2)",
        params![
            consent.to_string(),
            brief.to_string(),
            &operation[..],
            created
        ],
    )
    .unwrap();
    db.execute(
        "INSERT INTO retained_collections VALUES (?1,?2,?3,'Panta',?4,?5)",
        params![
            collection.to_string(),
            first.to_string(),
            brief.to_string(),
            &json[..],
            created
        ],
    )
    .unwrap();
    db.execute(
        "INSERT INTO collection_attempts VALUES (?1,?2,1,?3)",
        params![collection.to_string(), consent.to_string(), &origin[..]],
    )
    .unwrap();
    drop(db);
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("com.ejupilabs.kareero");
        let store = GoalStore::new(&profile);
        let first = Uuid::new_v4();
        let other = Uuid::new_v4();
        for id in [first, other] {
            store
                .create_goal(CreateGoalInput {
                    id: id.to_string(),
                    title: "Research".into(),
                    aim: None,
                })
                .unwrap();
        }
        let directory = profile.join("swiss-listing-access");
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .unwrap();
        let collection = Uuid::new_v4();
        let consent = Uuid::new_v4();
        let brief = Uuid::new_v4();
        create_fixture_ledger(&profile, first, collection, consent, brief);
        Self {
            _temp: temp,
            caller: Caller {
                window: "main".into(),
                profile,
            },
            first,
            other,
            collection,
            consent,
            brief,
        }
    }

    fn open(&self, entries: &Entries, id: Uuid) -> Uuid {
        let opening = entries.begin_open().unwrap();
        let result = entries.accept_goal(&self.caller, opening, id).unwrap();
        assert_eq!(result.entry.as_deref(), Some(opening.to_string().as_str()));
        assert_eq!(result.goal.id, id.to_string());
        opening
    }
}
#[test]
fn direct_and_agent_child_read_only_their_current_saved_goal_and_original_collection() {
    let f = Fixture::new();
    let entries = Entries::default();
    let bytes = original_files(&f.caller.profile);
    let direct = f.open(&entries, f.first);
    assert_eq!(
        entries.list(&f.caller, direct, || ()).unwrap().rows[0].collection,
        f.collection.to_string()
    );
    let parent = Uuid::parse_str(
        &entries
            .transition(&f.caller, direct, Move::OpenAgent, check_session)
            .unwrap(),
    )
    .unwrap();
    assert!(entries.list(&f.caller, parent, || ()).is_err());
    let child = Uuid::parse_str(
        &entries
            .transition(&f.caller, parent, Move::OpenSearch, |_, _| {
                panic!("child does not reopen session")
            })
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        entries.list(&f.caller, child, || ()).unwrap().rows[0].collection,
        f.collection.to_string()
    );
    assert!(
        entries
            .transition(&f.caller, parent, Move::OpenSearch, |_, _| Ok(()))
            .is_err()
    );
    let paused = Uuid::parse_str(
        &entries
            .transition(&f.caller, child, Move::LeaveAgentView, |_, _| Ok(()))
            .unwrap(),
    )
    .unwrap();
    assert!(entries.list(&f.caller, paused, || ()).is_err());
    assert!(
        entries
            .transition(&f.caller, paused, Move::OpenSearch, |_, _| Ok(()))
            .is_err()
    );
    let restored = Uuid::parse_str(
        &entries
            .transition(&f.caller, paused, Move::OpenAgent, check_session)
            .unwrap(),
    )
    .unwrap();
    assert_ne!(restored, parent);
    assert!(
        matches!(entries.get(&f.caller, restored).unwrap().route, Route::Agent { session } if session == parent)
    );
    let other = f.open(&entries, f.other);
    assert!(entries.list(&f.caller, child, || ()).is_err());
    assert!(
        entries
            .list(&f.caller, other, || ())
            .unwrap()
            .rows
            .is_empty()
    );
    assert_eq!(original_files(&f.caller.profile), bytes);
}

#[test]
fn a_withdrawn_read_cannot_release_into_a_new_entry_for_the_same_goal() {
    let f = Fixture::new();
    let entries = Entries::default();
    let bytes = original_files(&f.caller.profile);
    for agent in [false, true] {
        let direct = f.open(&entries, f.first);
        let handle = if agent {
            let parent = entries
                .transition(&f.caller, direct, Move::OpenAgent, check_session)
                .unwrap();
            Uuid::parse_str(
                &entries
                    .transition(
                        &f.caller,
                        Uuid::parse_str(&parent).unwrap(),
                        Move::OpenSearch,
                        |_, _| Ok(()),
                    )
                    .unwrap(),
            )
            .unwrap()
        } else {
            direct
        };
        let mut next = None;
        assert!(
            entries
                .list(&f.caller, handle, || {
                    entries.leave(&f.caller, handle).unwrap();
                    next = Some(f.open(&entries, f.first));
                    entries.leave(&f.caller, handle).unwrap();
                })
                .is_err()
        );
        let successor = next.unwrap();
        assert_ne!(handle, successor);
        assert_eq!(
            entries.list(&f.caller, successor, || ()).unwrap().rows[0].collection,
            f.collection.to_string()
        );
    }
    assert_eq!(original_files(&f.caller.profile), bytes);
}

#[test]
fn foreign_window_profile_missing_goal_inactive_session_and_torn_down_handle_withhold_the_result() {
    let f = Fixture::new();
    let entries = Entries::default();
    let bytes = original_files(&f.caller.profile);
    let handle = f.open(&entries, f.first);
    for foreign in [
        Caller {
            window: "other".into(),
            ..f.caller.clone()
        },
        Caller {
            window: "main".into(),
            profile: f.caller.profile.join("other"),
        },
    ] {
        assert!(entries.list(&foreign, handle, || ()).is_err());
        entries.leave(&foreign, handle).unwrap();
    }
    assert!(
        entries
            .transition(&f.caller, handle, Move::OpenSearch, |_, _| Ok(()))
            .is_err()
    );
    assert!(
        entries
            .transition(&f.caller, handle, Move::OpenAgent, |_, _| Err(Unavailable))
            .is_err()
    );
    assert!(entries.list(&f.caller, Uuid::new_v4(), || ()).is_err());
    entries.teardown("main");
    assert!(entries.list(&f.caller, handle, || ()).is_err());
    let discarded = entries.begin_open().unwrap();
    f.open(&entries, f.first);
    assert!(entries.accept_goal(&f.caller, discarded, f.first).is_err());
    let pending = entries.begin_open().unwrap();
    assert!(
        entries
            .accept_goal(&f.caller, pending, Uuid::new_v4())
            .is_err()
    );
    assert_eq!(original_files(&f.caller.profile), bytes);
}

#[test]
fn the_passive_ipc_reply_contains_the_original_nonempty_collection_for_both_live_entries() {
    use tauri::ipc::{InvokeResponseBody, IpcResponse};
    let f = Fixture::new();
    let entries = Entries::default();
    let bytes = original_files(&f.caller.profile);
    let mut handle = f.open(&entries, f.first);
    for route in ["direct", "agent"] {
        if route == "agent" {
            let parent = entries
                .transition(&f.caller, handle, Move::OpenAgent, check_session)
                .unwrap();
            let child = entries
                .transition(
                    &f.caller,
                    Uuid::parse_str(&parent).unwrap(),
                    Move::OpenSearch,
                    |_, _| Ok(()),
                )
                .unwrap();
            handle = Uuid::parse_str(&child).unwrap();
        }
        let computed = entries.list(&f.caller, handle, || ()).unwrap();
        let reply = entries.release_list(&f.caller, handle, computed).unwrap();
        let InvokeResponseBody::Json(body) = reply.body().unwrap() else {
            panic!("expected a JSON IPC response")
        };
        let observed: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(observed.as_array().unwrap().len(), 1);
        assert_eq!(observed[0]["collection"], f.collection.to_string());
        assert_eq!(observed[0]["brief"]["terms"], "research");
        println!("retained-reply-{route}={body}");
    }
    assert_eq!(original_files(&f.caller.profile), bytes);
}

#[test]
fn reply_release_requires_the_original_profile_and_goals_file_after_the_worker_finishes() {
    for replace_profile in [false, true] {
        let f = Fixture::new();
        let entries = Entries::default();
        let handle = f.open(&entries, f.first);
        let computed = entries.list(&f.caller, handle, || ()).unwrap();
        assert_eq!(computed.rows.len(), 1);
        let profile = &f.caller.profile;
        let goals = profile.join("goals.sqlite3");
        if replace_profile {
            let previous = profile.with_extension("previous");
            fs::rename(profile, &previous).unwrap();
            fs::DirBuilder::new().mode(0o700).create(profile).unwrap();
            fs::copy(previous.join("goals.sqlite3"), &goals).unwrap();
        } else {
            let successor = profile.join("replacement.sqlite3");
            fs::copy(&goals, &successor).unwrap();
            fs::rename(successor, &goals).unwrap();
        }
        // The new pathname still exposes a valid saved goal with the same ID and fields.
        assert_eq!(
            GoalStore::new(profile)
                .get_existing_goal(&f.first.to_string())
                .unwrap()
                .id,
            f.first.to_string()
        );
        let before = original_files(profile);
        assert!(entries.get(&f.caller, handle).is_ok());
        assert!(entries.release_list(&f.caller, handle, computed).is_err());
        assert_eq!(original_files(profile), before);
    }
}

#[test]
fn reply_release_refuses_a_removed_goal_or_collection_without_replacing_the_navigation_generation()
{
    for remove_goal in [false, true] {
        let f = Fixture::new();
        let entries = Entries::default();
        let handle = f.open(&entries, f.first);
        let computed = entries.list(&f.caller, handle, || ()).unwrap();
        assert_eq!(computed.rows.len(), 1);
        if remove_goal {
            let db = Connection::open(f.caller.profile.join("goals.sqlite3")).unwrap();
            assert_eq!(
                db.execute("DELETE FROM goals WHERE id=?1", [f.first.to_string()])
                    .unwrap(),
                1
            );
        } else {
            let db = Connection::open(
                f.caller
                    .profile
                    .join("swiss-listing-access/request-budget.sqlite3"),
            )
            .unwrap();
            db.execute(
                "DELETE FROM collection_attempts WHERE collection=?1",
                [f.collection.to_string()],
            )
            .unwrap();
            assert_eq!(
                db.execute(
                    "DELETE FROM retained_collections WHERE collection=?1",
                    [f.collection.to_string()]
                )
                .unwrap(),
                1
            );
        }
        let before = original_files(&f.caller.profile);
        assert!(entries.get(&f.caller, handle).is_ok());
        assert!(entries.release_list(&f.caller, handle, computed).is_err());
        assert_eq!(original_files(&f.caller.profile), before);
    }
}

#[test]
fn an_old_worker_reply_cannot_reenter_a_fresh_same_goal_even_with_identical_visible_rows() {
    let f = Fixture::new();
    let entries = Entries::default();
    let bytes = original_files(&f.caller.profile);
    let retired = f.open(&entries, f.first);
    let delayed = entries.list(&f.caller, retired, || ()).unwrap();
    entries.leave(&f.caller, retired).unwrap();
    let successor = f.open(&entries, f.first);
    let current = entries.list(&f.caller, successor, || ()).unwrap();
    assert!(current.rows == delayed.rows);
    assert!(entries.release_list(&f.caller, retired, delayed).is_err());
    assert!(entries.release_list(&f.caller, successor, current).is_ok());
    assert_eq!(original_files(&f.caller.profile), bytes);
}

#[test]
fn an_equal_shelf_from_an_independently_bound_provider_store_cannot_release_an_earlier_reply() {
    for restore_original in [false, true] {
        let f = Fixture::new();
        let entries = Entries::default();
        let profile = &f.caller.profile;
        let ledger = profile.join("swiss-listing-access/request-budget.sqlite3");
        let first = f._temp.path().join("first.sqlite3");
        let second = f._temp.path().join("second.sqlite3");
        fs::rename(&ledger, &first).unwrap();
        create_fixture_ledger(profile, f.first, f.collection, f.consent, f.brief);
        fs::rename(&ledger, &second).unwrap();
        let identity = |path: &Path| {
            let metadata = fs::symlink_metadata(path).unwrap();
            (metadata.dev(), metadata.ino())
        };
        let original_id = identity(&first);
        let second_id = identity(&second);
        assert_ne!(original_id, second_id);
        let original_bytes = fs::read(&first).unwrap();
        let second_bytes = fs::read(&second).unwrap();
        fs::rename(&first, &ledger).unwrap();
        let handle = f.open(&entries, f.first);
        let before = original_files(profile);
        let pending = entries.list(&f.caller, handle, || ()).unwrap();
        assert_eq!(pending.rows.len(), 1);
        assert_eq!(pending.rows[0].collection, f.collection.to_string());
        assert_eq!(original_files(profile), before);

        fs::rename(&ledger, &first).unwrap();
        fs::rename(&second, &ledger).unwrap();
        assert_eq!(identity(&ledger), second_id);
        let before = original_files(profile);
        let other = entries.list(&f.caller, handle, || ()).unwrap();
        assert!(other.rows == pending.rows);
        assert!(entries.release_list(&f.caller, handle, other).is_ok());
        assert_eq!(original_files(profile), before);
        if restore_original {
            fs::rename(&ledger, &second).unwrap();
            fs::rename(&first, &ledger).unwrap();
            assert_eq!(identity(&ledger), original_id);
        }
        let before = original_files(profile);
        assert!(entries.release_list(&f.caller, handle, pending).is_err());
        let fresh = entries.list(&f.caller, handle, || ()).unwrap();
        assert_eq!(fresh.rows[0].collection, f.collection.to_string());
        assert!(entries.release_list(&f.caller, handle, fresh).is_ok());
        assert_eq!(original_files(profile), before);
        if restore_original {
            assert_eq!(fs::read(&ledger).unwrap(), original_bytes);
            assert_eq!(fs::read(&second).unwrap(), second_bytes);
        } else {
            assert_eq!(fs::read(&first).unwrap(), original_bytes);
            assert_eq!(fs::read(&ledger).unwrap(), second_bytes);
        }
    }
}

#[test]
fn a_continuously_absent_provider_can_return_empty_but_reappearing_storage_retires_the_pending_reply()
 {
    let f = Fixture::new();
    let entries = Entries::default();
    let profile = &f.caller.profile;
    let directory = profile.join("swiss-listing-access");
    let stored = f._temp.path().join("standby");
    fs::rename(&directory, &stored).unwrap();
    let handle = f.open(&entries, f.first);
    let absent_files = original_files(profile);
    let unaffected = entries.list(&f.caller, handle, || ()).unwrap();
    assert!(unaffected.rows.is_empty());
    let unrelated = profile.join("other-work");
    fs::create_dir(&unrelated).unwrap();
    fs::remove_dir(unrelated).unwrap();
    assert!(entries.release_list(&f.caller, handle, unaffected).is_ok());
    let pending = entries.list(&f.caller, handle, || ()).unwrap();
    assert!(pending.rows.is_empty());
    fs::rename(&stored, &directory).unwrap();
    fs::rename(&directory, &stored).unwrap();
    assert!(entries.release_list(&f.caller, handle, pending).is_err());
    assert_eq!(original_files(profile), absent_files);
    fs::rename(&stored, &directory).unwrap();
    let before = original_files(profile);
    let present = entries.list(&f.caller, handle, || ()).unwrap();
    assert_eq!(present.rows[0].collection, f.collection.to_string());
    assert!(entries.release_list(&f.caller, handle, present).is_ok());
    assert_eq!(original_files(profile), before);
}

fn open_first_search(f: &Fixture, entries: &Entries, agent: bool) -> Uuid {
    let direct = f.open(entries, f.first);
    if !agent {
        return direct;
    }
    let parent = Uuid::parse_str(
        &entries
            .transition(&f.caller, direct, Move::OpenAgent, check_session)
            .unwrap(),
    )
    .unwrap();
    Uuid::parse_str(
        &entries
            .transition(&f.caller, parent, Move::OpenSearch, |_, _| Err(Unavailable))
            .unwrap(),
    )
    .unwrap()
}

fn first_fields(terms: &str, retain: bool) -> crate::saved_goal_entries::RetainedReviewFields<'_> {
    crate::saved_goal_entries::RetainedReviewFields {
        terms,
        canton: None,
        location: None,
        internship_only: true,
        retain,
    }
}

#[tokio::test]
async fn retained_first_review_and_departure_remain_passive_for_direct_and_agent() {
    for agent in [false, true] {
        let f = Fixture::new();
        fs::remove_dir_all(f.caller.profile.join("swiss-listing-access")).unwrap();
        let receiver = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = receiver.local_addr().unwrap();
        let owner = Arc::new(Entries::default());
        let entry = open_first_search(&f, &owner, agent);
        let before = original_files(&f.caller.profile);
        let old = owner
            .review_retained_first(&f.caller, entry, first_fields("geology", true))
            .unwrap()
            .unwrap();
        let current = owner
            .review_retained_first(&f.caller, entry, first_fields("research", true))
            .unwrap()
            .unwrap();
        assert_ne!(old.consent, current.consent);
        assert!(
            owner
                .dismiss_retained_first(&f.caller, entry, old.consent)
                .is_err()
        );
        assert!(
            owner
                .confirm_retained_fixture(&f.caller, entry, old.consent, endpoint)
                .is_err()
        );
        owner
            .dismiss_retained_first(&f.caller, entry, current.consent)
            .unwrap();
        let current = owner
            .review_retained_first(&f.caller, entry, first_fields("research", true))
            .unwrap()
            .unwrap();
        assert!(
            owner
                .review_retained_first(&f.caller, entry, first_fields("", true))
                .is_err()
        );
        assert!(
            owner
                .confirm_retained_fixture(&f.caller, entry, current.consent, endpoint)
                .is_err()
        );
        let current = owner
            .review_retained_first(&f.caller, entry, first_fields("research", true))
            .unwrap()
            .unwrap();
        assert!(
            owner
                .review_retained_first(&f.caller, entry, first_fields("", false))
                .unwrap()
                .is_none()
        );
        assert!(
            owner
                .confirm_retained_fixture(&f.caller, entry, current.consent, endpoint)
                .is_err()
        );
        let current = owner
            .review_retained_first(&f.caller, entry, first_fields("research", true))
            .unwrap()
            .unwrap();
        let failed_open = owner.begin_open().unwrap();
        assert!(
            owner
                .accept_goal(&f.caller, failed_open, Uuid::new_v4())
                .is_err()
        );
        let reopened = open_first_search(&f, &owner, agent);
        assert!(
            owner
                .confirm_retained_fixture(&f.caller, reopened, current.consent, endpoint)
                .is_err()
        );
        assert_eq!(original_files(&f.caller.profile), before);
        assert!(!f.caller.profile.join("swiss-listing-access").exists());
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), receiver.accept())
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn retained_first_confirmation_dispatches_once_and_settles_after_entry_departure() {
    for agent in [false, true] {
        exercise_retained_first_dispatch(agent, None, None, Some("10")).await;
    }
}

#[tokio::test]
async fn retained_first_prepoll_review_changes_keep_the_original_request_and_cold_page() {
    for agent in [false, true] {
        for replacement in [("", true), ("surveying", true), ("", false)] {
            let snapshot = match replacement {
                ("", true) => Some("2026-12-01T01:30:45.123+01:30"),
                ("surveying", true) => Some("2026-12-01T00:00:00Z"),
                _ => None,
            };
            exercise_retained_first_dispatch(agent, Some(replacement), snapshot, None).await;
        }
    }
}

#[tokio::test]
async fn retained_first_passive_reply_distinguishes_indefinite_provider_wait_from_no_wait() {
    for agent in [false, true] {
        exercise_retained_first_dispatch(agent, None, None, Some("18446744073709551616")).await;
        exercise_retained_first_dispatch(agent, None, None, None).await;
    }
}

fn released_first_json(
    owner: &Entries,
    caller: &Caller,
    handle: Uuid,
    selection: (Uuid, Uuid),
) -> serde_json::Value {
    use tauri::ipc::{InvokeResponseBody, IpcResponse};
    let pending = owner
        .compute_first_result(caller, handle, selection)
        .unwrap();
    let released = owner
        .release_first_result(caller, handle, selection, pending)
        .unwrap();
    let InvokeResponseBody::Json(body) = released.body().unwrap() else {
        panic!("expected a serialized native first result");
    };
    serde_json::from_str(&body).unwrap()
}

async fn exercise_retained_first_dispatch(
    agent: bool,
    replacement: Option<(&str, bool)>,
    snapshot: Option<&'static str>,
    retry_header: Option<&'static str>,
) {
    use panta_source::{
        ProviderFailure, RetainedFirstFailure, RetainedFirstOutcome, RetainedFirstResult,
        RetryDelay,
    };
    use std::{
        io::{BufRead, BufReader, Write},
        time::Duration,
    };
    let f = Fixture::new();
    fs::remove_dir_all(f.caller.profile.join("swiss-listing-access")).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = listener.local_addr().unwrap();
    let owner = Arc::new(Entries::default());
    let entry = open_first_search(&f, &owner, agent);
    let reviewed = owner
        .review_retained_first(&f.caller, entry, first_fields("synthetic engineer", true))
        .unwrap()
        .unwrap();
    let waiting = owner
        .confirm_retained_fixture(&f.caller, entry, reviewed.consent, endpoint)
        .unwrap();
    assert!(
        owner
            .confirm_retained_fixture(&f.caller, entry, reviewed.consent, endpoint)
            .is_err()
    );
    if let Some((terms, retain)) = replacement {
        let replaced = owner.review_retained_first(&f.caller, entry, first_fields(terms, retain));
        if retain {
            // Invalid input or the shared single in-flight admission refuses a new review.
            assert!(replaced.is_err());
        } else {
            assert!(replaced.unwrap().is_none());
        }
    }
    let keep_original_page = replacement.is_some();
    let (socket, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let socket = socket.into_std().unwrap();
    let (arrived, request) = tokio::sync::oneshot::channel();
    let (release, reply) = std::sync::mpsc::channel();
    let receiver = std::thread::spawn(move || {
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(&socket);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(
            line,
            "GET /api/v1/jobs?q=synthetic+engineer&limit=5&engagement=internship HTTP/1.1\r\n"
        );
        while line != "\r\n" {
            line.clear();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        }
        arrived.send(()).unwrap();
        reply.recv_timeout(Duration::from_secs(3)).unwrap();
        if keep_original_page {
            let body = r#"{"count":null,"page_count":2,"limit":5,"offset":0,"has_more":true,"next_offset":18,"snapshot_at":"SNAPSHOT_FIXTURE","query":"synthetic engineer","interpreted_terms":["synthetic","engineer"],"query_truncated":false,"jobs":[{"id":"native-original","title":"Synthetic role","source_enabled":true,"location_class":"physical_ch","employment_type":"Internship","job_url":"https://example.invalid/match","source_url":"https://example.invalid/match"},{"id":"native-unresolved","title":"Synthetic lead","source_enabled":true,"location_class":"physical_ch","job_url":"https://example.invalid/unresolved","source_url":"https://example.invalid/unresolved"}]}"#.replace("SNAPSHOT_FIXTURE", snapshot.unwrap_or("not recorded"));
            write!(&socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Request-ID: first-observed\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()).unwrap();
            (&socket).write_all(body.as_bytes()).unwrap();
            return;
        }
        if let Some(retry) = retry_header {
            write!(&socket, "HTTP/1.1 429 Too Many Requests\r\nRetry-After: {retry}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        } else {
            (&socket)
                .write_all(
                    b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
        }
    });
    tokio::time::timeout(Duration::from_secs(5), request)
        .await
        .unwrap()
        .unwrap();
    let selection = (reviewed.collection, reviewed.consent);
    let before = released_first_json(&owner, &f.caller, entry, selection);
    assert_eq!(before["result"]["status"], "unresolvedDebit");
    let wrong = (selection.0, Uuid::new_v4());
    assert!(owner.compute_first_result(&f.caller, entry, wrong).is_err());
    let wrong_caller = Caller {
        window: "other".into(),
        profile: f.caller.profile.clone(),
    };
    let wrong_reply = owner
        .compute_first_result(&f.caller, entry, selection)
        .unwrap();
    assert!(
        owner
            .release_first_result(&wrong_caller, entry, selection, wrong_reply)
            .is_err()
    );
    let wrong_reply = owner
        .compute_first_result(&f.caller, entry, selection)
        .unwrap();
    assert!(
        owner
            .release_first_result(&f.caller, entry, wrong, wrong_reply)
            .is_err()
    );
    // No other lookup supersedes this one before the held reply arrives.
    let stale = owner
        .compute_first_result(&f.caller, entry, selection)
        .unwrap();
    if !keep_original_page {
        owner.leave(&f.caller, entry).unwrap();
    }
    release.send(()).unwrap();
    assert_eq!(
        waiting.wait().await,
        panta_source::RetainedDispatchStatus::Settled
    );
    receiver.join().unwrap();
    assert!(
        owner
            .release_first_result(&f.caller, entry, selection, stale)
            .is_err()
    );
    if keep_original_page {
        let next = owner
            .review_retained_first(&f.caller, entry, first_fields("surveying", true))
            .unwrap()
            .unwrap();
        assert_ne!(next.consent, reviewed.consent);
        assert!(
            owner
                .dismiss_retained_first(&f.caller, entry, reviewed.consent)
                .is_err()
        );
        owner
            .dismiss_retained_first(&f.caller, entry, next.consent)
            .unwrap();
        owner.leave(&f.caller, entry).unwrap();
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    let cold = Entries::default();
    let handle = open_first_search(&f, &cold, agent);
    assert_eq!(cold.list(&f.caller, handle, || ()).unwrap().rows.len(), 1);
    let bytes = original_files(&f.caller.profile);
    let cold_reply = released_first_json(&cold, &f.caller, handle, selection);
    let independently_opened = Entries::default();
    let independent_handle = open_first_search(&f, &independently_opened, agent);
    assert_eq!(
        cold_reply,
        released_first_json(
            &independently_opened,
            &f.caller,
            independent_handle,
            selection
        )
    );
    assert_eq!(cold_reply["header"]["collection"], selection.0.to_string());
    assert_eq!(
        cold_reply["header"]["originalRead"],
        selection.1.to_string()
    );
    if keep_original_page {
        assert_eq!(cold_reply["result"]["status"], "page");
        assert_eq!(
            cold_reply["result"]["leads"][0]["listingId"],
            "native-original"
        );
        assert_eq!(
            cold_reply["result"]["unresolvedLeads"][0]["lead"]["listingId"],
            "native-unresolved"
        );
        assert_eq!(
            cold_reply["result"]["unresolvedLeads"][0]["reasons"][0],
            "engagement"
        );
        let ordinary_snapshot = crate::vacancies::source_time(snapshot);
        assert_eq!(
            cold_reply["result"]["snapshotAt"],
            serde_json::json!(ordinary_snapshot)
        );
        if snapshot == Some("2026-12-01T01:30:45.123+01:30") {
            assert_eq!(
                cold_reply["result"]["snapshotAt"],
                "2026-12-01T00:00:45.123Z"
            );
        }
        assert!(cold_reply["result"]["receivedAt"].is_string());
        assert!(cold_reply["result"]["observedMs"].is_string());
        let serialized = cold_reply.to_string();
        for forbidden in [
            "jobOpenKey",
            "openKey",
            "nextOffset",
            "nextPageUrl",
            "requestId",
        ] {
            assert!(!serialized.contains(forbidden));
        }
    } else {
        assert_eq!(cold_reply["result"]["status"], "responseFailure");
        let result = &cold_reply["result"];
        match retry_header {
            Some("10") => {
                let observed: i64 = result["observedMs"].as_str().unwrap().parse().unwrap();
                assert_eq!(result["reason"], "rateLimited");
                assert_eq!(
                    result["wait"],
                    serde_json::json!({
                        "kind": "until",
                        "deadlineMs": (observed + 10_001).to_string(),
                    })
                );
            }
            Some(_) => {
                assert_eq!(result["reason"], "rateLimited");
                assert_eq!(result["wait"], serde_json::json!({ "kind": "indefinite" }));
            }
            None => {
                assert_eq!(result["reason"], "invalidBrief");
                assert_eq!(result["wait"], serde_json::json!({ "kind": "none" }));
            }
        }
    }
    assert_eq!(original_files(&f.caller.profile), bytes);
    let original = cold.get(&f.caller, handle).unwrap();
    original
        .with_current(
            || true,
            |active| {
                let origin = active.pin_shelf()?;
                active.with_original_first_result(
                    &origin,
                    reviewed.collection,
                    reviewed.consent,
                    |result| {
                        if keep_original_page {
                            let RetainedFirstResult::Settled {
                                outcome: RetainedFirstOutcome::Page { page, .. },
                                ..
                            } = result
                            else {
                                panic!("expected the original retained page");
                            };
                            // Storage keeps the source's civil time and offset. The reply
                            // applies the same UTC presentation as the ordinary vacancy read.
                            assert_eq!(page.snapshot_at.as_deref(), snapshot);
                        } else {
                            let RetainedFirstResult::Settled {
                                observed,
                                outcome:
                                    RetainedFirstOutcome::Failure {
                                        failure:
                                            RetainedFirstFailure::Response { failure, retry_at },
                                        request_id: None,
                                    },
                            } = result
                            else {
                                panic!("expected the original receiver's recorded response");
                            };
                            let expected = match retry_header {
                                Some("10") => (
                                    ProviderFailure::RateLimited(RetryDelay::Seconds(10)),
                                    Some(observed + 10_001),
                                ),
                                Some(_) => (
                                    ProviderFailure::RateLimited(RetryDelay::Indefinite),
                                    Some(i64::MAX),
                                ),
                                None => (ProviderFailure::InvalidBrief, None),
                            };
                            assert_eq!((failure, retry_at), expected);
                        }
                        Ok(())
                    },
                )
            },
        )
        .unwrap();
    let stale = cold
        .compute_first_result(&f.caller, handle, selection)
        .unwrap();
    let moved = if agent {
        cold.transition(&f.caller, handle, Move::LeaveAgentView, |_, _| {
            Err(Unavailable)
        })
        .unwrap()
    } else {
        let parent = cold
            .transition(&f.caller, handle, Move::OpenAgent, check_session)
            .unwrap();
        cold.transition(
            &f.caller,
            Uuid::parse_str(&parent).unwrap(),
            Move::OpenSearch,
            |_, _| Err(Unavailable),
        )
        .unwrap()
    };
    let moved = Uuid::parse_str(&moved).unwrap();
    assert!(
        cold.release_first_result(&f.caller, moved, selection, stale)
            .is_err()
    );
    if agent {
        assert!(
            cold.compute_first_result(&f.caller, moved, selection)
                .is_err()
        );
    }
    let handle = open_first_search(&f, &cold, agent);
    let stale = cold
        .compute_first_result(&f.caller, handle, selection)
        .unwrap();
    let other = f.open(&cold, f.other);
    assert!(
        cold.release_first_result(&f.caller, other, selection, stale)
            .is_err()
    );
    assert!(
        cold.compute_first_result(&f.caller, other, selection)
            .is_err()
    );
    let handle = open_first_search(&f, &cold, agent);
    let stale = cold
        .compute_first_result(&f.caller, handle, selection)
        .unwrap();
    let returned = open_first_search(&f, &cold, agent);
    assert!(
        cold.release_first_result(&f.caller, returned, selection, stale)
            .is_err()
    );
    let stale = cold
        .compute_first_result(&f.caller, returned, selection)
        .unwrap();
    let goals = f.caller.profile.join("goals.sqlite3");
    Connection::open(&goals)
        .unwrap()
        .execute(
            "UPDATE goals SET title=?1 WHERE id=?2",
            params!["Changed after Check", f.first.to_string()],
        )
        .unwrap();
    assert!(
        cold.release_first_result(&f.caller, returned, selection, stale)
            .is_err()
    );
    let returned = open_first_search(&f, &cold, agent);
    let stale = cold
        .compute_first_result(&f.caller, returned, selection)
        .unwrap();
    let main = f
        .caller
        .profile
        .join("swiss-listing-access/request-budget-v3.sqlite3");
    let original_main = f._temp.path().join("original-history.sqlite3");
    fs::rename(&main, &original_main).unwrap();
    fs::copy(&original_main, &main).unwrap();
    assert_eq!(fs::read(&main).unwrap(), fs::read(&original_main).unwrap());
    assert!(
        cold.release_first_result(&f.caller, returned, selection, stale)
            .is_err()
    );
}

#[tokio::test]
async fn retained_first_refuses_changed_saved_content_and_physical_profile_without_a_charge() {
    for agent in [false, true] {
        for replace_profile in [false, true] {
            let f = Fixture::new();
            let profile = &f.caller.profile;
            fs::remove_dir_all(profile.join("swiss-listing-access")).unwrap();
            let receiver = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let endpoint = receiver.local_addr().unwrap();
            let owner = Arc::new(Entries::default());
            let entry = open_first_search(&f, &owner, agent);
            let review = owner
                .review_retained_first(&f.caller, entry, first_fields("research", true))
                .unwrap()
                .unwrap();
            let goals = profile.join("goals.sqlite3");
            if replace_profile {
                let previous = profile.with_extension("previous");
                fs::rename(profile, &previous).unwrap();
                fs::DirBuilder::new().mode(0o700).create(profile).unwrap();
                fs::copy(previous.join("goals.sqlite3"), goals).unwrap();
            } else {
                Connection::open(goals)
                    .unwrap()
                    .execute(
                        "UPDATE goals SET title=?1 WHERE id=?2",
                        params!["Changed goal", f.first.to_string()],
                    )
                    .unwrap();
            }
            let bytes = original_files(profile);
            assert!(
                owner
                    .confirm_retained_fixture(&f.caller, entry, review.consent, endpoint)
                    .is_err()
            );
            assert!(
                owner
                    .dismiss_retained_first(&f.caller, entry, review.consent)
                    .is_err()
            );
            assert_eq!(original_files(profile), bytes);
            assert!(!profile.join("swiss-listing-access").exists());
            assert!(
                tokio::time::timeout(std::time::Duration::from_millis(100), receiver.accept())
                    .await
                    .is_err()
            );
        }
    }
}

#[tokio::test]
async fn retained_first_teardown_before_the_worker_polls_records_only_withdrawal() {
    use panta_source::{RetainedFirstFailure, RetainedFirstOutcome, RetainedFirstResult};
    for agent in [false, true] {
        let f = Fixture::new();
        fs::remove_dir_all(f.caller.profile.join("swiss-listing-access")).unwrap();
        let receiver = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = receiver.local_addr().unwrap();
        let owner = Arc::new(Entries::default());
        let entry = open_first_search(&f, &owner, agent);
        let review = owner
            .review_retained_first(&f.caller, entry, first_fields("research", true))
            .unwrap()
            .unwrap();
        let other_window = Caller {
            window: "other".into(),
            profile: f.caller.profile.clone(),
        };
        assert!(
            owner
                .confirm_retained_fixture(&other_window, entry, review.consent, endpoint)
                .is_err()
        );
        let waiter = owner
            .confirm_retained_fixture(&f.caller, entry, review.consent, endpoint)
            .unwrap();
        // This current-thread runtime has not yielded to the detached worker.
        owner.teardown("main");
        assert_eq!(
            waiter.wait().await,
            panta_source::RetainedDispatchStatus::Settled
        );
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), receiver.accept())
                .await
                .is_err()
        );
        let cold = Entries::default();
        let reopened = open_first_search(&f, &cold, agent);
        let reply = released_first_json(
            &cold,
            &f.caller,
            reopened,
            (review.collection, review.consent),
        );
        assert_eq!(reply["result"]["status"], "withdrawn");
        assert!(reply["result"].get("leads").is_none());
        assert!(reply["result"].get("wait").is_none());
        let original = cold.get(&f.caller, reopened).unwrap();
        original
            .with_current(
                || true,
                |active| {
                    let origin = active.pin_shelf()?;
                    active.with_original_first_result(
                        &origin,
                        review.collection,
                        review.consent,
                        |result| {
                            assert!(matches!(
                                result,
                                RetainedFirstResult::Settled {
                                    outcome: RetainedFirstOutcome::Failure {
                                        failure: RetainedFirstFailure::Withdrawn,
                                        request_id: None,
                                    },
                                    ..
                                }
                            ));
                            Ok(())
                        },
                    )
                },
            )
            .unwrap();
    }
}

#[tokio::test]
async fn retained_first_lost_goal_evidence_before_poll_stays_uncertain_and_passively_visible() {
    for agent in [false, true] {
        let f = Fixture::new();
        fs::remove_dir_all(f.caller.profile.join("swiss-listing-access")).unwrap();
        let receiver = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let owner = Arc::new(Entries::default());
        let entry = open_first_search(&f, &owner, agent);
        let review = owner
            .review_retained_first(&f.caller, entry, first_fields("research", true))
            .unwrap()
            .unwrap();
        let waiting = owner
            .confirm_retained_fixture(
                &f.caller,
                entry,
                review.consent,
                receiver.local_addr().unwrap(),
            )
            .unwrap();
        Connection::open(f.caller.profile.join("goals.sqlite3"))
            .unwrap()
            .execute(
                "UPDATE goals SET title=?1 WHERE id=?2",
                params!["Changed before handoff", f.first.to_string()],
            )
            .unwrap();
        assert_eq!(
            waiting.wait().await,
            panta_source::RetainedDispatchStatus::Uncertain
        );
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), receiver.accept())
                .await
                .is_err()
        );
        let bytes = original_files(&f.caller.profile);
        let cold = Entries::default();
        let reopened = open_first_search(&f, &cold, agent);
        let reply = released_first_json(
            &cold,
            &f.caller,
            reopened,
            (review.collection, review.consent),
        );
        assert_eq!(reply["result"]["status"], "unresolvedDebit");
        assert!(reply["result"].get("leads").is_none());
        assert!(reply["result"].get("wait").is_none());
        assert_eq!(cold.list(&f.caller, reopened, || ()).unwrap().rows.len(), 1);
        let entry = cold.get(&f.caller, reopened).unwrap();
        entry
            .with_current(
                || true,
                |active| {
                    let origin = active.pin_shelf()?;
                    active.with_original_first_result(
                        &origin,
                        review.collection,
                        review.consent,
                        |result| {
                            assert!(matches!(
                                result,
                                panta_source::RetainedFirstResult::InFlight
                            ));
                            Ok(())
                        },
                    )
                },
            )
            .unwrap();
        assert_eq!(original_files(&f.caller.profile), bytes);
    }
}

#[test]
fn first_use_eligibility_distinguishes_an_ordinary_store_from_absence_and_partial_history() {
    for agent in [false, true] {
        let f = Fixture::new();
        let owner = Entries::default();
        let entry = open_first_search(&f, &owner, agent);
        let provider = f.caller.profile.join("swiss-listing-access");
        let probe = || {
            owner
                .compute_retained_eligibility(&f.caller, entry)
                .and_then(|pending| owner.release_retained_eligibility(&f.caller, entry, pending))
        };

        let ordinary = original_files(&f.caller.profile);
        assert_eq!(probe().unwrap(), RetainedEligibility::Ordinary);
        assert_eq!(original_files(&f.caller.profile), ordinary);
        fs::remove_dir_all(&provider).unwrap();
        let absent = original_files(&f.caller.profile);
        let reviewed = owner
            .review_retained_first(&f.caller, entry, first_fields("synthetic engineer", true))
            .unwrap()
            .unwrap();
        assert_eq!(probe().unwrap(), RetainedEligibility::Fresh);
        owner
            .dismiss_retained_first(&f.caller, entry, reviewed.consent)
            .unwrap();
        assert_eq!(original_files(&f.caller.profile), absent);
        assert!(!provider.exists());

        let pending = owner
            .compute_retained_eligibility(&f.caller, entry)
            .unwrap();
        fs::DirBuilder::new().mode(0o700).create(&provider).unwrap();
        assert!(probe().is_err());
        assert!(
            owner
                .release_retained_eligibility(&f.caller, entry, pending)
                .is_err()
        );
        assert_eq!(original_files(&f.caller.profile), absent);
        assert_eq!(fs::read_dir(&provider).unwrap().count(), 0);
    }
}

#[test]
fn retained_eligibility_refuses_a_replaced_goal_entry_and_history_even_if_restored() {
    for agent in [false, true] {
        let f = Fixture::new();
        let owner = Entries::default();
        let entry = open_first_search(&f, &owner, agent);
        let pending = owner
            .compute_retained_eligibility(&f.caller, entry)
            .unwrap();
        let replacement = open_first_search(&f, &owner, agent);
        assert!(
            owner
                .release_retained_eligibility(&f.caller, replacement, pending)
                .is_err()
        );

        let pending = owner
            .compute_retained_eligibility(&f.caller, replacement)
            .unwrap();
        let provider = f.caller.profile.join("swiss-listing-access");
        let moved = f._temp.path().join("moved-history");
        fs::rename(&provider, &moved).unwrap();
        fs::DirBuilder::new().mode(0o700).create(&provider).unwrap();
        fs::remove_dir(&provider).unwrap();
        fs::rename(&moved, &provider).unwrap();
        let before = original_files(&f.caller.profile);
        assert!(
            owner
                .release_retained_eligibility(&f.caller, replacement, pending)
                .is_err()
        );
        assert_eq!(original_files(&f.caller.profile), before);
    }
}
