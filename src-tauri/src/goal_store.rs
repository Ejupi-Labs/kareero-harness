use std::{
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use time::{OffsetDateTime, format_description::BorrowedFormatItem, macros::format_description};

use crate::goals::{
    CreateGoalInput, ErrorCode, Goal, GoalError, GoalSummary, SavedGoalPage, Today,
    normalize_input, validate_id,
};

pub(crate) const SCHEMA: &str = "CREATE TABLE goals (id TEXT PRIMARY KEY NOT NULL, title TEXT NOT NULL, aim TEXT, created_at TEXT NOT NULL)";
const TIMESTAMP: &[BorrowedFormatItem<'_>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");
const BUSY_TIMEOUT: Duration = Duration::from_millis(500);
// Cover first creation and all local opens so a create_new descriptor cannot
// close after a different thread has opened the same goal database in SQLite.
static OPENING: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone)]
pub struct GoalStore {
    directory: PathBuf,
}

impl GoalStore {
    pub fn new(directory: impl AsRef<Path>) -> Self {
        Self {
            directory: directory.as_ref().to_owned(),
        }
    }

    pub(crate) fn connection(&self) -> Result<Connection, GoalError> {
        let unavailable = || GoalError::code(ErrorCode::StoreUnavailable);
        let opening = OPENING.lock().map_err(|_| unavailable())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true).mode(0o700);
            builder.create(&self.directory).map_err(|_| unavailable())?;
        }
        #[cfg(not(unix))]
        fs::create_dir_all(&self.directory).map_err(|_| unavailable())?;

        let path = self.directory.join("goals.sqlite3");
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(file) => drop(file),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
            Err(_) => return Err(unavailable()),
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_URI;
        let mut db = Connection::open_with_flags(&path, flags).map_err(|_| unavailable())?;
        drop(opening);
        db.busy_timeout(BUSY_TIMEOUT).map_err(|_| unavailable())?;
        let check: String = db
            .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
            .map_err(|_| unavailable())?;
        if check != "ok" {
            return Err(unavailable());
        }
        // Do not change an unknown store's persistent journal mode while inspecting it.
        let journal: String = db
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .map_err(|_| unavailable())?;
        if !journal.eq_ignore_ascii_case("delete") {
            return Err(unavailable());
        }
        db.pragma_update(None, "synchronous", "EXTRA")
            .map_err(|_| unavailable())?;
        let synchronous: i64 = db
            .query_row("PRAGMA synchronous", [], |row| row.get(0))
            .map_err(|_| unavailable())?;
        if synchronous != 3 {
            return Err(unavailable());
        }
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|_| unavailable())?;
        if version == 0 {
            let transaction = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|_| unavailable())?;
            // Another first opener may have completed initialization while this one waited.
            let current: i64 = transaction
                .query_row("PRAGMA user_version", [], |row| row.get(0))
                .map_err(|_| unavailable())?;
            match current {
                0 => {
                    if !is_pristine_empty(&transaction)? {
                        return Err(unavailable());
                    }
                    transaction.execute(SCHEMA, []).map_err(|_| unavailable())?;
                    transaction
                        .pragma_update(None, "user_version", 1)
                        .map_err(|_| unavailable())?;
                    transaction.commit().map_err(|_| unavailable())?;
                }
                1 => {
                    validate_schema(&transaction)?;
                    transaction.rollback().map_err(|_| unavailable())?;
                }
                _ => return Err(unavailable()),
            }
        } else if version != 1 {
            return Err(unavailable());
        }
        validate_schema(&db)?;
        Ok(db)
    }

    pub fn get_today(&self) -> Result<Today, GoalError> {
        let db = self.connection()?;
        let goal = db.query_row("SELECT id,title,aim,created_at FROM goals ORDER BY created_at DESC,id DESC LIMIT 1", [], read_goal)
            .optional().map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?;
        Ok(Today {
            recent_goal: goal.map(GoalSummary::from),
        })
    }

    fn existing_connection(
        &self,
    ) -> Result<Option<(Connection, crate::store_file::StoreFile)>, GoalError> {
        let unavailable = || GoalError::code(ErrorCode::StoreUnavailable);
        let opening = OPENING.lock().map_err(|_| unavailable())?;
        if !crate::store_file::directory_exists(&self.directory).map_err(|_| unavailable())? {
            return Ok(None);
        }
        let path = self.directory.join("goals.sqlite3");
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                for suffix in ["-journal", "-wal", "-shm"] {
                    let mut name = path.as_os_str().to_os_string();
                    name.push(suffix);
                    match fs::symlink_metadata(PathBuf::from(name)) {
                        Err(error) if error.kind() == ErrorKind::NotFound => (),
                        _ => return Err(unavailable()),
                    }
                }
                match fs::symlink_metadata(&path) {
                    Err(error) if error.kind() == ErrorKind::NotFound => (),
                    _ => return Err(unavailable()),
                }
                return Ok(None);
            }
            Ok(m) if m.file_type().is_file() && !m.file_type().is_symlink() => (),
            _ => return Err(unavailable()),
        }
        let binding = crate::store_file::StoreFile::bind(&self.directory, "goals.sqlite3", false)
            .map_err(|_| unavailable())?;
        #[cfg(windows)]
        binding.rollback_header(false).map_err(|_| unavailable())?;
        let db = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| unavailable())?;
        drop(opening);
        #[cfg(unix)]
        binding
            .rollback_header(&db, false)
            .map_err(|_| unavailable())?;
        db.busy_timeout(BUSY_TIMEOUT).map_err(|_| unavailable())?;
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| unavailable())?;
        let check: String = db
            .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
            .map_err(|_| unavailable())?;
        let journal: String = db
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .map_err(|_| unavailable())?;
        if version != 1 || check != "ok" || !journal.eq_ignore_ascii_case("delete") {
            return Err(unavailable());
        }
        validate_schema(&db)?;
        let mut stmt = db
            .prepare("SELECT type,name,sql FROM sqlite_schema ORDER BY name")
            .map_err(|_| unavailable())?;
        let objects: Vec<(String, String, Option<String>)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .map_err(|_| unavailable())?
            .collect::<Result<_, _>>()
            .map_err(|_| unavailable())?;
        if objects
            != vec![
                (
                    "table".to_owned(),
                    "goals".to_owned(),
                    Some(SCHEMA.to_owned()),
                ),
                (
                    "index".to_owned(),
                    "sqlite_autoindex_goals_1".to_owned(),
                    None,
                ),
            ]
        {
            return Err(unavailable());
        }
        drop(stmt);
        binding.recheck().map_err(|_| unavailable())?;
        Ok(Some((db, binding)))
    }

    pub fn get_existing_goal(&self, id: &str) -> Result<Goal, GoalError> {
        validate_id(id)?;
        let (db, binding) = self
            .existing_connection()?
            .ok_or_else(|| GoalError::code(ErrorCode::GoalNotFound))?;
        let result = db
            .query_row(
                "SELECT id,title,aim,created_at FROM goals WHERE id=?1",
                [id],
                read_goal,
            )
            .optional()
            .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?;
        binding
            .recheck()
            .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?;
        result.ok_or_else(|| GoalError::code(ErrorCode::GoalNotFound))
    }

    /// Draft eligibility must not read through an unsettled rollback journal.
    pub(crate) fn with_draft_goal<T, E>(
        &self,
        id: &str,
        action: impl FnOnce(Goal) -> Result<T, E>,
        map_error: impl Fn(GoalError) -> E,
    ) -> Result<T, E> {
        use crate::career_document_db::check_read_snapshot;
        validate_id(id).map_err(&map_error)?;
        let unavailable = || map_error(GoalError::code(ErrorCode::StoreUnavailable));
        let (mut db, binding) = self
            .existing_connection()
            .map_err(&map_error)?
            .ok_or_else(|| map_error(GoalError::code(ErrorCode::GoalNotFound)))?;
        let check = || {
            check_read_snapshot(&binding, &self.directory, "goals.sqlite3")
                .map_err(|_| unavailable())
        };
        check()?;
        let tx = db.transaction().map_err(|_| unavailable())?;
        let goal = tx
            .query_row(
                "SELECT id,title,aim,created_at FROM goals WHERE id=?1",
                [id],
                read_goal,
            )
            .optional()
            .map_err(|_| unavailable())?
            .ok_or_else(|| map_error(GoalError::code(ErrorCode::GoalNotFound)))?;
        check()?;
        action(goal)
    }

    /// Lend only the bounded summaries needed by one campaign activity response.
    /// Keep the original goal snapshot through projection and final custody checks.
    pub(crate) fn with_activity_goal_summaries<T, E>(
        &self,
        ids: &[String],
        action: impl FnOnce(Vec<GoalSummary>) -> Result<T, E>,
        map_error: impl Fn(GoalError) -> E,
    ) -> Result<T, E> {
        use crate::career_document_db::check_read_snapshot;
        let unavailable = || map_error(GoalError::code(ErrorCode::StoreUnavailable));
        if ids.is_empty() || ids.len() > 20 {
            return Err(unavailable());
        }
        let (mut db, owner) = self
            .existing_connection()
            .map_err(&map_error)?
            .ok_or_else(&unavailable)?;
        let check = || {
            check_read_snapshot(&owner, &self.directory, "goals.sqlite3").map_err(|_| unavailable())
        };
        check()?;
        let tx = db.transaction().map_err(|_| unavailable())?;
        let summaries = {
            let mut query = tx.prepare(
                "SELECT id,CASE WHEN length(CAST(title AS BLOB)) BETWEEN 1 AND 800 THEN title END,
                        CASE WHEN length(CAST(created_at AS BLOB)) BETWEEN 20 AND 30 THEN created_at END
                 FROM goals WHERE id=?1",
            ).map_err(|_| unavailable())?;
            let mut summaries = Vec::with_capacity(ids.len());
            for id in ids {
                validate_id(id).map_err(&map_error)?;
                let summary = query
                    .query_row([id], |row| {
                        Ok(GoalSummary {
                            id: row.get(0)?,
                            title: row.get(1)?,
                            created_at: row.get(2)?,
                        })
                    })
                    .optional()
                    .map_err(|_| unavailable())?
                    .ok_or_else(|| map_error(GoalError::code(ErrorCode::GoalNotFound)))?;
                let normalized = normalize_input(CreateGoalInput {
                    id: summary.id.clone(),
                    title: summary.title.clone(),
                    aim: None,
                })
                .map_err(&map_error)?;
                let date = &summary.created_at;
                let calendar =
                    OffsetDateTime::parse(date, &time::format_description::well_known::Rfc3339);
                if summary.id != *id
                    || summary.title != normalized.title
                    || date.as_bytes().get(10) != Some(&b'T')
                    || !date.ends_with('Z')
                    || !date.get(17..19).is_some_and(|seconds| seconds <= "59")
                    || !calendar.is_ok_and(|at| at.unix_timestamp() >= 0)
                {
                    return Err(unavailable());
                }
                summaries.push(summary);
            }
            summaries
        };
        check()?;
        let result = action(summaries)?;
        check()?;
        tx.commit().map_err(|_| unavailable())?;
        check()?;
        Ok(result)
    }

    pub(crate) fn require_draft_goal(&self, id: &str) -> Result<(), GoalError> {
        self.with_draft_goal(id, |_| Ok(()), |error| error)
    }

    /// Page existing rows without creating or changing the goal store.
    pub fn list_saved_goals(
        &self,
        after_goal_id: Option<&str>,
    ) -> Result<SavedGoalPage, GoalError> {
        if let Some(id) = after_goal_id {
            validate_id(id)?;
        }
        let unavailable = || GoalError::code(ErrorCode::StoreUnavailable);
        let Some((db, binding)) = self.existing_connection()? else {
            return if after_goal_id.is_none() {
                Ok(SavedGoalPage {
                    goals: Vec::new(),
                    next_goal_id: None,
                })
            } else {
                Err(GoalError::code(ErrorCode::GoalNotFound))
            };
        };
        let anchor: Option<(String, String)> = if let Some(id) = after_goal_id {
            let anchor = db
                .query_row("SELECT created_at,id FROM goals WHERE id=?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()
                .map_err(|_| unavailable())?;
            binding.recheck().map_err(|_| unavailable())?;
            Some(anchor.ok_or_else(|| GoalError::code(ErrorCode::GoalNotFound))?)
        } else {
            None
        };
        let mut stmt = db.prepare("SELECT id,title,aim,created_at FROM goals WHERE (?1 IS NULL OR created_at < ?1 OR (created_at = ?1 AND id < ?2)) ORDER BY created_at DESC,id DESC LIMIT 21").map_err(|_| unavailable())?;
        let mut goals: Vec<GoalSummary> = stmt
            .query_map(
                params![anchor.as_ref().map(|a| &a.0), anchor.as_ref().map(|a| &a.1)],
                read_goal,
            )
            .map_err(|_| unavailable())?
            .map(|row| row.map(GoalSummary::from))
            .collect::<Result<_, _>>()
            .map_err(|_| unavailable())?;
        let next_goal_id = if goals.len() > 20 {
            goals.truncate(20);
            goals.last().map(|g| g.id.clone())
        } else {
            None
        };
        binding.recheck().map_err(|_| unavailable())?;
        Ok(SavedGoalPage {
            goals,
            next_goal_id,
        })
    }

    pub fn get_goal(&self, id: &str) -> Result<Goal, GoalError> {
        validate_id(id)?;
        let db = self.connection()?;
        db.query_row(
            "SELECT id,title,aim,created_at FROM goals WHERE id=?1",
            [id],
            read_goal,
        )
        .optional()
        .map_err(|_| GoalError::code(ErrorCode::StoreUnavailable))?
        .ok_or_else(|| GoalError::code(ErrorCode::GoalNotFound))
    }

    pub fn create_goal(&self, input: CreateGoalInput) -> Result<Goal, GoalError> {
        self.create_with_hooks(input, || false, || false)
    }

    fn create_with_hooks(
        &self,
        input: CreateGoalInput,
        fail_before_commit: impl FnOnce() -> bool,
        lose_ack: impl FnOnce() -> bool,
    ) -> Result<Goal, GoalError> {
        let input = normalize_input(input)?;
        let no_write = || GoalError::code(ErrorCode::SaveNotWritten);
        let unknown = || GoalError::code(ErrorCode::SaveOutcomeUnknown);
        let mut db = self.connection().map_err(|_| no_write())?;
        let transaction = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| no_write())?;
        let existing = match transaction
            .query_row(
                "SELECT id,title,aim,created_at FROM goals WHERE id=?1",
                [&input.id],
                read_goal,
            )
            .optional()
        {
            Ok(row) => row,
            Err(_) => {
                return Err(if transaction.rollback().is_ok() {
                    no_write()
                } else {
                    unknown()
                });
            }
        };
        if let Some(goal) = existing {
            let same = goal.title == input.title && goal.aim == input.aim;
            if transaction.rollback().is_err() {
                return Err(unknown());
            }
            return if same {
                Ok(goal)
            } else {
                Err(GoalError::code(ErrorCode::RequestConflict))
            };
        }
        let goal = match insert_new_goal(&transaction, &input) {
            Ok(goal) => goal,
            Err(_) => {
                return Err(if transaction.rollback().is_ok() {
                    no_write()
                } else {
                    unknown()
                });
            }
        };
        if fail_before_commit() {
            return Err(if transaction.rollback().is_ok() {
                no_write()
            } else {
                unknown()
            });
        }
        transaction.commit().map_err(|_| unknown())?;
        if lose_ack() { Err(unknown()) } else { Ok(goal) }
    }
}

