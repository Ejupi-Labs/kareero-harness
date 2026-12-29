//! Store immutable source definitions without sharing a database with provider data.
use super::{
    CheckedDefinition, DEFINITION_BYTES, Entry, Reply, definition, definition_json, mode_name,
    provenance_valid, read_mode, role_valid, valid_id,
};
use crate::store_file::{ProfileLifecycle, StoreFile, directory_exists};
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};
use uuid::Uuid;

pub(super) const FILE: &str = "vacancy-sources.sqlite3";
const SCHEMA: &str = "CREATE TABLE definitions (id TEXT PRIMARY KEY NOT NULL, mode TEXT NOT NULL CHECK(mode IN ('supplied','create')), definition TEXT NOT NULL, role TEXT NOT NULL, UNIQUE(mode,definition,role)) STRICT";
const APP_ID: i64 = 0x4b56_534c;
const VERSION: i64 = 1;
const LIMIT: usize = 100;
const MAX_FILE: u64 = 2 * 1024 * 1024;
const WAIT: Duration = Duration::from_millis(500);
type ProfileGate = Mutex<()>;
static OPEN: Mutex<Vec<(PathBuf, Weak<ProfileGate>)>> = Mutex::new(Vec::new());

fn gate(profile: &Path) -> Storage<Arc<ProfileGate>> {
    let mut profiles = OPEN.lock().map_err(|_| Unavailable)?;
    profiles.retain(|(_, gate)| gate.strong_count() > 0);
    if let Some(gate) = profiles
        .iter()
        .find(|(path, _)| path == profile)
        .and_then(|(_, gate)| gate.upgrade())
    {
        return Ok(gate);
    }
    if profiles.len() >= 128 {
        return Err(Unavailable);
    }
    let gate = Arc::new(Mutex::new(()));
    profiles.push((profile.into(), Arc::downgrade(&gate)));
    Ok(gate)
}

#[derive(Debug)]
struct Unavailable;

type Storage<T> = Result<T, Unavailable>;

fn absent(profile: &Path, leaf: &str, suffixes: &[&str]) -> Storage<()> {
    for suffix in suffixes {
        match fs::symlink_metadata(profile.join(format!("{leaf}{suffix}"))) {
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            _ => return Err(Unavailable),
        }
    }
    Ok(())
}

/// Required before publication, when no existing database can own a journal.
fn no_sidecars(profile: &Path, leaf: &str) -> Storage<()> {
    absent(profile, leaf, &["-journal", "-wal", "-shm"])
}

/// An existing database may own the rollback journal of an interrupted write.
fn no_write_ahead_files(profile: &Path, leaf: &str) -> Storage<()> {
    absent(profile, leaf, &["-wal", "-shm"])
}

fn rollback_journal(profile: &Path, leaf: &str) -> Storage<Option<StoreFile>> {
    let name = format!("{leaf}-journal");
    match fs::symlink_metadata(profile.join(&name)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Ok(_) => StoreFile::bind(profile, &name, true)
            .map(Some)
            .map_err(|_| Unavailable),
        Err(_) => Err(Unavailable),
    }
}

/// Read the main file alone, so that SQLite replays nothing before the file is
/// known to be this library.
fn require_library_header(db: &Connection) -> Storage<()> {
    let mut header = [0; 100];
    if crate::sqlite_header::read_header(db, c"main", &mut header).map_err(|_| Unavailable)?
        != crate::sqlite_header::HeaderRead::Present
        || &header[..16] != b"SQLite format 3\0"
        || header[18..20] != [1, 1]
        || header[60..64] != (VERSION as i32).to_be_bytes()
        || header[68..72] != (APP_ID as i32).to_be_bytes()
    {
        return Err(Unavailable);
    }
    Ok(())
}

fn present(profile: &Path) -> Storage<bool> {
    match fs::symlink_metadata(profile.join(FILE)) {
        Ok(metadata) if metadata.is_file() && metadata.len() <= MAX_FILE => Ok(true),
        Ok(_) => Err(Unavailable),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Unavailable),
    }
}

fn create_directory(profile: &Path) -> Storage<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(profile)
            .map_err(|_| Unavailable)
    }
    #[cfg(not(unix))]
    fs::create_dir_all(profile).map_err(|_| Unavailable)
}

