//! The files of Kareero's ordinary stores: the checks before SQLite opens one,
//! the first save of a store, the end of a save which a stopped process left
//! behind, and the publication of a new store.

pub mod first_save;
#[cfg(feature = "test-support")]
pub mod pause;
pub mod publication;
pub mod sqlite_header;
pub mod stopped_save;
#[cfg_attr(unix, path = "store_file_unix.rs")]
pub mod store_file;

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
