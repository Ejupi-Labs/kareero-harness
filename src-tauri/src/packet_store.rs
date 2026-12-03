use crate::{
    application_packet::{
        PacketOperation, PacketVersion, ReviewedPacket, VersionId, VersionSummary, evidence_digest,
    },
    vacancies::{VacancyError, stamp},
    vacancy_store::open_private_database,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
const APP: i64 = 0x4b504b54;
const SCHEMA: &str = "CREATE TABLE packet_versions(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,vacancy TEXT NOT NULL,version INTEGER NOT NULL CHECK(version>0),record TEXT NOT NULL,UNIQUE(goal,vacancy,version)) STRICT";

pub struct PacketStore(PathBuf);
impl PacketStore {
    pub fn new(dir: &Path) -> Self {
        Self(dir.join("application-packets.sqlite3"))
    }
    fn connection(&self, write: bool) -> Result<Option<Connection>, VacancyError> {
        let Some(mut db) = open_private_database(&self.0, write)? else {
            return Ok(None);
        };
        let tx = db.transaction_with_behavior(if write {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        })?;
        let (app, version): (i64, i64) = tx.query_row(
            "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE sql IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        if write && (app, version, count) == (0, 0, 0) {
            tx.execute(SCHEMA, [])?;
            tx.pragma_update(None, "application_id", APP)?;
            tx.pragma_update(None, "user_version", 1)?;
        } else {
            let schema: Option<String> = tx
                .query_row(
                    "SELECT sql FROM sqlite_schema WHERE name='packet_versions'",
                    [],
                    |r| r.get(0),
                )
                .optional()?;
            if (app, version, count) != (APP, 1, 1) || schema.as_deref() != Some(SCHEMA) {
                return Err(VacancyError::store());
            }
        }
        tx.commit()?;
        Ok(Some(db))
    }
    fn lookup(db: &Connection, id: &VersionId) -> Result<Option<PacketVersion>, VacancyError> {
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
            Ok(v)
        })
        .transpose()
    }
    pub fn get(&self, id: &VersionId) -> Result<Option<PacketVersion>, VacancyError> {
        match self.connection(false)? {
            Some(db) => Self::lookup(&db, id),
            None => Ok(None),
        }
    }
    pub fn history(&self, goal: &str, vacancy: &str) -> Result<Vec<VersionSummary>, VacancyError> {
        let Some(db) = self.connection(false)? else {
            return Ok(Vec::new());
        };
        let mut stmt=db.prepare("SELECT version,operation,json_extract(record,'$.savedAt') FROM packet_versions WHERE goal=? AND vacancy=? ORDER BY version DESC")?;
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
    pub fn save(
        &self,
        operation: PacketOperation,
        reviewed: ReviewedPacket,
    ) -> Result<PacketVersion, VacancyError> {
        let mut db = self.connection(true)?.ok_or_else(VacancyError::store)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = VersionId {
            goal_id: operation.goal_id.clone(),
            vacancy_id: operation.vacancy_id.clone(),
            operation_id: operation.operation_id.clone(),
        };
        if let Some(done) = Self::lookup(&tx, &id)? {
            return if done.operation == operation {
                Ok(done)
            } else {
                Err(VacancyError::new("packet_conflict"))
            };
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
        tx.commit()
            .map_err(|_| VacancyError::new("packet_save_uncertain"))?;
        Ok(v)
    }
}
