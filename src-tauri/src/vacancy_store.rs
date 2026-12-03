use crate::vacancies::{
    Lead, ObservationState, PreviousObservation, SavedVacancy, VacancyError, stamp,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::{
    fs,
    fs::OpenOptions,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};
use time::OffsetDateTime;
const APPLICATION_ID: i64 = 0x4b565343;
const SCHEMA: &str = "CREATE TABLE vacancies(
    goal_id TEXT NOT NULL,
    provider TEXT NOT NULL,
    listing_id TEXT NOT NULL,
    vacancy_id TEXT NOT NULL UNIQUE,
    checked_ns INTEGER NOT NULL,
    record TEXT NOT NULL,
    PRIMARY KEY(goal_id,provider,listing_id)
) STRICT";
const INDEX: &str =
    "CREATE INDEX goal_vacancies_by_check ON vacancies(goal_id, checked_ns DESC, vacancy_id)";
pub(crate) const ASSESSMENTS: &str = "CREATE TABLE vacancy_assessments(
    operation_id TEXT PRIMARY KEY NOT NULL,
    goal_id TEXT NOT NULL,
    vacancy_id TEXT NOT NULL,
    record TEXT NOT NULL,
    FOREIGN KEY(vacancy_id) REFERENCES vacancies(vacancy_id)
) STRICT";
pub(crate) const BROWSER_ASSESSMENTS: &str = "CREATE TABLE browser_assessments(
    operation_id TEXT PRIMARY KEY NOT NULL,
    goal_id TEXT NOT NULL,
    vacancy_id TEXT NOT NULL,
    record TEXT NOT NULL
) STRICT";

impl From<rusqlite::Error> for VacancyError {
    fn from(_: rusqlite::Error) -> Self {
        Self::store()
    }
}
fn decode(json: String, goal: &str, id: &str) -> Result<SavedVacancy, VacancyError> {
    let saved: SavedVacancy = serde_json::from_str(&json).map_err(|_| VacancyError::store())?;
    if saved.provider != panta_source::INDEX_NAME
        || saved.goal_id != goal
        || saved.vacancy_id != id
        || VacancyStore::id(goal, &saved.lead.listing_id) != id
    {
        return Err(VacancyError::store());
    }
    Ok(saved)
}

pub(crate) fn open_private_database(
    path: &Path,
    create: bool,
) -> Result<Option<Connection>, VacancyError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => (),
        Ok(_) => return Err(VacancyError::store()),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            for suffix in ["-journal", "-wal", "-shm"] {
                let mut sidecar = path.as_os_str().to_owned();
                sidecar.push(suffix);
                match fs::symlink_metadata(sidecar) {
                    Err(error) if error.kind() == ErrorKind::NotFound => (),
                    // Another opener may have created the main file and journal together.
                    Ok(_) if fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) => break,
                    _ => return Err(VacancyError::store()),
                }
            }
            if create {
                let mut options = OpenOptions::new();
                options.create_new(true).write(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                match options.open(path) {
                    Ok(file) => drop(file),
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
                    Err(_) => return Err(VacancyError::store()),
                }
            } else {
                match fs::symlink_metadata(path) {
                    Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
                    Ok(metadata) if metadata.file_type().is_file() => (),
                    _ => return Err(VacancyError::store()),
                }
            }
        }
        Err(_) => return Err(VacancyError::store()),
    }
    let metadata = fs::symlink_metadata(path).map_err(|_| VacancyError::store())?;
    if !metadata.file_type().is_file() {
        return Err(VacancyError::store());
    }
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(Duration::from_millis(500))?;
    let journal: String = db.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    if !journal.eq_ignore_ascii_case("delete") {
        return Err(VacancyError::store());
    }
    db.pragma_update(None, "synchronous", "EXTRA")?;
    Ok(Some(db))
}

