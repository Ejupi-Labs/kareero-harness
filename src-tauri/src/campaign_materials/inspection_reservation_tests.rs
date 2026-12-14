//! An older writer need not know about the current profile lifecycle guard.
use super::*;
use crate::campaign_materials::FILE;
use crate::career_document_db::tests::reservation_probe::{isolated, observing, record};
use rusqlite::{Connection, TransactionBehavior};

/// Leave the writer's real rollback journal in place, without running SQLite's
/// normal statement, transaction or connection cleanup in the writer process.
pub(super) fn interrupt_writer(root: &Path) -> ! {
    assert!(root.starts_with(std::env::temp_dir()));
    assert_eq!(root.file_name().unwrap(), "profile");
    let writer = Connection::open_with_flags(
        root.join(FILE),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .unwrap();
    writer.busy_timeout(Duration::ZERO).unwrap();
    let spill = writer.execute_batch(
        "PRAGMA synchronous=FULL; PRAGMA cache_size=4; PRAGMA cache_spill=ON;
             BEGIN IMMEDIATE; UPDATE material_reviews SET save_attempted=0;
             CREATE TABLE interrupted_write(value BLOB);
             INSERT INTO interrupted_write VALUES(zeroblob(131072));",
    );
    if matches!(&spill, Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::DatabaseBusy)
    {
        std::process::exit(85);
    }
    spill.unwrap();
    std::process::exit(84);
}

#[test]
fn first_inspection_never_recovers_an_interrupted_materials_writer() {
    tauri::async_runtime::block_on(async {
        let mut failures = Vec::new();
        for (point, protected) in [
            ("before-inspection-admission", false),
            ("before-original-shared-reader", false),
            ("before-original-shared-read", false),
            ("before-original-journal-mode", true),
            ("before-original-materials-begin", true),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("profile");
            original_file(&root).await;
            let file = root.join(FILE);
            let journal = root.join(format!("{FILE}-journal"));
            let custody = root.join("saved-cv-inspection-custody.sqlite3");
            let original = fs::read(&file).unwrap();
            let ledger = fs::read(&custody).unwrap();
            let inode = fs::metadata(&file).unwrap().ino();
            assert!(!journal.exists());
            let first = PausedChild::start(&root, "profile-order-interrupted", point);
            let writer = subprocess(&root, "profile-order-interrupt-writer")
                .output()
                .unwrap();
            // SQLite may keep the entire update in cache while a reader is
            // active. Judge the persisted main and journal at interruption.
            let code = writer.status.code();
            assert!(
                code == Some(84) || (protected && code == Some(85)),
                "{point} {code:?}: {}",
                String::from_utf8_lossy(&writer.stderr)
            );
            let active = fs::read(&journal).unwrap();
            let interrupted = fs::read(&file).unwrap();
            assert!(active.len() > 512);
            if protected {
                assert_eq!(interrupted, original);
            } else {
                assert_eq!(
                    &active[..8],
                    &[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]
                );
                assert_ne!(interrupted, original);
            }
            assert_eq!(fs::metadata(&file).unwrap().ino(), inode);
            first.release();
            // Opening SQLite again here could itself perform recovery.
            let observation: serde_json::Value =
                load_fixture(temp.path(), "profile-order-interrupted.json");
            // At the final cut a journal can invalidate the recheck after
            // rollback. Only the exact unresolved Start may be returned.
            let outcome = &observation["outcome"];
            let expected = if point == "before-original-materials-begin" {
                "unconfirmed"
            } else {
                "refused"
            };
            let untouched = fs::read(&file).unwrap() == interrupted
                && fs::metadata(&file).unwrap().ino() == inode;
            let preserved = fs::read(&journal).is_ok_and(|bytes| bytes == active);
            let unpublished = fs::read(&custody).unwrap() == ledger
                && !root.join(INSPECTION_SNAPSHOT_FILE).exists()
                && !root.join(INSPECTION_SNAPSHOT_WITNESS_FILE).exists();
            println!(
                "{point}: writer={code:?} spill_blocked={protected} outcome={outcome} main_intact={untouched} journal_intact={preserved} unpublished={unpublished}"
            );
            if !(outcome == expected && untouched && preserved && unpublished) {
                failures.push(point);
            }
        }
        assert!(
            failures.is_empty(),
            "changed interrupted originals at {failures:?}"
        );
    });
}

#[test]
fn shared_read_excludes_a_competing_commit_before_each_writable_operation() {
    tauri::async_runtime::block_on(async {
        for point in [
            "before-original-journal-mode",
            "before-original-materials-begin",
        ] {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("profile");
            original_file(&root).await;
            let file = root.join(FILE);
            let original = fs::read(&file).unwrap();
            let first = PausedChild::start(&root, ADMIT, point);
            {
                let writer = Connection::open(&file).unwrap();
                writer.busy_timeout(Duration::ZERO).unwrap();
                writer.execute_batch("BEGIN IMMEDIATE").unwrap();
                let updates = writer
                    .execute("UPDATE material_reviews SET save_attempted=0", [])
                    .unwrap();
                assert!(updates > 0);
                let error = writer.execute_batch("COMMIT").unwrap_err();
                assert_eq!(
                    error.sqlite_error_code(),
                    Some(rusqlite::ErrorCode::DatabaseBusy)
                );
                assert!(!writer.is_autocommit());
                writer.execute_batch("ROLLBACK").unwrap();
            }
            assert_eq!(fs::read(&file).unwrap(), original);
            assert!(!root.join(format!("{FILE}-journal")).exists());
            first.release();
            assert_eq!(fs::read(&file).unwrap(), original);
            assert!(root.join(INSPECTION_SNAPSHOT_FILE).is_file());
            assert!(root.join(INSPECTION_SNAPSHOT_WITNESS_FILE).is_file());
        }
    });
}

async fn original_file(root: &Path) -> (InspectionProfile, Original) {
    let profile = InspectionProfile::provision_new(root).unwrap();
    let fixture = letter_fixture(root, true).await;
    let reviews = Reviews::default();
    reviews.present(root, &fixture.cv).unwrap();
    let original = Original {
        generation: profile.generation(),
        goal: Uuid::parse_str(&fixture.request.selection.goal_id).unwrap(),
        review: fixture.cv.clone(),
        document: reviews.save(root, &fixture.cv).unwrap(),
    };
    save_fixture(root, "original-cv.json", &original);
    save_fixture(root, "letter-intent.json", &letter_input(&fixture));
    assert_eq!(catalogue(root), Catalogue::Legacy);
    (profile, original)
}

fn assert_no_admission(root: &Path, prepared: &HistoricalInspection) {
    let reply = observing(|| start(root, prepared));
    assert!(
        matches!(reply, AdmissionResult::Refused { .. }),
        "{reply:?}"
    );
    let custody = prepared
        .custody
        .custody(prepared.file.binding(), Some(ORIGINAL_START))
        .unwrap();
    assert!(
        custody.store.is_none()
            && custody.operation.is_none()
            && custody.latest_for_binding.is_none()
    );
    assert!(!root.join(INSPECTION_SNAPSHOT_FILE).exists());
    assert!(!root.join(INSPECTION_SNAPSHOT_WITNESS_FILE).exists());
}

#[test]
fn prepared_start_rechecks_the_original_materials_file_and_exact_saved_row() {
    isolated(
        concat!(
            "campaign_materials::draft_order::tests::authored_storage::profile_order::original_reservation::",
            "prepared_start_rechecks_the_original_materials_file_and_exact_saved_row"
        ),
        &[
            "replacement",
            "identity refused",
            "refused",
            "token",
            "borrowed snapshot",
            "refused",
            "marker",
            "borrowed snapshot",
            "refused",
            "bytes",
            "borrowed snapshot",
            "refused",
            "catalogue",
            "borrowed snapshot",
            "refused",
            "missing",
            "identity refused",
            "refused",
            "journal",
            "read refused",
            "refused",
        ],
        check_changed_originals,
    );
}

fn check_changed_originals() {
    tauri::async_runtime::block_on(async {
        for change in [
            "replacement",
            "token",
            "marker",
            "bytes",
            "catalogue",
            "missing",
            "journal",
        ] {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("profile");
            let (profile, original) = original_file(&root).await;
            let authority = FirstInspectionAuthority::for_controlled_writers(&profile);
            historical_inspection::with_still_v1_admission(&profile, Some(&authority), entry(&original), |prepared| {
                let file = root.join(FILE);
                let journal = root.join(format!("{FILE}-journal"));
                match change {
                    "replacement" | "missing" => {
                        let retained = temp.path().join("original");
                        fs::rename(&file, &retained).unwrap();
                        if change == "replacement" {
                            fs::copy(&retained, &file).unwrap();
                            assert_ne!(fs::metadata(&file).unwrap().ino(), fs::metadata(&retained).unwrap().ino());
                            assert_eq!(fs::read(&file).unwrap(), fs::read(&retained).unwrap());
                        } else {
                            assert!(!file.try_exists().unwrap());
                        }
                    }
                    "token" | "marker" | "bytes" | "catalogue" => {
                        let prior = fs::read(&file).unwrap();
                        let db = Connection::open(&file).unwrap();
                        let operation = original.review.operation_id.to_string();
                        match change {
                            "token" => assert_eq!(db.execute("UPDATE material_reviews SET token=?1 WHERE operation=?2",
                                [Uuid::new_v4().to_string(), operation]).unwrap(), 1),
                            "marker" => assert_eq!(db.execute("UPDATE material_reviews SET save_attempted=0 WHERE operation=?1",
                                [operation]).unwrap(), 1),
                            "bytes" => assert_eq!(db.execute("UPDATE material_reviews SET docx=zeroblob(length(docx)) WHERE operation=?1",
                                [operation]).unwrap(), 1),
                            _ => db.pragma_update(None, "user_version", 99).unwrap(),
                        }
                        drop(db);
                        assert_ne!(fs::read(&file).unwrap(), prior);
                    }
                    "journal" => fs::write(&journal, b"held").unwrap(),
                    _ => unreachable!(),
                }
                record(change);
                let before = fs::read(&file).ok();
                assert_no_admission(&root, &prepared);
                assert_eq!(fs::read(&file).ok(), before);
                assert_eq!(fs::read(&journal).ok(), (change == "journal").then(|| b"held".to_vec()));
                record("refused");
            }).unwrap();
        }
    });
}

#[test]
fn an_independent_writer_in_either_store_blocks_start_without_leaving_an_attempt() {
    isolated(
        concat!(
            "campaign_materials::draft_order::tests::authored_storage::profile_order::original_reservation::",
            "an_independent_writer_in_either_store_blocks_start_without_leaving_an_attempt"
        ),
        &[
            FILE,
            "blocked",
            "materials transaction refused",
            "refused",
            "released",
            "saved-cv-inspection-custody.sqlite3",
            "blocked",
            "borrowed snapshot",
            "original verified",
            "custody transaction refused",
            "refused",
            "released",
            "released",
            "borrowed snapshot",
            "original verified",
            "first start admitted",
        ],
        check_contending_writers,
    );
}

fn check_contending_writers() {
    tauri::async_runtime::block_on(async {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("profile");
        let (profile, original) = original_file(&root).await;
        let authority = FirstInspectionAuthority::for_controlled_writers(&profile);
        historical_inspection::with_still_v1_admission(
            &profile,
            Some(&authority),
            entry(&original),
            |prepared| {
                for leaf in [FILE, "saved-cv-inspection-custody.sqlite3"] {
                    let mut writer = Connection::open(root.join(leaf)).unwrap();
                    let transaction = writer
                        .transaction_with_behavior(TransactionBehavior::Immediate)
                        .unwrap();
                    record(leaf);
                    crate::career_document_db::tests::assert_writer_reservation(
                        &root.join(leaf),
                        true,
                    );
                    let began = Instant::now();
                    assert_no_admission(&root, &prepared);
                    assert!(began.elapsed() < Duration::from_secs(5));
                    record("refused");
                    transaction.rollback().unwrap();
                    if leaf != FILE {
                        crate::career_document_db::tests::assert_writer_reservation(
                            &root.join(leaf),
                            false,
                        );
                    }
                    crate::career_document_db::tests::assert_writer_reservation(
                        &root.join(FILE),
                        false,
                    );
                }
                let AdmissionResult::Admitted { attempt } = observing(|| start(&root, &prepared))
                else {
                    panic!("the unchanged original must remain available after release");
                };
                assert_eq!(attempt.stage, Stage::Admitted);
                record("first start admitted");
            },
        )
        .unwrap();
    });
}

#[test]
fn original_write_reservation_spans_the_real_provider_commit_and_ends_before_publication() {
    use crate::career_document_db::tests::assert_writer_reservation;

    tauri::async_runtime::block_on(async {
        for (point, held, committed, upgrade) in [
            ("before-original-provider-commit", true, false, CV),
            ("after-original-provider-commit", true, true, LETTER),
            ("before-original-publication", false, true, CV),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("profile");
            let (profile, original) = original_file(&root).await;
            let file = root.join(FILE);
            let inode = fs::metadata(&file).unwrap().ino();
            let before = fs::read(&file).unwrap();
            let first = PausedChild::start(&root, ADMIT, point);
            assert_writer_reservation(&file, held);
            let review = Reviews::default().check(&root, &original.review).unwrap();
            assert_eq!(review, Some(original.document.clone()));
            assert_writer_reservation(&file, held);
            assert_eq!(fs::metadata(&file).unwrap().ino(), inode);
            assert_eq!(fs::read(&file).unwrap(), before);
            for suffix in ["-journal", "-wal", "-shm"] {
                assert!(!root.join(format!("{FILE}{suffix}")).exists());
            }
            assert!(!root.join(INSPECTION_SNAPSHOT_FILE).exists());
            assert!(!root.join(INSPECTION_SNAPSHOT_WITNESS_FILE).exists());
            let readback = historical_inspection::recover_recorded_v1(&profile, entry(&original));
            assert_eq!(readback.is_ok(), committed);
            first.release();
            assert_writer_reservation(&file, false);
            assert_eq!(fs::read(&file).unwrap(), before);
            succeeded(child(&root, upgrade));
            succeeded(child(&root, "profile-order-cold-receipt"));
            succeeded(child(&root, "profile-order-cold-history"));
        }
    });
}

#[test]
fn losing_the_original_across_commit_keeps_the_exact_request_out_of_publication() {
    use crate::contract::ReservationPhase;

    tauri::async_runtime::block_on(async {
        for (point, committed) in [
            ("before-original-provider-commit", false),
            ("after-original-provider-commit", true),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("profile");
            let (profile, original) = original_file(&root).await;
            let file = root.join(FILE);
            let retained = temp.path().join("original");
            let before = fs::read(&file).unwrap();
            let first = PausedChild::start(&root, "profile-order-original-changed", point);
            fs::rename(&file, &retained).unwrap();
            fs::copy(&retained, &file).unwrap();
            first.release();
            assert_eq!(fs::read(&file).unwrap(), before);
            assert!(
                historical_inspection::recover_recorded_v1(&profile, entry(&original)).is_err()
            );
            fs::rename(&retained, &file).unwrap();
            assert_eq!(fs::read(&file).unwrap(), before);
            let recovered = historical_inspection::recover_recorded_v1(&profile, entry(&original));
            assert_eq!(recovered.is_ok(), committed);
            if let Ok(prepared) = recovered {
                let binding = prepared.file.binding();
                let expected = prepared
                    .custody
                    .custody(binding, Some(ORIGINAL_START))
                    .unwrap();
                let record = expected.operation.as_ref().unwrap();
                assert_eq!(record.phase, ReservationPhase::Unpublished);
                assert_eq!(record.reservation.request.operation_id, ORIGINAL_START);
                assert_eq!(record.reservation.request.binding, *binding);
                let store = InspectionStore::new(&root, Some(Arc::new(prepared.custody.clone())));
                let check = AdmissionCheck::SavedBinding {
                    binding: binding.clone(),
                };
                let AdmissionReadback::StartReserved { continuation } =
                    store.check(&prepared.file, &check, &Artifacts::AVAILABLE)
                else {
                    panic!("the verified original must recover its sole reservation");
                };
                assert_eq!(continuation.attempt_id, record.reservation.attempt_id);
                assert!(matches!(
                    start(&root, &prepared),
                    AdmissionResult::Unconfirmed { .. }
                ));
                assert_eq!(
                    prepared.custody.custody(binding, Some(ORIGINAL_START)),
                    Some(expected)
                );
            }
            assert!(!root.join(INSPECTION_SNAPSHOT_FILE).exists());
            assert!(!root.join(INSPECTION_SNAPSHOT_WITNESS_FILE).exists());
        }
    });
}
