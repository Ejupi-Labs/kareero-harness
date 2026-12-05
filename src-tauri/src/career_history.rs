//! Bounded inspection of an explicitly selected historical JSON source.
//! Rows are claims for review; this module does not resolve a vacancy or receipt.
use crate::vacancies::VacancyError;
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{self, MapAccess, Visitor},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt,
};

const MAX_BYTES: usize = 1024 * 1024;
const MAX_ROWS: usize = 1000;
fn invalid() -> VacancyError {
    VacancyError::new("history_invalid")
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    rows: Vec<StrictRow>,
}
struct StrictRow(BTreeMap<String, Option<String>>);
impl<'de> Deserialize<'de> for StrictRow {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RowVisitor;
        impl<'de> Visitor<'de> for RowVisitor {
            type Value = StrictRow;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a bounded row of text fields")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut row = BTreeMap::new();
                while let Some((key, value)) = map.next_entry::<String, Option<String>>()? {
                    if key.is_empty()
                        || key.len() > 80
                        || key.chars().any(char::is_control)
                        || row.len() >= 32
                        || value
                            .as_ref()
                            .is_some_and(|s| s.len() > 2048 || s.contains('\0'))
                        || row.contains_key(&key)
                    {
                        return Err(de::Error::custom("invalid row"));
                    }
                    row.insert(key, value);
                }
                Ok(StrictRow(row))
            }
        }
        deserializer.deserialize_map(RowVisitor)
    }
}