fn connect_file(
    profile: &Path,
    leaf: &str,
    binding: &StoreFile,
    write: bool,
    allow_empty: bool,
) -> Storage<Connection> {
    #[cfg(not(unix))]
    binding
        .rollback_header(allow_empty)
        .map_err(|_| Unavailable)?;
    no_write_ahead_files(profile, leaf)?;
    let journal = rollback_journal(profile, leaf)?;
    let interrupted = journal.is_some();
    // Replaying a journal needs write access, also for a list or lookup.
    let access = if write || interrupted {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let connection = Connection::open_with_flags(
        profile.join(leaf),
        access | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(|_| Unavailable)?;
    #[cfg(unix)]
    binding
        .rollback_header(&connection, allow_empty)
        .map_err(|_| Unavailable)?;
    if let Some(journal) = journal {
        require_library_header(&connection)?;
        journal.recheck().map_err(|_| Unavailable)?;
        // The binding closes here, before SQLite may delete or replace the file.
    }
    binding.recheck().map_err(|_| Unavailable)?;
    no_write_ahead_files(profile, leaf)?;
    connection.busy_timeout(WAIT).map_err(|_| Unavailable)?;
    if interrupted && !write {
        connection
            .pragma_update(None, "query_only", "ON")
            .map_err(|_| Unavailable)?;
    }
    connection
        .pragma_update(None, "trusted_schema", "OFF")
        .map_err(|_| Unavailable)?;
    let journal: String = connection
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .map_err(|_| Unavailable)?;
    if journal != "delete" {
        return Err(Unavailable);
    }
    if write {
        connection
            .pragma_update(None, "synchronous", "EXTRA")
            .map_err(|_| Unavailable)?;
        if pragma(&connection, "PRAGMA synchronous")? != 3 {
            return Err(Unavailable);
        }
    }
    Ok(connection)
}

struct StageCleanup<'a> {
    path: PathBuf,
    directory: &'a ProfileLifecycle,
    binding: &'a StoreFile,
    root_identity: (u64, u64),
    armed: bool,
}

impl Drop for StageCleanup<'_> {
    fn drop(&mut self) {
        // The private directory gate orders cooperating writers. The
        // pathname operation is still separate from identity validation.
        if self.armed
            && self.directory.recheck(self.root_identity).is_ok()
            && self.binding.recheck().is_ok()
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn publish_empty(
    profile: &Path,
    directory: &ProfileLifecycle,
    initialize_schema: impl FnOnce(&Connection) -> Storage<()>,
    before_publish: impl FnOnce() -> Storage<()>,
) -> Storage<StoreFile> {
    let staging = tempfile::Builder::new()
        .prefix(".vacancy-sources-init-")
        // A TempPath destructor must never unlink a replacement.
        .disable_cleanup(true)
        .tempfile_in(profile)
        .map_err(|_| Unavailable)?;
    let leaf = staging
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(Unavailable)?
        .to_owned();
    let binding = StoreFile::bind(profile, &leaf, true).map_err(|_| Unavailable)?;
    let original = binding.witness().map_err(|_| Unavailable)?;
    directory.recheck(original.0).map_err(|_| Unavailable)?;
    if !binding
        .matches_handle(staging.as_file())
        .map_err(|_| Unavailable)?
    {
        return Err(Unavailable);
    }
    let mut cleanup = StageCleanup {
        path: staging.path().into(),
        directory,
        binding: &binding,
        root_identity: original.0,
        armed: true,
    };
    // Closing this separate descriptor before SQLite opens preserves POSIX
    // process-wide database locks.
    let staging = staging.into_temp_path();
    let mut db = connect_file(profile, &leaf, &binding, true, true)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| Unavailable)?;
    initialize_schema(&tx)?;
    binding.recheck().map_err(|_| Unavailable)?;
    tx.commit().map_err(|_| Unavailable)?;
    if !entries(&db)?.is_empty() {
        return Err(Unavailable);
    }
    db.close().map_err(|_| Unavailable)?;
    before_publish()?;
    directory.recheck(original.0).map_err(|_| Unavailable)?;
    binding.recheck().map_err(|_| Unavailable)?;
    no_sidecars(profile, &leaf)?;
    no_sidecars(profile, FILE)?;
    // Never open a competing destination as part of this first save.
    staging
        .persist_noclobber(profile.join(FILE))
        .map_err(|_| Unavailable)?;
    cleanup.armed = false;
    let published = StoreFile::bind(profile, FILE, true).map_err(|_| Unavailable)?;
    if published.witness().map_err(|_| Unavailable)? != original {
        return Err(Unavailable);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(profile)
            .and_then(|root| root.sync_all())
            .map_err(|_| Unavailable)?;
    }
    directory.recheck(original.0).map_err(|_| Unavailable)?;
    Ok(published)
}

fn connect(
    profile: &Path,
    write: bool,
    permit_create: bool,
) -> Storage<Option<(Connection, StoreFile, ProfileLifecycle)>> {
    if !directory_exists(profile).map_err(|_| Unavailable)? {
        if !permit_create {
            return Ok(None);
        }
        create_directory(profile)?;
    }
    let directory = ProfileLifecycle::for_materials(profile).map_err(|_| Unavailable)?;
    let existing = present(profile)?;
    // A passive or unknown store must not be repaired by SQLite. A journal is
    // left to the connection, which checks its database before any replay.
    if existing {
        no_write_ahead_files(profile, FILE)?;
    } else {
        no_sidecars(profile, FILE)?;
    }
    let binding = if existing {
        StoreFile::bind(profile, FILE, true).map_err(|_| Unavailable)?
    } else if permit_create {
        publish_empty(profile, &directory, initialize, || Ok(()))?
    } else {
        return Ok(None);
    };
    directory
        .recheck(binding.witness().map_err(|_| Unavailable)?.0)
        .map_err(|_| Unavailable)?;
    let db = connect_file(profile, FILE, &binding, write, false)?;
    Ok(Some((db, binding, directory)))
}

fn pragma(db: &Connection, sql: &str) -> Storage<i64> {
    db.query_row(sql, [], |row| row.get(0))
        .map_err(|_| Unavailable)
}

fn initialize(db: &Connection) -> Storage<()> {
    let existing: i64 = db
        .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))
        .map_err(|_| Unavailable)?;
    if existing != 0
        || pragma(db, "PRAGMA application_id")? != 0
        || pragma(db, "PRAGMA user_version")? != 0
    {
        return Err(Unavailable);
    }
    db.execute(SCHEMA, []).map_err(|_| Unavailable)?;
    db.pragma_update(None, "application_id", APP_ID)
        .map_err(|_| Unavailable)?;
    db.pragma_update(None, "user_version", VERSION)
        .map_err(|_| Unavailable)
}

