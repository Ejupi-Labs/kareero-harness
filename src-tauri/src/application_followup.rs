use crate::store_file::{StoreFile, directory_exists};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};
use time::{
    Date, OffsetDateTime, format_description::well_known::Rfc3339, macros::format_description,
};
use uuid::{Uuid, Version};

const FILE: &str = "application-followup.sqlite3";
const APPLICATION_ID: i64 = 0x4b464f4c;
const OPERATIONS: &str = "CREATE TABLE followup_operations(
    sequence INTEGER PRIMARY KEY,
    operation_id TEXT NOT NULL UNIQUE,
    attempt_id TEXT NOT NULL,
    preview_id TEXT NOT NULL,
    action TEXT NOT NULL CHECK(action IN ('response', 'reminder')),
    request TEXT NOT NULL,
    recorded_at TEXT NOT NULL
) STRICT";
const BY_ATTEMPT: &str =
    "CREATE INDEX followup_by_attempt ON followup_operations(attempt_id, action, sequence DESC)";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowupError {
    InvalidInput,
    AttemptUnavailable,
    OperationConflict,
    ReminderChanged,
    StoreUnavailable,
}

impl From<rusqlite::Error> for FollowupError {
    fn from(_: rusqlite::Error) -> Self {
        Self::StoreUnavailable
    }
}

type Result<T> = std::result::Result<T, FollowupError>;

/// Constructed at the native boundary from the exact durable original attempt.
#[derive(Debug, Eq, PartialEq)]
pub struct OriginalApplication<'a> {
    pub attempt_id: &'a str,
    pub preview_id: &'a str,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResponseKind {
    Reply,
    Interview,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FollowupChange {
    RecordResponse {
        response: ResponseKind,
        note: String,
    },
    SetReminder {
        due_on: String,
        next_step: String,
        expected_revision: Option<String>,
    },
    ClearReminder {
        expected_revision: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FollowupRequest {
    pub attempt_id: String,
    pub operation_id: String,
    pub change: FollowupChange,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowupReceipt {
    pub attempt_id: String,
    pub preview_id: String,
    pub operation_id: String,
    pub recorded_at: String,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationResponse {
    pub operation_id: String,
    pub response: ResponseKind,
    pub note: String,
    pub recorded_at: String,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationReminder {
    pub due_on: String,
    pub next_step: String,
}

#[derive(Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationFollowup {
    pub responses: Vec<ApplicationResponse>,
    pub reminder: Option<ApplicationReminder>,
    pub reminder_revision: Option<String>,
}

pub struct FollowupStore {
    dir: PathBuf,
}

fn uuid(value: &str) -> bool {
    Uuid::parse_str(value)
        .is_ok_and(|id| id.get_version() == Some(Version::Random) && id.to_string() == value)
}

fn note(value: &str, max_chars: usize, multiline: bool) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= max_chars
        && !value
            .chars()
            .any(|c| c.is_control() && !(multiline && c == '\n'))
}

impl FollowupRequest {
    fn validate(&self) -> Result<()> {
        let valid = uuid(&self.attempt_id)
            && uuid(&self.operation_id)
            && match &self.change {
                FollowupChange::RecordResponse { note: text, .. } => note(text, 2000, true),
                FollowupChange::SetReminder {
                    due_on,
                    next_step,
                    expected_revision,
                } => {
                    due_on.len() == 10
                        && Date::parse(due_on, format_description!("[year]-[month]-[day]")).is_ok()
                        && note(next_step, 240, false)
                        && expected_revision.as_deref().is_none_or(uuid)
                }
                FollowupChange::ClearReminder { expected_revision } => uuid(expected_revision),
            };
        valid.then_some(()).ok_or(FollowupError::InvalidInput)
    }

    fn action(&self) -> &'static str {
        match self.change {
            FollowupChange::RecordResponse { .. } => "response",
            _ => "reminder",
        }
    }
}

impl OriginalApplication<'_> {
    fn validate(&self) -> Result<()> {
        (uuid(self.attempt_id) && uuid(self.preview_id))
            .then_some(())
            .ok_or(FollowupError::AttemptUnavailable)
    }

    fn request(&self, request: &FollowupRequest) -> Result<()> {
        self.validate()?;
        request.validate()?;
        (self.attempt_id == request.attempt_id)
            .then_some(())
            .ok_or(FollowupError::AttemptUnavailable)
    }
}

fn table_schema(db: &Connection) -> Result<()> {
    let objects = db
        .prepare("SELECT name, sql FROM sqlite_schema ORDER BY name")?
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let expected = [
        ("followup_by_attempt", Some(BY_ATTEMPT)),
        ("followup_operations", Some(OPERATIONS)),
        ("sqlite_autoindex_followup_operations_1", None),
    ];
    if db.pragma_query_value(None, "application_id", |r| r.get::<_, i64>(0))? != APPLICATION_ID
        || db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? != 1
        || !objects
            .iter()
            .map(|(name, sql)| (name.as_str(), sql.as_deref()))
            .eq(expected)
    {
        return Err(FollowupError::StoreUnavailable);
    }
    Ok(())
}

type StoredOperation = (String, String, String, String);

fn decode(
    row: StoredOperation,
    owner: &OriginalApplication<'_>,
    action: &str,
) -> Result<(FollowupRequest, FollowupReceipt)> {
    let (operation_id, preview_id, raw, recorded_at) = row;
    let request: FollowupRequest =
        serde_json::from_str(&raw).map_err(|_| FollowupError::StoreUnavailable)?;
    if preview_id != owner.preview_id
        || request.attempt_id != owner.attempt_id
        || request.operation_id != operation_id
        || request.action() != action
        || request.validate().is_err()
        || OffsetDateTime::parse(&recorded_at, &Rfc3339).is_err()
    {
        return Err(FollowupError::StoreUnavailable);
    }
    Ok((
        request,
        FollowupReceipt {
            attempt_id: owner.attempt_id.into(),
            preview_id: owner.preview_id.into(),
            operation_id,
            recorded_at,
        },
    ))
}

fn row_value(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredOperation> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
}

fn ensure_owner(db: &Connection, owner: &OriginalApplication<'_>) -> Result<()> {
    let different_owner = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM followup_operations WHERE attempt_id = ?1 AND preview_id <> ?2)",
        params![owner.attempt_id, owner.preview_id],
        |row| row.get::<_, bool>(0),
    )?;
    if different_owner {
        return Err(FollowupError::AttemptUnavailable);
    }
    Ok(())
}

