use super::*;
use crate::{
    career_document_db::{check_binding, check_read_snapshot, open_bound_initialized_read},
    store_file::StoreFile,
};
use std::os::unix::fs::MetadataExt;

/// The original saved-goal entry supplies the identity, even after a cold reopen.
/// A replacement at the same path cannot be its own proof of ownership.
#[derive(Clone, Copy)]
pub(crate) struct RetainedProfile<'a> {
    pub(crate) root: &'a Path,
    pub(crate) original: (u64, u64),
}

impl RetainedProfile<'_> {
    fn verify(&self) -> Result<(), VacancyError> {
        if directory_identity(self.root)? != self.original {
            return Err(VacancyError::store());
        }
        Ok(())
    }
}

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
pub(super) fn original_handle(db: &Connection) -> Result<(), VacancyError> {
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
    read_bound_with_decision(root, leaf, binding, read, Ok)
}

fn read_bound_with_decision<T, U>(
    root: &Path,
    leaf: &str,
    binding: &StoreFile,
    read: impl FnOnce(&Connection) -> Result<T, VacancyError>,
    decide: impl FnOnce(T) -> Result<U, VacancyError>,
) -> Result<U, VacancyError> {
    let mut db = open_bound_initialized_read(binding, root, leaf)?;
    original_handle(&db)?;
    let snapshot = db.transaction()?;
    let result = read(&snapshot)?;
    check_read_snapshot(binding, root, leaf)?;
    original_handle(&snapshot)?;
    // Keep the original read transaction through the qualified local decision.
    let response = decide(result)?;
    check_read_snapshot(binding, root, leaf)?;
    original_handle(&snapshot)?;
    snapshot.commit()?;
    check_read_snapshot(binding, root, leaf)?;
    original_handle(&db)?;
    Ok(response)
}

pub(crate) fn read<T>(
    profile: RetainedProfile<'_>,
    leaf: &str,
    read: impl FnOnce(&Connection) -> Result<T, VacancyError>,
) -> Result<Option<T>, VacancyError> {
    profile.verify()?;
    let result = match bind_optional(profile.root, leaf)? {
        None => None,
        Some(binding) => {
            if binding.witness().map_err(|_| VacancyError::store())?.0 != profile.original {
                return Err(VacancyError::store());
            }
            Some(read_bound(profile.root, leaf, &binding, read)?)
        }
    };
    profile.verify()?;
    Ok(result)
}

pub(crate) fn read_with_decision<T, U>(
    profile: RetainedProfile<'_>,
    leaf: &str,
    read: impl FnOnce(&Connection) -> Result<T, VacancyError>,
    decide: impl FnOnce(Option<T>) -> Result<U, VacancyError>,
) -> Result<U, VacancyError> {
    profile.verify()?;
    let result = match bind_optional(profile.root, leaf)? {
        None => {
            // No SQLite read lock exists for an absent file. Qualify absence
            // on both sides of the decision without creating a database.
            if bind_optional(profile.root, leaf)?.is_some() {
                return Err(VacancyError::store());
            }
            let result = decide(None)?;
            if bind_optional(profile.root, leaf)?.is_some() {
                return Err(VacancyError::store());
            }
            result
        }
        Some(binding) => {
            if binding.witness().map_err(|_| VacancyError::store())?.0 != profile.original {
                return Err(VacancyError::store());
            }
            read_bound_with_decision(profile.root, leaf, &binding, read, |result| {
                decide(Some(result))
            })?
        }
    };
    profile.verify()?;
    Ok(result)
}

fn bounded_text<'a>(
    row: &'a rusqlite::Row<'_>,
    field: usize,
    limit: usize,
) -> Result<&'a str, VacancyError> {
    match row.get_ref(field)? {
        rusqlite::types::ValueRef::Text(bytes) if bytes.len() <= limit => {
            std::str::from_utf8(bytes).map_err(|_| VacancyError::store())
        }
        _ => Err(VacancyError::store()),
    }
}

fn original_is_empty(binding: &StoreFile, root: &Path, leaf: &str) -> Result<bool, VacancyError> {
    let identity = binding.witness().map_err(|_| VacancyError::store())?.1;
    let metadata = fs::symlink_metadata(root.join(leaf)).map_err(|_| VacancyError::store())?;
    if (metadata.dev(), metadata.ino()) != identity {
        return Err(VacancyError::store());
    }
    binding.recheck().map_err(|_| VacancyError::store())?;
    Ok(metadata.len() == 0)
}

