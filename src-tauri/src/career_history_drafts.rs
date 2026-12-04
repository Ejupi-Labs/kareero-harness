//! Reviewed history mapping drafts. Campaign staging and dedup are separate.
use crate::{
    career_documents::DocumentStore,
    career_history::{HistoryMapping, map_saved_history},
    vacancies::VacancyError,
    vacancy_store::open_private_database,
};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use uuid::{Uuid, Variant};

const APP: i64 = 0x4b484452;
const SCHEMA: &str = "CREATE TABLE history_drafts(operation TEXT PRIMARY KEY NOT NULL,source_id TEXT NOT NULL,source_digest TEXT NOT NULL,mapping_digest TEXT NOT NULL,mapping TEXT NOT NULL,accepted TEXT NOT NULL) STRICT";
fn invalid() -> VacancyError {
    VacancyError::new("history_invalid")
}
fn conflict() -> VacancyError {
    VacancyError::new("history_conflict")
}
fn uuid(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|value| {
        value.get_version_num() == 4
            && value.get_variant() == Variant::RFC4122
            && value.hyphenated().to_string() == id
    })
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryDraftInput {
    pub operation_id: String,
    pub file_version_id: String,
    pub content_digest: String,
    pub mapping_digest: String,
    pub mapping: HistoryMapping,
    pub accepted_row_ids: Vec<String>,
}
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDraftReceipt {
    pub operation_id: String,
    pub file_version_id: String,
    pub content_digest: String,
    pub mapping_digest: String,
    pub accepted: usize,
    pub reported: usize,
    pub uncertain: usize,
    pub unknown: usize,
    pub review_required: usize,
    pub applications: usize,
    pub contacts: usize,
    pub unknown_kind: usize,
    pub review_kind: usize,
    pub rows: Vec<HistoryDraftRow>,
    pub state: &'static str,
}
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDraftRow {
    pub row_id: String,
    pub outcome: &'static str,
    pub record_kind: &'static str,
}
pub struct HistoryDraftStore(PathBuf);
impl HistoryDraftStore {
    pub fn new(profile: &Path) -> Self {
        Self(profile.to_owned())
    }
    fn connection(&self, create: bool) -> Result<Option<rusqlite::Connection>, VacancyError> {
        let Some(mut db) =
            open_private_database(&self.0.join("history-mapping-drafts.sqlite3"), create)?
        else {
            return Ok(None);
        };
        let tx = db.transaction_with_behavior(if create {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        })?;
        let (app, version, count): (i64,i64,i64) = tx.query_row("SELECT application_id,user_version,(SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL) FROM pragma_application_id,pragma_user_version", [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        if create && (app, version, count) == (0, 0, 0) {
            tx.execute(SCHEMA, [])?;
            tx.pragma_update(None, "application_id", APP)?;
            tx.pragma_update(None, "user_version", 1)?;
        } else {
            let schema: Option<String> = tx
                .query_row(
                    "SELECT sql FROM sqlite_schema WHERE name='history_drafts'",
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
    fn receipt(&self, input: &HistoryDraftInput) -> Result<HistoryDraftReceipt, VacancyError> {
        if !uuid(&input.operation_id)
            || input.accepted_row_ids.is_empty()
            || input.accepted_row_ids.len() > 1000
        {
            return Err(invalid());
        }
        let batch = map_saved_history(
            &DocumentStore::new(&self.0),
            &input.file_version_id,
            &input.content_digest,
            &input.mapping,
        )?;
        if batch.mapping_digest != input.mapping_digest {
            return Err(conflict());
        }
        let accepted: HashSet<_> = input.accepted_row_ids.iter().collect();
        if accepted.len() != input.accepted_row_ids.len()
            || batch
                .rows
                .iter()
                .filter(|row| accepted.contains(&row.row_id))
                .count()
                != accepted.len()
        {
            return Err(conflict());
        }
        let mut receipt = HistoryDraftReceipt {
            operation_id: input.operation_id.clone(),
            file_version_id: input.file_version_id.clone(),
            content_digest: input.content_digest.clone(),
            mapping_digest: input.mapping_digest.clone(),
            accepted: accepted.len(),
            reported: 0,
            uncertain: 0,
            unknown: 0,
            review_required: 0,
            applications: 0,
            contacts: 0,
            unknown_kind: 0,
            review_kind: 0,
            rows: Vec::new(),
            state: "draft_only",
        };
        for row in batch
            .rows
            .iter()
            .filter(|row| accepted.contains(&row.row_id))
        {
            match row.outcome {
                "reported" => receipt.reported += 1,
                "uncertain" => receipt.uncertain += 1,
                "unknown" => receipt.unknown += 1,
                "review_required" => receipt.review_required += 1,
                _ => return Err(conflict()),
            }
            match row.record_kind {
                "application" => receipt.applications += 1,
                "contact" => receipt.contacts += 1,
                "unknown" => receipt.unknown_kind += 1,
                "review_required" => receipt.review_kind += 1,
                _ => return Err(conflict()),
            }
            receipt.rows.push(HistoryDraftRow {
                row_id: row.row_id.clone(),
                outcome: row.outcome,
                record_kind: row.record_kind,
            });
        }
        Ok(receipt)
    }
    pub fn save(&self, mut input: HistoryDraftInput) -> Result<HistoryDraftReceipt, VacancyError> {
        let receipt = self.receipt(&input)?;
        input.mapping.reported_values.sort();
        input.mapping.uncertain_values.sort();
        input.mapping.application_values.sort();
        input.mapping.contact_values.sort();
        let mapping = serde_json::to_string(&input.mapping).map_err(|_| invalid())?;
        let accepted = serde_json::to_string(&input.accepted_row_ids).map_err(|_| invalid())?;
        let mut db = self.connection(true)?.ok_or_else(VacancyError::store)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let prior: Option<(String,String,String,String,String)> = tx.query_row("SELECT source_id,source_digest,mapping_digest,mapping,accepted FROM history_drafts WHERE operation=?", [&input.operation_id], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
        if let Some(prior) = prior {
            if prior
                != (
                    input.file_version_id,
                    input.content_digest,
                    input.mapping_digest,
                    mapping,
                    accepted,
                )
            {
                return Err(conflict());
            }
            return Ok(receipt);
        }
        tx.execute("INSERT INTO history_drafts(operation,source_id,source_digest,mapping_digest,mapping,accepted) VALUES(?,?,?,?,?,?)", params![input.operation_id,input.file_version_id,input.content_digest,input.mapping_digest,mapping,accepted])?;
        tx.commit()?;
        Ok(receipt)
    }
    pub fn get(&self, operation: &str) -> Result<Option<HistoryDraftReceipt>, VacancyError> {
        if !uuid(operation) {
            return Err(invalid());
        }
        let Some(db) = self.connection(false)? else {
            return Ok(None);
        };
        let row: Option<(String,String,String,String,String)> = db.query_row("SELECT source_id,source_digest,mapping_digest,mapping,accepted FROM history_drafts WHERE operation=?", [operation], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
        let Some((file_version_id, content_digest, mapping_digest, mapping, accepted)) = row else {
            return Ok(None);
        };
        let input = HistoryDraftInput {
            operation_id: operation.to_owned(),
            file_version_id,
            content_digest,
            mapping_digest,
            mapping: serde_json::from_str(&mapping).map_err(|_| conflict())?,
            accepted_row_ids: serde_json::from_str(&accepted).map_err(|_| conflict())?,
        };
        self.receipt(&input).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draft_is_idempotent_and_rechecked_against_original_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let docs = DocumentStore::new(dir.path());
        let raw = br#"{"version":1,"rows":[{"status":"sent"},{"status":"waiting"}]}"#.to_vec();
        let source = crate::career_history::inspect_history(raw).unwrap();
        let item =
            crate::career_documents::inspect_history_document("history.json", &source).unwrap();
        let meta = item.metadata();
        let saved = docs
            .import(
                &item,
                &meta.token,
                &meta.content_digest,
                "history",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let mapping = HistoryMapping {
            source_authority: None,
            posting_id: None,
            advertised_url: None,
            destination: None,
            channel: None,
            date: None,
            outcome: "status".into(),
            reported_values: vec!["sent".into()],
            uncertain_values: vec!["waiting".into()],
            record_kind: None,
            application_values: vec![],
            contact_values: vec![],
        };
        let batch = map_saved_history(
            &docs,
            &saved.file_version_id,
            &saved.content_digest,
            &mapping,
        )
        .unwrap();
        let input = HistoryDraftInput {
            operation_id: Uuid::new_v4().to_string(),
            file_version_id: saved.file_version_id,
            content_digest: saved.content_digest,
            mapping_digest: batch.mapping_digest,
            mapping,
            accepted_row_ids: batch.rows.into_iter().map(|row| row.row_id).collect(),
        };
        let first = HistoryDraftStore::new(dir.path())
            .save(input.clone())
            .unwrap();
        assert_eq!(
            first,
            HistoryDraftStore::new(dir.path())
                .save(input.clone())
                .unwrap()
        );
        assert_eq!(
            Some(first),
            HistoryDraftStore::new(dir.path())
                .get(&input.operation_id)
                .unwrap()
        );
        let mut conflict = input.clone();
        conflict.accepted_row_ids.pop();
        assert!(HistoryDraftStore::new(dir.path()).save(conflict).is_err());
        let db = rusqlite::Connection::open(dir.path().join("career-documents.sqlite3")).unwrap();
        db.execute(
            "UPDATE document_versions SET bytes=?",
            [b"tampered".as_slice()],
        )
        .unwrap();
        assert!(
            HistoryDraftStore::new(dir.path())
                .get(&input.operation_id)
                .is_err()
        );
    }
}
