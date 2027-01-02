//! Reviewed history mapping drafts. Campaign staging and dedup are separate.
use crate::{
    career_document_db::{self, BoundDatabase, StoreKind},
    career_documents::DocumentStore,
    career_history::{HistoryKindOverride, HistoryMapping, HistoryRow, map_saved_history},
    vacancies::VacancyError,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};
use uuid::{Uuid, Variant};

pub(crate) const APP: i64 = 0x4b484452;
pub(crate) const SCHEMA: &str = "CREATE TABLE history_drafts(operation TEXT PRIMARY KEY NOT NULL,source_id TEXT NOT NULL,source_digest TEXT NOT NULL,mapping_digest TEXT NOT NULL,mapping TEXT NOT NULL,accepted TEXT NOT NULL) STRICT";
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_draft_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_mapping_digest: Option<String>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_kind_basis: Option<&'static str>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDraftSummary {
    pub operation_id: String,
    pub file_version_id: String,
    pub filename: String,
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
    pub state: &'static str,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDraftPage {
    pub drafts: Vec<HistoryDraftSummary>,
    pub next_before: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryKindPreview {
    pub base_draft_id: String,
    pub base_mapping_digest: String,
    pub file_version_id: String,
    pub content_digest: String,
    pub mapping_digest: String,
    pub preview_digest: String,
    pub accepted: usize,
    pub applications: usize,
    pub contacts: usize,
    pub unknown_kind: usize,
    pub review_kind: usize,
    pub reported: usize,
    pub uncertain: usize,
    pub unknown: usize,
    pub review_required: usize,
    pub rows: Vec<HistoryRow>,
    pub existing: Option<HistoryDraftReceipt>,
}
pub struct HistoryDraftStore(PathBuf);
impl HistoryDraftStore {
    pub fn new(profile: &Path) -> Self {
        Self(profile.to_owned())
    }
    fn connection(&self, create: bool) -> Result<Option<BoundDatabase>, VacancyError> {
        let Some(mut bound) = career_document_db::open(
            &self.0,
            "history-mapping-drafts.sqlite3",
            create,
            StoreKind::History,
        )?
        else {
            return Ok(None);
        };
        let tx = bound.db.transaction_with_behavior(if create {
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
        career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)?;
        tx.commit()?;
        bound.recheck()?;
        Ok(Some(bound))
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
            || input
                .mapping
                .record_kind_overrides
                .iter()
                .any(|choice| !accepted.contains(&choice.row_id))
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
            base_draft_id: input.mapping.record_kind_base_draft_id.clone(),
            base_mapping_digest: input.mapping.record_kind_base_mapping_digest.clone(),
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
                record_kind_basis: row.record_kind_basis,
            });
        }
        Ok(receipt)
    }
    fn verify_parent(
        &self,
        db: &Connection,
        input: &HistoryDraftInput,
    ) -> Result<(), VacancyError> {
        let Some(parent) = input.mapping.record_kind_base_draft_id.as_deref() else {
            return Ok(());
        };
        if !uuid(parent) || parent == input.operation_id {
            return Err(conflict());
        }
        let row: Option<(String,String,String,String,String)>=db.query_row("SELECT source_id,source_digest,mapping_digest,mapping,accepted FROM history_drafts WHERE operation=? AND length(CAST(source_id AS BLOB))<=36 AND length(CAST(source_digest AS BLOB))<=64 AND length(CAST(mapping_digest AS BLOB))<=64 AND length(CAST(mapping AS BLOB))<=131072 AND length(CAST(accepted AS BLOB))<=262144",[parent],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
        let (file_version_id, content_digest, mapping_digest, mapping, accepted) =
            row.ok_or_else(conflict)?;
        let base = HistoryDraftInput {
            operation_id: parent.to_owned(),
            file_version_id,
            content_digest,
            mapping_digest,
            mapping: serde_json::from_str(&mapping).map_err(|_| conflict())?,
            accepted_row_ids: serde_json::from_str(&accepted).map_err(|_| conflict())?,
        };
        self.receipt(&base)?;
        let mut expected: BTreeMap<_, _> = base
            .mapping
            .record_kind_overrides
            .iter()
            .map(|choice| (choice.row_id.clone(), choice.kind))
            .collect();
        for choice in &input.mapping.record_kind_changes {
            expected.insert(choice.row_id.clone(), choice.kind);
        }
        let actual: BTreeMap<_, _> = input
            .mapping
            .record_kind_overrides
            .iter()
            .map(|choice| (choice.row_id.clone(), choice.kind))
            .collect();
        let mut a = base.mapping.clone();
        let mut b = input.mapping.clone();
        a.record_kind_base_draft_id = None;
        b.record_kind_base_draft_id = None;
        a.record_kind_base_mapping_digest = None;
        b.record_kind_base_mapping_digest = None;
        a.record_kind_overrides.clear();
        b.record_kind_overrides.clear();
        a.record_kind_changes.clear();
        b.record_kind_changes.clear();
        let base_rows: HashSet<_> = base.accepted_row_ids.iter().collect();
        let current_rows: HashSet<_> = input.accepted_row_ids.iter().collect();
        if input.mapping.record_kind_base_mapping_digest.as_deref()
            != Some(base.mapping_digest.as_str())
            || base.file_version_id != input.file_version_id
            || base.content_digest != input.content_digest
            || base_rows != current_rows
            || expected != actual
            || a != b
            || base.mapping.record_kind_base_draft_id.as_deref()
                == Some(input.operation_id.as_str())
        {
            return Err(conflict());
        }
        Ok(())
    }
    fn equivalent(
        &self,
        db: &Connection,
        input: &HistoryDraftInput,
    ) -> Result<Option<HistoryDraftReceipt>, VacancyError> {
        let mut mapping = input.mapping.clone();
        mapping.reported_values.sort();
        mapping.uncertain_values.sort();
        mapping.application_values.sort();
        mapping.contact_values.sort();
        mapping
            .record_kind_overrides
            .sort_by(|a, b| a.row_id.cmp(&b.row_id));
        mapping
            .record_kind_changes
            .sort_by(|a, b| a.row_id.cmp(&b.row_id));
        let encoded = serde_json::to_string(&mapping).map_err(|_| invalid())?;
        let accepted = serde_json::to_string(&input.accepted_row_ids).map_err(|_| invalid())?;
        let ids: Vec<String> = {
            let mut statement = db.prepare("SELECT operation FROM history_drafts WHERE source_id=? AND source_digest=? AND mapping_digest=? AND mapping=? AND accepted=? AND length(CAST(operation AS BLOB))<=36 ORDER BY operation LIMIT 2")?;
            let matches = statement.query_map(
                params![
                    input.file_version_id,
                    input.content_digest,
                    input.mapping_digest,
                    encoded,
                    accepted
                ],
                |r| r.get(0),
            )?;
            matches.collect::<Result<_, _>>()?
        };
        if ids.len() > 1 {
            return Err(conflict());
        }
        match ids.first() {
            None => Ok(None),
            Some(id) => Ok(Some(self.read_verified(db, id)?.ok_or_else(conflict)?.1)),
        }
    }
    pub fn save(&self, input: HistoryDraftInput) -> Result<HistoryDraftReceipt, VacancyError> {
        self.save_inner(input, false)
    }
    fn save_inner(
        &self,
        mut input: HistoryDraftInput,
        revision: bool,
    ) -> Result<HistoryDraftReceipt, VacancyError> {
        if input.mapping.record_kind_base_draft_id.is_some() != revision {
            return Err(conflict());
        }
        let receipt = self.receipt(&input)?;
        input.mapping.reported_values.sort();
        input.mapping.uncertain_values.sort();
        input.mapping.application_values.sort();
        input.mapping.contact_values.sort();
        input
            .mapping
            .record_kind_overrides
            .sort_by(|a, b| a.row_id.cmp(&b.row_id));
        input
            .mapping
            .record_kind_changes
            .sort_by(|a, b| a.row_id.cmp(&b.row_id));
        let mapping = serde_json::to_string(&input.mapping).map_err(|_| invalid())?;
        let accepted = serde_json::to_string(&input.accepted_row_ids).map_err(|_| invalid())?;
        let mut bound = self.connection(true)?.ok_or_else(VacancyError::store)?;
        let tx = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        self.verify_parent(&tx, &input)?;
        let prior: Option<(String,String,String,String,String)> = tx.query_row("SELECT source_id,source_digest,mapping_digest,mapping,accepted FROM history_drafts WHERE operation=? AND length(CAST(source_id AS BLOB))<=36 AND length(CAST(source_digest AS BLOB))<=64 AND length(CAST(mapping_digest AS BLOB))<=64 AND length(CAST(mapping AS BLOB))<=131072 AND length(CAST(accepted AS BLOB))<=262144", [&input.operation_id], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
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
            career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)?;
            tx.commit()?;
            bound.recheck()?;
            return Ok(receipt);
        }
        if revision && let Some(existing) = self.equivalent(&tx, &input)? {
            career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)?;
            tx.commit()?;
            bound.recheck()?;
            return Ok(existing);
        }
        tx.execute("INSERT INTO history_drafts(operation,source_id,source_digest,mapping_digest,mapping,accepted) VALUES(?,?,?,?,?,?)", params![input.operation_id,input.file_version_id,input.content_digest,input.mapping_digest,mapping,accepted])?;
        career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)?;
        tx.commit()?;
        bound.recheck()?;
        Ok(receipt)
    }
    fn read_verified(
        &self,
        db: &Connection,
        operation: &str,
    ) -> Result<Option<(HistoryDraftInput, HistoryDraftReceipt)>, VacancyError> {
        if !uuid(operation) {
            return Err(invalid());
        }
        let row: Option<[Option<String>; 5]> = db
            .query_row(
                "SELECT CASE WHEN length(CAST(source_id AS BLOB))<=36 THEN source_id END,
                    CASE WHEN length(CAST(source_digest AS BLOB))<=64 THEN source_digest END,
                    CASE WHEN length(CAST(mapping_digest AS BLOB))<=64 THEN mapping_digest END,
                    CASE WHEN length(CAST(mapping AS BLOB))<=131072 THEN mapping END,
                    CASE WHEN length(CAST(accepted AS BLOB))<=262144 THEN accepted END
             FROM history_drafts WHERE operation=?",
                [operation],
                |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?]),
            )
            .optional()?;
        let Some(
            [
                file_version_id,
                content_digest,
                mapping_digest,
                mapping,
                accepted,
            ],
        ) = row
        else {
            return Ok(None);
        };
        let input = HistoryDraftInput {
            operation_id: operation.to_owned(),
            file_version_id: file_version_id.ok_or_else(conflict)?,
            content_digest: content_digest.ok_or_else(conflict)?,
            mapping_digest: mapping_digest.ok_or_else(conflict)?,
            mapping: serde_json::from_str(&mapping.ok_or_else(conflict)?)
                .map_err(|_| conflict())?,
            accepted_row_ids: serde_json::from_str(&accepted.ok_or_else(conflict)?)
                .map_err(|_| conflict())?,
        };
        let receipt = self.receipt(&input)?;
        self.verify_parent(db, &input)?;
        Ok(Some((input, receipt)))
    }
    fn get_verified(
        &self,
        operation: &str,
    ) -> Result<Option<(HistoryDraftInput, HistoryDraftReceipt)>, VacancyError> {
        if !uuid(operation) {
            return Err(invalid());
        }
        let Some(mut bound) = self.connection(false)? else {
            return Ok(None);
        };
        let tx = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Deferred)?;
        let result = self.read_verified(&tx, operation)?;
        career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)?;
        tx.commit()?;
        bound.recheck()?;
        Ok(result)
    }
    pub fn read_for_staging(
        &self,
        operation: &str,
    ) -> Result<Option<HistoryDraftInput>, VacancyError> {
        Ok(self.get_verified(operation)?.map(|(input, _)| input))
    }
    pub fn get(&self, operation: &str) -> Result<Option<HistoryDraftReceipt>, VacancyError> {
        Ok(self.get_verified(operation)?.map(|(_, receipt)| receipt))
    }
    fn prepare_kind_revision(
        &self,
        base_id: &str,
        overrides: Vec<HistoryKindOverride>,
        operation_id: String,
    ) -> Result<(HistoryDraftInput, HistoryKindPreview), VacancyError> {
        if !uuid(base_id) || !uuid(&operation_id) || base_id == operation_id {
            return Err(invalid());
        }
        let base = self.read_for_staging(base_id)?.ok_or_else(conflict)?;
        let mut mapping = base.mapping.clone();
        mapping.record_kind_base_draft_id = Some(base_id.to_owned());
        mapping.record_kind_base_mapping_digest = Some(base.mapping_digest.clone());
        mapping.record_kind_changes = overrides.clone();
        let mut merged: BTreeMap<_, _> = mapping
            .record_kind_overrides
            .into_iter()
            .map(|choice| (choice.row_id.clone(), choice))
            .collect();
        let mut changed = HashSet::new();
        for choice in overrides {
            if !changed.insert(choice.row_id.clone()) {
                return Err(invalid());
            }
            merged.insert(choice.row_id.clone(), choice);
        }
        mapping.record_kind_overrides = merged.into_values().collect();
        let batch = map_saved_history(
            &DocumentStore::new(&self.0),
            &base.file_version_id,
            &base.content_digest,
            &mapping,
        )?;
        let input = HistoryDraftInput {
            operation_id,
            file_version_id: base.file_version_id.clone(),
            content_digest: base.content_digest.clone(),
            mapping_digest: batch.mapping_digest.clone(),
            mapping,
            accepted_row_ids: base.accepted_row_ids.clone(),
        };
        let receipt = self.receipt(&input)?;
        let mut accepted = base.accepted_row_ids.clone();
        accepted.sort_unstable();
        let binding = serde_json::to_vec(&(
            "history-kind-revision-v1",
            base_id,
            &base.file_version_id,
            &base.content_digest,
            &batch.mapping_digest,
            &accepted,
        ))
        .map_err(|_| invalid())?;
        let preview_digest = format!("{:x}", Sha256::digest(binding));
        let selected: HashSet<_> = accepted.iter().collect();
        let rows = batch
            .rows
            .into_iter()
            .filter(|row| selected.contains(&row.row_id))
            .collect();
        let preview = HistoryKindPreview {
            base_draft_id: base_id.to_owned(),
            base_mapping_digest: base.mapping_digest.clone(),
            file_version_id: base.file_version_id,
            content_digest: base.content_digest,
            mapping_digest: batch.mapping_digest,
            preview_digest,
            accepted: receipt.accepted,
            applications: receipt.applications,
            contacts: receipt.contacts,
            unknown_kind: receipt.unknown_kind,
            review_kind: receipt.review_kind,
            reported: receipt.reported,
            uncertain: receipt.uncertain,
            unknown: receipt.unknown,
            review_required: receipt.review_required,
            rows,
            existing: None,
        };
        Ok((input, preview))
    }
    pub fn preview_kind_revision(
        &self,
        base_id: &str,
        overrides: Vec<HistoryKindOverride>,
    ) -> Result<HistoryKindPreview, VacancyError> {
        let (input, mut preview) =
            self.prepare_kind_revision(base_id, overrides, Uuid::new_v4().to_string())?;
        let Some(mut bound) = self.connection(false)? else {
            return Ok(preview);
        };
        let tx = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Deferred)?;
        self.verify_parent(&tx, &input)?;
        preview.existing = self.equivalent(&tx, &input)?;
        career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)?;
        tx.commit()?;
        bound.recheck()?;
        Ok(preview)
    }
    pub fn save_kind_revision(
        &self,
        base_id: &str,
        overrides: Vec<HistoryKindOverride>,
        preview_digest: &str,
        operation_id: String,
    ) -> Result<HistoryDraftReceipt, VacancyError> {
        let (input, preview) = self.prepare_kind_revision(base_id, overrides, operation_id)?;
        if preview.preview_digest != preview_digest {
            return Err(conflict());
        }
        self.save_inner(input, true)
    }
    pub fn list(&self, before: Option<&str>) -> Result<HistoryDraftPage, VacancyError> {
        if before.is_some_and(|id| !uuid(id)) {
            return Err(invalid());
        }
        let Some(mut bound) = self.connection(false)? else {
            return if before.is_none() {
                Ok(HistoryDraftPage {
                    drafts: Vec::new(),
                    next_before: None,
                })
            } else {
                Err(conflict())
            };
        };
        let tx = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Deferred)?;
        let boundary: Option<i64> = match before {
            Some(id) => Some(
                tx.query_row(
                    "SELECT rowid FROM history_drafts WHERE operation=?",
                    [id],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or_else(conflict)?,
            ),
            None => None,
        };
        let ids: Vec<String> = {
            let mut statement = tx.prepare("SELECT COALESCE(CASE WHEN length(CAST(operation AS BLOB))<=36 THEN operation END,'') FROM history_drafts WHERE (?1 IS NULL OR rowid<?1) ORDER BY rowid DESC LIMIT 21")?;
            let rows = statement.query_map([boundary], |r| r.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        let more = ids.len() > 20;
        let mut drafts = Vec::new();
        for id in ids.into_iter().take(20) {
            let (input, receipt) = self.read_verified(&tx, &id)?.ok_or_else(conflict)?;
            let (filename, _) = DocumentStore::new(&self.0)
                .read_named_history_source(&input.file_version_id, &input.content_digest)?;
            drafts.push(HistoryDraftSummary {
                operation_id: receipt.operation_id,
                file_version_id: receipt.file_version_id,
                filename,
                content_digest: receipt.content_digest,
                mapping_digest: receipt.mapping_digest,
                accepted: receipt.accepted,
                reported: receipt.reported,
                uncertain: receipt.uncertain,
                unknown: receipt.unknown,
                review_required: receipt.review_required,
                applications: receipt.applications,
                contacts: receipt.contacts,
                unknown_kind: receipt.unknown_kind,
                review_kind: receipt.review_kind,
                state: receipt.state,
            });
        }
        let next_before = if more {
            drafts.last().map(|draft| draft.operation_id.clone())
        } else {
            None
        };
        career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)?;
        tx.commit()?;
        bound.recheck()?;
        Ok(HistoryDraftPage {
            drafts,
            next_before,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_revision_previews_then_saves_a_new_source_bound_draft() {
        use crate::career_history::{ExplicitHistoryKind, HistoryKindOverride};
        let dir = tempfile::tempdir().unwrap();
        let cold_root = std::env::var_os("KAREERO_HISTORY_KIND_WRITE_ROOT");
        let root = cold_root.as_deref().map(Path::new).unwrap_or(dir.path());
        let docs = DocumentStore::new(root);
        let raw=br#"{"version":1,"rows":[{"status":"sent","id":"1"},{"status":"waiting","id":"2"},{"status":"sent","id":"3"}]}"#.to_vec();
        let source = crate::career_history::inspect_history(raw).unwrap();
        let item =
            crate::career_documents::inspect_history_document("synthetic.json", &source).unwrap();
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
            posting_id: Some("id".into()),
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
            record_kind_overrides: vec![],
            record_kind_base_draft_id: None,
            record_kind_base_mapping_digest: None,
            record_kind_changes: vec![],
        };
        let batch = map_saved_history(
            &docs,
            &saved.file_version_id,
            &saved.content_digest,
            &mapping,
        )
        .unwrap();
        let rows: Vec<_> = batch.rows.iter().map(|row| row.row_id.clone()).collect();
        let base_id = std::env::var("KAREERO_HISTORY_KIND_BASE")
            .unwrap_or_else(|_| Uuid::new_v4().to_string());
        let drafts = HistoryDraftStore::new(root);
        drafts
            .save(HistoryDraftInput {
                operation_id: base_id.clone(),
                file_version_id: saved.file_version_id,
                content_digest: saved.content_digest,
                mapping_digest: batch.mapping_digest,
                mapping,
                accepted_row_ids: rows.clone(),
            })
            .unwrap();
        let db_path = root.join("history-mapping-drafts.sqlite3");
        let before = std::fs::read(&db_path).unwrap();
        let choices = vec![
            HistoryKindOverride {
                row_id: rows[0].clone(),
                kind: ExplicitHistoryKind::Application,
            },
            HistoryKindOverride {
                row_id: rows[1].clone(),
                kind: ExplicitHistoryKind::Contact,
            },
        ];
        let preview = drafts
            .preview_kind_revision(&base_id, choices.clone())
            .unwrap();
        assert!(preview.existing.is_none());
        let concurrent_preview = drafts
            .preview_kind_revision(&base_id, choices.clone())
            .unwrap();
        assert!(concurrent_preview.existing.is_none());
        assert_eq!(concurrent_preview.preview_digest, preview.preview_digest);
        assert_eq!(
            (
                preview.accepted,
                preview.applications,
                preview.contacts,
                preview.unknown_kind
            ),
            (3, 1, 1, 1)
        );
        assert_eq!((preview.reported, preview.uncertain), (2, 1));
        assert_eq!(std::fs::read(&db_path).unwrap(), before);
        let op = std::env::var("KAREERO_HISTORY_KIND_OPERATION")
            .unwrap_or_else(|_| Uuid::new_v4().to_string());
        assert!(
            drafts
                .save_kind_revision(&base_id, choices.clone(), &"0".repeat(64), op.clone())
                .is_err()
        );
        let receipt = drafts
            .save_kind_revision(
                &base_id,
                choices.clone(),
                &preview.preview_digest,
                op.clone(),
            )
            .unwrap();
        assert_eq!(receipt.base_draft_id.as_deref(), Some(base_id.as_str()));
        assert_eq!(
            (receipt.applications, receipt.contacts, receipt.unknown_kind),
            (1, 1, 1)
        );
        if cold_root.is_some() {
            return;
        }
        let before_duplicate = std::fs::read(&db_path).unwrap();
        let retry_id = Uuid::new_v4().to_string();
        let same = drafts
            .save_kind_revision(
                &base_id,
                choices.clone(),
                &concurrent_preview.preview_digest,
                retry_id.clone(),
            )
            .unwrap();
        assert_eq!(same.operation_id, op);
        assert!(drafts.get(&retry_id).unwrap().is_none());
        assert_eq!(std::fs::read(&db_path).unwrap(), before_duplicate);
        let passive = drafts
            .preview_kind_revision(&base_id, choices.clone())
            .unwrap();
        assert_eq!(passive.existing.unwrap().operation_id, op);
        assert_eq!(std::fs::read(&db_path).unwrap(), before_duplicate);
        let mut distinct = choices.clone();
        distinct[0].kind = ExplicitHistoryKind::Contact;
        let other = drafts
            .preview_kind_revision(&base_id, distinct.clone())
            .unwrap();
        assert!(other.existing.is_none());
        assert_ne!(other.mapping_digest, preview.mapping_digest);
        let other_id = Uuid::new_v4().to_string();
        assert_eq!(
            drafts
                .save_kind_revision(&base_id, distinct, &other.preview_digest, other_id.clone())
                .unwrap()
                .operation_id,
            other_id
        );
        let mut bypass = drafts.read_for_staging(&op).unwrap().unwrap();
        bypass.operation_id = Uuid::new_v4().to_string();
        bypass
            .mapping
            .record_kind_overrides
            .retain(|entry| entry.row_id != rows[0]);
        assert!(drafts.save(bypass).is_err());
        assert_eq!(
            drafts
                .save_kind_revision(
                    &base_id,
                    choices.clone(),
                    &preview.preview_digest,
                    op.clone()
                )
                .unwrap(),
            receipt
        );
        assert_eq!(
            HistoryDraftStore::new(dir.path()).get(&op).unwrap(),
            Some(receipt)
        );
        assert_eq!(drafts.get(&base_id).unwrap().unwrap().unknown_kind, 3);
        let next_choice = vec![HistoryKindOverride {
            row_id: rows[2].clone(),
            kind: ExplicitHistoryKind::Application,
        }];
        let next = drafts
            .preview_kind_revision(&op, next_choice.clone())
            .unwrap();
        let (mut omitted, _) = drafts
            .prepare_kind_revision(&op, next_choice.clone(), Uuid::new_v4().to_string())
            .unwrap();
        omitted
            .mapping
            .record_kind_overrides
            .retain(|entry| entry.row_id != rows[0]);
        omitted.mapping_digest = crate::career_history::map_saved_history(
            &DocumentStore::new(root),
            &omitted.file_version_id,
            &omitted.content_digest,
            &omitted.mapping,
        )
        .unwrap()
        .mapping_digest;
        assert!(drafts.save_inner(omitted, true).is_err());
        assert_eq!(
            (next.applications, next.contacts, next.unknown_kind),
            (2, 1, 0)
        );
        let next_receipt = drafts
            .save_kind_revision(
                &op,
                next_choice,
                &next.preview_digest,
                Uuid::new_v4().to_string(),
            )
            .unwrap();
        assert_eq!(next_receipt.base_draft_id.as_deref(), Some(op.as_str()));
        let mut wrong = vec![HistoryKindOverride {
            row_id: "0".repeat(64),
            kind: ExplicitHistoryKind::Application,
        }];
        assert!(
            drafts
                .preview_kind_revision(&base_id, wrong.clone())
                .is_err()
        );
        wrong[0].row_id = rows[0].clone();
        wrong.push(wrong[0].clone());
        assert!(drafts.preview_kind_revision(&base_id, wrong).is_err());
        let intact = drafts.read_for_staging(&base_id).unwrap().unwrap();
        for (column, original) in [
            ("source_id", &intact.file_version_id),
            ("source_digest", &intact.content_digest),
            ("mapping_digest", &intact.mapping_digest),
        ] {
            let sql = format!("UPDATE history_drafts SET {column}=? WHERE operation=?");
            {
                let db = Connection::open(&db_path).unwrap();
                db.execute(&sql, params!["x".repeat(4096), &base_id])
                    .unwrap();
            }
            assert!(drafts.get(&op).is_err());
            {
                let db = Connection::open(&db_path).unwrap();
                db.execute(&sql, params![original, &base_id]).unwrap();
            }
        }
        let mut changed = drafts.read_for_staging(&base_id).unwrap().unwrap();
        changed.mapping.reported_values.clear();
        let revised = map_saved_history(
            &docs,
            &changed.file_version_id,
            &changed.content_digest,
            &changed.mapping,
        )
        .unwrap();
        {
            let db = Connection::open(&db_path).unwrap();
            db.execute(
                "UPDATE history_drafts SET mapping=?,mapping_digest=? WHERE operation=?",
                params![
                    serde_json::to_string(&changed.mapping).unwrap(),
                    revised.mapping_digest,
                    base_id
                ],
            )
            .unwrap();
        }
        assert!(drafts.get(&op).is_err());
        assert!(
            drafts
                .save_kind_revision(
                    &base_id,
                    choices,
                    &preview.preview_digest,
                    Uuid::new_v4().to_string()
                )
                .is_err()
        );
    }

    #[test]
    fn kind_revision_survives_writer_exit_without_a_second_write() {
        let dir = tempfile::tempdir().unwrap();
        let base = Uuid::new_v4().to_string();
        let operation = Uuid::new_v4().to_string();
        let executable = std::env::current_exe().unwrap();
        let writer=std::process::Command::new(&executable)
            .args(["--exact","career_history_drafts::tests::kind_revision_previews_then_saves_a_new_source_bound_draft","--nocapture"])
            .env("KAREERO_HISTORY_KIND_WRITE_ROOT",dir.path()).env("KAREERO_HISTORY_KIND_BASE",&base).env("KAREERO_HISTORY_KIND_OPERATION",&operation).output().unwrap();
        assert!(
            writer.status.success(),
            "writer failed: {}",
            String::from_utf8_lossy(&writer.stderr)
        );
        assert!(String::from_utf8_lossy(&writer.stdout).contains("1 passed"));
        let reader = std::process::Command::new(executable)
            .args([
                "--exact",
                "career_history_drafts::tests::cold_kind_revision_reader_child",
                "--nocapture",
            ])
            .env("KAREERO_HISTORY_KIND_READ_ROOT", dir.path())
            .env("KAREERO_HISTORY_KIND_BASE", &base)
            .env("KAREERO_HISTORY_KIND_OPERATION", &operation)
            .output()
            .unwrap();
        assert!(
            reader.status.success(),
            "reader failed: {}",
            String::from_utf8_lossy(&reader.stderr)
        );
        assert!(String::from_utf8_lossy(&reader.stdout).contains("1 passed"));
    }

    #[test]
    fn cold_kind_revision_reader_child() {
        let Some(root) = std::env::var_os("KAREERO_HISTORY_KIND_READ_ROOT") else {
            return;
        };
        let root = Path::new(&root);
        let base = std::env::var("KAREERO_HISTORY_KIND_BASE").unwrap();
        let operation = std::env::var("KAREERO_HISTORY_KIND_OPERATION").unwrap();
        let history_before = std::fs::read(root.join("history-mapping-drafts.sqlite3")).unwrap();
        let source_before = std::fs::read(root.join("career-documents.sqlite3")).unwrap();
        let store = HistoryDraftStore::new(root);
        let saved = store.get(&operation).unwrap().unwrap();
        assert_eq!(saved.base_draft_id.as_deref(), Some(base.as_str()));
        assert_eq!(
            (
                saved.accepted,
                saved.applications,
                saved.contacts,
                saved.unknown_kind
            ),
            (3, 1, 1, 1)
        );
        assert_eq!((saved.reported, saved.uncertain), (2, 1));
        let original = store.get(&base).unwrap().unwrap();
        assert_eq!(
            saved.base_mapping_digest.as_deref(),
            Some(original.mapping_digest.as_str())
        );
        assert_eq!(original.unknown_kind, 3);
        let saved_input = store.read_for_staging(&operation).unwrap().unwrap();
        let passive = store
            .preview_kind_revision(&base, saved_input.mapping.record_kind_changes)
            .unwrap();
        assert_eq!(passive.existing.unwrap().operation_id, operation);
        let db = Connection::open_with_flags(
            root.join("history-mapping-drafts.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let count: i64 = db
            .query_row(
                "SELECT count(*) FROM history_drafts WHERE operation=?",
                [&operation],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
        drop(db);
        assert_eq!(
            std::fs::read(root.join("history-mapping-drafts.sqlite3")).unwrap(),
            history_before
        );
        assert_eq!(
            std::fs::read(root.join("career-documents.sqlite3")).unwrap(),
            source_before
        );
    }

    #[test]
    fn matching_publication_keeps_contact_and_uncertain_application_distinct() {
        let dir = tempfile::tempdir().unwrap();
        let docs = DocumentStore::new(dir.path());
        let raw = br#"{"version":1,"rows":[{"authority":"synthetic","posting":"42","status":"uncertain","kind":"application"},{"authority":"synthetic","posting":"42","status":"reported","kind":"contact"}]}"#.to_vec();
        let source = crate::career_history::inspect_history(raw).unwrap();
        let item =
            crate::career_documents::inspect_history_document("synthetic-history.json", &source)
                .unwrap();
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
            source_authority: Some("authority".into()),
            posting_id: Some("posting".into()),
            advertised_url: None,
            destination: None,
            channel: None,
            date: None,
            outcome: "status".into(),
            reported_values: vec!["reported".into()],
            uncertain_values: vec!["uncertain".into()],
            record_kind: Some("kind".into()),
            application_values: vec!["application".into()],
            contact_values: vec!["contact".into()],
            record_kind_overrides: vec![],
            record_kind_base_draft_id: None,
            record_kind_base_mapping_digest: None,
            record_kind_changes: vec![],
        };
        let batch = map_saved_history(
            &docs,
            &saved.file_version_id,
            &saved.content_digest,
            &mapping,
        )
        .unwrap();
        let contact_row = batch
            .rows
            .iter()
            .find(|row| row.record_kind == "contact")
            .unwrap()
            .row_id
            .clone();
        let application_row = batch
            .rows
            .iter()
            .find(|row| row.record_kind == "application")
            .unwrap()
            .row_id
            .clone();
        let input = HistoryDraftInput {
            operation_id: Uuid::new_v4().to_string(),
            file_version_id: saved.file_version_id,
            content_digest: saved.content_digest,
            mapping_digest: batch.mapping_digest,
            mapping,
            accepted_row_ids: batch.rows.into_iter().map(|row| row.row_id).collect(),
        };
        HistoryDraftStore::new(dir.path())
            .save(input.clone())
            .unwrap();
        let reopened = HistoryDraftStore::new(dir.path());
        let exact = reopened
            .read_for_staging(&input.operation_id)
            .unwrap()
            .unwrap();
        assert_eq!(exact.accepted_row_ids, input.accepted_row_ids);
        let page = reopened.list(None).unwrap();
        let summary = &page.drafts[0];
        assert_eq!(
            (
                summary.applications,
                summary.contacts,
                summary.uncertain,
                summary.reported
            ),
            (1, 1, 1, 1)
        );
        assert_eq!(summary.state, "draft_only");
        let mut contact_only = input.clone();
        contact_only.operation_id = Uuid::new_v4().to_string();
        contact_only.accepted_row_ids = vec![contact_row];
        reopened.save(contact_only.clone()).unwrap();
        let mut outside = contact_only.clone();
        outside.operation_id = Uuid::new_v4().to_string();
        outside
            .mapping
            .record_kind_overrides
            .push(crate::career_history::HistoryKindOverride {
                row_id: application_row,
                kind: crate::career_history::ExplicitHistoryKind::Application,
            });
        outside.mapping_digest = map_saved_history(
            &docs,
            &outside.file_version_id,
            &outside.content_digest,
            &outside.mapping,
        )
        .unwrap()
        .mapping_digest;
        assert!(reopened.save(outside).is_err());
        let page = reopened.list(None).unwrap();
        let contact = page
            .drafts
            .iter()
            .find(|row| row.operation_id == contact_only.operation_id)
            .unwrap();
        assert_eq!(
            (contact.applications, contact.contacts, contact.reported),
            (0, 1, 1)
        );
    }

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
            record_kind_overrides: vec![],
            record_kind_base_draft_id: None,
            record_kind_base_mapping_digest: None,
            record_kind_changes: vec![],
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
        let reopened = HistoryDraftStore::new(dir.path());
        let exact = reopened
            .read_for_staging(&input.operation_id)
            .unwrap()
            .unwrap();
        assert_eq!(exact.file_version_id, input.file_version_id);
        assert_eq!(exact.content_digest, input.content_digest);
        assert_eq!(exact.mapping_digest, input.mapping_digest);
        assert_eq!(exact.accepted_row_ids, input.accepted_row_ids);
        let page = reopened.list(None).unwrap();
        assert_eq!(page.drafts.len(), 1);
        assert_eq!(page.drafts[0].filename, "history.json");
        assert_eq!(
            (
                page.drafts[0].accepted,
                page.drafts[0].reported,
                page.drafts[0].uncertain
            ),
            (2, 1, 1)
        );
        assert_eq!(page.drafts[0].state, "draft_only");
        assert!(
            reopened
                .read_for_staging(&Uuid::new_v4().to_string())
                .unwrap()
                .is_none()
        );
        assert!(reopened.list(Some(&Uuid::new_v4().to_string())).is_err());
        for _ in 0..20 {
            let mut next = input.clone();
            next.operation_id = Uuid::new_v4().to_string();
            reopened.save(next).unwrap();
        }
        let first_page = reopened.list(None).unwrap();
        assert_eq!(first_page.drafts.len(), 20);
        let next_page = reopened.list(first_page.next_before.as_deref()).unwrap();
        assert_eq!(next_page.drafts.len(), 1);
        assert!(next_page.next_before.is_none());
        let sidecar = dir.path().join("history-mapping-drafts.sqlite3-shm");
        std::fs::write(&sidecar, b"untrusted").unwrap();
        assert!(
            HistoryDraftStore::new(dir.path())
                .get(&input.operation_id)
                .is_err()
        );
        assert!(
            HistoryDraftStore::new(dir.path())
                .read_for_staging(&input.operation_id)
                .is_err()
        );
        assert!(HistoryDraftStore::new(dir.path()).list(None).is_err());
        assert_eq!(std::fs::read(&sidecar).unwrap(), b"untrusted");
        std::fs::remove_file(sidecar).unwrap();
        let mut conflict = input.clone();
        conflict.accepted_row_ids.pop();
        assert!(HistoryDraftStore::new(dir.path()).save(conflict).is_err());
        let db = rusqlite::Connection::open(dir.path().join("career-documents.sqlite3")).unwrap();
        db.execute("UPDATE document_versions SET filename=?", ["x".repeat(256)])
            .unwrap();
        drop(db);
        assert!(HistoryDraftStore::new(dir.path()).list(None).is_err());
        let db = rusqlite::Connection::open(dir.path().join("career-documents.sqlite3")).unwrap();
        db.execute("UPDATE document_versions SET filename='history.json'", [])
            .unwrap();
        db.execute(
            "UPDATE document_versions SET bytes=?",
            [b"tampered".as_slice()],
        )
        .unwrap();
        drop(db);
        assert!(
            HistoryDraftStore::new(dir.path())
                .get(&input.operation_id)
                .is_err()
        );
        assert!(
            HistoryDraftStore::new(dir.path())
                .read_for_staging(&input.operation_id)
                .is_err()
        );
        assert!(HistoryDraftStore::new(dir.path()).list(None).is_err());
    }
}
