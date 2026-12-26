use super::*;
use crate::{
    career_document_db::{check_binding, check_read_snapshot, open_bound_initialized_read},
    store_file::StoreFile,
};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

fn directory_identity(root: &Path) -> Result<(u64, u64), VacancyError> {
    let meta = fs::symlink_metadata(root).map_err(|_| VacancyError::store())?;
    if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o022 != 0 {
        return Err(VacancyError::store());
    }
    Ok((meta.dev(), meta.ino()))
}

// Establish absence only inside the same existing profile. An orphan sidecar
// or a leaf that appears during the check makes this observation uncertain.
fn bind_optional(root: &Path, leaf: &str) -> Result<Option<StoreFile>, VacancyError> {
    let profile = directory_identity(root)?;
    let path = root.join(leaf);
    let binding = match fs::symlink_metadata(&path) {
        Ok(_) => Some(StoreFile::bind(root, leaf, true).map_err(|_| VacancyError::store())?),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            for suffix in ["-wal", "-shm", "-journal"] {
                if !matches!(
                    fs::symlink_metadata(root.join(format!("{leaf}{suffix}"))),
                    Err(error) if error.kind() == ErrorKind::NotFound
                ) {
                    return Err(VacancyError::store());
                }
            }
            if !matches!(fs::symlink_metadata(&path), Err(error) if error.kind() == ErrorKind::NotFound)
            {
                return Err(VacancyError::store());
            }
            None
        }
        Err(_) => return Err(VacancyError::store()),
    };
    if directory_identity(root)? != profile {
        return Err(VacancyError::store());
    }
    if let Some(binding) = &binding
        && binding.witness().map_err(|_| VacancyError::store())?.0 != profile
    {
        return Err(VacancyError::store());
    }
    Ok(binding)
}

// The Unix SQLite VFS compares the open database inode with its current path.
fn original_handle(db: &Connection) -> Result<(), VacancyError> {
    let mut moved: std::ffi::c_int = -1;
    // The main file is owned by SQLite for this borrow. The control writes one int.
    let rc = unsafe {
        rusqlite::ffi::sqlite3_file_control(
            db.handle(),
            c"main".as_ptr(),
            rusqlite::ffi::SQLITE_FCNTL_HAS_MOVED,
            std::ptr::addr_of_mut!(moved).cast(),
        )
    };
    if rc == rusqlite::ffi::SQLITE_OK && moved == 0 {
        Ok(())
    } else {
        Err(VacancyError::store())
    }
}

fn read_bound<T>(
    root: &Path,
    leaf: &str,
    binding: &StoreFile,
    read: impl FnOnce(&Connection) -> Result<T, VacancyError>,
) -> Result<T, VacancyError> {
    let mut db = open_bound_initialized_read(binding, root, leaf)?;
    original_handle(&db)?;
    let snapshot = db.transaction()?;
    let result = read(&snapshot)?;
    check_read_snapshot(binding, root, leaf)?;
    original_handle(&snapshot)?;
    snapshot.commit()?;
    check_read_snapshot(binding, root, leaf)?;
    original_handle(&db)?;
    Ok(result)
}

pub(crate) fn read<T>(
    root: &Path,
    leaf: &str,
    read: impl FnOnce(&Connection) -> Result<T, VacancyError>,
) -> Result<Option<T>, VacancyError> {
    bind_optional(root, leaf)?
        .map(|binding| read_bound(root, leaf, &binding, read))
        .transpose()
}