pub(crate) fn insert_new_goal(db: &Connection, input: &CreateGoalInput) -> Result<Goal, GoalError> {
    let no_write = || GoalError::code(ErrorCode::SaveNotWritten);
    let created_at = OffsetDateTime::now_utc()
        .format(TIMESTAMP)
        .map_err(|_| no_write())?;
    db.execute(
        "INSERT INTO main.goals(id,title,aim,created_at) VALUES (?1,?2,?3,?4)",
        params![input.id, input.title, input.aim, created_at],
    )
    .map_err(|_| no_write())?;
    Ok(Goal {
        id: input.id.clone(),
        title: input.title.clone(),
        aim: input.aim.clone(),
        created_at,
    })
}

pub(crate) fn read_goal(row: &rusqlite::Row<'_>) -> rusqlite::Result<Goal> {
    Ok(Goal {
        id: row.get(0)?,
        title: row.get(1)?,
        aim: row.get(2)?,
        created_at: row.get(3)?,
    })
}

pub(crate) fn validate_schema(db: &Connection) -> Result<(), GoalError> {
    let unavailable = || GoalError::code(ErrorCode::StoreUnavailable);
    let schema: Option<String> = db
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = 'goals'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| unavailable())?;
    let objects: i64 = db.query_row("SELECT count(*) FROM sqlite_schema WHERE type IN ('table','view','trigger','index') AND name NOT LIKE 'sqlite_%'", [], |row| row.get(0)).map_err(|_| unavailable())?;
    if schema.as_deref() != Some(SCHEMA) || objects != 1 {
        return Err(unavailable());
    }
    Ok(())
}

