//! Keep the selected personal file under its native read transaction until
//! one private company draft has been checked and stored. No bytes leave here.
use super::*;

impl DocumentStore {
    pub(crate) fn with_open_application_cv<T>(
        &self,
        original: crate::store_file::Witness,
        version: &str,
        filename: &str,
        format: &str,
        expected_digest: &str,
        visit: impl FnOnce(&dyn Fn() -> bool) -> T,
    ) -> Result<T, VacancyError> {
        if !valid_uuid(version)
            || !valid_filename(filename)
            || !matches!(format, "pdf" | "docx")
            || !valid_digest(expected_digest)
        {
            return Err(refused());
        }
        let mut bound = self.connection(false)?.ok_or_else(conflict)?;
        if bound.witness.witness().map_err(|_| conflict())? != original {
            return Err(conflict());
        }
        bound.recheck()?;
        let tx = bound.db.transaction()?;
        let bytes: Vec<u8> = tx
            .query_row(
                "SELECT bytes FROM document_versions
             WHERE version_id=?1 AND filename=?2 AND format=?3 AND digest=?4
               AND interpretation='document' AND length(bytes)=byte_length
               AND byte_length BETWEEN 1 AND ?5",
                params![
                    version,
                    filename,
                    format,
                    expected_digest,
                    DOCUMENT_LIMIT as u32
                ],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(conflict)?;
        if digest(&bytes) != expected_digest
            || origin_for_version(&tx, version)? != DocumentOrigin::Provided
        {
            return Err(conflict());
        }
        // The admitted row is still held by the original read transaction.
        drop(bytes);
        let current =
            || career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf).is_ok();
        if !current() {
            return Err(conflict());
        }
        let result = visit(&current);
        tx.commit()?;
        bound.recheck()?;
        Ok(result)
    }
}
