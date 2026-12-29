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

#[test]
#[ignore = "Requires the independently admitted disposable Linux account and physical filesystem handles"]
fn an_original_unpublished_reservation_is_a_read_only_exact_child_result() {
    use crate::{
        fault_controls::{CONFIGURATION, binding, verified},
        saved_cv_inspection::contract::{
            AdmissionIntent, AdmissionLockWitness, AdmissionProvenance, AdmissionRequest,
            AdmissionReservation, INSPECTION_LOCK_FILE, INSPECTION_SNAPSHOT_FILE,
            INSPECTION_SNAPSHOT_WITNESS_FILE, InspectionFileLock, ReservationResult, sha256,
        },
        store_file::StoreFile,
    };
    use std::{fs::OpenOptions, io::Write, os::unix::fs::OpenOptionsExt};

    crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::require_disposable_publication_account().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().canonicalize().unwrap();
    let parent = fs::File::open(&path).unwrap();
    let child = path.join(CHILD);
    let generation = Uuid::new_v4();
    let witnesses = create_child(&parent, &path, generation, &|| true).unwrap();
    let original = binding();
    let saved = verified(&original);
    let read = |file: &crate::saved_cv_inspection::contract::VerifiedSavedVersion| {
        read_settled_child(
            &parent,
            &path,
            generation,
            &witnesses,
            (file, None),
            &|| true,
            &|_| true,
        )
    };
    assert_eq!(read(&saved), Ok(SettledInspection::Uninspected));
    assert!(!child.join(INSPECTION_LOCK_FILE).exists());

    let profile = super::InspectionProfile::open_provisioned(&child, generation).unwrap();
    let provider = profile.supplier(&saved, None);
    let lock_path = child.join(INSPECTION_LOCK_FILE);
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&lock_path)
        .unwrap();
    let mut held = InspectionFileLock::acquire(lock, true).unwrap();
    let nonce = Uuid::new_v4();
    held.initialize(nonce.as_bytes()).unwrap();
    let reservation = AdmissionReservation {
        request: AdmissionRequest {
            operation_id: "original-start".into(),
            binding: original.clone(),
            intent: AdmissionIntent::Start {},
        },
        attempt_id: "original-attempt".into(),
        requested_configuration: CONFIGURATION.into(),
        store_witness: Uuid::new_v4(),
        first_snapshot: true,
        passage_commitment: None,
        lock: AdmissionLockWitness {
            file: StoreFile::bind(&child, INSPECTION_LOCK_FILE, true)
                .unwrap()
                .witness()
                .unwrap(),
            nonce,
        },
    };
    assert_eq!(provider.reserve(&reservation), ReservationResult::Confirmed);
    assert!(read(&saved).is_err());
    drop(held);

    let before = protected_bytes(&child);
    let first = read(&saved).unwrap();
    assert!(matches!(first, SettledInspection::Reserved(_)));
    assert_eq!(read(&saved), Ok(first.clone()));
    assert_eq!(protected_bytes(&child), before);
    let mut sibling = original.clone();
    sibling.file_version_id = "other-version-same-bytes".into();
    assert!(read(&verified(&sibling)).is_err());

    for leaf in [INSPECTION_SNAPSHOT_FILE, INSPECTION_SNAPSHOT_WITNESS_FILE] {
        let path = child.join(leaf);
        fs::write(&path, b"incomplete evidence").unwrap();
        assert!(read(&saved).is_err());
        fs::remove_file(path).unwrap();
    }

    let displaced = workspace.path().join("displaced-lock");
    fs::rename(&lock_path, &displaced).unwrap();
    assert!(read(&saved).is_err());
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&lock_path)
        .unwrap()
        .write_all(nonce.as_bytes())
        .unwrap();
    assert!(read(&saved).is_err());
    fs::remove_file(&lock_path).unwrap();
    fs::rename(&displaced, &lock_path).unwrap();
    assert_eq!(read(&saved), Ok(first.clone()));

    let mut substitute = reservation.clone();
    substitute.requested_configuration = "b".repeat(64);
    let record = super::DurableReservation::<()> {
        generation,
        reservation: substitute,
        legacy: None,
    };
    let payload = serde_json::to_string(&record).unwrap();
    let digest = sha256(payload.as_bytes());
    let writer = Connection::open(child.join(LEAF)).unwrap();
    writer
        .execute(
            "UPDATE inspection_reservations SET payload=?1,digest=?2",
            params![payload, digest],
        )
        .unwrap();
    drop(writer);
    let next = read(&saved).unwrap();
    assert!(matches!(next, SettledInspection::Reserved(_)));
    assert_ne!(
        first, next,
        "a same-status replacement must retire the original proof"
    );
    let overwrite = |sql| {
        let writer = Connection::open(child.join(LEAF)).unwrap();
        writer.execute(sql, []).unwrap();
    };
    overwrite("UPDATE inspection_profile SET first_operation='unobserved-start'");
    assert!(read(&saved).is_err());
    overwrite("UPDATE inspection_profile SET first_operation='original-start'");
    overwrite("UPDATE inspection_reservations SET phase=1");
    assert!(read(&saved).is_err());
    overwrite("UPDATE inspection_reservations SET phase=0");
    overwrite("UPDATE inspection_reservations SET digest='damaged'");
    assert!(read(&saved).is_err());
}

