use crate::vacancies::{
    Lead, ObservationState, OfficialVacancySource, PreviousObservation, SavedVacancy, Source,
    VacancyError, stamp,
};
use crate::vacancy_assessment::official_observation::OfficialObservation;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::{
    fs,
    fs::OpenOptions,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[cfg(all(test, target_os = "linux"))]
mod creation_tests;
#[cfg(target_os = "linux")]
mod destination_creation;
#[cfg(all(test, target_os = "linux"))]
pub(crate) mod original_history;
#[cfg(target_os = "linux")]
pub(crate) mod retained_destination;

const LEAF: &str = "goal-vacancies.sqlite3";
const APPLICATION_ID: i64 = 0x4b565343;
const OFFICIAL_PROVIDER: &str = "official_campaign";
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
    let source_matches = match (saved.provider.as_str(), &saved.official_source) {
        (panta_source::INDEX_NAME, None) => VacancyStore::id(goal, &saved.lead.listing_id) == id,
        (OFFICIAL_PROVIDER, Some(source)) => official_listing_key(source).is_some_and(|key| {
            key == saved.lead.listing_id
                && VacancyStore::typed_id(goal, OFFICIAL_PROVIDER, &key) == id
        }),
        _ => false,
    };
    if saved.goal_id != goal || saved.vacancy_id != id || !source_matches {
        return Err(VacancyError::store());
    }
    Ok(saved)
}

fn official_listing_key(source: &OfficialVacancySource) -> Option<String> {
    if source.authority.is_empty() || source.tenant.is_empty() || source.posting_id.is_empty() {
        return None;
    }
    let bytes =
        serde_json::to_vec(&(&source.authority, &source.tenant, &source.posting_id)).ok()?;
    Some(format!("{:x}", Sha256::digest(bytes)))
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
    configure_private_database(&db)?;
    Ok(Some(db))
}

fn configure_private_database(db: &Connection) -> Result<(), VacancyError> {
    db.busy_timeout(Duration::from_millis(500))?;
    let journal: String = db.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    if !journal.eq_ignore_ascii_case("delete") {
        return Err(VacancyError::store());
    }
    db.pragma_update(None, "synchronous", "EXTRA")?;
    Ok(())
}