pub(crate) fn write<T, U>(
    destination: RetainedProfile<'_>,
    leaf: &str,
    mutate: impl FnOnce(&Connection) -> Result<T, VacancyError>,
    readback: impl FnOnce(&Connection, T) -> Result<U, VacancyError>,
    #[cfg(test)] after_commit: impl FnOnce(),
) -> Result<U, VacancyError> {
    destination.verify()?;
    let root = destination.root;
    let profile = destination.original;
    let binding = match bind_optional(root, leaf)? {
        Some(binding) => binding,
        None => super::destination_creation::publish_empty(root, leaf, Some(profile))?,
    };
    destination.verify()?;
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
    let empty = original_is_empty(&binding, root, leaf)?;
    db.pragma_update(None, "synchronous", "EXTRA")?;
    check_read_snapshot(&binding, root, leaf)?;
    let tx = db.transaction_with_behavior(if empty {
        TransactionBehavior::Deferred
    } else {
        TransactionBehavior::Immediate
    })?;
    if empty {
        // An immediate transaction on an empty file can create its journal
        // while initializing page one. Hold a real read before the first write.
        let objects: i64 = tx.query_row("SELECT count(*) FROM main.sqlite_schema", [], |row| {
            row.get(0)
        })?;
        if objects != 0 || !original_is_empty(&binding, root, leaf)? {
            return Err(VacancyError::store());
        }
    }
    original_handle(&tx)?;
    let mode: String = tx.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("delete") {
        return Err(VacancyError::store());
    }
    check_read_snapshot(&binding, root, leaf)?;
    original_handle(&tx)?;
    destination.verify()?;
    let effect = mutate(&tx)?;
    // The transaction may now own its rollback journal.
    check_binding(&binding, root, leaf)?;
    original_handle(&tx)?;
    destination.verify()?;
    tx.commit()?;
    #[cfg(test)]
    after_commit();
    check_read_snapshot(&binding, root, leaf)?;
    original_handle(&db)?;
    drop(db);
    read_bound(root, leaf, &binding, |snapshot| readback(snapshot, effect))
}

impl VacancyStore {
    #[cfg(test)]
    pub(crate) fn save_retained_match(
        &self,
        original: (u64, u64),
        goal: &str,
        lead: &Lead,
        when: OffsetDateTime,
    ) -> Result<(), VacancyError> {
        self.save_retained_match_with_commit(
            original,
            goal,
            lead,
            when,
            #[cfg(test)]
            || (),
        )
    }

    pub(crate) fn save_retained_match_with_commit(
        &self,
        original: (u64, u64),
        goal: &str,
        lead: &Lead,
        when: OffsetDateTime,
        #[cfg(test)] after_commit: impl FnOnce(),
    ) -> Result<(), VacancyError> {
        let listing = &lead.listing_id;
        write(
            RetainedProfile {
                root: &self.dir,
                original,
            },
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
            #[cfg(test)]
            after_commit,
        )
    }

    pub(crate) fn check_retained_match(
        &self,
        original: (u64, u64),
        goal: &str,
        listing: &str,
    ) -> Result<bool, VacancyError> {
        Ok(read(
            RetainedProfile {
                root: &self.dir,
                original,
            },
            LEAF,
            |db| Self::retained_match_in(db, goal, listing),
        )?
        .unwrap_or(false))
    }

    pub(crate) fn with_retained_vacancy_id<T>(
        &self,
        original: (u64, u64),
        goal: &str,
        vacancy: &str,
        decide: impl FnOnce(bool) -> Result<T, VacancyError>,
    ) -> Result<T, VacancyError> {
        read_with_decision(
            RetainedProfile {
                root: &self.dir,
                original,
            },
            LEAF,
            |db| {
                Self::validate_schema(db)?;
                let mut exact = db.prepare(
                    "SELECT goal_id,provider,listing_id FROM vacancies WHERE vacancy_id=?1",
                )?;
                let mut selected = exact.query([vacancy])?;
                let Some(saved) = selected.next()? else {
                    // A corrupted vacancy ID must not disguise the same logical
                    // listing as absence. Bound this fallback for large stores.
                    const EMPTY_CHECK_LIMIT: usize = 4_096;
                    let mut lookup = db.prepare(
                        "SELECT listing_id, vacancy_id
                         FROM vacancies WHERE goal_id=?1 AND provider=?2 LIMIT ?3",
                    )?;
                    let mut rows = lookup.query(params![
                        goal,
                        panta_source::INDEX_NAME,
                        EMPTY_CHECK_LIMIT + 1
                    ])?;
                    for index in 0..=EMPTY_CHECK_LIMIT {
                        let Some(row) = rows.next()? else {
                            return Ok(false);
                        };
                        if index == EMPTY_CHECK_LIMIT {
                            return Err(VacancyError::store());
                        }
                        let listing = bounded_text(row, 0, 500)?;
                        let found = bounded_text(row, 1, 64)?;
                        let canonical = Self::id(goal, listing);
                        if canonical != found || canonical == vacancy {
                            return Err(VacancyError::store());
                        }
                    }
                    return Err(VacancyError::store());
                };
                let listing = bounded_text(saved, 2, 500)?;
                if bounded_text(saved, 0, 36)? != goal
                    || bounded_text(saved, 1, 32)? != panta_source::INDEX_NAME
                    || Self::id(goal, listing) != vacancy
                    || !Self::retained_match_in(db, goal, listing)?
                {
                    return Err(VacancyError::store());
                }
                Ok(true)
            },
            |found| decide(found.unwrap_or(false)),
        )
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
        // The retained original provider response is bounded at 512 KiB.
        // Leave room for the normalized record and its JSON encoding.
        let saved = decode(bounded_text(row, 5, 1024 * 1024)?.to_owned(), goal, &id)?;
        let checked_at = OffsetDateTime::parse(&saved.last_checked_at, &Rfc3339)
            .map_err(|_| VacancyError::store())?;
        if bounded_text(row, 0, 36)? != goal
            || bounded_text(row, 1, 32)? != panta_source::INDEX_NAME
            || bounded_text(row, 2, 500)? != listing
            || bounded_text(row, 3, 64)? != id
            || i128::from(row.get::<_, i64>(4)?) != checked_at.unix_timestamp_nanos()
            || rows.next()?.is_some()
        {
            return Err(VacancyError::store());
        }
        Ok(true)
    }
}