fn confirmation_ledger(generation: Uuid) -> Connection {
    let mut db = Connection::open_in_memory().unwrap();
    let tx = db.transaction().unwrap();
    initialize_passage_ledger(&tx, generation).unwrap();
    tx.commit().unwrap();
    db
}

fn passage_claim(file: &str) -> super::PassageClaim {
    super::PassageClaim {
        file_version_id: file.into(),
        binding_digest: "a".repeat(64),
        comparison_digest: "b".repeat(64),
        owner_digest: "c".repeat(64),
    }
}

fn passage_positions() -> super::PassagePositions {
    super::PassagePositions {
        name: 1,
        contact: vec![1, 64],
        essential: vec![2, 64],
    }
}

#[test]
fn passage_positions_require_nonempty_sorted_original_body_numbers() {
    use serde_json::json;

    assert!(passage_positions().valid());
    for positions in [
        json!({"name": 0, "contact": [1], "essential": [2]}),
        json!({"name": 65, "contact": [1], "essential": [2]}),
        json!({"name": 1, "contact": [], "essential": [2]}),
        json!({"name": 1, "contact": [1], "essential": []}),
        json!({"name": 1, "contact": [2,1], "essential": [2]}),
        json!({"name": 1, "contact": [1], "essential": [2,2]}),
        json!({"name": 1, "contact": [1,65], "essential": [2]}),
        json!({"name": 1, "contact": [1], "essential": [2], "unexpected": true}),
    ] {
        assert!(
            !serde_json::from_value::<super::PassagePositions>(positions)
                .is_ok_and(|value| value.valid())
        );
    }
}

