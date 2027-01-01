//! The files of Kareero's ordinary stores: the checks before SQLite opens one,
//! the first save of a store, the end of a save which a stopped process left
//! behind, and the publication of a new store. Also the rule about who can
//! write to a folder which leads to one of Kareero's files or copies.

pub mod first_save;
#[cfg(target_os = "linux")]
pub mod only_owner_writes;
#[cfg(feature = "test-support")]
pub mod pause;
pub mod publication;
pub mod sqlite_header;
pub mod stopped_save;
#[cfg_attr(unix, path = "store_file_unix.rs")]
pub mod store_file;

/// Whether `path` is this user's own folder and others can write to it, which
/// keeps a new store from being published in it. Modes are not checked on
/// Windows, so no folder is refused for them there.
pub fn others_can_write(path: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::symlink_metadata(path).is_ok_and(|m| {
            m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o022 != 0
        })
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

/// The setting of every ordinary store which writes, so that a save is on disk
/// when it returns as far as SQLite can ask for it. Call outside a transaction.
pub fn save_durably(db: &rusqlite::Connection, schema: &str) -> rusqlite::Result<()> {
    db.execute_batch(&format!(
        "PRAGMA {schema}.synchronous=EXTRA;PRAGMA fullfsync=ON;"
    ))?;
    let set: i64 = db.query_row(&format!("PRAGMA {schema}.synchronous"), [], |row| {
        row.get(0)
    })?;
    if set == 3 {
        Ok(())
    } else {
        // SQLite ignores a setting which it cannot make.
        Err(rusqlite::Error::InvalidQuery)
    }
}