pub(crate) fn write<T, U>(
    root: &Path,
    leaf: &str,
    mutate: impl FnOnce(&Connection) -> Result<T, VacancyError>,
    readback: impl FnOnce(&Connection, T) -> Result<U, VacancyError>,
) -> Result<U, VacancyError> {
    let profile = directory_identity(root)?;
    let binding = match bind_optional(root, leaf)? {
        Some(binding) => binding,
        None => {
            match OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(root.join(leaf))
            {
                Ok(file) => {
                    #[cfg(test)]
                    super::creation_tests::visible(root, leaf);
                    let binding =
                        StoreFile::bind(root, leaf, true).map_err(|_| VacancyError::store())?;
                    if !binding
                        .matches_handle(&file)
                        .map_err(|_| VacancyError::store())?
                    {
                        return Err(VacancyError::store());
                    }
                    binding
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    StoreFile::bind(root, leaf, true).map_err(|_| VacancyError::store())?
                }
                Err(_) => return Err(VacancyError::store()),
            }
        }
    };
    if binding.witness().map_err(|_| VacancyError::store())?.0 != profile {
        return Err(VacancyError::store());
    }
    check_read_snapshot(&binding, root, leaf)?;
    let mut db = Connection::open_with_flags(
        root.join(leaf),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    binding
        .rollback_header(&db, true)
        .map_err(|_| VacancyError::store())?;
    original_handle(&db)?;
    db.busy_timeout(Duration::from_millis(500))?;
    check_read_snapshot(&binding, root, leaf)?;
    db.pragma_update(None, "synchronous", "EXTRA")?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_read_snapshot(&binding, root, leaf)?;
    original_handle(&tx)?;
    let mode: String = tx.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("delete") {
        return Err(VacancyError::store());
    }
    let effect = mutate(&tx)?;
    // The transaction may now own its rollback journal.
    check_binding(&binding, root, leaf)?;
    original_handle(&tx)?;
    tx.commit()?;
    check_read_snapshot(&binding, root, leaf)?;
    original_handle(&db)?;
    drop(db);
    read_bound(root, leaf, &binding, |snapshot| readback(snapshot, effect))
}

impl VacancyStore {
    pub(crate) fn save_retained_match(
        &self,
        goal: &str,
        lead: &Lead,
        when: OffsetDateTime,
    ) -> Result<(), VacancyError> {
        let listing = &lead.listing_id;
        write(
            &self.dir,
            LEAF,
            |db| {
                Self::initialize(db)?;
                Self::retained_match_in(db, goal, listing)?;
                Self::change_in(db, goal, listing, when, Some(lead), true, None)?
                    .map(|_| ())
                    .ok_or_else(VacancyError::store)
            },
            |db, ()| {
                if Self::retained_match_in(db, goal, listing)? {
                    Ok(())
                } else {
                    Err(VacancyError::store())
                }
            },
        )
    }

    pub(crate) fn check_retained_match(
        &self,
        goal: &str,
        listing: &str,
    ) -> Result<bool, VacancyError> {
        Ok(read(&self.dir, LEAF, |db| {
            Self::retained_match_in(db, goal, listing)
        })?
        .unwrap_or(false))
    }

    fn retained_match_in(db: &Connection, goal: &str, listing: &str) -> Result<bool, VacancyError> {
        Self::validate_schema(db)?;
        let id = Self::id(goal, listing);
        let mut stmt = db.prepare(
            "SELECT goal_id,provider,listing_id,vacancy_id,checked_ns,record FROM vacancies
             WHERE (goal_id=?1 AND provider=?2 AND listing_id=?3) OR vacancy_id=?4",
        )?;
        let mut rows = stmt.query(params![goal, panta_source::INDEX_NAME, listing, id])?;
        let Some(row) = rows.next()? else {
            return Ok(false);
        };
        let saved = decode(row.get(5)?, goal, &id)?;
        let checked_at = OffsetDateTime::parse(&saved.last_checked_at, &Rfc3339)
            .map_err(|_| VacancyError::store())?;
        if row.get::<_, String>(0)? != goal
            || row.get::<_, String>(1)? != panta_source::INDEX_NAME
            || row.get::<_, String>(2)? != listing
            || row.get::<_, String>(3)? != id
            || i128::from(row.get::<_, i64>(4)?) != checked_at.unix_timestamp_nanos()
            || rows.next()?.is_some()
        {
            return Err(VacancyError::store());
        }
        Ok(true)
    }
}
