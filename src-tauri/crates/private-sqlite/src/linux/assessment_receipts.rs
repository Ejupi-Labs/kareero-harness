//! The two fixed projections share one membership expression and transaction.
use super::*;
use rusqlite::params;
use std::sync::atomic::Ordering;
use uuid::Uuid;

const MAX_RECEIPT_BYTES: i64 = 24 * 1024 * 1024;

// A differently scoped receipt is excluded before charging the payload budget.
// A malformed JSON receipt or an ambiguous assessment selector cannot prove
// nonmembership. Removing the first key reveals a duplicate at each selector.
const CLASSIFY_RECEIPTS: &str = "WITH classified AS (
    SELECT rowid, id, receipt,
        CASE
            WHEN json_type(json_remove(receipt, '$.kind'), '$.kind') IS NOT NULL THEN -1
            WHEN json_extract(receipt, '$.kind') IS NOT 'vacancy_assessment' THEN 0
            WHEN json_type(json_remove(receipt, '$.assessment'), '$.assessment') IS NOT NULL
                OR json_type(json_remove(receipt, '$.assessment.binding'), '$.assessment.binding') IS NOT NULL
                OR json_type(json_remove(receipt, '$.assessment.binding.goalId'), '$.assessment.binding.goalId') IS NOT NULL
                OR json_type(receipt, '$.assessment.binding.goalId') IS NOT 'text' THEN -1
            WHEN json_extract(receipt, '$.assessment.binding.goalId') = ?2 THEN 1
            ELSE 0
        END AS membership
    FROM main.requests
    WHERE rowid >= (SELECT rowid FROM main.requests WHERE id = ?1)
)";

pub struct AssessmentReceiptRow {
    pub row_id: i64,
    pub request_id: String,
    pub receipt: String,
}

/// Available only inside a single original held read snapshot. The caller first
/// validates the recognized Campaign store using the default reader.
pub struct AssessmentReceiptReader<'a> {
    pub(super) db: &'a Connection,
    pub(super) projection_authorized: &'a AtomicBool,
}

struct ProjectionAuthorization<'a>(&'a AtomicBool);

impl Drop for ProjectionAuthorization<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

impl AssessmentReceiptReader<'_> {
    /// Return the exact selected assessment and applicable later receipts, in
    /// descending row order. The typed domain owns their IDs and disposition.
    pub fn read(
        &self,
        goal_id: Uuid,
        selected_request_id: Uuid,
    ) -> Result<Vec<AssessmentReceiptRow>, PrivateStoreUnavailable> {
        if goal_id.is_nil()
            || selected_request_id.is_nil()
            || self.projection_authorized.swap(true, Ordering::Relaxed)
        {
            return Err(PrivateStoreUnavailable);
        }
        let _authorized = ProjectionAuthorization(self.projection_authorized);
        let ids = (selected_request_id.to_string(), goal_id.to_string());
        let budget = format!(
            "{CLASSIFY_RECEIPTS}
             SELECT sum(length(CAST(receipt AS BLOB))) FILTER (WHERE membership = 1),
                 count(*) FILTER (WHERE membership = -1),
                 count(*) FILTER (WHERE membership = 1 AND id = ?1)
             FROM classified"
        );
        let (bytes, ambiguous, selected) =
            self.db.query_row(&budget, params![ids.0, ids.1], |row| {
                Ok((
                    row.get::<_, Option<i64>>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?;
        if !matches!(bytes, Some(1..=MAX_RECEIPT_BYTES)) || ambiguous != 0 || selected != 1 {
            return Err(PrivateStoreUnavailable);
        }
        let payload = format!(
            "{CLASSIFY_RECEIPTS}
             SELECT rowid, id, receipt FROM classified WHERE membership = 1 ORDER BY rowid DESC"
        );
        let mut statement = self.db.prepare(&payload)?;
        let mut rows = statement.query(params![ids.0, ids.1])?;
        let mut receipts = Vec::new();
        while let Some(row) = rows.next()? {
            let id = row
                .get_ref(1)?
                .as_str()
                .map_err(|_| PrivateStoreUnavailable)?;
            if id.len() != 36
                || !Uuid::parse_str(id)
                    .is_ok_and(|parsed| !parsed.is_nil() && parsed.to_string() == id)
            {
                return Err(PrivateStoreUnavailable);
            }
            receipts.push(AssessmentReceiptRow {
                row_id: row.get(0)?,
                request_id: id.to_owned(),
                receipt: row.get(2)?,
            });
        }
        Ok(receipts)
    }
}
