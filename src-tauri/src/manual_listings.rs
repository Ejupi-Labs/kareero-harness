use crate::{
    goal_store::GoalStore,
    goals::{ErrorCode as GoalCode, validate_id},
    store_file::{FileError, StoreFile, directory_exists},
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[cfg(test)]
#[path = "manual_listing_tests.rs"]
mod tests;

const FILE: &str = "manual-listings.sqlite3";
const APP_ID: i64 = 0x4b4d4c53;
const PAGE_SIZE: usize = 20;
const TABLE: &str = "CREATE TABLE manual_listings (
    sequence INTEGER PRIMARY KEY,
    listing_id TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    url TEXT NOT NULL,
    employer TEXT,
    excerpt TEXT,
    entered_at TEXT NOT NULL,
    goal_id TEXT
) STRICT";
const INDEX: &str =
    "CREATE INDEX manual_listings_by_goal ON manual_listings(goal_id, sequence DESC)";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportError {
    InvalidInput,
    Conflict,
    Unavailable,
    NotFound,
}

impl From<rusqlite::Error> for ImportError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Unavailable
    }
}
impl From<FileError> for ImportError {
    fn from(_: FileError) -> Self {
        Self::Unavailable
    }
}
type Result<T> = std::result::Result<T, ImportError>;

