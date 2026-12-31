use super::GraphicalUnavailableReason::{Collision, Unavailable, Unsupported};
use super::*;

// The graphical reader additionally bounds DOCX, claim, receipt and all retained proof.
// This query returns only a bounded header record, to choose words if that read fails.
const GRAPHICAL_RECORD_LIMIT: u32 = 256 * 1024;

struct Row {
    id: Option<String>,
    plain_exists: bool,
    graphical_exists: bool,
    plain_digest: Option<Vec<u8>>,
    graphical_digest: Option<Vec<u8>>,
    graphical_record: Option<Vec<u8>>,
}

pub(super) fn positions(
    db: &rusqlite::Connection,
    goal: Uuid,
    before: Option<Uuid>,
) -> Result<(Vec<Position>, Option<Uuid>), Error> {
    if let Some(cursor) = before {
        let present: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM material_reviews WHERE goal=?1 AND operation=?2)
                 OR EXISTS(SELECT 1 FROM graphical_cv_reviews WHERE goal=?1 AND operation=?2)",
                params![goal.to_string(), cursor.to_string()],
                |row| row.get(0),
            )
            .map_err(|_| Error::StoreUnavailable)?;
        if !present {
            return Err(Error::ReviewUnavailable);
        }
    }
    // Bound each family before merging. UNION collapses a cross-family collision into
    // one cursor position. The joins discover a conflicting owner in any goal, while
    // reading record metadata only from the requested goal.
    let rows = db
        .prepare(
        "WITH positions AS MATERIALIZED (
            SELECT operation FROM (
                SELECT operation FROM material_reviews
                WHERE goal=?1 AND (?2 IS NULL OR operation<?2)
                ORDER BY operation DESC LIMIT 21
            ) UNION SELECT operation FROM (
                SELECT operation FROM graphical_cv_reviews
                WHERE goal=?1 AND (?2 IS NULL OR operation<?2)
                ORDER BY operation DESC LIMIT 21
            ) ORDER BY operation DESC LIMIT 21
        ) SELECT CASE WHEN length(CAST(positions.operation AS BLOB))=36 THEN positions.operation END,
            p.operation IS NOT NULL, g.operation IS NOT NULL,
            CASE WHEN p.goal=?1 AND g.operation IS NULL AND length(CAST(p.review_digest AS BLOB))=64 THEN CAST(p.review_digest AS BLOB) END,
            CASE WHEN g.goal=?1 AND p.operation IS NULL AND length(CAST(g.review_digest AS BLOB))=64 THEN CAST(g.review_digest AS BLOB) END,
            CASE WHEN g.goal=?1 AND p.operation IS NULL AND length(CAST(g.record AS BLOB))<=?3 THEN CAST(g.record AS BLOB) END
          FROM positions LEFT JOIN material_reviews p ON p.operation=positions.operation
          LEFT JOIN graphical_cv_reviews g ON g.operation=positions.operation
          ORDER BY positions.operation DESC",
        )
        .and_then(|mut query| {
            query.query_map(
                params![goal.to_string(), before.map(|v| v.to_string()), GRAPHICAL_RECORD_LIMIT],
                |row| {
                    Ok(Row {
                        id: row.get(0)?,
                        plain_exists: row.get(1)?,
                        graphical_exists: row.get(2)?,
                        plain_digest: row.get(3)?,
                        graphical_digest: row.get(4)?,
                        graphical_record: row.get(5)?,
                    })
                },
            )?.collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|_| Error::StoreUnavailable)?;
    let more = rows.len() > 20;
    let mut last = before;
    let mut selected = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        let id = ordered_identity(row.id, last)?;
        if index == 20 {
            break;
        }
        let position = match (row.plain_exists, row.graphical_exists) {
            (true, true) => Position::Held(id, Collision),
            // A photo edit can hold this identity as well. Hold this position
            // alone, before reading a record that another file owns.
            (true, false) => match storage_schema::require_no_graphical_review(db, id) {
                Ok(()) => review_position(db, goal, id, row.plain_digest)?,
                Err(Error::RequestConflict) => Position::Held(id, Collision),
                Err(error) => return Err(error),
            },
            (false, true) => {
                graphical_position(db, id, row.graphical_digest, row.graphical_record)?
            }
            (false, false) => return Err(Error::StoreUnavailable),
        };
        selected.push(position);
        last = Some(id);
    }
    Ok((selected, if more { last } else { None }))
}

fn graphical_position(
    db: &rusqlite::Connection,
    id: Uuid,
    digest: Option<Vec<u8>>,
    record: Option<Vec<u8>>,
) -> Result<Position, Error> {
    match storage_schema::require_no_other_graphical_owner(db, id) {
        Ok(()) => (),
        Err(Error::RequestConflict) => return Ok(Position::Held(id, Collision)),
        Err(error) => return Err(error),
    }
    let Some(review_digest) = digest.and_then(|bytes| String::from_utf8(bytes).ok()) else {
        return Ok(Position::Held(id, Unavailable));
    };
    let operation = Operation {
        operation_id: id,
        review_digest,
    };
    if validate_operation(&operation).is_err() {
        return Ok(Position::Held(id, Unavailable));
    }
    Ok(Position::Graphical { operation, record })
}

/// Words for a review whose ordinary read has failed.
fn unread_reason(record: Option<&[u8]>) -> GraphicalUnavailableReason {
    let Some(record) = record.and_then(|record| serde_json::from_slice::<Value>(record).ok())
    else {
        return Unavailable;
    };
    // Version 1 is Photo off as first reviewed; version 2 follows a photo edit.
    match record.get("version").and_then(Value::as_u64) {
        // A later version may only have changed what the frozen CV holds.
        Some(1 | 2) if unreadable::graphical_is_newer(&record) => Unsupported,
        Some(3..) => Unsupported,
        _ => Unavailable,
    }
}

pub(super) fn unavailable(
    goal_id: Uuid,
    operation_id: Uuid,
    reason: GraphicalUnavailableReason,
) -> CatalogueItem {
    CatalogueItem::GraphicalUnavailable {
        state: "graphical_unavailable",
        goal_id,
        operation_id,
        reason,
    }
}

pub(super) fn project(
    root: &Path,
    goal: Uuid,
    operation: Operation,
    record: Option<&[u8]>,
) -> CatalogueItem {
    // Check resolves historical authority independently from live editing. It receives
    // the exact selected digest; a lost, replaced or moved record cannot be substituted.
    match graphical_file::check(
        root,
        goal,
        operation.operation_id,
        Some(&operation.review_digest),
    ) {
        Ok(Some(review)) if review.operation == operation => CatalogueItem::Graphical {
            state: "graphical_cv",
            review: Box::new(review),
        },
        Err(Error::RequestConflict) => unavailable(goal, operation.operation_id, Collision),
        _ => unavailable(goal, operation.operation_id, unread_reason(record)),
    }
}
