use crate::store_file::{StoreFile, directory_exists};
use rusqlite::{Connection, OpenFlags};
use std::{fs, io::ErrorKind, path::Path, time::Duration};

pub type Result<T> = std::result::Result<T, &'static str>;
pub const UNAVAILABLE: &str = "schedule_store_unavailable";
pub fn db_error(_: rusqlite::Error) -> &'static str {
    UNAVAILABLE
}
const FILE: &str = "local-search-schedules.sqlite3";
const APP_ID: i64 = 1263752008;

const SCHEMA: &str = "
CREATE TABLE grants(id TEXT PRIMARY KEY,goal TEXT NOT NULL,terms TEXT NOT NULL,interval_s INTEGER NOT NULL,cap INTEGER NOT NULL,used INTEGER NOT NULL DEFAULT 0,status TEXT NOT NULL,revision INTEGER NOT NULL DEFAULT 1,next_due INTEGER,created INTEGER NOT NULL) STRICT;
CREATE UNIQUE INDEX current_grant ON grants(goal) WHERE status <> 'revoked';
CREATE TABLE attempts(id TEXT PRIMARY KEY,grant_id TEXT NOT NULL REFERENCES grants(id),slot TEXT NOT NULL,revision INTEGER NOT NULL,trigger TEXT NOT NULL,started INTEGER NOT NULL,finished INTEGER,status TEXT NOT NULL,new_count INTEGER NOT NULL DEFAULT 0,UNIQUE(grant_id,slot)) STRICT;
CREATE TABLE findings(goal TEXT NOT NULL,grant_id TEXT NOT NULL REFERENCES grants(id),item_key TEXT NOT NULL,revision TEXT NOT NULL,observation TEXT NOT NULL,attempt_id TEXT NOT NULL REFERENCES attempts(id),found_at INTEGER NOT NULL,PRIMARY KEY(goal,item_key,revision)) STRICT;";

pub fn connect(dir: &Path, create: bool) -> Result<Option<Connection>> {
    if !directory_exists(dir).map_err(|_| UNAVAILABLE)? {
        return if create { Err(UNAVAILABLE) } else { Ok(None) };
    }
    let path = dir.join(FILE);
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && m.len() >= 100 => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {
            for suffix in ["-wal", "-shm", "-journal"] {
                if !matches!(fs::symlink_metadata(dir.join(format!("{FILE}{suffix}"))),Err(e) if e.kind()==ErrorKind::NotFound)
                {
                    return Err(UNAVAILABLE);
                }
            }
            if !create {
                return Ok(None);
            }
            let tmp = tempfile::Builder::new()
                .prefix(".local-search-init-")
                .tempfile_in(dir)
                .map_err(|_| UNAVAILABLE)?
                .into_temp_path();
            let db = Connection::open_with_flags(
                &tmp,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )
            .map_err(db_error)?;
            db.execute_batch(SCHEMA).map_err(db_error)?;
            db.pragma_update(None, "application_id", APP_ID)
                .map_err(db_error)?;
            db.pragma_update(None, "user_version", 1)
                .map_err(db_error)?;
            drop(db);
            match tmp.persist_noclobber(&path) {
                Ok(_) => {}
                Err(e) if e.error.kind() == ErrorKind::AlreadyExists => {}
                Err(_) => return Err(UNAVAILABLE),
            }
        }
        _ => return Err(UNAVAILABLE),
    }
    let file = StoreFile::bind(dir, FILE, true).map_err(|_| UNAVAILABLE)?;
    #[cfg(not(unix))]
    file.rollback_header(false).map_err(|_| UNAVAILABLE)?;
    let db = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(db_error)?;
    #[cfg(unix)]
    file.rollback_header(&db, false).map_err(|_| UNAVAILABLE)?;
    file.recheck().map_err(|_| UNAVAILABLE)?;
    db.busy_timeout(Duration::from_secs(2)).map_err(db_error)?;
    db.execute_batch("PRAGMA foreign_keys=ON;PRAGMA synchronous=EXTRA;PRAGMA trusted_schema=OFF;")
        .map_err(db_error)?;
    let (app,version,mode):(i64,i64,String)=db.query_row("SELECT application_id,user_version,journal_mode FROM pragma_application_id,pragma_user_version,pragma_journal_mode",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(db_error)?;
    if app != APP_ID || version != 1 || mode != "delete" {
        return Err(UNAVAILABLE);
    }
    let mut expected: Vec<_> = SCHEMA
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    expected.sort_unstable();
    let actual = db.prepare("SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL AND name NOT GLOB 'sqlite_*' ORDER BY sql")
        .and_then(|mut q|q.query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()).map_err(db_error)?;
    if actual != expected {
        return Err(UNAVAILABLE);
    }
    Ok(Some(db))
}
