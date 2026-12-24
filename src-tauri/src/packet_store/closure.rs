//! Durable closure of an exact manual packet operation. Every caller holds the
//! ordinary packet store's immediate writer transaction before entering here.
use super::publication::{Stage, absent, bind, interrupt, settled_files, witness};
use crate::{
    application_packet::{PacketOperation, validate_closure_identity},
    career_document_db::open_bound_initialized_read,
    store_file::{StoreFile, Witness, directory_exists},
    vacancies::VacancyError,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::{path::Path, time::Duration};

const FILE: &str = "application-packet-closures.sqlite3";
const APP: i64 = 0x4b50434c;
const SCHEMA: &str = "CREATE TABLE closed_packet_operations(operation TEXT NOT NULL,goal TEXT NOT NULL,vacancy TEXT NOT NULL,digest TEXT NOT NULL,PRIMARY KEY(operation,goal,vacancy,digest)) STRICT";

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

fn read_rows(db: &Connection) -> Result<Vec<PacketOperation>, VacancyError> {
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
        db.prepare("SELECT operation,goal,vacancy,digest FROM closed_packet_operations ORDER BY operation,goal,vacancy,digest")?;
    let mut rows = statement.query([])?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        let recorded = PacketOperation {
            operation_id: row.get(0)?,
            goal_id: row.get(1)?,
            vacancy_id: row.get(2)?,
            digest: row.get(3)?,
        };
        validate_closure_identity(&recorded).map_err(|_| VacancyError::store())?;
        if result.last() == Some(&recorded) {
            return Err(VacancyError::store());
        }
        result.push(recorded);
    }
    Ok(result)
}

fn read_set(
    root: &Path,
    leaf: &str,
) -> Result<Option<(Witness, Vec<PacketOperation>)>, VacancyError> {
    settled_files(root, leaf)?;
    if absent(&root.join(leaf))? {
        return Ok(None);
    }
    let original = bind(root, leaf)?;
    let mut db = open_bound_initialized_read(&original, root, leaf)?;
    let tx = db.transaction()?;
    let rows = read_rows(&tx)?;
    tx.commit()?;
    db.close().map_err(|_| VacancyError::store())?;
    settled_files(root, leaf)?;
    let original = witness(&original)?;
    Ok(Some((original, rows)))
}

pub(super) fn contains(root: &Path, operation: &PacketOperation) -> Result<bool, VacancyError> {
    established_root(root)?;
    Ok(read_set(root, FILE)?.is_some_and(|(_, rows)| rows.contains(operation)))
}

pub(super) fn record(
    root: &Path,
    operation: &PacketOperation,
    packet: &StoreFile,
) -> Result<(), VacancyError> {
    established_root(root)?;
    let packet_origin = witness(packet)?;
    let previous = read_set(root, FILE)?;
    if previous
        .as_ref()
        .is_some_and(|(original, _)| original.0 != packet_origin.0)
    {
        return Err(VacancyError::store());
    }
    let mut rows = previous
        .as_ref()
        .map(|(_, rows)| rows.clone())
        .unwrap_or_default();
    if rows.contains(operation) {
        return Ok(());
    }
    rows.push(operation.clone());
    rows.sort_by(|a, b| {
        (&a.operation_id, &a.goal_id, &a.vacancy_id, &a.digest).cmp(&(
            &b.operation_id,
            &b.goal_id,
            &b.vacancy_id,
            &b.digest,
        ))
    });
    let stage = Stage::new(root, ".application-packet-closures-init-")?;
    interrupt("closure-created");
    let mut db = Connection::open_with_flags(
        root.join(stage.leaf()),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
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
    if schema_header(&tx)? != (0, 0, 0) {
        return Err(VacancyError::store());
    }
    tx.execute(SCHEMA, [])?;
    tx.pragma_update(None, "application_id", APP)?;
    tx.pragma_update(None, "user_version", 1)?;
    for row in &rows {
        tx.execute(
            "INSERT INTO closed_packet_operations(operation,goal,vacancy,digest) VALUES(?,?,?,?)",
            params![row.operation_id, row.goal_id, row.vacancy_id, row.digest],
        )?;
    }
    interrupt("closure-journal");
    if read_rows(&tx)? != rows {
        return Err(VacancyError::store());
    }
    tx.commit()?;
    db.close().map_err(|_| VacancyError::store())?;
    stage.verify(root)?;
    let (staged, verified) = read_set(root, stage.leaf())?.ok_or_else(VacancyError::store)?;
    if verified != rows
        || staged.0 != packet_origin.0
        || read_set(root, FILE)? != previous
        || witness(packet)? != packet_origin
    {
        return Err(VacancyError::store());
    }
    interrupt("closure-before-publication");
    if stage.publish(root, FILE, previous.map(|(original, _)| original))? != Some(staged) {
        return Err(VacancyError::store());
    }
    interrupt("closure-published");
    if read_set(root, FILE)? != Some((staged, rows)) || witness(packet)? != packet_origin {
        return Err(VacancyError::store());
    }
    Ok(())
}