fn validate(db: &Connection) -> Storage<()> {
    if pragma(db, "PRAGMA application_id")? != APP_ID
        || pragma(db, "PRAGMA user_version")? != VERSION
    {
        return Err(Unavailable);
    }
    let size = pragma(db, "PRAGMA page_size")?;
    let count = pragma(db, "PRAGMA page_count")?;
    if size <= 0 || count <= 0 || size.saturating_mul(count) > MAX_FILE as i64 {
        return Err(Unavailable);
    }
    let mut statement = db
        .prepare("SELECT type,name,tbl_name,sql FROM sqlite_schema ORDER BY name LIMIT 4")
        .map_err(|_| Unavailable)?;
    let mut rows = statement.query([]).map_err(|_| Unavailable)?;
    for (kind, name, sql) in [
        ("table", "definitions", Some(SCHEMA)),
        ("index", "sqlite_autoindex_definitions_1", None),
        ("index", "sqlite_autoindex_definitions_2", None),
    ] {
        let row = rows.next().map_err(|_| Unavailable)?.ok_or(Unavailable)?;
        let same = (|| -> rusqlite::Result<bool> {
            Ok(
                row.get_ref(0)? == rusqlite::types::ValueRef::Text(kind.as_bytes())
                    && row.get_ref(1)? == rusqlite::types::ValueRef::Text(name.as_bytes())
                    && row.get_ref(2)? == rusqlite::types::ValueRef::Text(b"definitions")
                    && row.get_ref(3)?
                        == sql.map_or(rusqlite::types::ValueRef::Null, |sql| {
                            rusqlite::types::ValueRef::Text(sql.as_bytes())
                        }),
            )
        })()
        .map_err(|_| Unavailable)?;
        if !same {
            return Err(Unavailable);
        }
    }
    if rows.next().map_err(|_| Unavailable)?.is_some() {
        return Err(Unavailable);
    }
    let check = db
        .query_row("PRAGMA quick_check(1)", [], |row| {
            Ok(row.get_ref(0)? == rusqlite::types::ValueRef::Text(b"ok"))
        })
        .map_err(|_| Unavailable)?;
    if !check {
        return Err(Unavailable);
    }
    Ok(())
}