#[derive(Clone)]
pub struct VacancyStore {
    dir: PathBuf,
}
impl VacancyStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_owned(),
        }
    }
    pub(crate) fn connection(&self, create: bool) -> Result<Option<Connection>, VacancyError> {
        let path = self.dir.join("goal-vacancies.sqlite3");
        let Some(mut db) = open_private_database(&path, create)? else {
            return Ok(None);
        };
        let app: i64 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        if app == 0 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let app: i64 = tx.query_row("PRAGMA application_id", [], |r| r.get(0))?;
            if app == 0 {
                let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
                let count: i64 =
                    tx.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
                if count != 0 || version != 0 {
                    return Err(VacancyError::store());
                }
                tx.execute(SCHEMA, [])?;
                tx.execute(INDEX, [])?;
                tx.pragma_update(None, "user_version", 1)?;
                tx.pragma_update(None, "application_id", APPLICATION_ID)?;
            }
            tx.commit()?;
        }
        let inspection = db.transaction()?;
        let header: (i64, i64) = inspection.query_row(
            "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let valid: i64 = inspection.query_row(
            "SELECT count(*) FROM sqlite_schema
             WHERE (name='vacancies' AND sql=?1) OR (name='goal_vacancies_by_check' AND sql=?2)",
            [SCHEMA, INDEX],
            |r| r.get(0),
        )?;
        let extras: i64 = inspection.query_row(
            "SELECT count(*) FROM sqlite_schema
             WHERE sql IS NOT NULL AND name NOT IN ('vacancies','goal_vacancies_by_check')",
            [],
            |r| r.get(0),
        )?;
        let snapshots: i64 = inspection.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name='vacancy_assessments' AND sql=?1",
            [ASSESSMENTS],
            |r| r.get(0),
        )?;
        let browser_snapshots: i64 = inspection.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name='browser_assessments' AND sql=?1",
            [BROWSER_ASSESSMENTS],
            |r| r.get(0),
        )?;
        if valid != 2
            || !matches!(
                (header, extras, snapshots, browser_snapshots),
                ((APPLICATION_ID, 1), 0, 0, 0)
                    | ((APPLICATION_ID, 2), 1, 1, 0)
                    | ((APPLICATION_ID, 3), 2, 1, 1)
            )
        {
            return Err(VacancyError::store());
        }
        inspection.commit()?;
        Ok(Some(db))
    }
    pub fn id(goal: &str, listing: &str) -> String {
        let mut sha = Sha256::new();
        for field in [goal, panta_source::INDEX_NAME, listing] {
            sha.update((field.len() as u64).to_be_bytes());
            sha.update(field.as_bytes());
        }
        format!("{:x}", sha.finalize())
    }
    pub fn get(&self, goal: &str, id: &str) -> Result<Option<SavedVacancy>, VacancyError> {
        let Some(db) = self.connection(false)? else {
            return Ok(None);
        };
        Self::get_in(&db, goal, id)
    }
    pub(crate) fn get_in(
        db: &Connection,
        goal: &str,
        id: &str,
    ) -> Result<Option<SavedVacancy>, VacancyError> {
        let record: Option<String> = db
            .query_row(
                "SELECT record FROM vacancies WHERE goal_id=?1 AND vacancy_id=?2",
                params![goal, id],
                |r| r.get(0),
            )
            .optional()?;
        record.map(|r| decode(r, goal, id)).transpose()
    }
    pub fn list(&self, goal: &str) -> Result<Vec<SavedVacancy>, VacancyError> {
        let Some(db) = self.connection(false)? else {
            return Ok(Vec::new());
        };
        let mut q = db.prepare(
            "SELECT vacancy_id,record FROM vacancies WHERE goal_id=?1 ORDER BY checked_ns DESC,vacancy_id",
        )?;
        let rows = q.query_map([goal], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        rows.map(|r| {
            let (id, json) = r?;
            decode(json, goal, &id)
        })
        .collect()
    }
    /// Non-selected results only update a vacancy the person already kept.
    pub fn observe(
        &self,
        goal: &str,
        lead: &Lead,
        when: OffsetDateTime,
        keep: bool,
    ) -> Result<Option<SavedVacancy>, VacancyError> {
        self.change(goal, &lead.listing_id, when, Some(lead), keep, None)
    }
    pub fn unavailable(
        &self,
        goal: &str,
        listing: &str,
        when: OffsetDateTime,
        reason: &str,
    ) -> Result<(), VacancyError> {
        self.change(goal, listing, when, None, false, Some(reason))?;
        Ok(())
    }
    fn change(
        &self,
        goal: &str,
        listing: &str,
        when: OffsetDateTime,
        new_lead: Option<&Lead>,
        keep: bool,
        reason: Option<&str>,
    ) -> Result<Option<SavedVacancy>, VacancyError> {
        let provider = panta_source::INDEX_NAME;
        let Some(mut db) = self.connection(keep)? else {
            return Ok(None);
        };
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous: Option<(i64, String)> = tx.query_row(
            "SELECT checked_ns,record FROM vacancies WHERE goal_id=?1 AND provider=?2 AND listing_id=?3",
            params![goal, provider, listing], |r| Ok((r.get(0)?,r.get(1)?)),
        ).optional()?;
        let ns = i64::try_from(when.unix_timestamp_nanos()).map_err(|_| VacancyError::store())?;
        let at = stamp(when)?;
        let updated = match previous {
            Some((latest, json)) => {
                let mut saved = decode(json, goal, &Self::id(goal, listing))?;
                if latest >= ns {
                    return Ok(Some(saved));
                }
                saved.last_checked_at = at.clone();
                saved.last_check_error_code = reason.map(str::to_owned);
                if let Some(lead) = new_lead {
                    saved.state = if lead.inactive() {
                        ObservationState::Inactive
                    } else if saved.lead != *lead {
                        ObservationState::Changed
                    } else {
                        ObservationState::Observed
                    };
                    if saved.lead != *lead {
                        saved.previous_observation = Some(PreviousObservation {
                            lead: saved.lead.clone(),
                            observed_at: saved.observed_at.clone(),
                        });
                    }
                    saved.lead = lead.clone();
                    saved.observed_at = at;
                } else {
                    saved.state = ObservationState::Unavailable;
                }
                saved
            }
            None if keep => {
                let lead = new_lead.ok_or_else(VacancyError::store)?;
                SavedVacancy {
                    goal_id: goal.to_owned(),
                    vacancy_id: Self::id(goal, listing),
                    provider: provider.to_owned(),
                    lead: lead.clone(),
                    observed_at: at.clone(),
                    last_checked_at: at,
                    state: if lead.inactive() {
                        ObservationState::Inactive
                    } else {
                        ObservationState::Observed
                    },
                    last_check_error_code: None,
                    previous_observation: None,
                }
            }
            None => return Ok(None),
        };
        let json = serde_json::to_string(&updated).map_err(|_| VacancyError::store())?;
        tx.execute(
            "INSERT INTO vacancies (goal_id,provider,listing_id,vacancy_id,checked_ns,record)
             VALUES (?1,?2,?3,?4,?5,?6)
             ON CONFLICT(goal_id,provider,listing_id) DO UPDATE SET
               checked_ns=excluded.checked_ns, record=excluded.record",
            params![goal, provider, listing, updated.vacancy_id, ns, json],
        )?;
        tx.commit()?;
        Ok(Some(updated))
    }
}