// A reviewed optional field can be null. An omitted field is an incomplete observation.
fn nullable_text<'de, D: serde::Deserializer<'de>>(
    field: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(field)
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewedListing {
    pub listing_id: String,
    pub title: String,
    pub url: String,
    #[serde(deserialize_with = "nullable_text")]
    pub employer: Option<String>,
    #[serde(deserialize_with = "nullable_text")]
    pub excerpt: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManualListing {
    pub listing_id: String,
    pub title: String,
    pub url: String,
    #[serde(deserialize_with = "nullable_text")]
    pub employer: Option<String>,
    #[serde(deserialize_with = "nullable_text")]
    pub excerpt: Option<String>,
    pub entered_at: String,
    #[serde(deserialize_with = "nullable_text")]
    pub goal_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkListing {
    pub listing: ManualListing,
    pub goal_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListingPage {
    pub listings: Vec<ManualListing>,
    pub next_after_listing_id: Option<String>,
}

fn id(value: &str) -> Result<()> {
    validate_id(value).map_err(|_| ImportError::InvalidInput)
}
fn whitespace(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}
fn text(value: &str, limit: usize) -> bool {
    !value.is_empty() && value.trim_matches(whitespace) == value && value.chars().count() <= limit
}
fn single_line(value: &str) -> bool {
    text(value, 200)
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}
fn validate_fields(
    title: &str,
    url: &str,
    employer: Option<&str>,
    excerpt: Option<&str>,
) -> Result<()> {
    if !single_line(title)
        || !text(url, 2048)
        || !employer.is_none_or(single_line)
        || !excerpt.is_none_or(|v| {
            text(v, 4000)
                && !v
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
        })
        || url
            .chars()
            .any(|c| c.is_control() || whitespace(c) || c == '\\')
    {
        return Err(ImportError::InvalidInput);
    }
    let (scheme, rest) = url.split_once("://").ok_or(ImportError::InvalidInput)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        || authority.is_empty()
        || authority.contains('@')
    {
        return Err(ImportError::InvalidInput);
    }
    let parsed = tauri::Url::parse(url).map_err(|_| ImportError::InvalidInput)?;
    if !parsed.has_host() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ImportError::InvalidInput);
    }
    Ok(())
}
impl ManualListing {
    pub(crate) fn valid(&self) -> Result<()> {
        id(&self.listing_id)?;
        if let Some(goal) = &self.goal_id {
            id(goal)?;
        }
        validate_fields(
            &self.title,
            &self.url,
            self.employer.as_deref(),
            self.excerpt.as_deref(),
        )?;
        if !self.entered_at.ends_with('Z')
            || OffsetDateTime::parse(&self.entered_at, &Rfc3339).is_err()
        {
            return Err(ImportError::InvalidInput);
        }
        Ok(())
    }
    fn matches_review(&self, review: &ReviewedListing) -> bool {
        self.listing_id == review.listing_id
            && self.title == review.title
            && self.url == review.url
            && self.employer == review.employer
            && self.excerpt == review.excerpt
    }
}
fn read_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ManualListing> {
    Ok(ManualListing {
        listing_id: row.get("listing_id")?,
        title: row.get("title")?,
        url: row.get("url")?,
        employer: row.get("employer")?,
        excerpt: row.get("excerpt")?,
        entered_at: row.get("entered_at")?,
        goal_id: row.get("goal_id")?,
    })
}
fn find(db: &Connection, listing_id: &str) -> Result<Option<ManualListing>> {
    let found = db
        .query_row(
            "SELECT * FROM manual_listings WHERE listing_id=?1",
            [listing_id],
            read_row,
        )
        .optional()?;
    if let Some(row) = &found {
        row.valid().map_err(|_| ImportError::Unavailable)?;
    }
    Ok(found)
}

pub struct ListingStore(PathBuf);

// Publishing with link(2) followed by unlink(2) could strand a two-link
// database after a crash. Only a single no-replace rename qualifies.
#[cfg(unix)]
fn publish(staging: &mut tempfile::TempPath, destination: &Path) -> std::io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let from = CString::new(staging.as_os_str().as_bytes())?;
    let to = CString::new(destination.as_os_str().as_bytes())?;
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    #[cfg(target_vendor = "apple")]
    let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
    return Err(std::io::ErrorKind::Unsupported.into());
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    if result == 0 {
        staging.disable_cleanup(true);
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

impl ListingStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self(dir.into())
    }

    fn stage_database(&self) -> Result<tempfile::TempPath> {
        // Publish the fully initialized private file once, including across simultaneous first saves.
        let staging = tempfile::Builder::new()
            .prefix(".manual-listings-init-")
            .tempfile_in(&self.0)
            .map_err(|_| ImportError::Unavailable)?
            .into_temp_path();
        {
            let mut db = Connection::open_with_flags(
                &staging,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )?;
            db.pragma_update(None, "synchronous", "EXTRA")?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(TABLE, [])?;
            tx.execute(INDEX, [])?;
            tx.pragma_update(None, "application_id", APP_ID)?;
            tx.pragma_update(None, "user_version", 1)?;
            tx.commit()?;
        }
        Ok(staging)
    }
    fn publish_database(staging: tempfile::TempPath, path: &Path) -> Result<()> {
        #[cfg(unix)]
        let result = {
            let mut staging = staging;
            publish(&mut staging, path)
        };
        #[cfg(not(unix))]
        let result = staging.persist_noclobber(path).map_err(|error| error.error);
        match result {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
            Err(_) => Err(ImportError::Unavailable),
        }
    }

    fn open(&self, write: bool, create: bool) -> Result<Option<(Connection, StoreFile)>> {
        if !directory_exists(&self.0)? {
            if !create {
                return Ok(None);
            }
            let mut directory = fs::DirBuilder::new();
            directory.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                directory.mode(0o700);
            }
            directory
                .create(&self.0)
                .map_err(|_| ImportError::Unavailable)?;
            if !directory_exists(&self.0)? {
                return Err(ImportError::Unavailable);
            }
        }
        let path = self.0.join(FILE);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => (),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                for suffix in ["-wal", "-shm", "-journal"] {
                    if !fs::symlink_metadata(self.0.join(format!("{FILE}{suffix}")))
                        .is_err_and(|e| e.kind() == ErrorKind::NotFound)
                    {
                        return Err(ImportError::Unavailable);
                    }
                }
                if !create {
                    return Ok(None);
                }
                Self::publish_database(self.stage_database()?, &path)?;
            }
            _ => return Err(ImportError::Unavailable),
        }
        let file = StoreFile::bind(&self.0, FILE, true)?;
        #[cfg(not(unix))]
        file.rollback_header(false)?;
        let mode = if write {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        } else {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        };
        let db = Connection::open_with_flags(&path, mode | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
        #[cfg(unix)]
        file.rollback_header(&db, false)?;
        db.busy_timeout(Duration::from_millis(650))?;
        let (app, version): (i64, i64) = db.query_row(
            "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let mut stmt =
            db.prepare("SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY type DESC")?;
        let definitions = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        if (app, version) != (APP_ID, 1) || definitions != [TABLE, INDEX] {
            return Err(ImportError::Unavailable);
        }
        if write {
            db.pragma_update(None, "synchronous", "EXTRA")?;
        }
        file.recheck()?;
        Ok(Some((db, file)))
    }

    fn existing_goal(&self, goal: &str) -> Result<()> {
        id(goal)?;
        GoalStore::new(&self.0)
            .get_existing_goal(goal)
            .map(|_| ())
            .map_err(|e| match e.code {
                GoalCode::GoalNotFound => ImportError::NotFound,
                _ => ImportError::Unavailable,
            })
    }

    pub fn get(&self, listing_id: &str) -> Result<Option<ManualListing>> {
        id(listing_id)?;
        let Some((db, file)) = self.open(false, false)? else {
            return Ok(None);
        };
        let found = find(&db, listing_id)?;
        file.recheck()?;
        Ok(found)
    }

    pub fn get_for_goal(&self, goal: &str, listing_id: &str) -> Result<Option<ManualListing>> {
        id(listing_id)?;
        self.existing_goal(goal)?;
        let Some((db, file)) = self.open(false, false)? else {
            return Ok(None);
        };
        let found = db
            .query_row(
                "SELECT * FROM manual_listings WHERE goal_id=?1 AND listing_id=?2",
                params![goal, listing_id],
                read_row,
            )
            .optional()?;
        if let Some(listing) = &found {
            listing.valid().map_err(|_| ImportError::Unavailable)?;
        }
        file.recheck()?;
        Ok(found)
    }

    pub fn visit_goal_listings(
        &self,
        goal: &str,
        mut visit: impl FnMut(ManualListing) -> Result<()>,
    ) -> Result<()> {
        self.existing_goal(goal)?;
        let Some((db, file)) = self.open(false, false)? else {
            return Ok(());
        };
        let mut stmt = db.prepare("SELECT * FROM manual_listings WHERE goal_id=?1")?;
        for listing in stmt.query_map([goal], read_row)? {
            let listing = listing?;
            listing.valid().map_err(|_| ImportError::Unavailable)?;
            visit(listing)?;
        }
        file.recheck()?;
        Ok(())
    }

    pub fn save(&self, input: ReviewedListing) -> Result<ManualListing> {
        id(&input.listing_id)?;
        validate_fields(
            &input.title,
            &input.url,
            input.employer.as_deref(),
            input.excerpt.as_deref(),
        )?;
        let (mut db, file) = self.open(true, true)?.ok_or(ImportError::Unavailable)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(existing) = find(&tx, &input.listing_id)? {
            file.recheck()?;
            return if existing.matches_review(&input) {
                Ok(existing)
            } else {
                Err(ImportError::Conflict)
            };
        }
        let entered_at = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|_| ImportError::Unavailable)?;
        tx.execute("INSERT INTO manual_listings(listing_id,title,url,employer,excerpt,entered_at) VALUES(?1,?2,?3,?4,?5,?6)",
            params![input.listing_id,input.title,input.url,input.employer,input.excerpt,entered_at])?;
        let saved = find(&tx, &input.listing_id)?.ok_or(ImportError::Unavailable)?;
        file.recheck()?;
        tx.commit()?;
        file.recheck()?;
        Ok(saved)
    }

    pub fn link(&self, input: LinkListing) -> Result<ManualListing> {
        input.listing.valid()?;
        self.existing_goal(&input.goal_id)?;
        let (mut db, file) = self.open(true, false)?.ok_or(ImportError::NotFound)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut current = find(&tx, &input.listing.listing_id)?.ok_or(ImportError::NotFound)?;
        if current
            .goal_id
            .as_ref()
            .is_some_and(|assigned| assigned != &input.goal_id)
            || input.listing.goal_id.is_some() && input.listing.goal_id != current.goal_id
        {
            return Err(ImportError::Conflict);
        }
        let previous_goal = current.goal_id.take();
        if current
            != (ManualListing {
                goal_id: None,
                ..input.listing
            })
        {
            return Err(ImportError::Conflict);
        }
        if previous_goal.is_none() {
            tx.execute(
                "UPDATE manual_listings SET goal_id=?1 WHERE listing_id=?2 AND goal_id IS NULL",
                params![input.goal_id, current.listing_id],
            )?;
        }
        current.goal_id = Some(input.goal_id);
        file.recheck()?;
        tx.commit()?;
        file.recheck()?;
        Ok(current)
    }

    pub fn page(&self, goal: Option<&str>, after: Option<&str>) -> Result<ListingPage> {
        if let Some(goal) = goal {
            self.existing_goal(goal)?;
        }
        if let Some(anchor) = after {
            id(anchor)?;
        }
        let Some((mut db, file)) = self.open(false, false)? else {
            return if after.is_some() {
                Err(ImportError::NotFound)
            } else {
                Ok(ListingPage {
                    listings: Vec::new(),
                    next_after_listing_id: None,
                })
            };
        };
        let tx = db.transaction()?;
        let anchor: Option<i64> = match after {
            None => None,
            Some(id) => Some(
                tx.query_row(
                    "SELECT sequence FROM manual_listings WHERE listing_id=?1 AND goal_id IS ?2",
                    params![id, goal],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(ImportError::NotFound)?,
            ),
        };
        let mut stmt = tx.prepare("SELECT * FROM manual_listings WHERE goal_id IS ?1 AND (?2 IS NULL OR sequence < ?2) ORDER BY sequence DESC LIMIT ?3")?;
        let mut listings = stmt
            .query_map(params![goal, anchor, (PAGE_SIZE + 1) as i64], read_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        for listing in &listings {
            listing.valid().map_err(|_| ImportError::Unavailable)?;
        }
        let next_after_listing_id = if listings.len() > PAGE_SIZE {
            listings.truncate(PAGE_SIZE);
            listings.last().map(|listing| listing.listing_id.clone())
        } else {
            None
        };
        file.recheck()?;
        Ok(ListingPage {
            listings,
            next_after_listing_id,
        })
    }
}
