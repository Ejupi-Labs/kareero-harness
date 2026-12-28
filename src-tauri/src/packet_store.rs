use crate::{
    application_packet::{
        ClosePacketSave, PacketOperation, PacketVersion, ReviewedPacket, VersionId, VersionSummary,
        evidence_digest, validate_closure_scope, validate_manual_review,
    },
    assessment_store,
    career_document_db::open_bound_initialized_read,
    goals::validate_id,
    store_file::{StoreFile, Witness, directory_exists},
    vacancies::{GetInput, VacancyError, stamp},
    vacancy_assessment::is_manual_source,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
const APP: i64 = 0x4b504b54;
const SCHEMA: &str = "CREATE TABLE packet_versions(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,vacancy TEXT NOT NULL,version INTEGER NOT NULL CHECK(version>0),record TEXT NOT NULL,UNIQUE(goal,vacancy,version)) STRICT";
// First-file creation closes a native descriptor before SQLite opens it. On
// Unix another thread's close of that inode could otherwise release pager locks.
static OPENING: Mutex<()> = Mutex::new(());

mod closure;
mod publication;
use publication::{Stage, absent, bind, interrupt, settled_files, witness};
const FILE: &str = "application-packets.sqlite3";

pub struct PacketStore(PathBuf);
impl PacketStore {
    pub fn new(dir: &Path) -> Self {
        Self(dir.join(FILE))
    }
    fn validate_schema(db: &Connection) -> Result<(), VacancyError> {
        let (app, version): (i64, i64) = db.query_row(
            "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let count: i64 = db.query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE sql IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        let schema: Option<String> = db
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE name='packet_versions'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if (app, version, count) != (APP, 1, 1) || schema.as_deref() != Some(SCHEMA) {
            return Err(VacancyError::store());
        }
        Ok(())
    }

    fn create_schema(db: &Connection) -> Result<(), VacancyError> {
        db.execute(SCHEMA, [])?;
        db.pragma_update(None, "application_id", APP)?;
        db.pragma_update(None, "user_version", 1)?;
        Ok(())
    }

    /// A private zero-length file is what remains when a writer stopped between
    /// creating the database and committing its schema. It holds no record.
    fn leftover_empty(&self) -> Result<bool, VacancyError> {
        let _opening = OPENING.lock().map_err(|_| VacancyError::store())?;
        if absent(&self.0)? {
            return Ok(false);
        }
        let root = self.0.parent().ok_or_else(VacancyError::store)?;
        let original = bind(root, FILE)?;
        let empty = Self::zero_length(&self.0)?;
        original.recheck().map_err(|_| VacancyError::store())?;
        Ok(empty)
    }

    fn zero_length(path: &Path) -> Result<bool, VacancyError> {
        Ok(std::fs::symlink_metadata(path)
            .map_err(|_| VacancyError::store())?
            .len()
            == 0)
    }

    fn initialize(root: &Path) -> Result<Option<Witness>, VacancyError> {
        let stage = Stage::new(root, ".application-packets-init-")?;
        interrupt("packet-created");
        let mut db = Connection::open_with_flags(
            root.join(stage.leaf()),
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.pragma_update(None, "synchronous", "EXTRA")?;
        let synchronous: i64 = db.pragma_query_value(None, "synchronous", |r| r.get(0))?;
        if synchronous != 3 {
            return Err(VacancyError::store());
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::create_schema(&tx)?;
        interrupt("packet-journal");
        tx.commit()?;
        db.close().map_err(|_| VacancyError::store())?;
        stage.verify(root)?;
        let staged = bind(root, stage.leaf())?;
        let db = open_bound_initialized_read(&staged, root, stage.leaf())?;
        Self::validate_schema(&db)?;
        let integrity: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        let count: i64 = db.query_row("SELECT count(*) FROM packet_versions", [], |r| r.get(0))?;
        if integrity != "ok" || count != 0 {
            return Err(VacancyError::store());
        }
        db.close().map_err(|_| VacancyError::store())?;
        staged.recheck().map_err(|_| VacancyError::store())?;
        drop(staged);
        interrupt("packet-before-publication");
        let published = stage.publish(root, FILE, None)?;
        if published.is_some() {
            interrupt("packet-published");
        }
        Ok(published)
    }

    fn connection(&self, write: bool) -> Result<Option<(Connection, StoreFile)>, VacancyError> {
        let _opening = OPENING.lock().map_err(|_| VacancyError::store())?;
        let root = self.0.parent().ok_or_else(VacancyError::store)?;
        let mut published = None;
        if absent(&self.0)? {
            // Refuse an orphan ordinary sidecar, while tolerating a legitimate
            // winner which published concurrently with our absence check.
            if settled_files(root, FILE).is_err() && absent(&self.0)? {
                return Err(VacancyError::store());
            }
            if absent(&self.0)? {
                if !write {
                    return Ok(None);
                }
                if !directory_exists(root).map_err(|_| VacancyError::store())? {
                    return Err(VacancyError::store());
                }
                published = Self::initialize(root)?;
            }
        }
        let original = bind(root, FILE)?;
        if published.is_some_and(|expected| witness(&original).ok() != Some(expected)) {
            return Err(VacancyError::store());
        }
        #[cfg(not(unix))]
        original
            .rollback_header(write)
            .map_err(|_| VacancyError::store())?;
        let mut db = Connection::open_with_flags(
            &self.0,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        #[cfg(unix)]
        original
            .rollback_header(&db, write)
            .map_err(|_| VacancyError::store())?;
        db.busy_timeout(std::time::Duration::from_millis(500))?;
        let mode: String = db.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("delete") {
            return Err(VacancyError::store());
        }
        db.pragma_update(None, "synchronous", "EXTRA")?;
        let tx = db.transaction_with_behavior(if write {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        })?;
        // Only a write may adopt a leftover empty file. The length is read while
        // this transaction holds the writer lock, so no other writer can fill it.
        if write && Self::zero_length(&self.0)? {
            Self::create_schema(&tx)?;
        }
        Self::validate_schema(&tx)?;
        tx.commit()?;
        original.recheck().map_err(|_| VacancyError::store())?;
        Ok(Some((db, original)))
    }
    fn validate_manual(
        &self,
        id: &VersionId,
        reviewed: &ReviewedPacket,
    ) -> Result<(), VacancyError> {
        validate_manual_review(reviewed)?;
        let directory = self.0.parent().ok_or_else(VacancyError::store)?;
        let choices = assessment_store::choices(
            directory,
            GetInput {
                goal_id: id.goal_id.clone(),
                vacancy_id: id.vacancy_id.clone(),
            },
        )?;
        if choices.len() != 1
            || choices[0].source != reviewed.source
            || choices[0].selection != reviewed.draft.selection
        {
            return Err(VacancyError::store());
        }
        Ok(())
    }

    fn lookup(
        &self,
        db: &Connection,
        id: &VersionId,
    ) -> Result<Option<PacketVersion>, VacancyError> {
        let raw:Option<(u32,String)>=db.query_row("SELECT version,record FROM packet_versions WHERE operation=? AND goal=? AND vacancy=?",
            params![id.operation_id,id.goal_id,id.vacancy_id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
        raw.map(|(version, row)| {
            let v: PacketVersion = serde_json::from_str(&row).map_err(|_| VacancyError::store())?;
            if v.operation.operation_id != id.operation_id
                || v.operation.goal_id != id.goal_id
                || v.operation.vacancy_id != id.vacancy_id
                || v.reviewed.source.goal_id != id.goal_id
                || v.reviewed.source.vacancy_id != id.vacancy_id
                || version != v.version
                || v.operation.digest != evidence_digest(&v.reviewed)?
            {
                return Err(VacancyError::store());
            }
            let manual =
                id.vacancy_id.starts_with("manual:") || is_manual_source(&v.reviewed.source);
            let raw: serde_json::Value =
                serde_json::from_str(&row).map_err(|_| VacancyError::store())?;
            let raw_source = &raw["reviewed"]["source"];
            if (manual
                && raw_source
                    != &serde_json::to_value(&v.reviewed.source)
                        .map_err(|_| VacancyError::store())?)
                || (!manual && raw_source.get("manualObservation").is_some())
            {
                return Err(VacancyError::store());
            }
            if manual {
                if validate_id(&v.operation.operation_id).is_err()
                    || OffsetDateTime::parse(&v.saved_at, &Rfc3339).is_err()
                    || v.reviewed.draft.base_version.checked_add(1) != Some(version)
                {
                    return Err(VacancyError::store());
                }
                self.validate_manual(id, &v.reviewed)?;
            }
            Ok(v)
        })
        .transpose()
    }
    pub fn get(&self, id: &VersionId) -> Result<Option<PacketVersion>, VacancyError> {
        match self.connection(false)? {
            Some((db, original)) => {
                let result = self.lookup(&db, id)?;
                original.recheck().map_err(|_| VacancyError::store())?;
                Ok(result)
            }
            None => Ok(None),
        }
    }
    pub fn history(&self, goal: &str, vacancy: &str) -> Result<Vec<VersionSummary>, VacancyError> {
        if self.leftover_empty()? {
            return Ok(Vec::new());
        }
        let Some((mut db, _original)) = self.connection(false)? else {
            return Ok(Vec::new());
        };
        let tx = db.transaction()?;
        if vacancy.starts_with("manual:") {
            let mut statement = tx.prepare("SELECT operation FROM packet_versions WHERE goal=? AND vacancy=? ORDER BY version DESC")?;
            let operations = statement
                .query_map([goal, vacancy], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            let mut history = Vec::new();
            for operation_id in operations {
                let id = VersionId {
                    goal_id: goal.into(),
                    vacancy_id: vacancy.into(),
                    operation_id,
                };
                let version = self.lookup(&tx, &id)?.ok_or_else(VacancyError::store)?;
                history.push(VersionSummary {
                    version: version.version,
                    operation_id: version.operation.operation_id,
                    saved_at: version.saved_at,
                });
            }
            return Ok(history);
        }
        let mixed: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM packet_versions WHERE goal=? AND vacancy=? AND
            (json_extract(record,'$.reviewed.source.provider')='Manual' OR json_extract(record,'$.reviewed.source.referenceState')='entered'
             OR json_type(record,'$.reviewed.source.manualObservation') IS NOT NULL))", [goal, vacancy], |r| r.get(0))?;
        if mixed {
            return Err(VacancyError::store());
        }
        let mut stmt=tx.prepare("SELECT version,operation,json_extract(record,'$.savedAt') FROM packet_versions WHERE goal=? AND vacancy=? ORDER BY version DESC")?;
        Ok(stmt
            .query_map([goal, vacancy], |r| {
                Ok(VersionSummary {
                    version: r.get(0)?,
                    operation_id: r.get(1)?,
                    saved_at: r.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?)
    }

    fn existing_operation(db: &Connection, operation: &str) -> Result<bool, VacancyError> {
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM packet_versions WHERE operation=?)",
            [operation],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn close_unfinished(
        &self,
        operation: PacketOperation,
    ) -> Result<ClosePacketSave, VacancyError> {
        // An existing empty or malformed database is not absence. Only a genuinely
        // missing database may enter the ordinary first-creation path.
        let (mut db, original) = match self.connection(false)? {
            Some(bound) => bound,
            None => self.connection(true)?.ok_or_else(VacancyError::store)?,
        };
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        original.recheck().map_err(|_| VacancyError::store())?;
        let integrity: String = tx.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if integrity != "ok" {
            return Err(VacancyError::store());
        }
        let directory = self.0.parent().ok_or_else(VacancyError::store)?;
        validate_closure_scope(directory, &operation)?;
        let id = VersionId {
            goal_id: operation.goal_id.clone(),
            vacancy_id: operation.vacancy_id.clone(),
            operation_id: operation.operation_id.clone(),
        };
        let result = if let Some(version) = self.lookup(&tx, &id)? {
            if version.operation != operation {
                return Err(VacancyError::new("packet_conflict"));
            }
            ClosePacketSave::Saved {
                version: Box::new(version),
            }
        } else {
            if Self::existing_operation(&tx, &operation.operation_id)? {
                return Err(VacancyError::new("packet_conflict"));
            }
            // Both the last manual Save guard and this publication run while the
            // ordinary packet writer holds BEGIN IMMEDIATE. Closure commits and
            // closes its own database before we release that common writer.
            closure::record(directory, &operation, &original)?;
            ClosePacketSave::Closed { operation }
        };
        original.recheck().map_err(|_| VacancyError::store())?;
        tx.commit()?;
        Ok(result)
    }

    /// The replay lookup made by Save itself. Unlike Check it may pass over a
    /// leftover empty file, which the following write initializes.
    pub(crate) fn replay(&self, id: &VersionId) -> Result<Option<PacketVersion>, VacancyError> {
        if self.leftover_empty()? {
            return Ok(None);
        }
        self.get(id)
    }

    pub fn save(
        &self,
        operation: PacketOperation,
        reviewed: ReviewedPacket,
    ) -> Result<PacketVersion, VacancyError> {
        let (mut db, original) = self.connection(true)?.ok_or_else(VacancyError::store)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        original.recheck().map_err(|_| VacancyError::store())?;
        let id = VersionId {
            goal_id: operation.goal_id.clone(),
            vacancy_id: operation.vacancy_id.clone(),
            operation_id: operation.operation_id.clone(),
        };
        let manual = id.vacancy_id.starts_with("manual:") || is_manual_source(&reviewed.source);
        if manual {
            if validate_id(&operation.operation_id).is_err()
                || operation.digest != evidence_digest(&reviewed)?
            {
                return Err(VacancyError::store());
            }
            self.validate_manual(&id, &reviewed)?;
        }
        if let Some(done) = self.lookup(&tx, &id)? {
            return if done.operation == operation && (!manual || reviewed == done.reviewed) {
                Ok(done)
            } else {
                Err(VacancyError::new("packet_conflict"))
            };
        }
        if manual {
            if Self::existing_operation(&tx, &id.operation_id)? {
                return Err(VacancyError::new("packet_conflict"));
            }
            let directory = self.0.parent().ok_or_else(VacancyError::store)?;
            if closure::contains(directory, &operation)? {
                return Err(VacancyError::new("packet_save_closed"));
            }
            original.recheck().map_err(|_| VacancyError::store())?;
        }
        let base: u32 = tx.query_row(
            "SELECT COALESCE(MAX(version),0) FROM packet_versions WHERE goal=? AND vacancy=?",
            [&id.goal_id, &id.vacancy_id],
            |r| r.get(0),
        )?;
        if base != reviewed.draft.base_version {
            return Err(VacancyError::new("packet_conflict"));
        }
        let v = PacketVersion {
            operation,
            version: base.checked_add(1).ok_or_else(VacancyError::store)?,
            saved_at: stamp(OffsetDateTime::now_utc())?,
            reviewed,
        };
        let record = serde_json::to_string(&v).map_err(|_| VacancyError::store())?;
        tx.execute(
            "INSERT INTO packet_versions(operation,goal,vacancy,version,record) VALUES(?,?,?,?,?)",
            params![
                id.operation_id,
                id.goal_id,
                id.vacancy_id,
                v.version,
                record
            ],
        )?;
        original.recheck().map_err(|_| VacancyError::store())?;
        tx.commit()
            .map_err(|_| VacancyError::new("packet_save_uncertain"))?;
        Ok(v)
    }
}
