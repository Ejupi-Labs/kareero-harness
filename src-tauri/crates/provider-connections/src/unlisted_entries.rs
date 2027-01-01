//! The password store entries of a connection which was stopped while it was
//! saved. Their names are written into the record of changes before the first
//! secret is saved, and compared with the list afterwards, so that an entry
//! which no connection uses is removed and no other is touched. The contract
//! gives the states.

use std::path::Path;

use rusqlite::OptionalExtension;

use crate::{
    actions::{between_changes, open_marker, replace_marker},
    config::ProviderStore,
    vault::{SecretRef, Vault},
};

/// Beside the marker, which earlier versions read alone.
const TABLE: &str = "entries_being_saved";
const FAILED: &str = "connection_status_unavailable";

/// Write the names of the entries which the running change is about to save,
/// first into the list and then into the record. The caller holds the lock of
/// changes and has recorded the request.
pub(crate) fn name_before_saving(
    catalog: &Path,
    entries: &[&SecretRef],
) -> Result<(), &'static str> {
    ProviderStore::open(catalog)
        .and_then(|mut list| list.expect_entries(entries))
        .map_err(|_| FAILED)?;
    replace_marker(catalog, |tx| {
        tx.execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS {TABLE}(name TEXT PRIMARY KEY NOT NULL) STRICT"
        ))
        .map_err(|_| FAILED)?;
        for entry in entries {
            tx.execute(
                &format!("INSERT OR IGNORE INTO {TABLE}(name) VALUES(?1)"),
                [entry.id()],
            )
            .map_err(|_| FAILED)?;
        }
        Ok(())
    })
}

/// The names in the record. A record of an earlier version has none.
pub(crate) fn named(catalog: &Path) -> Result<Vec<SecretRef>, &'static str> {
    let Some(db) = open_marker(catalog)? else {
        return Ok(Vec::new());
    };
    let table = db
        .query_row(
            "SELECT name FROM sqlite_schema WHERE type='table' AND name=?1",
            [TABLE],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|_| FAILED)?;
    if table.is_none() {
        return Ok(Vec::new());
    }
    let mut query = db
        .prepare(&format!("SELECT name FROM {TABLE}"))
        .map_err(|_| FAILED)?;
    let rows = query
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|_| FAILED)?;
    let mut entries = Vec::new();
    for name in rows {
        // A name which Kareero did not write is no entry it may remove.
        if let Ok(entry) = SecretRef::parse(&name.map_err(|_| FAILED)?) {
            entries.push(entry);
        }
    }
    Ok(entries)
}

fn forget(catalog: &Path, entries: &[SecretRef]) {
    if entries.is_empty() {
        return;
    }
    // A name which cannot be forgotten is compared again next time.
    let _ = replace_marker(catalog, |tx| {
        for entry in entries {
            tx.execute(&format!("DELETE FROM {TABLE} WHERE name=?1"), [entry.id()])
                .map_err(|_| FAILED)?;
        }
        Ok(())
    });
}

/// The recorded names which the list has given to a connection, and those which
/// it can call unused. Neither while the list cannot be read, and a name which
/// the list knows nothing about is in neither. The caller holds the lock of
/// changes, so no change which could still list one is running.
fn judged(catalog: &Path) -> (Vec<SecretRef>, Vec<SecretRef>) {
    let Ok(entries) = named(catalog) else {
        return Default::default();
    };
    if entries.is_empty() {
        return Default::default();
    }
    let Ok(list) = ProviderStore::entry_names(catalog) else {
        return Default::default();
    };
    let (used, unlisted): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|entry| list.used.contains(&entry.id()));
    let unused = unlisted
        .into_iter()
        .filter(|entry| list.expected.contains(&entry.id()))
        .collect();
    (used, unused)
}

/// Forget the names in use and answer the unused ones.
fn unlisted(catalog: &Path) -> Vec<SecretRef> {
    let (used, unused) = judged(catalog);
    forget(catalog, &used);
    unused
}

fn remove<V: Vault + ?Sized>(vault: &V, entries: Vec<SecretRef>) -> Vec<SecretRef> {
    entries
        .into_iter()
        .filter(|entry| vault.remove_unasked(entry).is_ok())
        .collect()
}

/// The comparison at the end of a change, which still holds the lock of changes.
pub(crate) fn remove_after_change<V: Vault + ?Sized>(catalog: &Path, vault: &V) {
    forget(catalog, &remove(vault, unlisted(catalog)));
}

/// The comparison when a program starts. The password store can be slow, so the
/// lock of changes is not held while it is asked: a name which is not listed now
/// belongs to a change which has ended, and no later change uses it again.
pub(crate) fn remove_at_start<V: Vault + ?Sized>(catalog: &Path, vault: &V) {
    // Nothing is created where there is nothing to compare.
    if !named(catalog).is_ok_and(|entries| !entries.is_empty()) {
        return;
    }
    let Some(unused) = between_changes(catalog, || unlisted(catalog)) else {
        return;
    };
    // A locked macOS keychain can show a dialog when asked to remove.
    if cfg!(target_os = "macos") {
        return;
    }
    let gone = remove(vault, unused);
    between_changes(catalog, || forget(catalog, &gone));
}

/// Whether the record names an entry which the list can call unused, while no
/// change is running which might still list it.
pub fn may_remain(catalog: &Path) -> bool {
    if !named(catalog).is_ok_and(|entries| !entries.is_empty()) {
        return false;
    }
    between_changes(catalog, || !judged(catalog).1.is_empty()).unwrap_or(false)
}