fn text<'a>(row: &'a rusqlite::Row<'_>, column: usize, maximum: usize) -> Storage<&'a str> {
    let value = row
        .get_ref(column)
        .map_err(|_| Unavailable)?
        .as_str()
        .map_err(|_| Unavailable)?;
    if value.len() > maximum {
        Err(Unavailable)
    } else {
        Ok(value)
    }
}

fn entries(db: &Connection) -> Storage<Vec<Entry>> {
    validate(db)?;
    let mut query = db.prepare("SELECT id,mode,definition,role FROM definitions ORDER BY definition,mode,role,id LIMIT 101")
        .map_err(|_| Unavailable)?;
    let mut rows = query.query([]).map_err(|_| Unavailable)?;
    let mut entries: Vec<Entry> = Vec::new();
    while let Some(row) = rows.next().map_err(|_| Unavailable)? {
        if entries.len() == LIMIT {
            return Err(Unavailable);
        }
        let id = text(row, 0, 36)?;
        let mode = read_mode(text(row, 1, 8)?).ok_or(Unavailable)?;
        let raw = text(row, 2, DEFINITION_BYTES)?;
        let role = text(row, 3, 320)?;
        let definition = definition(raw).map_err(|_| Unavailable)?;
        if !valid_id(id)
            || !role_valid(role)
            || !provenance_valid(mode, &definition)
            || definition_json(&definition) != raw
            || entries
                .iter()
                .any(|entry| entry.id == id || entry.same_rules(mode, &definition, role))
        {
            return Err(Unavailable);
        }
        entries.push(Entry {
            id: id.into(),
            mode,
            definition,
            role: role.into(),
        });
    }
    Ok(entries)
}

fn with_read(profile: &Path, found: impl FnOnce(Vec<Entry>) -> Reply) -> Storage<Reply> {
    let gate = gate(profile)?;
    let _guard = gate.try_lock().map_err(|_| Unavailable)?;
    let Some((mut db, binding, _directory)) = connect(profile, false, false)? else {
        return Ok(found(Vec::new()));
    };
    let tx = db.transaction().map_err(|_| Unavailable)?;
    let result = found(entries(&tx)?);
    tx.rollback().map_err(|_| Unavailable)?;
    let closed = db.close();
    if closed.is_err() || binding.recheck().is_err() {
        return Err(Unavailable);
    }
    Ok(result)
}

fn with_write(
    profile: &Path,
    create: bool,
    mutate: impl FnOnce(&Connection, Vec<Entry>) -> Storage<(Reply, bool)>,
) -> Storage<Reply> {
    let gate = gate(profile)?;
    let _guard = gate.try_lock().map_err(|_| Unavailable)?;
    let Some((mut db, binding, _directory)) = connect(profile, true, create)? else {
        return Ok(Reply::Stale);
    };
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| Unavailable)?;
    let original = entries(&tx)?;
    binding.recheck().map_err(|_| Unavailable)?;
    let (result, changed) = mutate(&tx, original)?;
    if changed {
        entries(&tx)?;
        binding.recheck().map_err(|_| Unavailable)?;
        if tx.commit().is_err() {
            return Ok(Reply::Unconfirmed);
        }
    } else {
        tx.rollback().map_err(|_| Unavailable)?;
    }
    if db.close().is_err() || binding.recheck().is_err() {
        return if changed {
            Ok(Reply::Unconfirmed)
        } else {
            Err(Unavailable)
        };
    }
    Ok(result)
}

pub(super) fn list(profile: &Path) -> Reply {
    with_read(profile, |entries| Reply::Listed { entries }).unwrap_or(Reply::Unavailable)
}

pub(super) fn open(profile: &Path, requested: Entry) -> Reply {
    with_read(profile, |all| {
        match all.into_iter().find(|row| {
            row.id == requested.id
                && row.same_rules(requested.mode, &requested.definition, &requested.role)
        }) {
            Some(entry) => Reply::Opened { entry },
            None => Reply::Stale,
        }
    })
    .unwrap_or(Reply::Unavailable)
}