#[test]
fn passage_ledger_requires_v2_and_retains_independent_ordered_originals() {
    use super::{
        AdmissionLockWitness,
        passages::{append_record, exact_record, read_ledger},
    };
    let generation = Uuid::new_v4();
    let mut legacy = Connection::open_in_memory().unwrap();
    initialize(&mut legacy, generation);
    assert!(read_ledger(&legacy, generation).is_err());
    let workspace = tempfile::tempdir().unwrap();
    let database = workspace.path().join("inspection.sqlite3");
    let mut db = Connection::open(&database).unwrap();
    let setup = db.transaction().unwrap();
    initialize_passage_ledger(&setup, generation).unwrap();
    setup.commit().unwrap();
    assert!(read_ledger(&db, generation).unwrap().is_empty());
    assert!(read_ledger(&db, Uuid::new_v4()).is_err());
    let lock = AdmissionLockWitness {
        file: ((1, 2), (1, 3)),
        nonce: Uuid::new_v4(),
    };
    let original = passage_claim("original");
    let sibling = passage_claim("sibling");
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let exact = |confirmed: &super::PassageConfirmation, operation, predecessor, revision| {
        assert_eq!(confirmed.operation, operation);
        assert_eq!(confirmed.predecessor, predecessor);
        assert_eq!(confirmed.revision, revision);
        assert_eq!(confirmed.positions, passage_positions());
        assert!(confirmed.confirmed_at_ms > 0);
    };
    let tx = db.transaction().unwrap();
    let original_first = append_record(
        &tx,
        generation,
        &original,
        (first, None, passage_positions()),
        lock,
    )
    .unwrap();
    exact(&original_first, first, None, 1);
    assert!(
        append_record(
            &tx,
            generation,
            &original,
            (first, None, passage_positions()),
            lock
        )
        .is_err()
    );
    assert!(
        append_record(
            &tx,
            generation,
            &original,
            (second, None, passage_positions()),
            lock
        )
        .is_err()
    );
    let different_owner = super::PassageClaim {
        owner_digest: "d".repeat(64),
        ..original.clone()
    };
    assert!(
        append_record(
            &tx,
            generation,
            &different_owner,
            (second, Some(first), passage_positions()),
            lock
        )
        .is_err()
    );
    let replacement = AdmissionLockWitness {
        nonce: Uuid::new_v4(),
        ..lock
    };
    assert!(
        append_record(
            &tx,
            generation,
            &original,
            (second, Some(first), passage_positions()),
            replacement
        )
        .is_err()
    );
    let original_second = append_record(
        &tx,
        generation,
        &original,
        (second, Some(first), passage_positions()),
        lock,
    )
    .unwrap();
    exact(&original_second, second, Some(first), 2);
    let sibling_first = Uuid::new_v4();
    let separate = append_record(
        &tx,
        generation,
        &sibling,
        (sibling_first, None, passage_positions()),
        lock,
    )
    .unwrap();
    exact(&separate, sibling_first, None, 1);
    tx.commit().unwrap();
    drop(db);

    let original_bytes = std::fs::read(&database).unwrap();
    let db =
        Connection::open_with_flags(&database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let records = read_ledger(&db, generation).unwrap();
    assert_eq!(records.len(), 3);
    assert_eq!(
        exact_record(&records, &original, Some(first)),
        Ok(Some(&original_first))
    );
    assert_eq!(
        exact_record(&records, &original, None),
        Ok(Some(&original_second))
    );
    assert_eq!(exact_record(&records, &sibling, None), Ok(Some(&separate)));
    assert!(exact_record(&records, &sibling, Some(first)).is_err());
    assert_eq!(
        exact_record(&records, &passage_claim("different-file"), None),
        Ok(None)
    );
    let starts: i64 = db
        .query_row("SELECT reservations FROM inspection_profile", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(starts, 0);
    drop(db);
    assert_eq!(std::fs::read(&database).unwrap(), original_bytes);
    let db = Connection::open(&database).unwrap();
    db.execute(
        "UPDATE inspection_passages SET digest=?1 WHERE ordinal=1",
        ["0".repeat(64)],
    )
    .unwrap();
    assert!(read_ledger(&db, generation).is_err());
}

#[test]
fn passage_ledger_refuses_a_gap_or_additional_schema() {
    use super::{
        AdmissionLockWitness,
        passages::{append_record, read_ledger},
    };
    let generation = Uuid::new_v4();
    let mut db = confirmation_ledger(generation);
    let lock = AdmissionLockWitness {
        file: ((1, 2), (1, 3)),
        nonce: Uuid::new_v4(),
    };
    let tx = db.transaction().unwrap();
    append_record(
        &tx,
        generation,
        &passage_claim("original"),
        (Uuid::new_v4(), None, passage_positions()),
        lock,
    )
    .unwrap();
    tx.commit().unwrap();
    db.execute(
        "UPDATE inspection_passages SET ordinal=2 WHERE ordinal=1",
        [],
    )
    .unwrap();
    assert!(read_ledger(&db, generation).is_err());
    db.execute(
        "UPDATE inspection_passages SET ordinal=1 WHERE ordinal=2",
        [],
    )
    .unwrap();
    assert!(read_ledger(&db, generation).is_ok());
    db.execute("CREATE TABLE unexpected(value TEXT)", [])
        .unwrap();
    assert!(read_ledger(&db, generation).is_err());
}

#[test]
#[ignore = "Requires the independently admitted disposable Linux account and physical filesystem handles"]
fn primed_passage_ledger_is_read_only_without_an_inspection_start() {
    use super::ordinary::reservation::{append_passages_child, read_passages_child};
    use super::{INSPECTION_LOCK_FILE, PassageAppend};

    crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::require_disposable_publication_account().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().canonicalize().unwrap();
    let parent = fs::File::open(&path).unwrap();
    let child = path.join(CHILD);
    let generation = Uuid::new_v4();
    let witnesses = create_passage_child(&parent, &path, generation, &|| true).unwrap();
    let claim = passage_claim("original");
    let operation = Uuid::new_v4();
    let saved = crate::fault_controls::verified(&crate::fault_controls::binding());
    let read = |operation| {
        read_passages_child(
            &parent,
            &path,
            (&witnesses, generation),
            &claim,
            operation,
            &|| true,
        )
    };
    let ordinary_check = || {
        read_settled_child(
            &parent,
            &path,
            generation,
            &witnesses,
            (&saved, None),
            &|| true,
            &|_| true,
        )
    };
    let untouched = protected_bytes(&child);
    assert_eq!(read(None), Ok(None));
    assert_eq!(ordinary_check(), Ok(SettledInspection::Uninspected));
    assert_eq!(protected_bytes(&child), untouched);
    let outcome = append_passages_child(
        &parent,
        &path,
        (&witnesses, generation),
        &claim,
        (operation, None, passage_positions()),
        &|| true,
        |held, commit| commit(held),
    );
    let PassageAppend::Confirmed(confirmed) = outcome else {
        panic!("passage append did not produce an exact result");
    };
    let primed = protected_bytes(&child);
    assert_eq!(primed.len(), 3);
    assert!(child.join(INSPECTION_LOCK_FILE).exists());
    assert_eq!(read(Some(operation)), Ok(Some(confirmed)));
    assert_eq!(ordinary_check(), Ok(SettledInspection::Uninspected));
    assert_eq!(protected_bytes(&child), primed);
    let lock = child.join(INSPECTION_LOCK_FILE);
    fs::rename(&lock, path.join("original-lock")).unwrap();
    assert!(read(None).is_err());
    assert!(ordinary_check().is_err());
    fs::copy(path.join("original-lock"), &lock).unwrap();
    assert!(read(None).is_err());
    assert!(ordinary_check().is_err());
}

#[test]
#[ignore = "Requires the independently admitted disposable Linux account and physical filesystem handles"]
fn interrupted_passage_lock_is_preserved_and_proves_no_result() {
    use super::ordinary::reservation::{append_passages_child, read_passages_child};
    use super::{INSPECTION_LOCK_FILE, PassageAppend};

    crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::require_disposable_publication_account().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().canonicalize().unwrap();
    let parent = fs::File::open(&path).unwrap();
    let child = path.join(CHILD);
    let generation = Uuid::new_v4();
    let witnesses = create_passage_child(&parent, &path, generation, &|| true).unwrap();
    let claim = passage_claim("original");
    assert!(matches!(
        append_passages_child(
            &parent,
            &path,
            (&witnesses, generation),
            &claim,
            (Uuid::new_v4(), None, passage_positions()),
            &|| true,
            |_, _| PassageAppend::Refused,
        ),
        PassageAppend::Refused | PassageAppend::Uncertain
    ));
    let interrupted = protected_bytes(&child);
    assert!(child.join(INSPECTION_LOCK_FILE).exists());
    assert!(
        read_passages_child(
            &parent,
            &path,
            (&witnesses, generation),
            &claim,
            None,
            &|| true
        )
        .is_err()
    );
    assert_eq!(protected_bytes(&child), interrupted);
}

#[test]
#[ignore = "Requires the independently admitted disposable Linux account and physical filesystem handles"]
fn first_snapshot_publication_is_exclusive_and_readback_binds_both_actual_objects() {
    use super::ordinary::reservation::publication::{
        check_first_snapshot, publish_first_snapshot, write_store_witness,
    };
    use super::{INSPECTION_SNAPSHOT_FILE, INSPECTION_SNAPSHOT_WITNESS_FILE};

    crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::require_disposable_publication_account().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let directory = fs::File::open(workspace.path()).unwrap();
    let witness_path = workspace.path().join(INSPECTION_SNAPSHOT_WITNESS_FILE);
    let snapshot_path = workspace.path().join(INSPECTION_SNAPSHOT_FILE);
    let nonce = Uuid::new_v4();
    let canonical = b"synthetic canonical snapshot bytes";
    let digest = "d".repeat(64);
    let witness = write_store_witness(&directory, nonce, &|| true).unwrap();
    assert_eq!(
        fs::read(&witness_path).unwrap().as_slice(),
        nonce.as_bytes()
    );
    assert!(write_store_witness(&directory, nonce, &|| true).is_err());

    let complete =
        publish_first_snapshot(&directory, &witness, nonce, &digest, canonical, &|| true).unwrap();
    assert_eq!(fs::read(&snapshot_path).unwrap().as_slice(), canonical);
    assert!(
        publish_first_snapshot(&directory, &witness, nonce, &digest, canonical, &|| true).is_err()
    );
    let stable = protected_bytes(workspace.path());
    assert!(check_first_snapshot(&directory, &complete, nonce, &digest, canonical).is_ok());
    assert!(
        check_first_snapshot(&directory, &complete, nonce, &"a".repeat(64), canonical).is_err()
    );
    assert!(
        check_first_snapshot(&directory, &complete, Uuid::new_v4(), &digest, canonical).is_err()
    );
    assert_eq!(protected_bytes(workspace.path()), stable);
    for leaf in [witness_path, snapshot_path] {
        let retired = workspace.path().join("retired-original");
        fs::rename(&leaf, &retired).unwrap();
        assert!(check_first_snapshot(&directory, &complete, nonce, &digest, canonical).is_err());
        fs::copy(&retired, &leaf).unwrap();
        assert_eq!(fs::read(&leaf).unwrap(), fs::read(&retired).unwrap());
        assert!(check_first_snapshot(&directory, &complete, nonce, &digest, canonical).is_err());
        fs::rename(retired, leaf).unwrap();
        assert!(check_first_snapshot(&directory, &complete, nonce, &digest, canonical).is_ok());
    }
}

#[test]
#[ignore = "Requires the independently admitted disposable Linux account and physical filesystem handles"]
fn interrupted_first_publication_keeps_evidence_and_never_issues_completion() {
    use super::ordinary::reservation::publication::{publish_first_snapshot, write_store_witness};
    use super::{INSPECTION_SNAPSHOT_FILE, INSPECTION_SNAPSHOT_WITNESS_FILE};

    crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::require_disposable_publication_account().unwrap();
    for boundary in [
        "before-witness",
        "witness-created",
        "temporary-created",
        "snapshot-renamed",
    ] {
        let workspace = tempfile::tempdir().unwrap();
        let directory = fs::File::open(workspace.path()).unwrap();
        let witness_path = workspace.path().join(INSPECTION_SNAPSHOT_WITNESS_FILE);
        let snapshot_path = workspace.path().join(INSPECTION_SNAPSHOT_FILE);
        let nonce = Uuid::new_v4();
        let canonical = b"synthetic canonical snapshot bytes";
        if boundary.starts_with("before") || boundary == "witness-created" {
            let outcome = write_store_witness(&directory, nonce, &|| {
                boundary != "before-witness" && !witness_path.exists()
            });
            assert!(outcome.is_err(), "{boundary}");
            assert_eq!(witness_path.exists(), boundary == "witness-created");
            assert!(!snapshot_path.exists());
        } else {
            let witness = write_store_witness(&directory, nonce, &|| true).unwrap();
            let outcome = publish_first_snapshot(
                &directory,
                &witness,
                nonce,
                &"d".repeat(64),
                canonical,
                &|| {
                    if boundary == "temporary-created" {
                        fs::read_dir(workspace.path()).unwrap().count() == 1
                    } else {
                        !snapshot_path.exists()
                    }
                },
            );
            assert!(outcome.is_err(), "{boundary}");
            assert!(witness_path.exists());
            if boundary == "snapshot-renamed" {
                assert_eq!(fs::read(&snapshot_path).unwrap().as_slice(), canonical);
            } else {
                assert!(!snapshot_path.exists());
                assert_eq!(fs::read_dir(workspace.path()).unwrap().count(), 2);
            }
            assert!(
                publish_first_snapshot(
                    &directory,
                    &witness,
                    nonce,
                    &"d".repeat(64),
                    canonical,
                    &|| true
                )
                .is_err()
            );
        }
    }
}