fn latest_reminder(
    db: &Connection,
    owner: &OriginalApplication<'_>,
) -> Result<Option<(FollowupRequest, FollowupReceipt)>> {
    db.query_row(
        "SELECT operation_id, preview_id, request, recorded_at FROM followup_operations
         WHERE attempt_id = ?1 AND action = 'reminder' ORDER BY sequence DESC LIMIT 1",
        [owner.attempt_id],
        row_value,
    )
    .optional()?
    .map(|row| decode(row, owner, "reminder"))
    .transpose()
}

fn operation(
    db: &Connection,
    owner: &OriginalApplication<'_>,
    request: &FollowupRequest,
) -> Result<Option<FollowupReceipt>> {
    let row = db
        .query_row(
            "SELECT operation_id, preview_id, request, recorded_at, attempt_id, action
         FROM followup_operations WHERE operation_id = ?1",
            [&request.operation_id],
            |row| {
                Ok((
                    row_value(row)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            },
        )
        .optional()?;
    let Some((row, attempt_id, action)) = row else {
        return Ok(None);
    };
    if attempt_id != owner.attempt_id || row.1 != owner.preview_id || action != request.action() {
        return Err(FollowupError::OperationConflict);
    }
    let (recorded, receipt) = decode(row, owner, &action)?;
    if recorded != *request {
        return Err(FollowupError::OperationConflict);
    }
    Ok(Some(receipt))
}

impl FollowupStore {
    pub fn new(dir: &Path) -> Self {
        Self { dir: dir.into() }
    }

    fn open(&self, write: bool) -> Result<Option<(Connection, StoreFile, bool)>> {
        let mut exists =
            directory_exists(&self.dir).map_err(|_| FollowupError::StoreUnavailable)?;
        if !exists && write {
            crate::data_folder::create(&self.dir).map_err(|_| FollowupError::StoreUnavailable)?;
            exists = directory_exists(&self.dir).map_err(|_| FollowupError::StoreUnavailable)?;
        }
        if !exists {
            return Ok(None);
        }
        let path = self.dir.join(FILE);
        let empty = match fs::symlink_metadata(&path) {
            Ok(m) => m.len() == 0,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                for suffix in ["-journal", "-wal", "-shm"] {
                    if !fs::symlink_metadata(self.dir.join(format!("{FILE}{suffix}")))
                        .is_err_and(|e| e.kind() == ErrorKind::NotFound)
                    {
                        return Err(FollowupError::StoreUnavailable);
                    }
                }
                if !write {
                    return Ok(None);
                }
                let mut options = OpenOptions::new();
                options.create_new(true).write(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                match options.open(&path) {
                    Ok(file) => drop(file),
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
                    Err(_) => return Err(FollowupError::StoreUnavailable),
                }
                fs::symlink_metadata(&path)
                    .map_err(|_| FollowupError::StoreUnavailable)?
                    .len()
                    == 0
            }
            Err(_) => return Err(FollowupError::StoreUnavailable),
        };
        let bound =
            StoreFile::bind(&self.dir, FILE, true).map_err(|_| FollowupError::StoreUnavailable)?;
        if empty
            && !fs::symlink_metadata(self.dir.join(format!("{FILE}-journal")))
                .is_err_and(|error| error.kind() == ErrorKind::NotFound)
        {
            return Err(FollowupError::StoreUnavailable);
        }
        #[cfg(windows)]
        bound
            .rollback_header(empty && write)
            .map_err(|_| FollowupError::StoreUnavailable)?;
        let flags = OpenFlags::SQLITE_OPEN_NOFOLLOW
            | if write {
                OpenFlags::SQLITE_OPEN_READ_WRITE
            } else {
                OpenFlags::SQLITE_OPEN_READ_ONLY
            };
        let db = Connection::open_with_flags(&path, flags)?;
        db.busy_timeout(Duration::from_millis(650))?;
        #[cfg(unix)]
        bound
            .rollback_header(&db, empty && write)
            .map_err(|_| FollowupError::StoreUnavailable)?;
        Ok(Some((db, bound, empty)))
    }

    pub fn read(&self, owner: &OriginalApplication<'_>) -> Result<ApplicationFollowup> {
        owner.validate()?;
        let Some((mut db, file, _)) = self.open(false)? else {
            return Ok(ApplicationFollowup::default());
        };
        let tx = db.transaction()?;
        table_schema(&tx)?;
        ensure_owner(&tx, owner)?;
        let responses = tx
            .prepare(
                "SELECT operation_id, preview_id, request, recorded_at FROM followup_operations
             WHERE attempt_id = ?1 AND action = 'response' ORDER BY sequence",
            )?
            .query_map([owner.attempt_id], row_value)?
            .map(|row| {
                let (request, receipt) = decode(row?, owner, "response")?;
                let FollowupChange::RecordResponse { response, note } = request.change else {
                    return Err(FollowupError::StoreUnavailable);
                };
                Ok(ApplicationResponse {
                    operation_id: receipt.operation_id,
                    response,
                    note,
                    recorded_at: receipt.recorded_at,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let latest = latest_reminder(&tx, owner)?;
        let reminder_revision = latest
            .as_ref()
            .map(|(_, receipt)| receipt.operation_id.clone());
        let reminder = latest.and_then(|(request, _)| match request.change {
            FollowupChange::SetReminder {
                due_on, next_step, ..
            } => Some(ApplicationReminder { due_on, next_step }),
            _ => None,
        });
        file.recheck()
            .map_err(|_| FollowupError::StoreUnavailable)?;
        tx.commit()?;
        Ok(ApplicationFollowup {
            responses,
            reminder,
            reminder_revision,
        })
    }

    pub(crate) fn reminders<'a>(
        &self,
        owners: impl IntoIterator<Item = OriginalApplication<'a>>,
    ) -> Result<std::collections::BTreeMap<String, ApplicationReminder>> {
        let mut reminders = std::collections::BTreeMap::new();
        let Some((mut db, file, _)) = self.open(false)? else {
            return Ok(reminders);
        };
        let tx = db.transaction()?;
        table_schema(&tx)?;
        for owner in owners {
            owner.validate()?;
            ensure_owner(&tx, &owner)?;
            if let Some((request, _)) = latest_reminder(&tx, &owner)?
                && let FollowupChange::SetReminder {
                    due_on, next_step, ..
                } = request.change
            {
                reminders.insert(
                    owner.attempt_id.into(),
                    ApplicationReminder { due_on, next_step },
                );
            }
        }
        file.recheck()
            .map_err(|_| FollowupError::StoreUnavailable)?;
        tx.commit()?;
        Ok(reminders)
    }
    pub fn check(
        &self,
        owner: &OriginalApplication<'_>,
        request: &FollowupRequest,
    ) -> Result<Option<FollowupReceipt>> {
        owner.request(request)?;
        let Some((mut db, file, _)) = self.open(false)? else {
            return Ok(None);
        };
        let tx = db.transaction()?;
        table_schema(&tx)?;
        ensure_owner(&tx, owner)?;
        let result = operation(&tx, owner, request)?;
        file.recheck()
            .map_err(|_| FollowupError::StoreUnavailable)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn apply(
        &self,
        owner: &OriginalApplication<'_>,
        request: &FollowupRequest,
    ) -> Result<FollowupReceipt> {
        owner.request(request)?;
        let (mut db, file, empty) = self.open(true)?.ok_or(FollowupError::StoreUnavailable)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if empty && tx.pragma_query_value(None, "application_id", |r| r.get::<_, i64>(0))? == 0 {
            tx.execute_batch(OPERATIONS)?;
            tx.execute_batch(BY_ATTEMPT)?;
            tx.pragma_update(None, "application_id", APPLICATION_ID)?;
            tx.pragma_update(None, "user_version", 1)?;
        }
        table_schema(&tx)?;
        ensure_owner(&tx, owner)?;
        if let Some(recorded) = operation(&tx, owner, request)? {
            file.recheck()
                .map_err(|_| FollowupError::StoreUnavailable)?;
            return Ok(recorded);
        }
        let expected = match &request.change {
            FollowupChange::RecordResponse { .. } => None,
            FollowupChange::SetReminder {
                expected_revision, ..
            } => Some(expected_revision.as_deref()),
            FollowupChange::ClearReminder { expected_revision } => {
                Some(Some(expected_revision.as_str()))
            }
        };
        if let Some(expected) = expected {
            let current = latest_reminder(&tx, owner)?.map(|(_, receipt)| receipt.operation_id);
            if current.as_deref() != expected {
                return Err(FollowupError::ReminderChanged);
            }
        }
        let recorded_at = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|_| FollowupError::StoreUnavailable)?;
        let payload = serde_json::to_string(request).map_err(|_| FollowupError::InvalidInput)?;
        tx.execute(
            "INSERT INTO followup_operations(operation_id, attempt_id, preview_id, action, request, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![request.operation_id, owner.attempt_id, owner.preview_id, request.action(), payload, recorded_at],
        )?;
        file.recheck()
            .map_err(|_| FollowupError::StoreUnavailable)?;
        tx.commit()?;
        Ok(FollowupReceipt {
            attempt_id: owner.attempt_id.into(),
            preview_id: owner.preview_id.into(),
            operation_id: request.operation_id.clone(),
            recorded_at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(attempt_id: &str, change: FollowupChange) -> FollowupRequest {
        FollowupRequest {
            attempt_id: attempt_id.into(),
            operation_id: Uuid::new_v4().to_string(),
            change,
        }
    }

    fn set_reminder(attempt: &str, expected_revision: Option<String>) -> FollowupRequest {
        request(
            attempt,
            FollowupChange::SetReminder {
                due_on: "2026-12-21".into(),
                next_step: "Prepare two interview questions".into(),
                expected_revision,
            },
        )
    }

    #[test]
    fn responses_and_next_step_reopen_by_exact_original_attempt() {
        let root = tempfile::tempdir().unwrap();
        let attempt = Uuid::new_v4().to_string();
        let preview = Uuid::new_v4().to_string();
        let owner = OriginalApplication {
            attempt_id: &attempt,
            preview_id: &preview,
        };
        let store = FollowupStore::new(root.path());
        assert_eq!(store.read(&owner), Ok(ApplicationFollowup::default()));
        assert!(!root.path().join(FILE).exists());

        let reply = request(
            &attempt,
            FollowupChange::RecordResponse {
                response: ResponseKind::Reply,
                note: "They asked about my availability.".into(),
            },
        );
        let saved = store.apply(&owner, &reply).unwrap();
        let reopened = FollowupStore::new(root.path());
        assert_eq!(reopened.check(&owner, &reply), Ok(Some(saved)));
        assert_eq!(
            reopened.apply(&owner, &reply),
            reopened.check(&owner, &reply).map(Option::unwrap)
        );
        let interview = request(
            &attempt,
            FollowupChange::RecordResponse {
                response: ResponseKind::Interview,
                note: "A first conversation is booked.".into(),
            },
        );
        reopened.apply(&owner, &interview).unwrap();
        let reminder = set_reminder(&attempt, None);
        reopened.apply(&owner, &reminder).unwrap();
        let snapshot = FollowupStore::new(root.path()).read(&owner).unwrap();
        assert_eq!(
            snapshot
                .responses
                .iter()
                .map(|r| &r.response)
                .collect::<Vec<_>>(),
            [&ResponseKind::Reply, &ResponseKind::Interview]
        );
        assert_eq!(snapshot.reminder.unwrap().due_on, "2026-12-21");
        assert_eq!(
            snapshot.reminder_revision.as_deref(),
            Some(reminder.operation_id.as_str())
        );

        let other_attempt = Uuid::new_v4().to_string();
        let other = OriginalApplication {
            attempt_id: &other_attempt,
            preview_id: &preview,
        };
        assert_eq!(reopened.read(&other), Ok(ApplicationFollowup::default()));
        assert_eq!(
            reopened.apply(&other, &reply),
            Err(FollowupError::AttemptUnavailable)
        );
        let foreign_preview = Uuid::new_v4().to_string();
        let foreign = OriginalApplication {
            attempt_id: &attempt,
            preview_id: &foreign_preview,
        };
        assert_eq!(
            reopened.read(&foreign),
            Err(FollowupError::AttemptUnavailable)
        );

        let mut changed_request = reply.clone();
        changed_request.change = interview.change;
        assert_eq!(
            reopened.apply(&owner, &changed_request),
            Err(FollowupError::OperationConflict)
        );
        assert_eq!(
            reopened.check(&owner, &changed_request),
            Err(FollowupError::OperationConflict)
        );
    }

    #[test]
    fn stale_reminder_revision_cannot_recreate_cleared_step() {
        let root = tempfile::tempdir().unwrap();
        let attempt = Uuid::new_v4().to_string();
        let preview = Uuid::new_v4().to_string();
        let owner = OriginalApplication {
            attempt_id: &attempt,
            preview_id: &preview,
        };
        let store = FollowupStore::new(root.path());
        let stale_write = set_reminder(&attempt, None);
        let create = set_reminder(&attempt, None);
        store.apply(&owner, &create).unwrap();
        assert_eq!(
            store.apply(&owner, &stale_write),
            Err(FollowupError::ReminderChanged)
        );

        let clear = request(
            &attempt,
            FollowupChange::ClearReminder {
                expected_revision: create.operation_id,
            },
        );
        store.apply(&owner, &clear).unwrap();
        let after = store.read(&owner).unwrap();
        assert_eq!(after.reminder, None);
        assert_eq!(after.reminder_revision, Some(clear.operation_id.clone()));
        assert_eq!(
            store.apply(&owner, &stale_write),
            Err(FollowupError::ReminderChanged)
        );
        store
            .apply(&owner, &set_reminder(&attempt, Some(clear.operation_id)))
            .unwrap();
        assert!(store.read(&owner).unwrap().reminder.is_some());
    }

    #[test]
    fn invalid_date_and_corrupt_file_never_write() {
        let root = tempfile::tempdir().unwrap();
        let attempt = Uuid::new_v4().to_string();
        let preview = Uuid::new_v4().to_string();
        let owner = OriginalApplication {
            attempt_id: &attempt,
            preview_id: &preview,
        };
        let store = FollowupStore::new(root.path());
        let invalid = request(
            &attempt,
            FollowupChange::SetReminder {
                due_on: "2026-02-29".into(),
                next_step: "Bring notes".into(),
                expected_revision: None,
            },
        );
        assert_eq!(
            store.apply(&owner, &invalid),
            Err(FollowupError::InvalidInput)
        );
        let path = root.path().join(FILE);
        assert!(!path.exists());
        fs::write(&path, [42]).unwrap();
        assert_eq!(store.read(&owner), Err(FollowupError::StoreUnavailable));
        assert_eq!(
            store.apply(&owner, &set_reminder(&attempt, None)),
            Err(FollowupError::StoreUnavailable)
        );
        assert_eq!(fs::read(path).unwrap(), [42]);
    }

    #[test]
    fn concurrent_reminder_writes_from_one_revision_admit_only_one() {
        let root = tempfile::tempdir().unwrap();
        let attempt = Uuid::new_v4().to_string();
        let preview = Uuid::new_v4().to_string();
        let owner = OriginalApplication {
            attempt_id: &attempt,
            preview_id: &preview,
        };
        let store = FollowupStore::new(root.path());
        let initial = set_reminder(&attempt, None);
        store.apply(&owner, &initial).unwrap();
        let left = set_reminder(&attempt, Some(initial.operation_id.clone()));
        let right = set_reminder(&attempt, Some(initial.operation_id));
        let (left, right) = std::thread::scope(|scope| {
            let one = scope.spawn(|| store.apply(&owner, &left));
            let two = scope.spawn(|| store.apply(&owner, &right));
            (one.join().unwrap(), two.join().unwrap())
        });
        assert!(matches!(
            (left, right),
            (Ok(_), Err(FollowupError::ReminderChanged))
                | (Err(FollowupError::ReminderChanged), Ok(_))
        ));
    }
}