pub(crate) fn open_destination_database(
    dir: &Path,
    leaf: &str,
    create: bool,
) -> Result<Option<Connection>, VacancyError> {
    let path = dir.join(leaf);
    #[cfg(target_os = "linux")]
    {
        let existing = open_private_database(&path, false)?;
        if existing.is_some() || !create {
            return Ok(existing);
        }
        let binding = destination_creation::publish_empty(dir, leaf, None)?;
        let db = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        binding
            .rollback_header(&db, true)
            .map_err(|_| VacancyError::store())?;
        retained_destination::original_handle(&db)?;
        configure_private_database(&db)?;
        binding.recheck().map_err(|_| VacancyError::store())?;
        retained_destination::original_handle(&db)?;
        Ok(Some(db))
    }
    #[cfg(not(target_os = "linux"))]
    open_private_database(&path, create)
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
        let Some(mut db) = open_destination_database(&self.dir, LEAF, create)? else {
            return Ok(None);
        };
        let app: i64 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        if app == 0 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            Self::initialize(&tx)?;
            tx.commit()?;
        }
        let inspection = db.transaction()?;
        Self::validate_schema(&inspection)?;
        inspection.commit()?;
        Ok(Some(db))
    }

    fn initialize(db: &Connection) -> Result<(), VacancyError> {
        let app: i64 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        if app == 0 {
            let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            let count: i64 =
                db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
            if count != 0 || version != 0 {
                return Err(VacancyError::store());
            }
            db.execute(SCHEMA, [])?;
            db.execute(INDEX, [])?;
            db.pragma_update(None, "user_version", 1)?;
            db.pragma_update(None, "application_id", APPLICATION_ID)?;
        }
        Ok(())
    }

    fn validate_schema(db: &Connection) -> Result<(), VacancyError> {
        let header: (i64, i64) = db.query_row(
            "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let valid: i64 = db.query_row(
            "SELECT count(*) FROM sqlite_schema
             WHERE (name='vacancies' AND sql=?1) OR (name='goal_vacancies_by_check' AND sql=?2)",
            [SCHEMA, INDEX],
            |r| r.get(0),
        )?;
        let extras: i64 = db.query_row(
            "SELECT count(*) FROM sqlite_schema
             WHERE sql IS NOT NULL AND name NOT IN ('vacancies','goal_vacancies_by_check')",
            [],
            |r| r.get(0),
        )?;
        let snapshots: i64 = db.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name='vacancy_assessments' AND sql=?1",
            [ASSESSMENTS],
            |r| r.get(0),
        )?;
        let browser_snapshots: i64 = db.query_row(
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
        Ok(())
    }

    /// Retain the SELECT's shared rollback-mode lock until the local callback finishes.
    pub(crate) fn with_existing_adopted<T, E>(
        &self,
        goal: &str,
        id: &str,
        action: impl FnOnce(SavedVacancy) -> Result<T, E>,
        map_error: impl Fn(VacancyError) -> E,
    ) -> Result<T, E> {
        use crate::career_document_db::{check_read_snapshot, open_initialized_read};
        let leaf = "goal-vacancies.sqlite3";
        let (mut db, witness) = open_initialized_read(&self.dir, leaf).map_err(&map_error)?;
        let tx = db.transaction().map_err(|error| map_error(error.into()))?;
        Self::validate_schema(&tx).map_err(&map_error)?;
        let saved = Self::read_existing_adoption(&tx, goal, id).map_err(&map_error)?;
        check_read_snapshot(&witness, &self.dir, leaf).map_err(&map_error)?;
        action(saved)
    }

    fn read_existing_adoption(
        db: &Connection,
        goal: &str,
        id: &str,
    ) -> Result<SavedVacancy, VacancyError> {
        let (provider, listing_id, checked_ns, raw): (String, String, i64, String) = db
            .query_row(
                "SELECT provider,listing_id,checked_ns,record FROM vacancies WHERE goal_id=?1 AND vacancy_id=?2",
                params![goal, id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?
            .ok_or_else(VacancyError::store)?;
        Self::validate_adoption(goal, id, &provider, &listing_id, checked_ns, raw)
    }

    fn validate_adoption(
        goal: &str,
        id: &str,
        provider: &str,
        listing_id: &str,
        checked_ns: i64,
        raw: String,
    ) -> Result<SavedVacancy, VacancyError> {
        let saved = decode(raw, goal, id)?;
        let parsed = |value: &str| {
            let at = OffsetDateTime::parse(value, &Rfc3339).map_err(|_| VacancyError::store())?;
            if stamp(at)? != value {
                return Err(VacancyError::store());
            }
            Ok(at)
        };
        let checked = parsed(&saved.last_checked_at)?;
        let [source] = saved.lead.sources.as_slice() else {
            return Err(VacancyError::store());
        };
        let valid_previous = match (&saved.state, &saved.previous_observation) {
            (ObservationState::Observed, None) => true,
            (ObservationState::Changed, Some(previous)) => parsed(&previous.observed_at)? < checked,
            _ => false,
        };
        if provider != OFFICIAL_PROVIDER
            || saved.provider != provider
            || saved.lead.listing_id != listing_id
            || checked.unix_timestamp_nanos() != i128::from(checked_ns)
            || saved.observed_at != saved.last_checked_at
            || saved.last_check_error_code.is_some()
            || !valid_previous
            || [
                source.observed_open_at.as_deref(),
                source.verified_open_at.as_deref(),
                source.last_seen_at.as_deref(),
            ]
            .into_iter()
            .any(|value| value != Some(saved.last_checked_at.as_str()))
        {
            return Err(VacancyError::store());
        }
        Ok(saved)
    }
    pub fn id(goal: &str, listing: &str) -> String {
        Self::typed_id(goal, panta_source::INDEX_NAME, listing)
    }

    fn typed_id(goal: &str, provider: &str, listing: &str) -> String {
        let mut sha = Sha256::new();
        for field in [goal, provider, listing] {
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
    /// Derive the immutable official source without opening the vacancy store.
    /// A later adoption can change the reference state but not the original observation.
    pub(crate) fn official_projection(
        goal: &str,
        observation: &OfficialObservation,
    ) -> Result<(SavedVacancy, i64), VacancyError> {
        crate::goals::validate_id(goal).map_err(|_| VacancyError::new("invalid_selection"))?;
        if !observation.validate() {
            return Err(VacancyError::new("invalid_selection"));
        }
        let source = OfficialVacancySource {
            authority: observation.identity.authority.clone(),
            tenant: observation.identity.tenant.clone(),
            posting_id: observation.identity.posting_id.clone(),
            verification_id: observation.verification_id,
            response_sha256: observation.response_sha256.clone(),
            content_sha256: observation.content_sha256.clone(),
            text_sha256: observation.text_sha256.clone(),
        };
        let listing =
            official_listing_key(&source).ok_or(VacancyError::new("invalid_selection"))?;
        let vacancy = Self::typed_id(goal, OFFICIAL_PROVIDER, &listing);
        let when = OffsetDateTime::from_unix_timestamp(observation.observed_at)
            .map_err(|_| VacancyError::store())?;
        let ns = i64::try_from(when.unix_timestamp_nanos()).map_err(|_| VacancyError::store())?;
        let at = stamp(when)?;
        let reference = Source {
            posting_id: Some(source.posting_id.clone()),
            source_id: Some(source.tenant.clone()),
            source_name: Some(source.authority.clone()),
            source_kind: Some("official".into()),
            source_url: Some(observation.source_url.clone()),
            open_key: None,
            link_status: "verified".into(),
            availability: "open".into(),
            freshness: None,
            observed_open_at: Some(at.clone()),
            verified_open_at: Some(at.clone()),
            last_seen_at: Some(at.clone()),
            published_at: None,
            active: None,
            source_enabled: None,
        };
        let saved = SavedVacancy {
            goal_id: goal.into(),
            vacancy_id: vacancy,
            provider: OFFICIAL_PROVIDER.into(),
            lead: Lead {
                listing_id: listing,
                title: observation.title.clone(),
                employer: observation.organization.clone(),
                location_class: "unknown".into(),
                location_text: observation.location.clone(),
                employment_type: None,
                job_url: Some(observation.source_url.clone()),
                job_open_key: None,
                active_in_index: None,
                sources: vec![reference],
                matched_location: None,
                countries: Vec::new(),
            },
            observed_at: at.clone(),
            last_checked_at: at,
            state: ObservationState::Observed,
            last_check_error_code: None,
            previous_observation: None,
            official_source: Some(source),
        };
        Ok((saved, ns))
    }

    pub(crate) fn adopt_official(
        &self,
        goal: &str,
        observation: &OfficialObservation,
    ) -> Result<SavedVacancy, VacancyError> {
        let (mut saved, ns) = Self::official_projection(goal, observation)?;
        let mut db = self.connection(true)?.ok_or_else(VacancyError::store)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous: Option<(i64, String)> = tx.query_row(
            "SELECT checked_ns,record FROM vacancies WHERE goal_id=?1 AND provider=?2 AND listing_id=?3",
            params![goal,OFFICIAL_PROVIDER,saved.lead.listing_id], |row| Ok((row.get(0)?,row.get(1)?))
        ).optional()?;
        if let Some((checked, record)) = previous {
            let prior = decode(record, goal, &saved.vacancy_id)?;
            if prior.official_source == saved.official_source {
                return Ok(prior);
            }
            if checked >= ns {
                return Err(VacancyError::new("stale_evidence"));
            }
            saved.state = ObservationState::Changed;
            saved.previous_observation = Some(PreviousObservation {
                lead: prior.lead,
                observed_at: prior.observed_at,
            });
        }
        let record = serde_json::to_string(&saved).map_err(|_| VacancyError::store())?;
        tx.execute(
            "INSERT INTO vacancies VALUES (?1,?2,?3,?4,?5,?6) ON CONFLICT(goal_id,provider,listing_id) DO UPDATE SET checked_ns=excluded.checked_ns,record=excluded.record",
            params![goal,OFFICIAL_PROVIDER,saved.lead.listing_id,saved.vacancy_id,ns,record],
        )?;
        #[cfg(test)]
        crate::campaign_materials::draft_order::tests::pause_at(
            &self.dir,
            "before-adoption-commit",
        );
        tx.commit()?;
        Ok(saved)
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
        let Some(mut db) = self.connection(keep)? else {
            return Ok(None);
        };
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let saved = Self::change_in(&tx, goal, listing, when, new_lead, keep, reason)?;
        tx.commit()?;
        Ok(saved)
    }

    fn change_in(
        db: &Connection,
        goal: &str,
        listing: &str,
        when: OffsetDateTime,
        new_lead: Option<&Lead>,
        keep: bool,
        reason: Option<&str>,
    ) -> Result<Option<SavedVacancy>, VacancyError> {
        let provider = panta_source::INDEX_NAME;
        let previous: Option<(i64, String)> = db.query_row(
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
                    official_source: None,
                }
            }
            None => return Ok(None),
        };
        let json = serde_json::to_string(&updated).map_err(|_| VacancyError::store())?;
        db.execute(
            "INSERT INTO vacancies (goal_id,provider,listing_id,vacancy_id,checked_ns,record)
             VALUES (?1,?2,?3,?4,?5,?6)
             ON CONFLICT(goal_id,provider,listing_id) DO UPDATE SET
               checked_ns=excluded.checked_ns, record=excluded.record",
            params![goal, provider, listing, updated.vacancy_id, ns, json],
        )?;
        Ok(Some(updated))
    }
}

#[cfg(all(test, target_os = "linux"))]
mod retained_tests;

#[cfg(test)]
mod official_tests {
    use super::*;
    use provider_connections::greenhouse::PostingObservation;
    use uuid::Uuid;

    fn observation(id: &str, at: i64, title: &str) -> OfficialObservation {
        OfficialObservation::from_greenhouse(
            Uuid::new_v4(),
            at,
            &PostingObservation {
                source_url: format!("https://boards.greenhouse.io/fixture/jobs/{id}"),
                api_url: format!("https://boards-api.greenhouse.io/v1/boards/fixture/jobs/{id}"),
                tenant: "fixture".into(),
                posting_id: id.into(),
                title: title.into(),
                company_name: None,
                location: None,
                content: "<p>Public fixture requirements.</p>".into(),
                response_sha256: "f".repeat(64),
                contact_hints: Vec::new(),
                reported_posting_url: None,
            },
        )
    }

    #[test]
    fn adoption_reuses_identity_across_reopen_and_never_uses_the_title() {
        let dir = tempfile::tempdir().unwrap();
        let goal = Uuid::new_v4().to_string();
        let first = observation("1", 100, "Same fixture title");
        let store = VacancyStore::new(dir.path());
        let stored = store.adopt_official(&goal, &first).unwrap();
        let distinct = store
            .adopt_official(&goal, &observation("2", 101, "Same fixture title"))
            .unwrap();
        assert_ne!(stored.vacancy_id, distinct.vacancy_id);

        let mut next = observation("1", 110, "Updated fixture title");
        next.source_url = "https://job-boards.greenhouse.io/fixture/jobs/1".into();
        let reopened = VacancyStore::new(dir.path());
        let latest = reopened.adopt_official(&goal, &next).unwrap();
        assert_eq!(latest.vacancy_id, stored.vacancy_id);
        assert_eq!(latest.state, ObservationState::Changed);
        assert_eq!(
            reopened.adopt_official(&goal, &first).unwrap_err().code,
            "stale_evidence"
        );
        assert_eq!(
            reopened.get(&goal, &stored.vacancy_id).unwrap().unwrap(),
            latest
        );
        assert_eq!(reopened.list(&goal).unwrap().len(), 2);
    }

    #[test]
    fn concurrent_adoption_keeps_one_durable_vacancy() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let goal = Uuid::new_v4().to_string();
        let first = observation("1", 100, "Fixture posting");
        VacancyStore::new(root).connection(true).unwrap();
        let (first_id, second_id) = std::thread::scope(|scope| {
            let one = scope.spawn(|| {
                VacancyStore::new(root)
                    .adopt_official(&goal, &first)
                    .unwrap()
                    .vacancy_id
            });
            let two = scope.spawn(|| {
                VacancyStore::new(root)
                    .adopt_official(&goal, &first)
                    .unwrap()
                    .vacancy_id
            });
            (one.join().unwrap(), two.join().unwrap())
        });
        assert_eq!(first_id, second_id);
        assert_eq!(VacancyStore::new(root).list(&goal).unwrap().len(), 1);
    }
}
