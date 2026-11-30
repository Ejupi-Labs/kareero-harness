use std::{
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use time::{OffsetDateTime, format_description::BorrowedFormatItem, macros::format_description};

use crate::goals::{
    CreateGoalInput, ErrorCode, Goal, GoalError, GoalSummary, Today, normalize_input, validate_id,
};

const SCHEMA: &str = "CREATE TABLE goals (id TEXT PRIMARY KEY NOT NULL, title TEXT NOT NULL, aim TEXT, created_at TEXT NOT NULL)";
const TIMESTAMP: &[BorrowedFormatItem<'_>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");
const BUSY_TIMEOUT: Duration = Duration::from_millis(500);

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

    fn connection(&self) -> Result<Connection, GoalError> {
        let unavailable = || GoalError::code(ErrorCode::StoreUnavailable);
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
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let mut db = Connection::open_with_flags(&path, flags).map_err(|_| unavailable())?;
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
        let created_at = match OffsetDateTime::now_utc().format(TIMESTAMP) {
            Ok(value) => value,
            Err(_) => {
                return Err(if transaction.rollback().is_ok() {
                    no_write()
                } else {
                    unknown()
                });
            }
        };
        let inserted = transaction.execute(
            "INSERT INTO goals(id,title,aim,created_at) VALUES (?1,?2,?3,?4)",
            params![input.id, input.title, input.aim, created_at],
        );
        if inserted.is_err() {
            return Err(if transaction.rollback().is_ok() {
                no_write()
            } else {
                unknown()
            });
        }
        if fail_before_commit() {
            return Err(if transaction.rollback().is_ok() {
                no_write()
            } else {
                unknown()
            });
        }
        let goal = Goal {
            id: input.id,
            title: input.title,
            aim: input.aim,
            created_at,
        };
        transaction.commit().map_err(|_| unknown())?;
        if lose_ack() { Err(unknown()) } else { Ok(goal) }
    }
}

fn read_goal(row: &rusqlite::Row<'_>) -> rusqlite::Result<Goal> {
    Ok(Goal {
        id: row.get(0)?,
        title: row.get(1)?,
        aim: row.get(2)?,
        created_at: row.get(3)?,
    })
}

fn validate_schema(db: &Connection) -> Result<(), GoalError> {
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