/// Private snapshot: keep original bytes in native custody, never infer authority from a row.
pub struct HistoryPreview {
    bytes: Vec<u8>,
    digest: String,
    rows: Vec<StrictRow>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySummary {
    pub content_digest: String,
    pub row_count: usize,
    pub columns: Vec<String>,
}
impl HistoryPreview {
    pub fn summary(&self) -> HistorySummary {
        let columns = self
            .rows
            .iter()
            .flat_map(|row| row.0.keys().cloned())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        HistorySummary {
            content_digest: self.digest.clone(),
            row_count: self.rows.len(),
            columns,
        }
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}
pub fn inspect_history(bytes: Vec<u8>) -> Result<HistoryPreview, VacancyError> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err(invalid());
    }
    let envelope: Envelope = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if envelope.version != 1 || envelope.rows.is_empty() || envelope.rows.len() > MAX_ROWS {
        return Err(invalid());
    }
    let columns: HashSet<_> = envelope.rows.iter().flat_map(|row| row.0.keys()).collect();
    if columns.len() > 128 {
        return Err(invalid());
    }
    Ok(HistoryPreview {
        digest: hash(&bytes),
        bytes,
        rows: envelope.rows,
    })
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryMapping {
    pub source_authority: Option<String>,
    pub posting_id: Option<String>,
    pub advertised_url: Option<String>,
    pub destination: Option<String>,
    pub channel: Option<String>,
    pub date: Option<String>,
    pub outcome: String,
    pub reported_values: Vec<String>,
    pub uncertain_values: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub application_values: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contact_values: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub record_kind_overrides: Vec<HistoryKindOverride>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_kind_base_draft_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_kind_base_mapping_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub record_kind_changes: Vec<HistoryKindOverride>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExplicitHistoryKind {
    Application,
    Contact,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryKindOverride {
    pub row_id: String,
    pub kind: ExplicitHistoryKind,
}
#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRow {
    pub row_id: String,
    pub source_authority: Option<String>,
    pub posting_id: Option<String>,
    pub advertised_url: Option<String>,
    pub destination: Option<String>,
    pub channel: Option<String>,
    pub date: Option<String>,
    pub outcome: &'static str,
    pub record_kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_kind_basis: Option<&'static str>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryBatch {
    pub file_version_id: String,
    pub content_digest: String,
    pub mapping_digest: String,
    pub rows: Vec<HistoryRow>,
}
/// A read-only mapping; the runtime must separately review and persist decisions.
pub fn map_saved_history(
    store: &crate::career_documents::DocumentStore,
    file_version_id: &str,
    content_digest: &str,
    mapping: &HistoryMapping,
) -> Result<HistoryBatch, VacancyError> {
    let bytes = store.read_history_source(file_version_id, content_digest)?;
    let preview = inspect_history(bytes)?;
    if preview.digest != content_digest {
        return Err(invalid());
    }
    let rows = map_history(&preview, mapping)?;
    let mut canonical = mapping.clone();
    canonical.reported_values.sort();
    canonical.uncertain_values.sort();
    canonical.application_values.sort();
    canonical.contact_values.sort();
    canonical
        .record_kind_overrides
        .sort_by(|a, b| a.row_id.cmp(&b.row_id));
    canonical
        .record_kind_changes
        .sort_by(|a, b| a.row_id.cmp(&b.row_id));
    let serialized = serde_json::to_vec(&canonical).map_err(|_| invalid())?;
    let mut digest = Sha256::new();
    digest.update(b"kareero-history-mapping-v1\0");
    digest.update(serialized);
    Ok(HistoryBatch {
        file_version_id: file_version_id.to_owned(),
        content_digest: content_digest.to_owned(),
        mapping_digest: format!("{:x}", digest.finalize()),
        rows,
    })
}
pub fn map_history(
    preview: &HistoryPreview,
    mapping: &HistoryMapping,
) -> Result<Vec<HistoryRow>, VacancyError> {
    if mapping.record_kind_base_draft_id.is_none() != mapping.record_kind_changes.is_empty() {
        return Err(invalid());
    }
    if mapping.record_kind_base_draft_id.is_some()
        != mapping.record_kind_base_mapping_digest.is_some()
        || mapping
            .record_kind_base_mapping_digest
            .as_deref()
            .is_some_and(|digest| {
                digest.len() != 64
                    || !digest
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
    {
        return Err(invalid());
    }
    if mapping
        .record_kind_base_draft_id
        .as_deref()
        .is_some_and(|id| {
            uuid::Uuid::parse_str(id).map_or(true, |v| {
                v.get_version_num() != 4
                    || v.get_variant() != uuid::Variant::RFC4122
                    || v.hyphenated().to_string() != id
            })
        })
    {
        return Err(invalid());
    }
    let keys = [
        &mapping.source_authority,
        &mapping.posting_id,
        &mapping.advertised_url,
        &mapping.destination,
        &mapping.channel,
        &mapping.date,
        &mapping.record_kind,
    ];
    let mut used = HashSet::new();
    if mapping.outcome.is_empty()
        || mapping.outcome.len() > 80
        || !used.insert(mapping.outcome.as_str())
    {
        return Err(invalid());
    }
    for key in keys.into_iter().flatten() {
        if key.is_empty() || key.len() > 80 || !used.insert(key.as_str()) {
            return Err(invalid());
        }
    }
    if used
        .iter()
        .any(|key| !preview.rows.iter().any(|row| row.0.contains_key(*key)))
    {
        return Err(invalid());
    }
    let mut values = HashSet::new();
    if mapping.reported_values.len() + mapping.uncertain_values.len() > 64 {
        return Err(invalid());
    }
    for value in mapping
        .reported_values
        .iter()
        .chain(&mapping.uncertain_values)
    {
        if value.is_empty() || value.len() > 128 || !values.insert(value) {
            return Err(invalid());
        }
    }
    if mapping.record_kind.is_none()
        && (!mapping.application_values.is_empty() || !mapping.contact_values.is_empty())
    {
        return Err(invalid());
    }
    let mut kinds = HashSet::new();
    if mapping.application_values.len() + mapping.contact_values.len() > 64 {
        return Err(invalid());
    }
    for value in mapping
        .application_values
        .iter()
        .chain(&mapping.contact_values)
    {
        if value.is_empty() || value.len() > 128 || !kinds.insert(value) {
            return Err(invalid());
        }
    }
    if mapping.record_kind_overrides.len() > MAX_ROWS {
        return Err(invalid());
    }
    let mut overrides = HashMap::new();
    for choice in &mapping.record_kind_overrides {
        if choice.row_id.len() != 64
            || !choice
                .row_id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || overrides
                .insert(choice.row_id.as_str(), &choice.kind)
                .is_some()
        {
            return Err(invalid());
        }
    }
    let mut changes = HashSet::new();
    for choice in &mapping.record_kind_changes {
        if !changes.insert(choice.row_id.as_str())
            || overrides
                .get(choice.row_id.as_str())
                .is_none_or(|kind| **kind != choice.kind)
        {
            return Err(invalid());
        }
    }
    let get = |row: &StrictRow, key: &Option<String>| {
        key.as_ref()
            .and_then(|k| row.0.get(k))
            .and_then(|v| v.clone())
            .filter(|v| !v.trim().is_empty())
    };
    let rows: Vec<HistoryRow> = preview
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let mut h = Sha256::new();
            h.update(b"kareero-history-row-v1\0");
            h.update(preview.digest.as_bytes());
            h.update((index as u64).to_be_bytes());
            let row_id = format!("{:x}", h.finalize());
            let value = row
                .0
                .get(&mapping.outcome)
                .and_then(|v| v.as_deref())
                .filter(|v| !v.trim().is_empty());
            let outcome = match value {
                None => "unknown",
                Some(v) if mapping.reported_values.iter().any(|x| x == v) => "reported",
                Some(v) if mapping.uncertain_values.iter().any(|x| x == v) => "uncertain",
                Some(_) => "review_required",
            };
            let kind = get(row, &mapping.record_kind);
            let inferred = match kind.as_deref() {
                None => "unknown",
                Some(v) if mapping.application_values.iter().any(|x| x == v) => "application",
                Some(v) if mapping.contact_values.iter().any(|x| x == v) => "contact",
                Some(_) => "review_required",
            };
            let record_kind = match overrides.get(row_id.as_str()) {
                Some(ExplicitHistoryKind::Application) => "application",
                Some(ExplicitHistoryKind::Contact) => "contact",
                None => inferred,
            };
            let record_kind_basis = overrides
                .contains_key(row_id.as_str())
                .then_some("person_selected");
            HistoryRow {
                row_id,
                source_authority: get(row, &mapping.source_authority),
                posting_id: get(row, &mapping.posting_id),
                advertised_url: get(row, &mapping.advertised_url),
                destination: get(row, &mapping.destination),
                channel: get(row, &mapping.channel),
                date: get(row, &mapping.date),
                outcome,
                record_kind,
                record_kind_basis,
            }
        })
        .collect();
    let ids: HashSet<_> = rows.iter().map(|row| row.row_id.as_str()).collect();
    if overrides.keys().any(|id| !ids.contains(id)) {
        return Err(invalid());
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mapping() -> HistoryMapping {
        HistoryMapping {
            source_authority: Some("source".into()),
            posting_id: Some("posting".into()),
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
        }
    }
    #[test]
    fn explicitly_classified_rows_keep_outcomes_and_canonical_mapping_identity() {
        use crate::career_documents::{DocumentStore, inspect_history_document};
        use uuid::Uuid;
        let rows: Vec<_> = (0..61).map(|i| {
            let status = match i {
                23..39 => "waiting",
                39..53 => "unclassified",
                _ => "sent",
            };
            serde_json::json!({"source":"synthetic","posting": (i != 52).then(|| i.to_string()),"status":status})
        }).collect();
        let bytes = serde_json::to_vec(&serde_json::json!({"version":1,"rows":rows})).unwrap();
        let preview = inspect_history(bytes).unwrap();
        let original = map_history(&preview, &mapping()).unwrap();
        assert!(original.iter().all(|row| row.record_kind == "unknown"));
        assert!(original.iter().all(|row| row.record_kind_basis.is_none()));
        let mut chosen = mapping();
        chosen.record_kind_overrides = original
            .iter()
            .enumerate()
            .map(|(i, row)| HistoryKindOverride {
                row_id: row.row_id.clone(),
                kind: if i < 53 {
                    ExplicitHistoryKind::Application
                } else {
                    ExplicitHistoryKind::Contact
                },
            })
            .collect();
        let revised = map_history(&preview, &chosen).unwrap();
        assert!(revised[52].posting_id.is_none());
        assert!(
            revised
                .iter()
                .all(|row| row.record_kind_basis == Some("person_selected"))
        );
        assert_eq!(
            revised
                .iter()
                .filter(|row| row.record_kind == "contact")
                .count(),
            8
        );
        assert_eq!(
            revised
                .iter()
                .filter(|row| row.record_kind == "application")
                .count(),
            53
        );
        assert!(
            revised
                .iter()
                .zip(&original)
                .all(|(a, b)| a.row_id == b.row_id && a.outcome == b.outcome)
        );
        assert_eq!(
            revised[..53]
                .iter()
                .filter(|row| row.outcome == "reported")
                .count(),
            23
        );
        assert_eq!(
            revised[..53]
                .iter()
                .filter(|row| row.outcome == "uncertain")
                .count(),
            16
        );
        assert_eq!(
            revised[..53]
                .iter()
                .filter(|row| row.outcome == "review_required")
                .count(),
            14
        );
        let dir = tempfile::tempdir().unwrap();
        let store = DocumentStore::new(dir.path());
        let snapshot = inspect_history_document("synthetic.json", &preview).unwrap();
        let saved = store
            .import(
                &snapshot,
                &snapshot.metadata().token,
                &snapshot.metadata().content_digest,
                "history",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let first = map_saved_history(
            &store,
            &saved.file_version_id,
            &saved.content_digest,
            &chosen,
        )
        .unwrap();
        chosen.record_kind_overrides.reverse();
        let second = map_saved_history(
            &store,
            &saved.file_version_id,
            &saved.content_digest,
            &chosen,
        )
        .unwrap();
        assert_eq!(first.mapping_digest, second.mapping_digest);
        assert_ne!(
            first.mapping_digest,
            map_saved_history(
                &store,
                &saved.file_version_id,
                &saved.content_digest,
                &mapping()
            )
            .unwrap()
            .mapping_digest
        );
        let mut partial = mapping();
        partial
            .record_kind_overrides
            .push(chosen.record_kind_overrides[0].clone());
        let partial_rows = map_history(&preview, &partial).unwrap();
        assert_eq!(
            partial_rows
                .iter()
                .filter(|row| row.record_kind == "unknown")
                .count(),
            60
        );
        partial
            .record_kind_overrides
            .push(partial.record_kind_overrides[0].clone());
        assert!(map_history(&preview, &partial).is_err());
        partial.record_kind_overrides.pop();
        partial.record_kind_overrides[0].row_id = "0".repeat(64);
        assert!(map_history(&preview, &partial).is_err());
    }
    #[test]
    fn mapped_rows_are_stable_claims_and_ambiguous_values_remain_reviewable() {
        let bytes = br#"{"version":1,"rows":[{"source":"sample","posting":"123","status":"sent"},{"source":null,"posting":null,"status":"unknown-value"}]}"#.to_vec();
        let preview = inspect_history(bytes.clone()).unwrap();
        let rows = map_history(&preview, &mapping()).unwrap();
        assert_eq!(rows[0].outcome, "reported");
        assert_eq!(rows[1].outcome, "review_required");
        assert!(rows[1].posting_id.is_none());
        assert_ne!(rows[0].row_id, rows[1].row_id);
        assert_eq!(
            rows,
            map_history(&inspect_history(bytes).unwrap(), &mapping()).unwrap()
        );
    }
    #[test]
    fn malformed_or_duplicate_json_is_rejected_without_partial_rows() {
        for bytes in [
            br#"{"version":1,"rows":[{"x":"a","x":"b"}]}"#.as_slice(),
            br#"{"version":1,"rows":[{"x":[1]}]}"#.as_slice(),
            br#"{"version":2,"rows":[{}]}"#.as_slice(),
        ] {
            assert!(inspect_history(bytes.to_vec()).is_err());
        }
    }
    #[test]
    fn mapping_cannot_reuse_columns_or_promote_claimed_receipts() {
        let preview = inspect_history(
            br#"{"version":1,"rows":[{"source":"x","posting":"y","status":"confirmed"}]}"#.to_vec(),
        )
        .unwrap();
        assert_eq!(
            map_history(&preview, &mapping()).unwrap()[0].outcome,
            "review_required"
        );
        let mut bad = mapping();
        bad.posting_id = Some("source".into());
        assert!(map_history(&preview, &bad).is_err());
        let mut bad = mapping();
        bad.uncertain_values.push("sent".into());
        assert!(map_history(&preview, &bad).is_err());
    }
    #[test]
    fn contact_is_not_promoted_and_old_mapping_serialization_is_unchanged() {
        let old = mapping();
        assert_eq!(
            serde_json::to_string(&old).unwrap(),
            r#"{"sourceAuthority":"source","postingId":"posting","advertisedUrl":null,"destination":null,"channel":null,"date":null,"outcome":"status","reportedValues":["sent"],"uncertainValues":["waiting"]}"#
        );
        let preview = inspect_history(br#"{"version":1,"rows":[{"source":"x","posting":"y","status":"sent","kind":"message"}]}"#.to_vec()).unwrap();
        assert_eq!(
            map_history(&preview, &old).unwrap()[0].record_kind,
            "unknown"
        );
        let mut mapped = mapping();
        mapped.record_kind = Some("kind".into());
        mapped.application_values.push("applied".into());
        mapped.contact_values.push("message".into());
        let result = map_history(&preview, &mapped).unwrap();
        assert_eq!(result[0].record_kind, "contact");
        assert_eq!(result[0].outcome, "reported");
        mapped.application_values.push("message".into());
        assert!(map_history(&preview, &mapped).is_err());
    }
    #[test]
    fn mapped_batch_is_bound_to_retained_source_and_refuses_wrong_digest() {
        use uuid::Uuid;
        let dir = tempfile::tempdir().unwrap();
        let store = crate::career_documents::DocumentStore::new(dir.path());
        let bytes =
            br#"{"version":1,"rows":[{"source":"sample","posting":"123","status":"sent"}]}"#
                .to_vec();
        let preview = inspect_history(bytes).unwrap();
        let doc =
            crate::career_documents::inspect_history_document("history.json", &preview).unwrap();
        let metadata = doc.metadata();
        let saved = store
            .import(
                &doc,
                &metadata.token,
                &metadata.content_digest,
                "history",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let batch = map_saved_history(
            &store,
            &saved.file_version_id,
            &saved.content_digest,
            &mapping(),
        )
        .unwrap();
        assert_eq!(batch.file_version_id, saved.file_version_id);
        assert_eq!(batch.content_digest, saved.content_digest);
        assert_eq!(batch.rows[0].outcome, "reported");
        let mut reordered = mapping();
        reordered.reported_values.push("applied".into());
        let first = map_saved_history(
            &store,
            &saved.file_version_id,
            &saved.content_digest,
            &reordered,
        )
        .unwrap();
        reordered.reported_values.reverse();
        let second = map_saved_history(
            &store,
            &saved.file_version_id,
            &saved.content_digest,
            &reordered,
        )
        .unwrap();
        assert_eq!(first.mapping_digest, second.mapping_digest);
        assert_ne!(batch.mapping_digest, first.mapping_digest);
        assert!(
            map_saved_history(&store, &saved.file_version_id, &"0".repeat(64), &mapping()).is_err()
        );
    }
    #[test]
    fn distinct_synthetic_scenarios_use_the_same_mapping_code() {
        let a = inspect_history(br#"{"version":1,"rows":[{"source":"local-a","posting":"baker-1","status":"sent","channel":"in person"}]}"#.to_vec()).unwrap();
        let b = inspect_history(br#"{"version":1,"rows":[{"source":"local-b","posting":"operations-2","status":"waiting","channel":"online"}]}"#.to_vec()).unwrap();
        let mut common = mapping();
        common.channel = Some("channel".into());
        let a = map_history(&a, &common).unwrap();
        let b = map_history(&b, &common).unwrap();
        assert_eq!(
            (a[0].outcome, a[0].channel.as_deref()),
            ("reported", Some("in person"))
        );
        assert_eq!(
            (b[0].outcome, b[0].channel.as_deref()),
            ("uncertain", Some("online"))
        );
    }
}
