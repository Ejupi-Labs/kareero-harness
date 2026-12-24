//! The ordinary first-generation reader has no authority over a prior attempt.
use super::ordinary::*;
use super::{
    APPLICATION, BINDING_INDEX, LEAF, PROFILE_SCHEMA, PROVISION, RESERVATION_SCHEMA, VERSION,
};
use rusqlite::{Connection, params};
use std::{fs, path::Path};
use uuid::Uuid;

fn initialize(db: &mut Connection, generation: Uuid) {
    let tx = db.transaction().unwrap();
    initialize_ledger(&tx, generation).unwrap();
    tx.commit().unwrap();
}

#[test]
fn exact_reserved_generation_and_empty_strict_ledger_are_required() {
    let generation = Uuid::new_v4();
    let mut db = Connection::open_in_memory().unwrap();
    initialize(&mut db, generation);
    assert!(verify_empty_ledger(&db, generation).is_ok());
    assert!(verify_empty_ledger(&db, Uuid::new_v4()).is_err());
    let header: (i64, i64) = db
        .query_row(
            "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(header, (APPLICATION, VERSION));
    for (name, sql) in [
        ("inspection_profile", PROFILE_SCHEMA),
        ("inspection_reservations", RESERVATION_SCHEMA),
        ("inspection_reservations_by_file", BINDING_INDEX),
    ] {
        let actual: String = db
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE name=?1",
                [name],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(actual, sql);
    }
    db.execute("INSERT INTO inspection_reservations VALUES(1,'operation','file','attempt','record','digest',0)", []).unwrap();
    assert!(verify_empty_ledger(&db, generation).is_err());
    db.execute(
        "UPDATE inspection_profile SET reservations=1,first_operation='operation'",
        [],
    )
    .unwrap();
    assert!(verify_empty_ledger(&db, generation).is_err());
    db.execute("DELETE FROM inspection_reservations", [])
        .unwrap();
    assert!(verify_empty_ledger(&db, generation).is_err());
    db.execute(
        "UPDATE inspection_profile SET reservations=0,first_operation=NULL",
        [],
    )
    .unwrap();
    assert!(verify_empty_ledger(&db, generation).is_ok());
    db.execute("CREATE TABLE unexpected(value TEXT)", [])
        .unwrap();
    assert!(verify_empty_ledger(&db, generation).is_err());
}

#[test]
fn initialization_refuses_a_non_v4_generation_or_an_existing_schema() {
    let mut db = Connection::open_in_memory().unwrap();
    let tx = db.transaction().unwrap();
    assert!(initialize_ledger(&tx, Uuid::nil()).is_err());
    tx.rollback().unwrap();
    let generation = Uuid::new_v4();
    initialize(&mut db, generation);
    let tx = db.transaction().unwrap();
    assert!(initialize_ledger(&tx, Uuid::new_v4()).is_err());
    tx.rollback().unwrap();
    assert!(verify_empty_ledger(&db, generation).is_ok());
    db.execute(
        "UPDATE inspection_profile SET generation=?1",
        params![Uuid::nil().to_string()],
    )
    .unwrap();
    assert!(verify_empty_ledger(&db, generation).is_err());
}

fn protected_bytes(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            (
                path.file_name().unwrap().to_str().unwrap().to_owned(),
                fs::read(path).unwrap(),
            )
        })
        .collect();
    files.sort();
    files
}

#[test]
#[ignore = "Requires the independently admitted disposable Linux account and physical filesystem handles"]
fn fixed_child_creation_cold_check_and_replacement() {
    crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::require_disposable_publication_account().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let original = fs::File::open(workspace.path()).unwrap();
    let path = workspace.path().canonicalize().unwrap();
    let generation = Uuid::new_v4();
    let child = path.join(CHILD);
    assert!(create_child(&original, &path, generation, &|| false).is_err());
    assert!(!child.exists());
    let witnesses = create_child(&original, &path, generation, &|| true).unwrap();
    let before = protected_bytes(&child);
    assert_eq!(
        before
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        vec![LEAF, PROVISION]
    );
    assert!(create_child(&original, &path, Uuid::new_v4(), &|| true).is_err());
    let saved = crate::fault_controls::verified(&crate::fault_controls::binding());
    assert!(
        check_settled_child(&original, &path, generation, &witnesses, &saved, &|| true).is_ok()
    );
    assert_eq!(protected_bytes(&child), before);
    assert!(
        check_settled_child(
            &original,
            &path,
            Uuid::new_v4(),
            &witnesses,
            &saved,
            &|| true
        )
        .is_err()
    );
    assert!(
        check_settled_child(&original, &path, generation, &witnesses, &saved, &|| false).is_err()
    );
    for name in [
        "saved-cv-inspection.lock",
        "saved-cv-inspection-admission",
        "saved-cv-inspection.json",
        "saved-cv-inspection-custody.sqlite3-wal",
        "unexpected",
    ] {
        let extra = child.join(name);
        fs::write(&extra, b"unexpected").unwrap();
        let existing = protected_bytes(&child);
        assert!(
            check_settled_child(&original, &path, generation, &witnesses, &saved, &|| true)
                .is_err()
        );
        assert_eq!(protected_bytes(&child), existing);
        fs::remove_file(extra).unwrap();
    }
    let displaced = path.join("retained-provision");
    fs::rename(child.join(PROVISION), &displaced).unwrap();
    fs::copy(&displaced, child.join(PROVISION)).unwrap();
    assert_eq!(protected_bytes(&child), before);
    assert!(
        check_settled_child(&original, &path, generation, &witnesses, &saved, &|| true).is_err()
    );
    assert_eq!(protected_bytes(&child), before);
}
