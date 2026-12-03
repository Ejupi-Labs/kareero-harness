use std::{
    fs,
    sync::{Arc, Barrier},
    thread,
};

use kareero_lib::{
    goal_store::GoalStore,
    goals::{CreateGoalInput, ErrorCode, Field, normalize_input},
};
use rusqlite::Connection;

const ID_A: &str = "11111111-1111-4111-8111-111111111111";
const ID_B: &str = "22222222-2222-4222-8222-222222222222";

fn input(id: &str, title: &str, aim: Option<&str>) -> CreateGoalInput {
    CreateGoalInput {
        id: id.into(),
        title: title.into(),
        aim: aim.map(str::to_owned),
    }
}

#[test]
fn unicode_whitespace_and_boundaries_are_consistent() {
    let normalized = normalize_input(input(
        ID_A,
        "\u{a0}\u{85}Goal\u{a0}",
        Some("\u{a0}one\r\ntwo\rthree\u{85}"),
    ))
    .unwrap();
    assert_eq!(normalized.title, "Goal");
    assert_eq!(normalized.aim.as_deref(), Some("one\ntwo\nthree"));
    for value in ["\u{200b}", "\u{feff}"] {
        assert_eq!(
            normalize_input(input(ID_A, value, None)).unwrap().title,
            value
        );
    }
    assert_eq!(
        normalize_input(input(ID_A, "\u{a0}\u{85}", None))
            .unwrap_err()
            .field,
        Some(Field::Title)
    );
    assert_eq!(
        normalize_input(input(ID_A, "a\u{85}b", None))
            .unwrap_err()
            .field,
        Some(Field::Title)
    );
    assert!(normalize_input(input(ID_A, &"x".repeat(200), Some(&"x".repeat(2000)))).is_ok());
    assert!(normalize_input(input(ID_A, &"🧪".repeat(200), None)).is_ok());
    assert_eq!(
        normalize_input(input(ID_A, &"🧪".repeat(201), None))
            .unwrap_err()
            .field,
        Some(Field::Title)
    );
    assert_eq!(
        normalize_input(input(ID_A, &"x".repeat(201), None))
            .unwrap_err()
            .field,
        Some(Field::Title)
    );
    assert_eq!(
        normalize_input(input(ID_A, "a", Some(&"x".repeat(2001))))
            .unwrap_err()
            .field,
        Some(Field::Aim)
    );
    assert_eq!(
        normalize_input(input(ID_A, "a", Some("a\0b")))
            .unwrap_err()
            .field,
        Some(Field::Aim)
    );
    assert_eq!(
        normalize_input(input("11111111-1111-1111-8111-111111111111", "a", None))
            .unwrap_err()
            .field,
        Some(Field::Id)
    );
}

#[test]
fn validation_does_not_create_a_database() {
    let temp = tempfile::tempdir().unwrap();
    let store = GoalStore::new(temp.path());
    assert_eq!(
        store.create_goal(input(ID_A, " ", None)).unwrap_err().code,
        ErrorCode::Validation
    );
    assert!(!temp.path().join("goals.sqlite3").exists());
}

#[test]
fn save_reopen_replay_conflict_and_same_title_are_distinct() {
    let temp = tempfile::tempdir().unwrap();
    let store = GoalStore::new(temp.path());
    assert!(store.get_today().unwrap().recent_goal.is_none());
    let first = store
        .create_goal(input(ID_A, "  Goal  ", Some(" \r\n ")))
        .unwrap();
    assert_eq!(first.title, "Goal");
    assert_eq!(first.aim, None);
    assert_eq!(first.created_at.len(), 24);
    assert!(first.created_at.ends_with('Z'));
    let reopened = GoalStore::new(temp.path());
    assert_eq!(reopened.get_goal(ID_A).unwrap(), first);
    assert_eq!(
        reopened.create_goal(input(ID_A, "Goal", None)).unwrap(),
        first
    );
    assert_eq!(
        reopened
            .create_goal(input(ID_A, "Changed", None))
            .unwrap_err()
            .code,
        ErrorCode::RequestConflict
    );
    assert_eq!(
        reopened
            .create_goal(input(ID_A, "Goal", Some("Changed aim")))
            .unwrap_err()
            .code,
        ErrorCode::RequestConflict
    );
    let second = reopened
        .create_goal(input(ID_B, "Goal", Some("first\nsecond")))
        .unwrap();
    assert_ne!(first.id, second.id);
    assert_eq!(second.aim.as_deref(), Some("first\nsecond"));
    let db = Connection::open(temp.path().join("goals.sqlite3")).unwrap();
    let count: i64 = db
        .query_row("SELECT count(*) FROM goals", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 2);
}

