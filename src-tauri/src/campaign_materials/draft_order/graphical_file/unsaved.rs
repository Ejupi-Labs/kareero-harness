//! A review which was never saved keeps a whole Word file, with any photo in
//! it, and nothing reads that file back. The file leaves its row, and the
//! record stays byte for byte, so the review digest still holds.
use super::{Frozen, RECORD_LIMIT, decode};
use crate::campaign::Error;
use crate::campaign_materials::{draft_order::layout_preview, storage_schema};
use rusqlite::{Connection, params};
use uuid::Uuid;

/// The most file bytes which one save empties beside what it stores.
const IN_ONE_SAVE: i64 = 32 * 1024 * 1024;

/// The Word file of a review which was never saved.
pub(in crate::campaign_materials::draft_order) struct File {
    pub operation: Uuid,
    pub draft: Uuid,
    /// The file holds a photo.
    picture: bool,
    length: i64,
}

/// Every such file, of one goal or of all, the newest review first. A record
/// which cannot be read, or does not give its digest, is not one of them.
pub(in crate::campaign_materials::draft_order) fn files(
    db: &Connection,
    goal: Option<Uuid>,
) -> Result<Vec<File>, Error> {
    if !storage_schema::recognize(db)?.has_graphical_cvs() {
        return Ok(Vec::new());
    }
    type Raw = (Option<String>, Option<String>, Option<String>, i64);
    let rows: Vec<Raw> = db
        .prepare(
            "SELECT CASE WHEN length(operation)=36 THEN operation END,
               CASE WHEN length(review_digest)=64 THEN review_digest END,
               CASE WHEN length(CAST(record AS BLOB))<=?2 THEN record END,
               length(docx)
             FROM graphical_cv_reviews
             WHERE claim IS NULL AND receipt IS NULL AND length(docx)>0
               AND (?1 IS NULL OR goal=?1)
             ORDER BY rowid DESC",
        )
        .and_then(|mut rows| {
            rows.query_map(
                params![goal.map(|goal| goal.to_string()), RECORD_LIMIT as u32],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?
            .collect()
        })
        .map_err(|_| Error::StoreUnavailable)?;
    Ok(rows
        .into_iter()
        .filter_map(|(operation, digest, record, length)| {
            let operation = Uuid::parse_str(&operation?).ok()?;
            let frozen: Frozen = decode(&record?, RECORD_LIMIT).ok()?;
            (frozen.request_id == operation && frozen.operation().ok()?.review_digest == digest?)
                .then(|| File {
                    operation,
                    draft: frozen.composition.draft_id(),
                    picture: frozen.picture.is_some(),
                    length,
                })
        })
        .collect())
}

/// Empty the file of one review, if it still was never saved.
pub(in crate::campaign_materials::draft_order) fn remove(
    db: &Connection,
    operation: Uuid,
) -> Result<bool, Error> {
    db.execute(
        "UPDATE graphical_cv_reviews SET docx=X''
         WHERE operation=?1 AND claim IS NULL AND receipt IS NULL AND length(docx)>0",
        [operation.to_string()],
    )
    .map(|changed| changed == 1)
    .map_err(|_| Error::StoreUnavailable)
}

/// In the save which stores a newer review or a photo change of one CV, empty
/// the files of its earlier reviews. Beyond the limit of one save, the clean-up
/// after the window opens takes the older ones.
pub(in crate::campaign_materials::draft_order) fn remove_earlier(
    db: &Connection,
    composition: &layout_preview::Input,
    keep: Option<Uuid>,
) -> Result<(), Error> {
    let draft = composition.draft_id();
    let mut left = IN_ONE_SAVE;
    for file in files(db, Some(composition.goal_id()?))? {
        if file.draft == draft && Some(file.operation) != keep {
            left -= file.length;
            if left < 0 {
                break;
            }
            remove(db, file.operation)?;
        }
    }
    Ok(())
}

/// Empty one file of this CV which holds a photo.
pub(in crate::campaign_materials::draft_order) fn remove_one_with_photo(
    db: &Connection,
    composition: &layout_preview::Input,
) -> Result<bool, Error> {
    let draft = composition.draft_id();
    match files(db, Some(composition.goal_id()?))?
        .into_iter()
        .find(|file| file.picture && file.draft == draft)
    {
        Some(file) => remove(db, file.operation),
        None => Ok(false),
    }
}