pub(super) fn save(profile: &Path, checked: CheckedDefinition) -> Reply {
    with_write(profile, true, |tx, all| {
        let count = all.len();
        if let Some(entry) = all
            .into_iter()
            .find(|row| row.same_rules(checked.mode, &checked.definition, &checked.role))
        {
            return Ok((
                Reply::Saved {
                    entry,
                    created: false,
                },
                false,
            ));
        }
        if count == LIMIT {
            return Ok((Reply::Full, false));
        }
        let id = Uuid::new_v4().hyphenated().to_string();
        let changed = tx
            .execute(
                "INSERT INTO definitions (id,mode,definition,role) VALUES (?1,?2,?3,?4)",
                params![
                    id,
                    mode_name(checked.mode),
                    definition_json(&checked.definition),
                    checked.role
                ],
            )
            .map_err(|_| Unavailable)?;
        if changed != 1 {
            return Err(Unavailable);
        }
        let entry = Entry {
            id,
            mode: checked.mode,
            definition: checked.definition,
            role: checked.role,
        };
        Ok((
            Reply::Saved {
                entry,
                created: true,
            },
            true,
        ))
    })
    .unwrap_or(Reply::Unavailable)
}

pub(super) fn remove(profile: &Path, requested: Entry) -> Reply {
    with_write(profile, false, |tx, all| {
        let id = requested.id;
        if !all.iter().any(|row| {
            row.id == id && row.same_rules(requested.mode, &requested.definition, &requested.role)
        }) {
            return Ok((Reply::Stale, false));
        }
        let changed = tx
            .execute(
                "DELETE FROM definitions WHERE id=?1 AND mode=?2 AND definition=?3 AND role=?4",
                params![
                    id,
                    mode_name(requested.mode),
                    definition_json(&requested.definition),
                    requested.role
                ],
            )
            .map_err(|_| Unavailable)?;
        if changed != 1 {
            return Err(Unavailable);
        }
        Ok((Reply::Removed { id }, true))
    })
    .unwrap_or(Reply::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn workshop() -> CheckedDefinition {
        let raw = json!({
            "schema":1,"name":"Workshop","publisher":"Kareero","platform":"Workshop","version":1,
            "capability":"preview_examples",
            "fields":{"id":"id","title":"title","employer":"employer","location":"location","status":"status"}
        }).to_string();
        CheckedDefinition {
            mode: read_mode("create").unwrap(),
            definition: definition(&raw).ok().unwrap(),
            role: String::new(),
        }
    }

    #[test]
    fn failed_first_publication_leaves_no_destination_and_a_normal_save_can_follow() {
        let profile = tempfile::tempdir().unwrap();
        {
            let directory = ProfileLifecycle::for_materials(profile.path()).unwrap();
            assert!(
                publish_empty(
                    profile.path(),
                    &directory,
                    |tx| {
                        initialize(tx)?;
                        assert!(!profile.path().join(FILE).exists());
                        Err(Unavailable)
                    },
                    || panic!("a rolled back schema reached publication")
                )
                .is_err()
            );
        }
        assert_eq!(profile.path().read_dir().unwrap().count(), 0);
        assert!(matches!(list(profile.path()), Reply::Listed { entries } if entries.is_empty()));
        assert_eq!(profile.path().read_dir().unwrap().count(), 0);
        assert!(matches!(
            save(profile.path(), workshop()),
            Reply::Saved { created: true, .. }
        ));
    }

    #[test]
    fn a_foreign_destination_appearing_at_publication_is_never_replaced_or_adopted() {
        let profile = tempfile::tempdir().unwrap();
        let destination = profile.path().join(FILE);
        let foreign = b"foreign destination";
        {
            let directory = ProfileLifecycle::for_materials(profile.path()).unwrap();
            assert!(
                publish_empty(profile.path(), &directory, initialize, || {
                    assert!(!destination.exists());
                    fs::write(&destination, foreign).map_err(|_| Unavailable)
                })
                .is_err()
            );
        }
        assert_eq!(profile.path().read_dir().unwrap().count(), 1);
        assert!(matches!(
            save(profile.path(), workshop()),
            Reply::Unavailable
        ));
        assert_eq!(fs::read(destination).unwrap().as_slice(), foreign);
    }

    #[test]
    fn a_substituted_staging_path_survives_failed_publication_and_cleanup() {
        let profile = tempfile::tempdir().unwrap();
        let retired = profile.path().join("retired-original");
        let mut substituted = None;
        let foreign = b"foreign staging file";
        {
            let directory = ProfileLifecycle::for_materials(profile.path()).unwrap();
            assert!(
                publish_empty(profile.path(), &directory, initialize, || {
                    let paths: Vec<_> = profile
                        .path()
                        .read_dir()
                        .unwrap()
                        .map(|row| row.unwrap().path())
                        .collect();
                    let [stage] = paths.as_slice() else {
                        panic!("expected just the initialized staging file")
                    };
                    assert!(
                        stage
                            .file_name()
                            .unwrap()
                            .to_string_lossy()
                            .starts_with(".vacancy-sources-init-")
                    );
                    fs::rename(stage, &retired).unwrap();
                    fs::write(stage, foreign).unwrap();
                    substituted = Some(stage.clone());
                    Ok(())
                })
                .is_err()
            );
        }
        let substituted = substituted.unwrap();
        assert_eq!(fs::read(&substituted).unwrap().as_slice(), foreign);
        assert!(retired.is_file());
        assert!(!profile.path().join(FILE).exists());
        assert!(matches!(
            save(profile.path(), workshop()),
            Reply::Saved { created: true, .. }
        ));
        assert_eq!(fs::read(substituted).unwrap().as_slice(), foreign);
    }

    #[cfg(unix)]
    #[test]
    fn withholds_a_read_if_the_original_profile_is_replaced_before_release() {
        let directory = tempfile::tempdir().unwrap();
        let profile = directory.path().join("profile");
        let retired = directory.path().join("retired");
        assert!(matches!(
            save(&profile, workshop()),
            Reply::Saved { created: true, .. }
        ));
        let original = fs::read(profile.join(FILE)).unwrap();
        {
            let inspection = ProfileLifecycle::for_inspection(&profile).unwrap();
            let binding = StoreFile::bind(&profile, FILE, true).unwrap();
            inspection.recheck(binding.witness().unwrap().0).unwrap();
        }
        let reply = with_read(&profile, |entries| {
            assert_eq!(entries.len(), 1);
            fs::rename(&profile, &retired).unwrap();
            fs::create_dir(&profile).unwrap();
            fs::copy(retired.join(FILE), profile.join(FILE)).unwrap();
            Reply::Listed { entries }
        });
        assert!(reply.is_err());
        assert_eq!(fs::read(retired.join(FILE)).unwrap(), original);
        assert_eq!(fs::read(profile.join(FILE)).unwrap(), original);
    }

    #[test]
    #[ignore = "child of the interrupted library write tests"]
    fn interrupted_library_write_child() {
        let root = std::env::current_dir().unwrap();
        assert!(
            root.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("interrupted-source-library-"))
        );
        let db = Connection::open(root.join("profile").join(FILE)).unwrap();
        db.execute_batch("BEGIN IMMEDIATE; DELETE FROM definitions")
            .unwrap();
        // Flushing makes SQLite synchronize the journal header before touching the
        // database. Without it the journal is left with a zeroed header.
        if root.join("flush").exists() {
            db.cache_flush().unwrap();
        }
        std::process::exit(86);
    }

    /// Save one entry, then end another process inside a transaction that deletes it.
    fn interrupted_library(hot: bool) -> (tempfile::TempDir, PathBuf, Entry) {
        let root = tempfile::Builder::new()
            .prefix("interrupted-source-library-")
            .tempdir()
            .unwrap();
        let profile = root.path().join("profile");
        let Reply::Saved { entry, .. } = save(&profile, workshop()) else {
            panic!("the fixture entry was not saved")
        };
        if hot {
            fs::write(root.path().join("flush"), b"").unwrap();
        }
        let name = module_path!().split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &format!("{name}::interrupted_library_write_child"),
                "--ignored",
            ])
            .current_dir(root.path())
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(86),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let journal = fs::read(journal_path(&profile)).unwrap();
        assert!(journal.len() > 512);
        let magic = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];
        assert_eq!(journal[..8], if hot { magic } else { [0; 8] });
        (root, profile, entry)
    }

    fn journal_path(profile: &Path) -> PathBuf {
        profile.join(format!("{FILE}-journal"))
    }

    fn listed(profile: &Path) -> Vec<String> {
        match list(profile) {
            Reply::Listed { entries } => entries.into_iter().map(|entry| entry.id).collect(),
            _ => panic!("the library was not listed"),
        }
    }

    #[test]
    fn an_interrupted_write_keeps_committed_entries_usable() {
        for hot in [false, true] {
            let (_root, profile, entry) = interrupted_library(hot);
            let id = entry.id.clone();
            assert_eq!(listed(&profile), std::slice::from_ref(&id));
            // SQLite ignores a journal that is not hot and leaves it for the next write.
            assert_eq!(journal_path(&profile).exists(), !hot);
            assert!(matches!(open(&profile, entry), Reply::Opened { .. }));

            let (_root, profile, entry) = interrupted_library(hot);
            assert!(matches!(open(&profile, entry), Reply::Opened { .. }));

            let (_root, profile, entry) = interrupted_library(hot);
            let mut other = workshop();
            other.role = "Research".into();
            assert!(matches!(
                save(&profile, other),
                Reply::Saved { created: true, .. }
            ));
            assert_eq!(listed(&profile).len(), 2);
            assert!(listed(&profile).contains(&entry.id));

            let (_root, profile, entry) = interrupted_library(hot);
            assert!(matches!(remove(&profile, entry), Reply::Removed { .. }));
            assert!(listed(&profile).is_empty());
        }
    }

    #[test]
    fn a_hot_journal_beside_another_kind_of_database_is_never_replayed() {
        let (_root, profile, _) = interrupted_library(true);
        let database = profile.join(FILE);
        let mut foreign = fs::read(&database).unwrap();
        foreign[68..72].copy_from_slice(&7_i32.to_be_bytes());
        fs::write(&database, &foreign).unwrap();
        let journal = fs::read(journal_path(&profile)).unwrap();
        assert!(matches!(list(&profile), Reply::Unavailable));
        assert!(matches!(save(&profile, workshop()), Reply::Unavailable));
        assert_eq!(fs::read(&database).unwrap(), foreign);
        assert_eq!(fs::read(journal_path(&profile)).unwrap(), journal);
    }

    #[test]
    fn an_unrecognized_journal_or_write_ahead_file_still_refuses_the_library() {
        let directory = tempfile::tempdir().unwrap();
        let profile = directory.path().join("profile");
        assert!(matches!(
            save(&profile, workshop()),
            Reply::Saved { created: true, .. }
        ));
        let database = fs::read(profile.join(FILE)).unwrap();
        let refused = || {
            assert!(matches!(list(&profile), Reply::Unavailable));
            assert!(matches!(save(&profile, workshop()), Reply::Unavailable));
            assert_eq!(fs::read(profile.join(FILE)).unwrap(), database);
        };
        for suffix in ["-wal", "-shm"] {
            let sidecar = profile.join(format!("{FILE}{suffix}"));
            fs::write(&sidecar, b"").unwrap();
            refused();
            fs::remove_file(sidecar).unwrap();
        }
        fs::create_dir(journal_path(&profile)).unwrap();
        refused();
        fs::remove_dir(journal_path(&profile)).unwrap();
        #[cfg(unix)]
        {
            let target = directory.path().join("elsewhere");
            fs::write(&target, b"do not touch").unwrap();
            std::os::unix::fs::symlink(&target, journal_path(&profile)).unwrap();
            refused();
            assert_eq!(fs::read(&target).unwrap(), b"do not touch");
            fs::remove_file(journal_path(&profile)).unwrap();
            fs::hard_link(&target, journal_path(&profile)).unwrap();
            refused();
            assert_eq!(fs::read(&target).unwrap(), b"do not touch");
        }
    }

    #[test]
    fn a_journal_without_a_library_is_not_adopted() {
        let profile = tempfile::tempdir().unwrap();
        fs::write(journal_path(profile.path()), b"left alone").unwrap();
        assert!(matches!(list(profile.path()), Reply::Unavailable));
        assert!(matches!(
            save(profile.path(), workshop()),
            Reply::Unavailable
        ));
        assert!(!profile.path().join(FILE).exists());
    }
}
