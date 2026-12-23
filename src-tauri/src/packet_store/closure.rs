//! Durable closure of an exact manual packet operation. Every caller holds the
//! ordinary packet store's immediate writer transaction before entering here.
use crate::{
    application_packet::{PacketOperation, validate_closure_identity},
    career_document_db::open_bound_initialized_read,
    store_file::{StoreFile, directory_exists},
    vacancies::VacancyError,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::{fs, io::ErrorKind, path::Path, time::Duration};

const FILE: &str = "application-packet-closures.sqlite3";
const APP: i64 = 0x4b50434c;
const SCHEMA: &str = "CREATE TABLE closed_packet_operations(operation TEXT NOT NULL,goal TEXT NOT NULL,vacancy TEXT NOT NULL,digest TEXT NOT NULL,PRIMARY KEY(operation,goal,vacancy,digest)) STRICT";

fn absent(path: &Path) -> Result<bool, VacancyError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
        Err(_) => Err(VacancyError::store()),
    }
}

fn settled_files(root: &Path) -> Result<(), VacancyError> {
    for suffix in ["-journal", "-wal", "-shm"] {
        if !absent(&root.join(format!("{FILE}{suffix}")))? {
            return Err(VacancyError::store());
        }
    }
    Ok(())
}

fn established_root(root: &Path) -> Result<(), VacancyError> {
    if directory_exists(root).map_err(|_| VacancyError::store())? {
        Ok(())
    } else {
        Err(VacancyError::store())
    }
}

fn schema_header(db: &Connection) -> Result<(i64, i64, i64), VacancyError> {
    Ok(db.query_row(
        "SELECT application_id,user_version,(SELECT count(*) FROM sqlite_schema) FROM pragma_application_id,pragma_user_version",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?)
}

fn validate_schema(db: &Connection) -> Result<(), VacancyError> {
    let sql: Option<String> = db
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type='table' AND name='closed_packet_operations'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let index: i64 = db.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type='index' AND name='sqlite_autoindex_closed_packet_operations_1' AND tbl_name='closed_packet_operations' AND sql IS NULL",
        [], |r| r.get(0),
    )?;
    let integrity: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if schema_header(db)? != (APP, 1, 2)
        || sql.as_deref() != Some(SCHEMA)
        || index != 1
        || integrity != "ok"
    {
        return Err(VacancyError::store());
    }
    let mut statement =
        db.prepare("SELECT operation,goal,vacancy,digest FROM closed_packet_operations")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let recorded = PacketOperation {
            operation_id: row.get(0)?,
            goal_id: row.get(1)?,
            vacancy_id: row.get(2)?,
            digest: row.get(3)?,
        };
        validate_closure_identity(&recorded).map_err(|_| VacancyError::store())?;
    }
    Ok(())
}

fn lookup(db: &Connection, operation: &PacketOperation) -> Result<bool, VacancyError> {
    // A cold caller cannot prove which absent review originally owned a UUID.
    // A closure of another scope or digest must not suppress a genuine Save.
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM closed_packet_operations WHERE operation=? AND goal=? AND vacancy=? AND digest=?)",
        params![operation.operation_id, operation.goal_id, operation.vacancy_id, operation.digest],
        |r| r.get(0),
    )?)
}

fn recheck(root: &Path, witness: &StoreFile) -> Result<(), VacancyError> {
    settled_files(root)?;
    witness.recheck().map_err(|_| VacancyError::store())
}

pub(super) fn contains(root: &Path, operation: &PacketOperation) -> Result<bool, VacancyError> {
    established_root(root)?;
    settled_files(root)?;
    if absent(&root.join(FILE))? {
        return Ok(false);
    }
    let witness = StoreFile::bind(root, FILE, true).map_err(|_| VacancyError::store())?;
    let mut db = open_bound_initialized_read(&witness, root, FILE)?;
    let tx = db.transaction()?;
    validate_schema(&tx)?;
    let result = lookup(&tx, operation)?;
    tx.commit()?;
    db.close().map_err(|_| VacancyError::store())?;
    recheck(root, &witness)?;
    Ok(result)
}

pub(super) fn record(root: &Path, operation: &PacketOperation) -> Result<(), VacancyError> {
    established_root(root)?;
    settled_files(root)?;
    let path = root.join(FILE);
    let created = absent(&path)?;
    if created {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        // A pre-existing empty or damaged file is never adopted as our origin.
        drop(options.open(&path).map_err(|_| VacancyError::store())?);
    }
    let witness = StoreFile::bind(root, FILE, true).map_err(|_| VacancyError::store())?;
    #[cfg(not(unix))]
    witness
        .rollback_header(created)
        .map_err(|_| VacancyError::store())?;
    let mut db = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    #[cfg(unix)]
    witness
        .rollback_header(&db, created)
        .map_err(|_| VacancyError::store())?;
    db.busy_timeout(Duration::from_millis(500))?;
    let mode: String = db.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("delete") {
        return Err(VacancyError::store());
    }
    db.execute_batch("PRAGMA synchronous=EXTRA;PRAGMA trusted_schema=OFF;")?;
    let synchronous: i64 = db.pragma_query_value(None, "synchronous", |r| r.get(0))?;
    if synchronous != 3 {
        return Err(VacancyError::store());
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if created {
        if schema_header(&tx)? != (0, 0, 0) {
            return Err(VacancyError::store());
        }
        tx.execute(SCHEMA, [])?;
        tx.pragma_update(None, "application_id", APP)?;
        tx.pragma_update(None, "user_version", 1)?;
    }
    validate_schema(&tx)?;
    if !lookup(&tx, operation)? {
        tx.execute(
            "INSERT INTO closed_packet_operations(operation,goal,vacancy,digest) VALUES(?,?,?,?)",
            params![
                operation.operation_id,
                operation.goal_id,
                operation.vacancy_id,
                operation.digest
            ],
        )?;
    }
    if !lookup(&tx, operation)? {
        return Err(VacancyError::store());
    }
    witness.recheck().map_err(|_| VacancyError::store())?;
    tx.commit()?;
    db.close().map_err(|_| VacancyError::store())?;
    recheck(root, &witness)?;
    #[cfg(unix)]
    fs::File::open(root)
        .and_then(|directory| directory.sync_all())
        .map_err(|_| VacancyError::store())?;
    recheck(root, &witness)
}