fn is_pristine_empty(db: &Connection) -> Result<bool, GoalError> {
    let unavailable = || GoalError::code(ErrorCode::StoreUnavailable);
    let objects: i64 = db
        .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))
        .map_err(|_| unavailable())?;
    let schema_version: i64 = db
        .query_row("PRAGMA schema_version", [], |row| row.get(0))
        .map_err(|_| unavailable())?;
    let application_id: i64 = db
        .query_row("PRAGMA application_id", [], |row| row.get(0))
        .map_err(|_| unavailable())?;
    let pages: i64 = db
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .map_err(|_| unavailable())?;
    let free_pages: i64 = db
        .query_row("PRAGMA freelist_count", [], |row| row.get(0))
        .map_err(|_| unavailable())?;
    Ok(objects == 0 && schema_version == 0 && application_id == 0 && pages <= 1 && free_pages == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    #[ignore = "child-only independent goal writer"]
    fn independent_goal_writer_probe() {
        let path = std::env::var_os("KAREERO_GOAL_LOCK_PROBE").expect("owned child path");
        let db = Connection::open(path).unwrap();
        db.busy_timeout(Duration::from_millis(100)).unwrap();
        let error = db.execute_batch("BEGIN IMMEDIATE").unwrap_err();
        assert!(
            matches!(error, rusqlite::Error::SqliteFailure(code, _) if code.code == rusqlite::ErrorCode::DatabaseBusy || code.code == rusqlite::ErrorCode::DatabaseLocked)
        );
    }

    #[cfg(unix)]
    #[test]
    fn existing_goal_read_does_not_release_local_goal_writer_lock() {
        let temp = tempfile::tempdir().unwrap();
        let store = GoalStore::new(temp.path());
        let input = CreateGoalInput {
            id: "9a468e69-4375-44e4-95e8-e0dfe2a8225c".into(),
            title: "Goal".into(),
            aim: None,
        };
        store.create_goal(input.clone()).unwrap();
        let path = temp.path().join("goals.sqlite3");
        let writer = Connection::open(&path).unwrap();
        writer.execute_batch("BEGIN IMMEDIATE").unwrap();
        assert_eq!(store.get_existing_goal(&input.id).unwrap().id, input.id);
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "goal_store::tests::independent_goal_writer_probe",
                "--ignored",
            ])
            .env("KAREERO_GOAL_LOCK_PROBE", &path)
            .output()
            .unwrap();
        assert!(result.status.success());
        assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed; 0 failed"));
        writer.execute_batch("ROLLBACK").unwrap();
    }

    #[test]
    fn existing_goal_authority_refuses_hardlinks_and_wal_without_sidecars() {
        let temp = tempfile::tempdir().unwrap();
        let origin = temp.path().join("origin");
        let profile = temp.path().join("profile");
        std::fs::create_dir(&origin).unwrap();
        std::fs::create_dir(&profile).unwrap();
        let store = GoalStore::new(&origin);
        let input = CreateGoalInput {
            id: "9a468e69-4375-44e4-95e8-e0dfe2a8225c".into(),
            title: "Goal".into(),
            aim: None,
        };
        store.create_goal(input.clone()).unwrap();
        let path = origin.join("goals.sqlite3");
        let link = profile.join("goals.sqlite3");
        std::fs::hard_link(&path, &link).unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(
            GoalStore::new(&profile)
                .get_existing_goal(&input.id)
                .is_err()
        );
        assert_eq!(before, std::fs::read(&path).unwrap());
        std::fs::remove_file(link).unwrap();
        let db = Connection::open(&path).unwrap();
        assert_eq!(
            db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0))
                .unwrap()
                .to_lowercase(),
            "wal"
        );
        drop(db);
        let before = std::fs::read(&path).unwrap();
        assert!(!origin.join("goals.sqlite3-wal").exists());
        assert!(!origin.join("goals.sqlite3-shm").exists());
        assert!(store.get_existing_goal(&input.id).is_err());
        assert!(store.list_saved_goals(None).is_err());
        assert_eq!(before, std::fs::read(path).unwrap());
        assert!(!origin.join("goals.sqlite3-wal").exists());
        assert!(!origin.join("goals.sqlite3-shm").exists());
    }

    #[test]
    fn every_open_uses_required_durable_settings() {
        let temp = tempfile::tempdir().unwrap();
        let store = GoalStore::new(temp.path());
        for _ in 0..2 {
            let db = store.connection().unwrap();
            let journal: String = db
                .query_row("PRAGMA journal_mode", [], |row| row.get(0))
                .unwrap();
            let synchronous: i64 = db
                .query_row("PRAGMA synchronous", [], |row| row.get(0))
                .unwrap();
            let version: i64 = db
                .query_row("PRAGMA user_version", [], |row| row.get(0))
                .unwrap();
            assert_eq!(journal, "delete");
            assert_eq!(synchronous, 3);
            assert_eq!(version, 1);
        }
    }

    #[test]
    fn lost_ack_after_commit_replays_original_row() {
        let temp = tempfile::tempdir().unwrap();
        let store = GoalStore::new(temp.path());
        let input = CreateGoalInput {
            id: "9a468e69-4375-44e4-95e8-e0dfe2a8225c".into(),
            title: "Goal".into(),
            aim: Some("First\r\nSecond".into()),
        };
        let error = store
            .create_with_hooks(input.clone(), || false, || true)
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::SaveOutcomeUnknown);
        let committed = store.get_goal(&input.id).unwrap();
        let replayed = store.create_goal(input).unwrap();
        assert_eq!(committed, replayed);
        let count: i64 = store
            .connection()
            .unwrap()
            .query_row("SELECT count(*) FROM goals", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn injected_failure_before_commit_rolls_back_and_retry_succeeds() {
        let temp = tempfile::tempdir().unwrap();
        let store = GoalStore::new(temp.path());
        let input = CreateGoalInput {
            id: "9a468e69-4375-44e4-95e8-e0dfe2a8225c".into(),
            title: "Goal".into(),
            aim: None,
        };
        let error = store
            .create_with_hooks(input.clone(), || true, || false)
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::SaveNotWritten);
        assert_eq!(
            store.get_goal(&input.id).unwrap_err().code,
            ErrorCode::GoalNotFound
        );
        assert_eq!(store.create_goal(input.clone()).unwrap().id, input.id);
    }
}