#[test]
fn latest_uses_id_as_a_deterministic_tie_breaker() {
    let temp = tempfile::tempdir().unwrap();
    let store = GoalStore::new(temp.path());
    store.create_goal(input(ID_A, "A", None)).unwrap();
    store.create_goal(input(ID_B, "B", None)).unwrap();
    let db = Connection::open(temp.path().join("goals.sqlite3")).unwrap();
    db.execute(
        "UPDATE goals SET created_at = '2026-01-01T00:00:00.000Z'",
        [],
    )
    .unwrap();
    assert_eq!(store.get_today().unwrap().recent_goal.unwrap().id, ID_B);
}

#[test]
fn unknown_or_damaged_existing_store_is_not_replaced() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("goals.sqlite3");
    let contents = b"not a database";
    fs::write(&path, contents).unwrap();
    let store = GoalStore::new(temp.path());
    assert_eq!(
        store.get_today().unwrap_err().code,
        ErrorCode::StoreUnavailable
    );
    assert_eq!(fs::read(path).unwrap(), contents);
    let other = tempfile::tempdir().unwrap();
    let other_path = other.path().join("goals.sqlite3");
    let other_db = Connection::open(&other_path).unwrap();
    other_db
        .execute_batch("CREATE TABLE unrelated(value TEXT); INSERT INTO unrelated VALUES ('kept');")
        .unwrap();
    drop(other_db);
    let before = fs::read(&other_path).unwrap();
    assert_eq!(
        GoalStore::new(other.path()).get_today().unwrap_err().code,
        ErrorCode::StoreUnavailable
    );
    assert_eq!(fs::read(&other_path).unwrap(), before);
    let other_db = Connection::open(&other_path).unwrap();
    let value: String = other_db
        .query_row("SELECT value FROM unrelated", [], |row| row.get(0))
        .unwrap();
    assert_eq!(value, "kept");
    let future = tempfile::tempdir().unwrap();
    let future_store = GoalStore::new(future.path());
    let saved = future_store.create_goal(input(ID_A, "Kept", None)).unwrap();
    let db = Connection::open(future.path().join("goals.sqlite3")).unwrap();
    db.pragma_update(None, "user_version", 2).unwrap();
    assert_eq!(
        future_store.get_today().unwrap_err().code,
        ErrorCode::StoreUnavailable
    );
    let stored: String = db
        .query_row("SELECT title FROM goals WHERE id=?1", [&saved.id], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(stored, "Kept");
}

#[test]
fn interrupted_empty_version_zero_initialization_can_resume() {
    for create_header in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("goals.sqlite3");
        if create_header {
            let db = Connection::open(&path).unwrap();
            db.pragma_update(None, "user_version", 0).unwrap();
        } else {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .unwrap();
            assert_eq!(fs::metadata(&path).unwrap().len(), 0);
        }
        let store = GoalStore::new(temp.path());
        assert!(store.get_today().unwrap().recent_goal.is_none());
        let saved = store.create_goal(input(ID_A, "Goal", None)).unwrap();
        assert_eq!(GoalStore::new(temp.path()).get_goal(ID_A).unwrap(), saved);
        let db = Connection::open(path).unwrap();
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 1);
    }
}

#[test]
fn concurrent_first_open_initializes_one_store() {
    let temp = tempfile::tempdir().unwrap();
    let store = GoalStore::new(temp.path());
    let start = Arc::new(Barrier::new(3));
    let workers: Vec<_> = (0..2)
        .map(|_| {
            let store = store.clone();
            let start = Arc::clone(&start);
            thread::spawn(move || {
                start.wait();
                store.get_today()
            })
        })
        .collect();
    start.wait();
    for worker in workers {
        assert!(worker.join().unwrap().unwrap().recent_goal.is_none());
    }
    let db = Connection::open(temp.path().join("goals.sqlite3")).unwrap();
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 1);
}

#[test]
fn version_zero_store_with_prior_schema_is_not_reinitialized() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("goals.sqlite3");
    let db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE prior(value TEXT); DROP TABLE prior; VACUUM;")
        .unwrap();
    let schema_version: i64 = db
        .query_row("PRAGMA schema_version", [], |row| row.get(0))
        .unwrap();
    assert_ne!(schema_version, 0);
    drop(db);
    let before = fs::read(&path).unwrap();
    assert_eq!(
        GoalStore::new(temp.path()).get_today().unwrap_err().code,
        ErrorCode::StoreUnavailable
    );
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn writer_contention_reports_no_write_and_retry_is_safe() {
    let temp = tempfile::tempdir().unwrap();
    let store = GoalStore::new(temp.path());
    store.get_today().unwrap();
    let blocker = Connection::open(temp.path().join("goals.sqlite3")).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(
        store
            .create_goal(input(ID_A, "Goal", None))
            .unwrap_err()
            .code,
        ErrorCode::SaveNotWritten
    );
    blocker.execute_batch("ROLLBACK").unwrap();
    assert_eq!(
        store.create_goal(input(ID_A, "Goal", None)).unwrap().id,
        ID_A
    );
    let count: i64 = blocker
        .query_row("SELECT count(*) FROM goals", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn concurrent_replay_returns_one_identical_row() {
    let temp = tempfile::tempdir().unwrap();
    let store = GoalStore::new(temp.path());
    store.get_today().unwrap();
    let start = Arc::new(Barrier::new(3));
    let workers: Vec<_> = (0..2)
        .map(|_| {
            let store = store.clone();
            let start = Arc::clone(&start);
            thread::spawn(move || {
                start.wait();
                store.create_goal(input(ID_A, "Goal", Some("Aim")))
            })
        })
        .collect();
    start.wait();
    let results: Vec<_> = workers
        .into_iter()
        .map(|worker| worker.join().unwrap().unwrap())
        .collect();
    assert_eq!(results[0], results[1]);
    let db = Connection::open(temp.path().join("goals.sqlite3")).unwrap();
    let count: i64 = db
        .query_row("SELECT count(*) FROM goals", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn saved_goal_pages_are_read_only_ordered_and_reject_stale_anchor() {
    let temp = tempfile::tempdir().unwrap();
    let store = GoalStore::new(temp.path());
    let empty = store.list_saved_goals(None).unwrap();
    assert!(empty.goals.is_empty());
    assert!(!temp.path().join("goals.sqlite3").exists());
    for i in 1..=21 {
        let id = format!("{i:08x}-1111-4111-8111-111111111111");
        store
            .create_goal(input(&id, &format!("Goal {i}"), Some("saved aim")))
            .unwrap();
    }
    let first = store.list_saved_goals(None).unwrap();
    assert_eq!(first.goals.len(), 20);
    let anchor = first.next_goal_id.unwrap();
    assert_eq!(first.goals.last().unwrap().id, anchor);
    let second = store.list_saved_goals(Some(&anchor)).unwrap();
    assert_eq!(second.goals.len(), 1);
    assert!(second.next_goal_id.is_none());
    assert!(!first.goals.iter().any(|g| g.id == second.goals[0].id));
    assert_eq!(
        store.get_today().unwrap().recent_goal.unwrap().id,
        first.goals[0].id
    );
    assert_eq!(
        store.get_goal(&second.goals[0].id).unwrap().aim.as_deref(),
        Some("saved aim")
    );
    assert_eq!(
        store
            .list_saved_goals(Some("eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee"))
            .unwrap_err()
            .code,
        ErrorCode::GoalNotFound
    );
}

#[test]
fn saved_goal_picker_does_not_infer_empty_from_orphan_sidecars() {
    for suffix in ["-journal", "-wal", "-shm"] {
        let temp = tempfile::tempdir().unwrap();
        let side = temp.path().join(format!("goals.sqlite3{suffix}"));
        fs::write(&side, b"owned evidence").unwrap();
        let store = GoalStore::new(temp.path());
        assert_eq!(
            store.list_saved_goals(None).unwrap_err().code,
            ErrorCode::StoreUnavailable
        );
        assert_eq!(fs::read(side).unwrap(), b"owned evidence");
        assert!(!temp.path().join("goals.sqlite3").exists());
    }
}

#[test]
fn existing_goal_authority_never_initializes_or_accepts_extra_schema() {
    let temp = tempfile::tempdir().unwrap();
    let store = GoalStore::new(temp.path());
    assert_eq!(
        store.get_existing_goal(ID_A).unwrap_err().code,
        ErrorCode::GoalNotFound
    );
    assert!(!temp.path().join("goals.sqlite3").exists());
    store.create_goal(input(ID_A, "Goal", None)).unwrap();
    let db = Connection::open(temp.path().join("goals.sqlite3")).unwrap();
    db.execute("CREATE TABLE sqliteXhidden(v TEXT)", [])
        .unwrap();
    drop(db);
    assert_eq!(
        store.get_existing_goal(ID_A).unwrap_err().code,
        ErrorCode::StoreUnavailable
    );
}
#[cfg(unix)]
#[test]
fn existing_goal_authority_rejects_a_linked_leaf_without_creating_data() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let target = other.path().join("goals.sqlite3");
    fs::write(&target, b"owned evidence").unwrap();
    symlink(&target, temp.path().join("goals.sqlite3")).unwrap();
    assert_eq!(
        GoalStore::new(temp.path())
            .get_existing_goal(ID_A)
            .unwrap_err()
            .code,
        ErrorCode::StoreUnavailable
    );
    assert_eq!(fs::read(target).unwrap(), b"owned evidence");
}
